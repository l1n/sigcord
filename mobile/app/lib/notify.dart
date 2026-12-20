// Notifications. guild-core decides which new messages deserve one (it
// has applied mutes, levels and Do Not Disturb, and hidden what AutoMod
// flagged) and folds them as the desktop does (Pure.notifyFold: one per
// chat, held and counted, bursts as one, the chat on screen skipped); here
// we only show them, through the "signal_guilds/notify" channel (Notify.kt:
// NotificationManager; Notify.swift: UNUserNotificationCenter). Also the
// Mute and Notifications menus.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'pure.dart';
import 'store.dart';
import 'theme.dart';

class NativeNotify {
  static const ch = MethodChannel('signal_guilds/notify');

  static Future<bool> request() async {
    try {
      return await ch.invokeMethod<bool>('request') ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  /// [chat]: a chat's conversation (Android shows it with photos, Mark
  /// read and Reply; iOS with the sender's photo and the same buttons);
  /// see [Notifier.conversation].
  static Future<void> show(
      {required int id, required String title, required String body, String? group, String? server, String? event, Json? chat}) async {
    try {
      await ch.invokeMethod('show', {'id': id, 'title': title, 'body': body, 'group': group, 'server': server, 'event': event, ...?chat});
    } on MissingPluginException {
      // No native side (tests): nothing to show.
    }
  }

  /// The presses [Notifier] took with "takeActions" are handled: iOS ends
  /// the background time it started the app with (Android has no need).
  static Future<void> actionsDone() async {
    try {
      await ch.invokeMethod('actionsDone');
    } on MissingPluginException {
      // Android, and tests.
    }
  }

  static Future<void> cancel(int id) async {
    try {
      await ch.invokeMethod('cancel', {'id': id});
    } on MissingPluginException {
      // As above.
    }
  }
}

/// Shows [GuildStore.notifications] as system notifications.
class Notifier with WidgetsBindingObserver {
  Notifier(this.store);
  final GuildStore store;

  /// Opens the Events screen (set by the home screen, which can navigate).
  void Function(String? server)? onEvent;

  /// Gather this long, so a burst is folded at once (core's GATHER_MS).
  static const gather = Duration(milliseconds: 400);

  StreamSubscription<Json>? _sub;
  final _batch = <Json>[];
  Timer? _timer;

  /// When core said to fold again, to show what it held back.
  Timer? _wake;

  /// The last fold's state, for the next (core's, kept as it gave it).
  Json _fold = const {};
  bool _foreground = true;
  String? _lastGroup;

  /// When each chat was last seen or read here (ms), so a notification
  /// still loading its photos then isn't shown after all.
  final _cleared = <String, int>{};

  bool _started = false;

  /// Once (the account's opening starts it; the home screen asks again).
  Future<void> start() async {
    if (_started) return;
    _started = true;
    WidgetsBinding.instance.addObserver(this);
    _foreground = WidgetsBinding.instance.lifecycleState == null || WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed;
    NativeNotify.ch.setMethodCallHandler((call) async {
      if (call.method == 'opened') _open(call.arguments);
      if (call.method == 'action') await _action(call.arguments);
    });
    _sub = store.notifications.listen(_add);
    store.addListener(_onStore);
    // A tap that launched us, and Mark read or Reply presses from before.
    try {
      _open(await NativeNotify.ch.invokeMethod('launchTarget'));
      final taken = (await NativeNotify.ch.invokeMethod<List>('takeActions')) ?? const [];
      for (final a in taken) {
        try {
          await _action(a);
        } catch (e) {
          // One that fails (a chat since left, say) mustn't stop the rest.
          debugPrint('notification action failed: $e');
        }
      }
      if (taken.isNotEmpty) await NativeNotify.actionsDone();
    } on MissingPluginException {
      return;
    }
  }

  /// Mark read or Reply on a chat's notification. iOS keeps us running
  /// until this returns (a live press waits for the answer).
  Future<void> _action(dynamic a) async {
    if (a is! Map) return;
    var group = a['group'] as String?;
    if (group == null || group.isEmpty) return;
    // The demo's world is made anew at each start, under new ids: a press
    // that started the app names its chat by the last world's (FFI
    // demo_chat). A real account's ids don't change.
    if (store.demo) group = await store.guild.call('demo_chat', {'group': group}) as String? ?? group;
    _cleared[group] = DateTime.now().millisecondsSinceEpoch;
    if (a['kind'] == 'reply') {
      final why = await store.replyIn(group, a['text'] as String? ?? '');
      if (why != null) {
        // Its tap opens the chat, where a reply that failed on its way
        // waits with Retry. Not under the chat's own id: its next message
        // would replace this at once.
        NativeNotify.show(
            id: idFor('reply-failed:$group'), title: 'Couldn’t send your reply', body: why, group: group, server: a['server'] as String?);
      }
    } else {
      await store.markReadIn(group);
    }
  }

  /// Ask to show notifications (Android 13+ and iOS ask the user once).
  Future<bool> ask() => NativeNotify.request();

  void stop() {
    if (!_started) return;
    _started = false;
    WidgetsBinding.instance.removeObserver(this);
    store.removeListener(_onStore);
    _sub?.cancel();
    _timer?.cancel();
    _wake?.cancel();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _foreground = state == AppLifecycleState.resumed;
    if (_foreground) {
      _clear(store.group);
      // The open chat wasn't read while we were away (GuildStore.inFront).
      store.backInFront();
    }
  }

  Future<void> _open(dynamic target) async {
    if (target is! Map) return;
    final server = target['server'] as String?;
    final event = target['event'] as String?;
    if (event != null && event.isNotEmpty) {
      // A reminder that an event we're interested in is starting.
      if (server != null && server.isNotEmpty && store.serverId != server) await store.selectServer(server, openFirst: true);
      onEvent?.call(server);
      return;
    }
    final group = target['group'] as String?;
    if (group == null || group.isEmpty) return;
    // Back from there returns to the chat that was open.
    await store.jumpToChat(group, server: server);
  }

  /// The chat on screen has been seen: drop its notification.
  void _onStore() {
    final g = store.group;
    if (g != _lastGroup) {
      _lastGroup = g;
      if (_foreground) _clear(g);
    }
  }

  /// Seen: its notification goes (core counts afresh from its read marker).
  void _clear(String? group) {
    if (group == null) return;
    _cleared[group] = DateTime.now().millisecondsSinceEpoch;
    NativeNotify.cancel(idFor(group));
  }

  void _add(Json n) {
    _batch.add(n);
    _timer ??= Timer(gather, _flush);
  }

  /// Fold what was gathered (or nothing, when core said to look again)
  /// and post what core says to show.
  void _flush() {
    _timer = null;
    final batch = List<Json>.of(_batch);
    _batch.clear();
    final Json f;
    try {
      f = Pure.notifyFold(batch, _fold, open: _foreground ? store.group : null);
    } catch (e) {
      debugPrint('notify_fold: $e');
      return;
    }
    _fold = (f['state'] as Map).cast<String, dynamic>();
    final at = DateTime.now().millisecondsSinceEpoch;
    for (final s in (f['shown'] as List).cast<Map>()) {
      _post(s.cast<String, dynamic>(), at);
    }
    final wake = f['wake_at'] as int?;
    _wake?.cancel();
    // A burst being gathered folds them too.
    _wake = wake == null ? null : Timer(Duration(milliseconds: wake > at ? wake - at : 0), () => _timer ?? _flush());
  }

  void _post(Json s, int at) {
    final group = s['group'] as String?;
    if (group == null) {
      // An event reminder, or many chats at once.
      NativeNotify.show(
          id: idFor(s['tag'] as String),
          title: s['title'] as String? ?? '',
          body: s['body'] as String? ?? '',
          server: s['server'] as String?,
          event: s['event'] as String?);
      return;
    }
    unawaited(_showChat(group, s, at));
  }

  Future<void> _showChat(String group, Json s, int at) async {
    final photos = <String, Uint8List?>{};
    for (final m in (s['messages'] as List).cast<Map>()) {
      final who = m['sender'] as String? ?? '';
      if (photos.containsKey(who)) continue;
      // A webhook's or bridged author's post: the picture its host sent
      // (an attachment), not the host's own photo.
      final picture = m['webhook_avatar'] as Json?;
      photos[who] = picture != null
          ? await store.attachmentBytes(picture)
          : m['webhook'] == true
              ? null
              : await store.avatarOf(m['author'] as String? ?? '');
    }
    // Read or opened while the photos loaded: nothing to show.
    if ((_cleared[group] ?? 0) >= at) return;
    NativeNotify.show(
        id: idFor(group),
        title: s['title'] as String? ?? '',
        body: s['body'] as String? ?? '',
        group: group,
        server: s['server'] as String?,
        chat: conversation(s, photos));
  }

  /// What Android and iOS show for a chat core folded ([s], one of its
  /// `shown`): its name, its kind, whether Reply makes sense, and each
  /// message with its sender's photo or initial (iOS shows the newest
  /// sender's).
  static Json conversation(Json s, Map<String, Uint8List?> photos) {
    return {
      'conversation': s['chat'] as String? ?? '',
      'groupChat': s['direct'] != true,
      'canReply': s['reply'] == true,
      'messages': [
        for (final m in (s['messages'] as List).cast<Map>())
          {
            'author': m['sender'] as String? ?? '',
            'name': m['name'] as String? ?? '',
            'text': m['text'] as String? ?? '',
            'at': m['at'] as int? ?? 0,
            'initial': Pure.initials(m['name'] as String? ?? ''),
            // As the chat colours their initial.
            'color': avatarColor(m['seed'] as String? ?? '').toARGB32(),
            'avatar': photos[m['sender']],
          }
      ],
    };
  }

  /// One notification id per chat, so a newer one replaces the last.
  static int idFor(String group) => (group.hashCode & 0x3fffffff) | 1;
}

/// Mute choices (null: until turned back on), as in Discord.
const muteFor = <(String, Duration?)>[
  ('For 15 minutes', Duration(minutes: 15)),
  ('For 1 hour', Duration(hours: 1)),
  ('For 8 hours', Duration(hours: 8)),
  ('For 24 hours', Duration(hours: 24)),
  ('Until I turn it back on', null),
];

/// Mute and notification level for a server (its id) or a channel or chat
/// (its group). [inherit]: the label for following the server's setting.
Future<void> showNotifyOptions(BuildContext context, GuildStore store,
    {required String target, required String noun, String? inherit}) async {
  final s = await store.notifySetting(target);
  if (!context.mounted) return;
  final muted = s['muted'] == true;
  var level = s['level'] as String? ?? 'default';
  // Without a server to follow, the default is every message.
  if (inherit == null && level == 'default') level = 'all';
  final until = s['muted_until'] as int?;
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(vertical: 8),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          _heading(muted ? '${noun.toUpperCase()} IS MUTED' : 'MUTE ${noun.toUpperCase()}'),
          if (muted) ...[
            ListTile(
              leading: const Icon(Icons.notifications_active_outlined),
              title: Text('Unmute $noun'),
              subtitle:
                  Text(s['forever'] == true || until == null ? 'Muted until you turn it back on' : 'Muted until ${Pure.whenLabel(until)}'),
              onTap: () {
                Navigator.pop(ctx);
                store.setNotify(target, level: s['level'] as String? ?? 'default');
              },
            ),
          ] else
            for (final (label, d) in muteFor)
              ListTile(
                dense: true,
                leading: const Icon(Icons.notifications_off_outlined),
                title: Text(label),
                onTap: () {
                  Navigator.pop(ctx);
                  store.setNotify(target,
                      level: s['level'] as String? ?? 'default',
                      mutedUntil: d == null ? null : DateTime.now().add(d).millisecondsSinceEpoch,
                      forever: d == null);
                },
              ),
          const Divider(),
          _heading('NOTIFICATIONS'),
          RadioGroup<String>(
            groupValue: level,
            onChanged: (v) {
              Navigator.pop(ctx);
              store.setNotify(target, level: v ?? 'default', mutedUntil: muted ? until : null, forever: muted && s['forever'] == true);
            },
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              for (final (value, label) in [
                if (inherit != null) ('default', inherit),
                ('all', 'All messages'),
                ('mentions', 'Only @mentions'),
                ('nothing', 'Nothing'),
              ])
                RadioListTile<String>(
                  dense: true,
                  value: value,
                  title: Text(label),
                ),
            ]),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
            child:
                Text('A mention still notifies while muted, but not with Nothing.', style: TextStyle(fontSize: 12, color: Palette.muted)),
          ),
        ]),
      ),
    ),
  );
}

Widget _heading(String t) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 10, 16, 4),
      child: Text(t, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
    );
