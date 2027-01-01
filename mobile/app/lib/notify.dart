// Notifications. guild-core decides which new messages deserve one (it
// has applied mutes, levels and Do Not Disturb, and hidden what AutoMod
// flagged) and folds them as the desktop does (Pure.notifyFold: one per
// chat, held and counted, bursts as one, the chat on screen skipped), and
// says which go, their chat read here or on another device; here we only
// show them and take them down, through the "signal_guilds/notify" channel
// (Notify.kt: NotificationManager; Notify.swift: UNUserNotificationCenter).
// The menus' mute and notification rows are notify_menu.dart's.

import 'dart:async';
import 'dart:convert' show utf8;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_badge.dart';
import 'app_lock.dart';
import 'map_play/moments.dart' show MapMoments;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

class NativeNotify {
  static const ch = MethodChannel('signal_guilds/notify');

  /// The language changed: the phone holds the buttons' words, and
  /// Android's channels' names, for us. It asks core for them itself.
  static Future<void> wordsChanged() async {
    try {
      await ch.invokeMethod<void>('words');
    } on MissingPluginException {
      // No phone under it.
    }
  }

  static Future<bool> request() async {
    try {
      return await ch.invokeMethod<bool>('request') ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  /// [chat]: a chat's conversation (Android shows it with photos, Mark
  /// read and Reply; iOS with the sender's photo and the same buttons);
  /// see [Notifier.conversation]. [number]: that chat's share of the
  /// app's badge, for Android's launchers (app_badge.dart). Not the count
  /// itself: iOS put a notification's number on the icon when its banner
  /// had gone, over any newer count the app had set since. [quiet]: in the
  /// place of the one that's up, with no sound or banner, and not at all if
  /// the user swept that one away. [silent]: no sound or banner either, but
  /// there's news in it, so it's posted whatever is up. [message]: it's
  /// about this message of ours (when it was sent): a tap opens the chat
  /// there, and it has no buttons and no share in any badge. [stack]: the
  /// phone lists it in this stack, not in its chat's. [map]: a moment on the friend map
  /// (map_play/moments.dart): {aci, ask?, answers?: [{id, label, opens}]};
  /// its tap opens the map, and an ask's answers are its buttons.
  /// [locked]: App lock has sigcord locked: no buttons.
  static Future<void> show(
      {required int id,
      required String title,
      required String body,
      String? group,
      String? server,
      String? event,
      Json? chat,
      Json? map,
      int? number,
      int? message,
      String? stack,
      bool silent = false,
      bool quiet = false,
      bool locked = false,
      bool away = false}) async {
    try {
      await ch.invokeMethod('show', {
        'id': id,
        'title': title,
        'body': body,
        'group': group,
        'server': server,
        'event': event,
        ...?chat,
        if (map != null) 'map': map,
        if (number != null) 'number': number,
        if (message != null) 'message': message,
        if (stack != null) 'stack': stack,
        if (quiet) 'quiet': true,
        if (silent) 'silent': true,
        if (locked) 'locked': true,
        // Only while we aren't in front.
        if (away) 'away': true,
      });
    } on MissingPluginException {
      // No native side (tests): nothing to show.
    }
  }

  /// The number on the app's icon (iOS; Android's launchers count the
  /// notifications' numbers instead: app_badge.dart).
  static Future<void> setBadge(int count) async {
    try {
      await ch.invokeMethod('setBadge', {'count': count});
    } on MissingPluginException {
      // As above.
    }
  }

  /// The presses [Notifier] took with "takeActions" are handled: the phone
  /// lets go of the process it held for them (iOS's background task,
  /// Android's short foreground service).
  static Future<void> actionsDone() async {
    try {
      await ch.invokeMethod('actionsDone');
    } on MissingPluginException {
      // Tests.
    }
  }

  /// What the system has up of ours, {id, body} each: for the demo the
  /// itests run (notify_away_demo.dart).
  static Future<List<Json>> up() async => ((await ch.invokeMethod<List>('up')) ?? const []).map((n) => (n as Map).cast<String, dynamic>()).toList();

  /// A notification is held back for [wait]: the phone keeps us running
  /// till then (Android's wake lock, iOS's background task), so that it
  /// comes in the background too. Zero once none is.
  static Future<void> hold(Duration wait) async {
    try {
      await ch.invokeMethod('hold', {'ms': wait.inMilliseconds});
    } on MissingPluginException {
      // Tests.
    }
  }

  /// Those the last run left up say [words] now (Pure.lockedWords), and have
  /// no buttons: it isn't known any more what they said (App lock).
  static Future<void> hush(Json words) async {
    try {
      await ch.invokeMethod('hush', {'text': words['message'], 'map_title': words['map_title'], 'map_text': words['map_body']});
    } on MissingPluginException {
      // Tests.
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

  /// Opens the friend map at a friend, or at the settings for sharing with
  /// them (set by the home screen).
  void Function(Json person, bool share)? onMap;

  /// A chat is being gone to from outside (its notification): what's open
  /// over the chat closes first (set by the home screen).
  Future<void> Function()? onArrive;

  /// Opens a thread of the open chat at a message ("author:time"; set by the
  /// home screen).
  void Function(String thread, String at)? onThread;

  /// What a tap opens over the chat waits here for the home screen: at a
  /// start the account opens before it's built.
  bool _home = false;
  final _whenHome = <void Function()>[];
  void _atHome(void Function() open) => _home ? open() : _whenHome.add(open);

  /// The home screen is there, its callbacks set.
  void homeReady() {
    _home = true;
    final waiting = [..._whenHome];
    _whenHome.clear();
    for (final open in waiting) {
      open();
    }
  }

  /// Gather this long, so a burst is folded at once (core's GATHER_MS).
  static const gather = Duration(milliseconds: 400);

  StreamSubscription<Json>? _sub;
  final _batch = <Json>[];
  Timer? _timer;

  /// When core said to fold again, to show what it held back.
  Timer? _wake;

  /// The phone keeps us running for what's held back ([NativeNotify.hold]).
  bool _holding = false;

  /// The last fold's state, for the next (core's, kept as it gave it).
  Json _fold = const {};
  bool _foreground = true;
  String? _lastGroup;

  /// Chats' notifications still loading their photos, by tag: one whose
  /// chat is seen or read meanwhile isn't shown after all, nor one a newer
  /// took over from (the desktop's own.rs, begin). `quiet`: it makes no
  /// sound, as none waits that would have.
  final _making = <String, ({int n, bool quiet})>{};
  int _made = 0;

  /// Chats whose notification was replied in: Android leaves it up, with
  /// the reply in it (Notify.kt's replied), as Signal's app does, though
  /// replying reads the chat. (iOS took it down with the press.)
  final _answered = <String>{};

  /// The app icon's number: core's, asked again whenever the store's
  /// servers (the rail's counts) are new.
  late final badge = AppBadge(store.guild);
  List<Json>? _servers;

  bool _started = false;

  /// Once (the account's opening starts it; the home screen asks again).
  Future<void> start() async {
    if (_started) return;
    _started = true;
    WidgetsBinding.instance.addObserver(this);
    _foreground = WidgetsBinding.instance.lifecycleState == null || WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed;
    _lock.addListener(_onLock);
    if (_wasLocked = _lock.locked) unawaited(NativeNotify.hush(Pure.lockedWords));
    NativeNotify.ch.setMethodCallHandler((call) async {
      if (call.method == 'opened') _tapped(call.arguments);
      if (call.method == 'action') await _action(call.arguments);
      // iOS is about to suspend us: what's held comes now, not whenever
      // we're next in front.
      if (call.method == 'showHeld' && _wake != null) _flush(ahead: const Duration(seconds: 10));
    });
    _sub = store.notifications.listen(_add);
    unawaited(_fromBefore());
    // From a run that ended while it was locked, and no lock now.
    if (!_wasLocked) unawaited(_repliesBack());
    store.addListener(_onStore);
    unawaited(badge.update());
    // A tap that launched us, and Mark read or Reply presses from before.
    try {
      if (!_asked) {
        final t = _launch ?? await NativeNotify.ch.invokeMethod('launchTarget');
        if (t != null) _lock.locked ? _tapped(t) : await _go(t);
      }
      _launch = null;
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

  /// The tap that launched us, when it isn't a chat's: [start] has it.
  dynamic _launch;

  /// [openLaunch] asked, and has dealt with it.
  bool _asked = false;

  /// At the account's start, before any chat is opened: the chat whose
  /// notification launched us, if one did. Opening the first server's
  /// first channel before it showed that for a moment, and read it.
  Future<bool> openLaunch() async {
    final dynamic t;
    try {
      t = await NativeNotify.ch.invokeMethod('launchTarget');
    } catch (_) {
      return false; // Tests: no native side, or no bindings.
    }
    _asked = true;
    if (t is! Map) return false;
    if ((t['group'] as String? ?? '').isEmpty || (t['event'] as String? ?? '').isNotEmpty || t['map'] != null) {
      _asked = false;
      _launch = t;
      return false;
    }
    // Locked: the account opens as it always does, unseen, and goes there
    // once it's unlocked.
    if (_lock.locked) {
      _tapped(t);
      return false;
    }
    await _go(t);
    return store.group != null;
  }

  AppLock get _lock => AppLock.instance;
  bool _wasLocked = false;

  /// Locked or unlocked: what's up says so (core's fold), and a chat's that
  /// shows our reply goes, as core has nothing more to say of it.
  void _onLock() {
    if (_lock.locked == _wasLocked) return;
    _wasLocked = _lock.locked;
    if (_wasLocked) [..._answered].forEach(_takeDown);
    if (!_wasLocked) unawaited(_repliesBack());
    _flush();
  }

  /// A tap, from outside: followed now, or once sigcord's unlocked.
  void _tapped(dynamic target) => _lock.whenOpen(() => unawaited(_go(target)));

  /// A tap being followed: coming back in front waits for it, so the chat
  /// that was open isn't read (and told so) on the way to another.
  Future<void>? _going;
  Future<void> _go(dynamic target) {
    final go = _open(target).catchError((Object e) => debugPrint('notification tap: $e'));
    _going = go;
    return go.whenComplete(() {
      if (_going == go) _going = null;
    });
  }

  /// What the last run left: chats read while nothing here listened, one of
  /// whose notifications may be up still (Android ends a background app when
  /// it likes, and the reads that waited for us can be through before we
  /// listen), and messages it ended before showing.
  Future<void> _fromBefore() async {
    try {
      ((await store.guild.call('notes_at_start') as List?) ?? const []).cast<Json>().forEach(_add);
    } catch (e) {
      debugPrint('notes_at_start: $e');
    }
  }

  /// The server [group] is in, if it's a channel. A press names only the
  /// chat, and a tap needs its server too: without one it looked for a
  /// channel under Signal, and gave up.
  Future<String?> _serverOf(String group) async =>
      await store.guild.call('server_of_group', {'group': group}).catchError((_) => null) as String?;

  /// [text] waits for the unlock, in core: the phone may end us before that
  /// (its waiting_replies).
  Future<void> _keepReply(String group, String text) async {
    try {
      await store.guild.call('keep_reply', {'group': group, 'text': text});
    } catch (e) {
      debugPrint('keep_reply: $e');
      return store.addToDraft(group, text);
    }
    // Unlocked in the meantime.
    if (!_lock.locked) await _repliesBack();
  }

  /// Unlocked: each reply that waited goes to its own chat's box.
  Future<void> _repliesBack() async {
    try {
      for (final r in (await store.guild.call('take_replies') as List?) ?? const []) {
        store.addToDraft((r as List)[0] as String, r[1] as String);
      }
    } catch (e) {
      debugPrint('take_replies: $e');
    }
  }

  /// Mark read or Reply on a chat's notification. Both phones keep us
  /// running until this returns (a live press waits for the answer), and may
  /// suspend or end us right after: so it returns once the read is saved
  /// and told.
  Future<void> _action(dynamic a) async {
    if (a is! Map) return;
    if (a['kind'] == 'map') {
      if (_lock.lockedNow()) return _tapped({'map': {'aci': a['aci']}});
      final share = await MapMoments.answered(store.guild.call, a);
      if (share != null) onMap?.call(share, true);
      return;
    }
    var group = a['group'] as String?;
    if (group == null || group.isEmpty) return;
    // The demo's world is made anew at each start, under new ids: a press
    // that started the app names its chat by the last world's (FFI
    // demo_chat). A real account's ids don't change.
    if (store.demo) group = await store.guild.call('demo_chat', {'group': group}) as String? ?? group;
    // Locked, there are no buttons; one from before we could take them off
    // opens the chat after unlocking. A reply waits in that chat's box,
    // whatever is pressed next.
    if (_lock.lockedNow()) {
      final to = group;
      final text = a['text'] as String? ?? '';
      _takeDown(group);
      if (text.trim().isNotEmpty) await _keepReply(to, text);
      final server = await _serverOf(to);
      _lock.whenOpen(() => unawaited(_go({'group': to, 'server': server})));
      return;
    }
    // The phone took the one pressed down itself, or shows the reply in it.
    _making.remove(group);
    if (a['kind'] == 'reply') {
      _answered.add(group);
      final why = await store.replyIn(group, a['text'] as String? ?? '');
      if (why != null) {
        // Core's notification, as the desktop's: its tap opens the chat,
        // where a reply that failed on its way waits with Retry. Under a
        // tag of its own: the chat's next message would replace it.
        final s = Pure.replyFailed(group, await _serverOf(group), why);
        NativeNotify.show(
            id: idFor(s['tag'] as String),
            title: s['title'] as String? ?? '',
            body: s['body'] as String? ?? '',
            group: s['group'] as String?,
            server: s['server'] as String?,
            stack: s['stack'] as String?);
      }
    } else {
      await store.markReadIn(group, reported: true);
    }
  }

  /// Ask to show notifications (Android 13+ and iOS ask the user once).
  Future<bool> ask() => NativeNotify.request();

  void stop() {
    if (!_started) return;
    _started = false;
    _lock.removeListener(_onLock);
    WidgetsBinding.instance.removeObserver(this);
    store.removeListener(_onStore);
    _sub?.cancel();
    _timer?.cancel();
    _wake?.cancel();
    _wake = null;
    _making.clear();
    _letGo();
    unawaited(badge.clear());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _foreground = state == AppLifecycleState.resumed;
    if (_foreground) unawaited(_back());
  }

  /// The open chat wasn't read while we were away (GuildStore.inFront).
  Future<void> _back() async {
    while (_going != null) {
      await _going;
    }
    if (!_foreground || !_started) return;
    _seen(store.group);
    await store.backInFront();
  }

  Future<void> _open(dynamic target) async {
    if (target is! Map) return;
    if (target['map'] case final Map m when '${m['aci'] ?? ''}'.isNotEmpty) {
      // An answer that opens the app (moments.dart, answerOpens).
      Json? share;
      try {
        if (m['answer'] != null) share = await MapMoments.answered(store.guild.call, m);
      } catch (_) {
        // Not taken (the ask is over, say): the map still opens on them.
      }
      _atHome(() => onMap?.call(share ?? {'aci': m['aci']}, share != null));
      return;
    }
    final server = target['server'] as String?;
    final event = target['event'] as String?;
    if (event != null && event.isNotEmpty) {
      // A reminder that an event we're interested in is starting.
      if (server != null && server.isNotEmpty && store.serverId != server) await store.selectServer(server, openFirst: true);
      _atHome(() => onEvent?.call(server));
      return;
    }
    var group = target['group'] as String?;
    if (group == null || group.isEmpty) return;
    // The demo's chats have new ids each start, as in [_action].
    if (store.demo) group = await store.guild.call('demo_chat', {'group': group}) as String? ?? group;
    if (_home) await onArrive?.call();
    // Reactions to a message of ours: to that one.
    var message = target['message'] as int?;
    if (store.demo && message != null) message = await store.guild.call('demo_ours', {'group': group, 'sent_at': message}).catchError((_) => null) as int? ?? message;
    // It, or the chat's newest message, may be in a thread, which the chat
    // doesn't show.
    final at = await store.guild.call('notified_thread', {'group': group, if (message != null) 'ours': message}).catchError((_) => null);
    // Back from there returns to the chat that was open.
    if (!await store.openNotified(group, server: server, message: at is Map ? null : message)) return;
    if (at is Map) _atHome(() => onThread?.call(at['thread'] as String, '${at['author']}:${at['sent_at']}'));
  }

  /// The chat on screen has been seen: drop its notification. New
  /// counts: the icon's number again.
  void _onStore() {
    if (!identical(store.servers, _servers)) {
      _servers = store.servers;
      unawaited(badge.update());
    }
    final g = store.group;
    if (g != _lastGroup) {
      _lastGroup = g;
      if (_foreground) _seen(g);
    }
  }

  /// On screen, so read, and its notification goes at once. Where reading
  /// waits for the newest message, so does this ([_flush] takes it down).
  void _seen(String? group) {
    if (group != null && !store.readAtNewest) _takeDown(group);
  }

  void _takeDown(String tag) {
    _making.remove(tag);
    _answered.remove(tag);
    NativeNotify.cancel(idFor(tag));
    _letGo();
  }

  void _add(Json n) {
    _batch.add(n);
    _timer ??= Timer(gather, _flush);
  }

  /// Fold what was gathered (or nothing, when core said to look again),
  /// take down what core says is read and post what it says to show.
  /// [ahead]: as if so much later.
  void _flush({Duration ahead = Duration.zero}) {
    _timer?.cancel();
    _timer = null;
    final batch = List<Json>.of(_batch);
    _batch.clear();
    final Json f;
    try {
      final locked = _lock.lockedNow();
      f = Pure.notifyFold(batch, _fold, open: _foreground && !locked ? store.group : null, now: DateTime.now().add(ahead), locked: locked);
    } catch (e) {
      debugPrint('notify_fold: $e');
      return;
    }
    _fold = (f['state'] as Map).cast<String, dynamic>();
    (f['gone'] as List).cast<String>().where((tag) => !_answered.contains(tag)).forEach(_takeDown);
    for (final s in (f['shown'] as List).cast<Map>()) {
      _post(s.cast<String, dynamic>());
    }
    final at = DateTime.now().millisecondsSinceEpoch;
    final wake = f['wake_at'] as int?;
    _wake?.cancel();
    // A burst being gathered folds them too.
    if (wake == null) {
      _wake = null;
      return _letGo();
    }
    final wait = Duration(milliseconds: wake > at ? wake - at : 0);
    _wake = Timer(wait, () => _timer ?? _flush());
    _holding = true;
    NativeNotify.hold(wait);
  }

  /// Nothing's held back or on its way any more: the phone needn't keep us
  /// running for it.
  void _letGo() {
    if (!_holding || _wake != null || _making.isNotEmpty) return;
    _holding = false;
    NativeNotify.hold(Duration.zero);
  }

  void _post(Json s) {
    final group = s['group'] as String?;
    final message = s['message'] as int?;
    if (group == null || message != null || (s['messages'] as List? ?? const []).isEmpty) {
      // An event reminder, many chats at once, reactions to a message, or
      // a scheduled one that couldn't go: there's nothing in it to answer.
      NativeNotify.show(
          id: idFor(s['tag'] as String),
          title: s['title'] as String? ?? '',
          body: s['body'] as String? ?? '',
          group: group,
          server: s['server'] as String?,
          event: s['event'] as String?,
          message: message,
          stack: s['stack'] as String?,
          quiet: s['quiet'] == true,
          silent: s['silent'] == true,
          locked: s['locked'] == true);
      return;
    }
    unawaited(_showChat(group, s));
  }

  Future<void> _showChat(String group, Json s) async {
    final tag = s['tag'] as String;
    // Quiet says less than one before it. If that one is still being made,
    // nobody has heard it: this takes its place, sound and all.
    final mine = (n: ++_made, quiet: s['quiet'] == true && (_making[tag]?.quiet ?? true));
    _making[tag] = mine;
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
    // The chat's share for Android's launchers, which add the
    // notifications' up. (iOS's icon is set on its own: AppBadge.)
    final count = await badge.forChat(group);
    // Read or opened while the photos loaded, or a newer one began.
    if (_making[tag] != mine) return;
    _making.remove(tag);
    _answered.remove(tag);
    NativeNotify.show(
        id: idFor(tag),
        title: s['title'] as String? ?? '',
        body: s['body'] as String? ?? '',
        group: group,
        server: s['server'] as String?,
        chat: conversation(s, photos),
        number: count?.chat,
        quiet: mine.quiet,
        locked: s['locked'] == true);
    _letGo();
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

  /// One notification id per tag, so a newer one replaces the last, and one
  /// from before a restart (or an update) can be taken down: FNV-1a, the
  /// same in every run and build, which Dart doesn't promise of hashCode.
  static int idFor(String tag) {
    var h = 0x811c9dc5;
    for (final b in utf8.encode(tag)) {
      h = ((h ^ b) * 0x01000193) & 0xffffffff;
    }
    return (h & 0x3fffffff) | 1;
  }
}
