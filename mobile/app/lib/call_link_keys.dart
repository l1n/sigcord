// The admin passkeys of the call links we made. Core keeps them, for every
// app (guild-core's client/link_passkeys.rs); builds before December 2026 kept
// them in the phone's preferences, which an iPhone puts in its backups. Losing
// one loses its link for good, so each goes from there only once core has
// read it back: stopped anywhere, at least one place has it, and the next
// start carries on.

import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'calls.dart' show NativeCalls;
import 'native.dart' show Guild;

class CallLinkKeys {
  CallLinkKeys(this.core, {this.native = NativeCalls.invoke<Object?>});

  /// The bridge ([Guild.call]).
  final Future<dynamic> Function(String method, Map<String, dynamic> params) core;

  /// The calls plugin.
  final Future<Object?> Function(String method, [Map<String, Object?>? args]) native;

  /// Those core hasn't taken (yet).
  Map<String, String> _old = const {};
  Future<void> _moved = Future.value();

  /// Move an earlier build's over; never throws. Only for a real account:
  /// the demo's core forgets.
  Future<void> moveOld() => _moved = _move();

  Future<void> _move() async {
    try {
      _old = (jsonDecode(await native('oldLinkKeys') as String? ?? '{}') as Map).cast<String, String>();
      if (_old.isEmpty) return;
      final kept = (await core('call_links_move_in', {'keys': _old}) as List).cast<String>().toSet();
      final done = {
        for (final e in _old.entries)
          if (kept.contains(e.key)) e.key: e.value,
      };
      if (done.length < _old.length) debugPrint('call links: ${_old.length - done.length} passkeys stay in the preferences');
      await native('dropOldLinkKeys', {'keys': jsonEncode(done)});
    } catch (e) {
      debugPrint("call links: couldn't move the passkeys, trying again at the next start: $e");
    }
  }

  /// Keep a new link's, before the link is made; throws if it couldn't be.
  Future<void> keep(String room, String admin) async => core('call_link_keep', {'room_id': room, 'admin': admin});

  /// The passkey of [room]'s link, if we made it.
  Future<String?> of(String room) async {
    await _moved;
    String? admin;
    try {
      admin = await core('call_link_admin', {'room_id': room}) as String?;
    } catch (e) {
      debugPrint('call links: joining without core: $e');
    }
    return admin ?? _old[room];
  }
}

/// The move on this phone, with its own preferences (made-up passkeys put
/// there by hand) and the demo's core, in a folder that goes after.
// Not translated: for us: `dev` reads it.
Future<String> linkKeysSelftest(String dir) async {
  if (File('$dir/presage.db').existsSync()) return "FAIL a linked account's passkeys aren't for this";
  Future<Map<String, dynamic>> old() async => jsonDecode(await NativeCalls.invoke<String>('oldLinkKeys') ?? '{}') as Map<String, dynamic>;
  final before = await old();
  if (before.isEmpty) return 'FAIL no passkeys in the preferences';
  final tmp = await Directory.systemTemp.createTemp('link-keys');
  Guild? g;
  try {
    g = await Guild.start({'mode': 'demo', 'live': false, 'data_dir': tmp.path});
    final keys = CallLinkKeys(g.call);
    await keys.moveOld();
    for (final e in before.entries) {
      if (await g.call('call_link_admin', {'room_id': e.key}) != e.value) return "FAIL core hasn't one of them";
    }
    final left = await old();
    return left.isEmpty ? 'PASS ${before.length} moved' : 'FAIL ${left.length} still in the preferences';
  } finally {
    await g?.stop();
    await tmp.delete(recursive: true);
  }
}
