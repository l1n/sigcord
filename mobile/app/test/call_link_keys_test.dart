import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/call_link_keys.dart';
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/native.dart' show Guild;

/// The phone's preferences and core's store, each stopping (a kill) when
/// [dies] names the step about to run, or the one just done.
class _Phone {
  _Phone(this.prefs);
  final Map<String, String> prefs;
  final kept = <String, String>{};
  final asked = <String>[];
  String? dies;

  /// Rooms core can't read back.
  Set<String> refused = {};

  void _step(String s) {
    asked.add(s);
    if (dies == s) throw StateError('killed at $s');
  }

  Future<Object?> native(String method, [Map<String, Object?>? args]) async {
    _step('before $method');
    Object? out;
    switch (method) {
      case 'oldLinkKeys':
        out = jsonEncode(prefs);
      case 'dropOldLinkKeys':
        (jsonDecode(args!['keys'] as String) as Map).forEach((room, admin) {
          if (prefs[room] == admin) prefs.remove(room);
        });
    }
    _step('after $method');
    return out;
  }

  Future<dynamic> core(String method, Map<String, dynamic> p) async {
    _step('before $method');
    dynamic out;
    switch (method) {
      case 'call_links_move_in':
        final keys = (p['keys'] as Map).cast<String, String>();
        keys.forEach((r, a) => refused.contains(r) ? null : kept.putIfAbsent(r, () => a));
        out = [for (final e in keys.entries) if (kept[e.key] == e.value) e.key];
      case 'call_link_admin':
        out = kept[p['room_id']];
      case 'call_link_keep':
        kept[p['room_id'] as String] = p['admin'] as String;
    }
    _step('after $method');
    return out;
  }

  CallLinkKeys get keys => CallLinkKeys(core, native: native);
}

class _Guild implements Guild {
  _Guild(this.phone);
  final _Phone phone;
  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) => phone.core(method, params);
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) async => {'presentation': 'p'};
  @override
  dynamic noSuchMethod(Invocation i) => super.noSuchMethod(i);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const old = {'room1': 'admin1', 'room2': 'admin2'};
  const steps = ['oldLinkKeys', 'call_links_move_in', 'dropOldLinkKeys'];

  test('an earlier build\'s passkeys go to core, then leave the preferences', () async {
    final p = _Phone({...old});
    await p.keys.moveOld();
    expect(p.kept, old);
    expect(p.prefs, isEmpty);
    expect(p.asked, [for (final s in steps) ...['before $s', 'after $s']]);
    // Nothing to move: core isn't asked.
    p.asked.clear();
    await p.keys.moveOld();
    expect(p.asked, ['before oldLinkKeys', 'after oldLinkKeys']);
  });

  test('stopped at any point, each is somewhere, and the next start finishes', () async {
    for (final at in [for (final s in steps) ...['before $s', 'after $s']]) {
      final p = _Phone({...old})..dies = at;
      await p.keys.moveOld();
      for (final e in old.entries) {
        expect([p.prefs[e.key], p.kept[e.key]], contains(e.value), reason: at);
      }
      p.dies = null;
      final next = p.keys;
      await next.moveOld();
      expect([p.kept, p.prefs], [old, isEmpty], reason: at);
      expect(await next.of('room1'), 'admin1', reason: at);
    }
  });

  test('one core can\'t take stays, and still opens its link', () async {
    final p = _Phone({...old})..refused = {'room2'};
    final k = p.keys;
    await k.moveOld();
    expect([p.prefs, p.kept], [{'room2': 'admin2'}, {'room1': 'admin1'}]);
    expect(await k.of('room2'), 'admin2');
    expect(await k.of('room3'), null);
    // And with core failing altogether.
    p.dies = 'before call_links_move_in';
    final j = p.keys;
    await j.moveOld();
    p.dies = 'before call_link_admin';
    expect(await j.of('room2'), 'admin2');
  });

  test('the phone\'s calls keep a link\'s passkey before making it, and join with it', () async {
    final p = _Phone({'old': 'old admin'});
    final asked = <String>[];
    Map<dynamic, dynamic>? joined;
    const channel = MethodChannel('signal_guilds/calls');
    final m = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    m.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls/events'), (_) async => null);
    m.setMockMethodCallHandler(channel, (c) async {
      asked.add(c.method);
      switch (c.method) {
        case 'oldLinkKeys' || 'dropOldLinkKeys':
          return p.native(c.method, (c.arguments as Map?)?.cast<String, Object?>());
        case 'newLink':
          return jsonEncode({'link': 'L', 'root_key': 'k', 'room_id': 'new', 'admin': 'new admin'});
        case 'createLink':
          expect(p.kept['new'], 'new admin');
          return jsonEncode({'link': 'L', 'room': 'new'});
        case 'linkKeys':
          return jsonEncode({'root_key': 'k', 'room_id': (c.arguments as Map)['link']});
        case 'micPermission':
          return true;
        case 'joinLink':
          joined = c.arguments as Map;
      }
      return null;
    });
    addTearDown(() => m.setMockMethodCallHandler(channel, null));
    final s = RingRtcCallService(_Guild(p));
    await s.start('me');
    await s.createLink('Book club');
    for (final (room, admin) in [('new', 'new admin'), ('old', 'old admin'), ('theirs', null)]) {
      await s.joinLink(room);
      expect(joined!['admin'], admin, reason: room);
    }
    // One that can't be kept isn't made.
    asked.clear();
    p.dies = 'before call_link_keep';
    await expectLater(s.createLink('x'), throwsStateError);
    expect(asked, isNot(contains('createLink')));
    s.dispose();
  });

  test('neither phone writes a passkey to its preferences', () {
    final ios = File('ios/Runner/Calls.swift').readAsStringSync();
    final android = File('android/app/src/main/kotlin/org/signalguilds/signal_guilds/Calls.kt').readAsStringSync();
    expect(ios, isNot(contains('.set(admin')));
    expect(android, isNot(contains('putString')));
  });
}
