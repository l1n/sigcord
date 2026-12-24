// The call over the lock screen (Android: CallScreen.kt), as Signal's own
// app has it: a screen with only the call, shown over the keyguard, never
// the app. What it shows is the call state's in guild-core
// (calls::screen, through Pure.callScreen); this only sends it on as it
// changes and does what its buttons say, as the app's own buttons do.

import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'background.dart';
import 'pure.dart';
import 'store.dart';

class LockCall {
  LockCall(this.store);
  final GuildStore store;

  /// What was sent last (its JSON), so the same isn't sent again.
  String? _sent;
  Timer? _tick;
  bool _closed = false;

  /// Android's alone: iOS wakes only Signal's own app for calls
  /// (background.dart), so ours rings only while it's open.
  bool get _here => defaultTargetPlatform == TargetPlatform.android;

  /// The screen now, as core says (null: no call to show).
  Map<String, dynamic>? get screen {
    final c = store.calls;
    if (c.state == null) return null;
    final people = <String, String>{};
    final places = <String, Map<String, dynamic>>{};
    for (final a in [c.peer, c.groupRing?.from]) {
      if (a != null) people[a] = store.nameOf(a);
    }
    for (final g in [c.groupRing?.group, c.group]) {
      if (g == null) continue;
      final p = store.callPlace(g);
      places[g] = {'place': p.$1, 'server': p.$2};
    }
    return Pure.callScreen(c.state, people: people, places: places, speaker: c.speaker, now: c.now());
  }

  /// The calls changed (or a name came): send the screen on if it did.
  void changed() {
    if (!_here || _closed) return;
    final s = screen;
    // A connected call's timer: asked again each second.
    if (s?['tick'] == true) {
      _tick ??= Timer.periodic(const Duration(seconds: 1), (_) => changed());
    } else {
      _tick?.cancel();
      _tick = null;
    }
    final json = s == null ? null : jsonEncode(s);
    if (json == _sent) return;
    _sent = json;
    NativeBackground.callScreen(json);
  }

  /// A button pressed on it (by its id). Decline and the notification's
  /// Answer are the store's; these are the rest.
  void press(String id) {
    final c = store.calls;
    final Future<void>? done = switch (id) {
      'accept' => c.accept(),
      'join' => _join(),
      'mute' => c.toggleMute(),
      'speaker' => c.toggleSpeaker(),
      'hangup' => c.hangup(),
      _ => null,
    };
    done?.catchError((Object e) => store.showNotice('$e'));
  }

  /// Join the group call ringing us, with no screen of the app's up: its
  /// call screen shows it once the app's opened.
  Future<void> _join() async {
    final r = store.calls.groupRing;
    if (r == null) return;
    final place = store.callPlace(r.group).$1;
    await store.calls.join(r.group, title: place.isEmpty ? 'Group call' : place);
  }

  /// The account's closing: nothing to show.
  void dispose() {
    _closed = true;
    _tick?.cancel();
    _tick = null;
    if (_sent != null) NativeBackground.callScreen(null);
    _sent = null;
  }
}
