// The call over the lock screen (lock_call.dart, Android's CallScreen.kt):
// what the app sends the native screen is core's call screen as the call
// goes (rings, answered, connected and timed, muted, over), and its
// buttons do what the app's own do. Against a fake session; the demo's
// call service, whose engine never answers here, so the test says what
// the engine would. No call is made.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore;

/// A session that knows Ada, Bo and the Family group; records what's asked.
class _Guild extends Fake implements Guild {
  final changes$ = StreamController<Map<String, dynamic>>.broadcast(sync: true);
  final asked = <String>[];
  @override
  Stream<Map<String, dynamic>> get changes => changes$.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    asked.add(method);
    return switch (method) {
      'messages' => <dynamic>[],
      'contacts' => [
          {'aci': 'ada', 'name': 'Ada'},
          {'aci': 'bo', 'name': 'Bo'},
        ],
      'channels' => {
          'categories': [
            {
              'channels': [
                {'group': fam, 'name': 'Family'},
              ],
            },
          ],
        },
      _ => null,
    };
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
}

/// A Signal group's id, as core reads them (32 bytes, base64).
final fam = base64Encode(List<int>.filled(32, 3));

const id = '17008902187523795001';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  const background = MethodChannel('signal_guilds/background');
  late List<Map<String, dynamic>?> screens;
  late _Guild g;
  late GuildStore store;
  var t = DateTime.fromMillisecondsSinceEpoch(1000000);

  setUp(() async {
    screens = [];
    binding.defaultBinaryMessenger.setMockMethodCallHandler(background, (call) async {
      if (call.method == 'callScreen') {
        final s = (call.arguments as Map)['screen'] as String?;
        screens.add(s == null ? null : (jsonDecode(s) as Map).cast<String, dynamic>());
      }
      return null;
    });
    g = _Guild();
    store = GuildStore(g, demo: true);
    store.calls.now = () => t;
    // The names are known (as a linked account's are, from its chats).
    await store.contacts();
  });
  tearDown(() {
    binding.defaultBinaryMessenger.setMockMethodCallHandler(background, null);
  });

  Future<void> say(Map<String, dynamic> e) async {
    g.changes$.add({'type': 'call', ...e});
    await Future<void>.delayed(Duration.zero);
  }

  Map<String, dynamic> phase(String p) => {'event': 'phase', 'peer': 'ada', 'call': id, 'phase': p, 'video': false, 'reason': 'RemoteHangup'};

  /// A press on the native screen, as Android sends it.
  Future<void> press(String button) async {
    await binding.defaultBinaryMessenger.handlePlatformMessage(
        background.name, background.codec.encodeMethodCall(MethodCall('callAction', button)), (_) {});
    await Future<void>.delayed(Duration.zero);
  }

  List<String> ids(Map<String, dynamic>? s) => [for (final b in (s?['buttons'] as List? ?? const [])) (b as Map)['id'] as String];

  test('a 1:1 call over the lock screen, from its ring to its end', () async {
    await say(phase('incoming'));
    final ring = screens.last!;
    expect((ring['key'], ring['title'], ring['status'], ring['ringing']), ('call-$id', 'Ada', 'Incoming voice call', true));
    expect(ids(ring), ['decline', 'accept']);
    expect(ring['key'], store.calls.ringNoticeKey?.key, reason: 'the ring’s own notification’s key');

    await press('accept');
    expect(g.asked, contains('call_accept'));
    expect((screens.last!['status'], screens.last!['ringing']), ('Connecting…', false));
    expect(ids(screens.last), ['mute', 'speaker', 'hangup']);

    await say(phase('connected'));
    expect((screens.last!['status'], screens.last!['tick']), ('Connected · 0:00', true));
    // The timer: asked again each second.
    final n = screens.length;
    t = t.add(const Duration(seconds: 42));
    await Future<void>.delayed(const Duration(milliseconds: 1100));
    expect(screens.length, greaterThan(n));
    expect(screens.last!['status'], 'Connected · 0:42');

    await press('mute');
    expect(g.asked, contains('call_mute'));
    final muted = (screens.last!['buttons'] as List).first as Map;
    expect((muted['label'], muted['on']), ('Unmute', true));
    await press('speaker');
    expect(((screens.last!['buttons'] as List)[1] as Map)['on'], true);

    await press('hangup');
    expect(g.asked, contains('call_hangup'));
    await say(phase('ended'));
    expect(screens.last!['status'], 'Call ended');
    expect(screens.last!['buttons'], isEmpty);
    t = t.add(const Duration(seconds: 3));
    store.calls.tick();
    expect(screens.last, isNull, reason: 'over and said: the screen goes');
    store.dispose();
  });

  test('declined from the lock screen: the screen goes at once', () async {
    await say(phase('incoming'));
    await press('decline');
    expect(g.asked, contains('call_hangup'));
    expect(screens.last, isNull);
    store.dispose();
  });

  test('a group’s ring, joined from the lock screen', () async {
    await say({'event': 'group_ring', 'group': fam, 'ring': '7', 'from': 'bo', 'update': 'requested'});
    // Where, once its chat is looked up.
    await Future<void>.delayed(const Duration(milliseconds: 10));
    final ring = screens.last!;
    expect((ring['title'], ring['status']), ('Family', 'Bo is calling you'));
    expect(ids(ring), ['decline', 'join']);
    await press('join');
    expect(g.asked, contains('call_join_group'));
    expect((store.calls.title, screens.last!['title'], screens.last!['status']), ('Family', 'Family', 'Connecting…'));
    expect(ids(screens.last), ['mute', 'speaker', 'hangup']);
    await say({'event': 'group', 'group': fam, 'phase': 'joined'});
    expect(screens.last!['status'], 'Voice connected');
    await say({'event': 'group', 'group': fam, 'phase': 'left'});
    expect(screens.last, isNull);
    store.dispose();
  });

  test('the account closing takes the screen down; iOS has none', () async {
    await say(phase('incoming'));
    expect(screens.last, isNotNull);
    store.dispose();
    expect(screens.last, isNull);

    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    screens.clear();
    final ig = _Guild();
    final ios = GuildStore(ig, demo: true);
    ig.changes$.add({'type': 'call', ...phase('incoming')});
    await Future<void>.delayed(Duration.zero);
    expect(ios.calls.ringingUs, isTrue);
    expect(screens, isEmpty);
    ios.dispose();
  });
}
