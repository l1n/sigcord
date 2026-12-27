// When scheduled messages are due, for the phone's own clock: the app may
// be asleep or closed then, and core sends only while it runs. Android
// sets an alarm for each (Later.kt), which wakes us, or without Stay
// connected reminds the person; iOS lets no app run at a set time, so
// there it's always the reminder (Later.swift). Core says what waits and
// has the words (guild_core::scheduled, scheduled_reminders).

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'background.dart';
import 'store.dart';

/// How core can send while nobody's using this phone (its Runs).
String laterRuns() => NativeBackground.stays.value
    ? 'phone'
    : LaterAlarms.reminds.value
        ? 'open'
        : 'unreminded';

class LaterAlarms {
  static const ch = MethodChannel('signal_guilds/later');
  static StreamSubscription<Json>? _sub;
  static AppLifecycleListener? _life;

  /// Our notifications are on, as last heard: a reminder would show.
  static final reminds = ValueNotifier(true);
  static int _asked = 0;

  /// Once the account is open: the alarms follow what waits.
  static void start(GuildStore store) {
    unawaited(NativeBackground.state());
    unawaited(_allowed());
    _sub?.cancel();
    _life?.dispose();
    // Left with one that's due and still here (no connection, slowmode): it
    // has a reminder to come again, as the one at its time doesn't show
    // over the app. Back, perhaps from the phone's settings: are they on?
    _life = AppLifecycleListener(onHide: () => unawaited(_set(store)), onResume: () => unawaited(_allowed()));
    _sub = store.guild.changes.where((c) => c['type'] == 'scheduled').listen((_) => _set(store));
    unawaited(_set(store));
  }

  /// No account here any more.
  static Future<void> stop() {
    _sub?.cancel();
    _sub = null;
    _life?.dispose();
    _life = null;
    _asked++;
    return _tell(const []);
  }

  static Future<void> _allowed() async {
    try {
      reminds.value = await ch.invokeMethod<bool>('allowed') ?? true;
    } on MissingPluginException {
      // Tests: no native side.
    }
  }

  static Future<void> _set(GuildStore store) async {
    final mine = ++_asked;
    try {
      final all = (await store.guild.call('scheduled_reminders') as List).cast<Json>();
      if (mine != _asked) return;
      await _tell([
        for (final r in all)
          if (r['shown'] case final Json s) {'id': r['id'], 'at': r['at'], 'remind': r['remind_at'], 'title': s['title'], 'body': s['body'], 'group': s['group'], 'server': s['server']},
      ]);
    } catch (_) {
      // The session has gone: the next one sets them.
    }
  }

  static Future<void> _tell(List<Json> items) async {
    try {
      await ch.invokeMethod('set', {'items': items});
    } on MissingPluginException {
      // Tests: no native side.
    }
  }
}
