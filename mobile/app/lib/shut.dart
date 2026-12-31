// What's outside the app while no account is open in it (docs/design/
// encryption-at-rest.md, Outside the app). Its files can't be opened, or not
// yet (at_rest.dart): notifications' and widgets' buttons are answered here,
// as what else would listen starts with the account. Or there's none any
// more: nothing may go on showing whom it knew.

import 'dart:async';

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/services.dart';

import 'app_lock.dart';
import 'map_extras.dart' show MapExtrasHub;
import 'map_widgets.dart' show MapWidgets;
import 'notify.dart';
import 'pure.dart';

class Shut {
  /// How long a press waits for the files: they may just be slow, or being
  /// encrypted. Under what the phone keeps us running for one (Android's 120 s,
  /// PressHold.kt; iOS's 30), after which it would be lost unsaid.
  static Duration get patience => Duration(seconds: defaultTargetPlatform == TargetPlatform.iOS ? 20 : 100);

  static const _drawn = Duration(seconds: 2);

  static Timer? _late;

  /// The account may open while a press is being answered.
  static bool _open = false;

  /// What core says while the files aren't open (filesOpen's show); null:
  /// they are.
  static void opening(Map<String, dynamic>? o) {
    final screen = o?['screen'] as Map?;
    _open = o == null;
    if (o == null) {
      _late?.cancel();
      _late = null;
      // The last run may have left it.
      unawaited(NativeNotify.cancel(_away));
    } else if (screen != null && screen['passes'] != true) {
      unawaited(_answer().then((_) => _sayAway()));
    } else {
      _late ??= Timer(patience, _answer);
    }
  }

  /// The presses that waited for the account, and any to come, until it's
  /// open and [Notifier] and [MapWidgets] listen instead: so both are
  /// listened for before the first wait, never over them.
  static Future<void> _answer() async {
    final ch = NativeNotify.ch;
    MapWidgets.shut(Pure.unopened().buzz);
    try {
      ch.setMethodCallHandler((c) async {
        if (c.method == 'action') await _undone(c.arguments);
      });
      final taken = await ch.invokeMethod<List>('takeActions') ?? const [];
      for (final a in taken) {
        await _undone(a);
      }
      if (taken.isNotEmpty) await NativeNotify.actionsDone();
    } on MissingPluginException {
      // Tests.
    }
  }

  /// A chat not marked read is still unread once it's open; a reply would
  /// be gone.
  static Future<void> _undone(dynamic a) async {
    if (a is! Map || a['kind'] != 'reply') return;
    final s = Pure.unopened(a['group'] as String? ?? '', AppLock.instance.on ? null : a['text'] as String?).reply;
    await _show(s);
    // Android goes on showing the chat's with the reply in it, as if it had
    // gone, though it's cancelled: until another has taken its place, for
    // long enough to be drawn (measured on Android 14; cancelled as soon as
    // it was up, the first stayed).
    if (a['id'] case final int id when defaultTargetPlatform == TargetPlatform.android) {
      await _show(s, id: id, silent: true);
      await Future<void>.delayed(_drawn);
      await NativeNotify.cancel(id);
    }
  }

  static Future<void> _show(Map<String, dynamic> s, {int? id, bool silent = false, bool away = false}) => NativeNotify.show(
      id: id ?? Notifier.idFor(s['tag'] as String),
      title: s['title'] as String,
      body: s['body'] as String,
      group: s['group'] as String?,
      stack: s['stack'] as String?,
      silent: silent,
      away: away);

  static final _away = Notifier.idFor(Pure.unopened().away['tag'] as String);

  /// Nothing comes in, and with the app not in front nobody would know:
  /// Android's own notice goes on saying we're connected. Once, though each
  /// start finds it again.
  static Future<void> _sayAway() async {
    if ((await NativeNotify.up()).any((n) => n['id'] == _away) || _open) return;
    await _show(Pure.unopened().away, away: true);
  }

  /// No account here (any more: one whose key was lost was started over,
  /// say): the widgets' friends, the notifications, and the chats the
  /// launcher and the share sheet offer go.
  static Future<void> forget() async {
    await MapExtrasHub.stop();
    try {
      await NativeNotify.ch.invokeMethod('forget');
    } on MissingPluginException {
      // Tests.
    }
  }
}
