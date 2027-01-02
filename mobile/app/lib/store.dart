// App state on top of a [Guild] session: the selected server and channel,
// their views, and a cache of custom emoji / sticker images.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show AppLifecycleState;

import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart' show SchedulerBinding;
import 'package:flutter/services.dart' show rootBundle;

import 'app_lock.dart';
import 'attachments.dart';
import 'background.dart';
import 'calls.dart';
import 'chat_folders.dart';
import 'chat_style.dart';
import 'emoji.dart' show maybeHasEmoji;
import 'drafts.dart';
import 'downloads.dart';
import 'enter_key.dart';
import 'forward.dart' show Forwarding;
import 'held_messages.dart';
import 'jump.dart' show MoreBelow, ScrollSpots, actedSince, rowOf;
import 'lock_call.dart';
import 'native.dart';
import 'notify.dart';
import 'notify_profiles.dart';
import 'peeks.dart';
import 'pictures.dart' show Kept;
import 'pure.dart';
import 'sending.dart' show Uploads, replyThrough;
import 'share_in.dart';
import 'updates.dart';

typedef Json = Map<String, dynamic>;

/// Set by home.dart's screenshot hooks (SG_OPEN) for what simulators can't
/// tap: "spoiler" shows spoilers revealed, "voice" starts the first voice
/// message playing.
final screenshotFlags = <String>{};

class GuildStore extends ChangeNotifier {
  GuildStore(this.guild, {this.demo = false}) {
    _sub = guild.changes.listen(_onChange);
    calls = CallController(CallService.pick(guild, demo: demo), sounds: Soundboard(guild))
      ..nameOf = nameOf
      ..notice = showNotice
      ..mayRing = notifyProfiles.rings;
    calls.addListener(_callChanged);
    // The call screen before the ring's notification: its full-screen
    // intent shows it.
    calls.addListener(lockCall.changed);
    calls.addListener(_ringNotice);
    calls.mutedBy.listen((by) => showNotice(Pure.mutedYou(nameOf(by))));
    NativeBackground.onCallAction(_callAction);
  }

  /// System notifications for new messages. Started with the account (not
  /// the home screen), so they keep coming while the app is closed.
  late final Notifier notifier = Notifier(this);

  /// Home's plain chats: Signal's folders, pins and archive (chat_folders.dart).
  late final HomeChats homeChats = HomeChats(guild.call, notifyListeners, () => group);

  /// Which notification profile is on (notify_profiles.dart).
  late final NotifyProfiles notifyProfiles = NotifyProfiles(guild.call, guild.changes, say: showNotice);

  /// What Enter does in a message box (enter_key.dart).
  late final EnterKey enterKey = EnterKey(guild.call, notifyListeners);

  /// Android updates from the update group (updates.dart; core watches it
  /// and keeps it out of every list).
  /// One installing by itself waits for any call to end.
  late final UpdateWatcher updates = UpdateWatcher.of(guild, inCall: () => calls.active || calls.groupRing != null, calls: calls)
    ..native.quiet = (() => calls.dnd || notifyProfiles.on != null);

  // ---- rings while the app is closed (background.dart)
  String? _ringKey;
  final _groupPlaces = <String, (String, String?)>{};

  /// Answer was tapped on a group call's ring notification: that ring's
  /// screen joins (call_ui.dart), and no later one's, if it's over first.
  String? answerRing;

  /// Shared from another app, for this chat's composer (share_in.dart).
  ShareDraft? shareDraft;

  /// The call over the lock screen (lock_call.dart).
  late final LockCall lockCall = LockCall(this);

  /// Where a group's call is (its chat's name, and its server's), as its
  /// ring and the call screen say it: blank until its chat has been
  /// looked up, and said again once it has.
  (String, String?) callPlace(String g) {
    final known = _groupPlaces[g];
    if (known != null) return known;
    _groupPlaces[g] = ('', null);
    channelOfGroup(g).then((c) {
      final sid = c?['server'] as String?;
      _groupPlaces[g] = (c?['name'] as String? ?? '', servers.where((s) => s['id'] == sid).firstOrNull?['name'] as String?);
      lockCall.changed();
      _ringNotice();
    });
    return ('', null);
  }

  void _ringNotice() {
    final r = calls.groupRing;
    final g = r?.group;
    // What's ringing out loud, as core says (nothing on Do Not Disturb:
    // the call screen still shows), in the words both apps use.
    final place = g == null ? null : callPlace(g);
    final w = switch (calls.ringNotice) {
      'incoming' => Pure.ringWords(name: nameOf(calls.peer ?? ''), video: calls.video),
      'ring' when r != null => Pure.ringWords(from: nameOf(r.from), place: place?.$1 ?? '', server: place?.$2),
      _ => null,
    };
    // One notification for each ring (core's key), its words changed in
    // place.
    final n = calls.ringNoticeKey;
    final key = w == null || n == null ? null : '${n.key}\n${w['title']}\n${w['body']}';
    if (key == _ringKey) return;
    _ringKey = key;
    NativeBackground.ring(w?['title'] as String?, body: w?['body'] as String? ?? '', key: n?.key, until: n?.until);
  }

  /// A button of the call's own screen, by its id: over the phone's lock
  /// screen, or on App lock's (app_lock_view.dart).
  void callButton(String id) => _callAction(id);

  void _callAction(String action) {
    if (action == 'decline') {
      if (calls.ringingUs) {
        calls.hangup();
      } else if (calls.groupRing != null) {
        calls.declineRing();
      }
    } else if (action == 'answer') {
      if (calls.ringingUs) {
        calls.accept().catchError((Object e) => showNotice('$e'));
      } else if (calls.groupRing != null) {
        // Its ring screen, which joins, is behind App lock's.
        if (AppLock.instance.locked) return lockCall.press('join');
        answerRing = calls.groupRing!.ring;
        notifyListeners();
      }
    } else {
      // The call screen's other buttons, over the lock screen.
      lockCall.press(action);
    }
  }

  String? _callGroup;

  void _callChanged() {
    // Out of a group call: who's left in it.
    final was = _callGroup;
    _callGroup = calls.group;
    if (was != null && calls.group == null) _peek(was, force: true);
    notifyListeners();
  }

  final Guild guild;
  late final StreamSubscription<Json> _sub;

  /// The demo backend (calls are acted out by the bridge then).
  final bool demo;

  /// The call we're in, if any (calls.dart).
  late final CallController calls;

  String me = '';

  /// Our Signal profile name (core's `me`), for the self bar.
  String myName = '';
  Json caps = {};
  List<Json> servers = [];

  /// The rail below Home, folders and all (server_folders.dart): servers by
  /// id, in the order [servers] has them.
  List<Json> rail = [];
  String? serverId;
  Json? tree;
  Json? channel;
  List<Json> messages = [];
  Json? members;
  List<String> typing = [];
  List<Json> emoji = [];
  Json? replyTo;

  /// Text for the composer to start with (screenshots); taken once.
  String? prefill;

  /// A file for the composer to start with, as view-once or not
  /// (screenshots); taken once.
  (PickedFile, bool)? attachOffer;

  void offerAttachment(PickedFile f, {bool viewOnce = false}) {
    attachOffer = (f, viewOnce);
    notifyListeners();
  }

  /// A message (by sent_at) whose actions to open (screenshots); taken once.
  int? actionsFor;

  void openActions(int sentAt) {
    actionsFor = sentAt;
    notifyListeners();
  }

  void offerDraft(String text) {
    prefill = text;
    notifyListeners();
  }

  /// The message being edited in the composer (one of ours).
  Json? editing;
  String? notice;
  bool connected = true;

  /// Signal's file servers don't answer here lately (a messaging-only
  /// network): failed pictures say so and offer to retry (unreachable.dart).
  bool filesUnreachable = false;
  // How to forget each failed picture, so it loads again (retryFiles).
  final _failedFiles = <void Function()>[];

  /// The open server's scheduled events (see events.dart).
  List<Json> events = [];

  /// When slowmode next lets us post in the open channel.
  DateTime? slowUntil;

  // Sticker and custom emoji bytes by pack and id (DESIGN.md, Stickers);
  // the drawn frames are Flutter's image cache's, at the size they're shown.
  final _images = Kept.bytes(most: 16 << 20, count: 240);
  // Attachment bytes by id; images only.
  final _files = Kept.bytes(most: 24 << 20, count: 48);
  final _packs = <String, Future<Json?>>{};
  final _avatars = Kept.bytes(most: 8 << 20, count: 1000);
  // When there was none: core is asked again before long (it only asks
  // Signal now and then, less often each time).
  final _noAvatar = <String, DateTime>{};

  /// Our presence as core shows it (presence::MyPresenceView): our
  /// choices {share, state, text, emoji, until}, and the line under our
  /// name {line, line_kind, dot, status_line}, the picker's choices and
  /// clear_after, and dnd.
  Json myPresence = const {};
  // Our status's line changes when it runs out.
  Timer? _statusRunsOut;
  List<Json>? _contacts;
  final _notes = StreamController<Json>.broadcast();

  /// Notifications guild-core decided to show (it has applied the user's
  /// settings); notify.dart shows them.
  Stream<Json> get notifications => _notes.stream;
  final _segs = <String, List<Json>>{};
  final _segFetches = <String, Future<void>>{};
  Timer? _segNotify;

  // The standard emoji catalog never changes, so it's kept for the process.
  static List<Json>? _catalog;
  static List<String> _categories = [];
  static Map<String, Json> _byEmoji = {};
  static Map<String, List<Json>> _byCategory = {};
  final _dirty = <String>{};
  Timer? _flush;

  String? get group => channel?['group'] as String?;
  bool get canManage => tree?['can_manage'] == true;
  bool get isOwner => tree?['is_owner'] == true;

  /// What we may do in the open server: the tree's `can`, worked out in
  /// guild-core (invite, kick, ban, timeout, manage_roles, manage_channels,
  /// manage_server, manage_emoji, manage_events, manage_webhooks,
  /// mention_everyone, administrator; administrators and the owner may do
  /// it all).
  bool can(String what) => (tree?['can'] as Map?)?[what] == true;

  /// Whether a settings page shows: the tree's `caps`, exactly what the
  /// manifest rules let us change on it.
  bool cap(String page) => (tree?['caps'] as Map?)?[page] == true;

  bool get isHome => serverId == 'home';
  bool get isDm => channel?['kind'] == 'dm';

  /// When our timeout in the open server ends, if we're timed out.
  DateTime? get timedOutUntil {
    final t = tree?['timed_out_until'] as int?;
    if (t == null || t <= DateTime.now().millisecondsSinceEpoch) return null;
    return DateTime.fromMillisecondsSinceEpoch(t);
  }

  /// The server's animated (APNG / animated WebP) emoji, by name.
  Set<String> animatedEmoji = {};

  List<Json> get memberList => [
        for (final s in ((members?['sections'] as List?) ?? []).cast<Json>()) ...(s['members'] as List).cast<Json>(),
      ];

  /// The open server's events row, from core (the computer's too):
  /// {upcoming, live, label}.
  Json get eventsSummary => Pure.eventsSummary([for (final e in events) e['status'] as String? ?? '']);

  /// How this phone's files are encrypted, in core's words, if there's
  /// anything to say (at_rest.dart).
  String? atRest;

  Future<void> init() async {
    await loadCatalog();
    unawaited(Downloads.of(this).start());
    final m = await guild.call('me') as Json;
    me = m['aci'] as String;
    myName = m['name'] as String? ?? '';
    calls.me = me;
    unawaited(_callsBlocked());
    unawaited(notifyProfiles.load());
    caps = await guild.call('capabilities') as Json;
    readAtNewest = await guild.call('read_at_newest').catchError((_) => false) == true;
    try {
      atRest = ((await guild.call('status')) as Json)['at_rest'] as String?;
    } catch (_) {}
    try {
      await calls.service.start(me);
    } catch (e) {
      debugPrint('calls: $e');
    }
    await _loadServers();
    // Open the first real server's first channel, like Discord does.
    // Unless a notification's tap started us: then only its chat is opened
    // (and read), not another on the way.
    if (!await notifier.openLaunch()) {
      final first = servers.firstWhere((s) => s['id'] != 'home', orElse: () => servers.isEmpty ? {} : servers.first);
      if (first.isNotEmpty) await selectServer(first['id'] as String, openFirst: true);
    }
    // Forms that came while we were away.
    try {
      for (final f in ((await guild.call('modals')) as List).cast<Json>()) {
        if (!formOffers.any((o) => o['id'] == f['id'])) formOffers.add(f);
      }
    } catch (_) {}
    await _warm();
    notifyListeners();
    if (!demo) unawaited(updates.start());
  }

  void _onChange(Json c) {
    switch (c['type']) {
      case 'notification':
        _notes.add(c);
        return;
      case 'modal':
        final f = c['modal'];
        if (f is Json && !formOffers.any((o) => o['id'] == f['id'])) {
          formOffers.add(f);
          notifyListeners();
        }
        return;
      case 'messages':
        if (c['group'] == group || c['group'] == _opening) _dirty.add('messages');
        _dirty.add('servers');
        _dirty.add('tree');
      case 'typing':
        if (c['group'] == group) _dirty.add('typing');
      case 'servers':
        _dirty.addAll(['servers', 'tree']);
      case 'channels':
        if (c['server'] == serverId) _dirty.add('tree');
        _dirty.add('servers');
      case 'members':
        // Its people, or what they're called: the open chat's messages say
        // it too, as on the computer.
        if (c['server'] == serverId) _dirty.addAll(['members', 'emoji', 'tree', 'messages']);
        // Someone's own name is new (docs/design/names.md): our copy of the
        // contacts, once read, is old.
        if (c['server'] == 'home' && _contacts != null) _dirty.add('contacts');
      case 'connection':
        connected = c['connected'] == true;
        // The line under our name says whether we're connected.
        unawaited(refreshPresence());
        // guild-core tries its file servers again on a reconnect: so do we.
        if (connected && _failedFiles.isNotEmpty) {
          unawaited(retryFiles(ask: false));
        }
        notifyListeners();
      case 'notice':
        notice = c['text'] as String?;
        notifyListeners();
      case 'upload':
        // A step of one of our uploads: its strip redraws alone (sending.dart).
        Uploads.apply(c);
        return;
      case 'forwarding':
        // How a forward's files are coming: its picker says (forward.dart).
        Forwarding.apply(c);
        return;
      case 'scheduled':
        // Home's line says what couldn't go; a chat's hears for itself
        // (scheduled.dart).
        if (!isHome) return;
        _dirty.add('tree');
      case 'downloads':
        // What may come by itself changed (downloads.dart).
        Downloads.of(this).changed();
        return;
      case 'file':
        // One that Signal has deleted: found out, asked for, or here at
        // last (files_again.dart).
        unawaited(Downloads.of(this).look(c['id'] as String?));
        return;
      case 'chat_style':
        // A chat's colour or wallpaper (chat_style.dart).
        unawaited(ChatStyles.of(this).again());
        return;
      case 'profile':
        // A new photo or name: fetched again when next shown.
        _avatars.remove(c['who']);
        if (c['who'] == me) _dirty.add('me');
    }
    _flush ??= Timer(const Duration(milliseconds: 120), _refresh);
  }

  Future<void> _refresh() async {
    _flush = null;
    final d = Set<String>.of(_dirty);
    _dirty.clear();
    try {
      if (d.contains('me')) myName = (await guild.call('me') as Json)['name'] as String? ?? myName;
      if (d.contains('servers')) {
        final open = servers.any((s) => s['id'] == serverId);
        await _loadServers();
        // The open server went (its owner deleted it): Home, as on the
        // computer.
        if (open && serverId != 'home' && !servers.any((s) => s['id'] == serverId)) {
          await selectServer('home');
          d.remove('tree');
        }
      }
      if (d.contains('tree')) await _loadTree();
      if (d.contains('members')) await _loadMembers();
      if (d.contains('emoji')) await _loadEmoji();
      if (d.contains('messages')) await _loadMessages(markRead: true);
      if (d.contains('typing')) await _loadTyping();
      if (d.contains('contacts')) {
        _contacts = null;
        await contacts();
      }
      await _warm();
    } catch (e) {
      notice = e.toString();
    }
    // The account closed while core answered: no one to tell.
    if (_disposed) return;
    notifyListeners();
  }

  Future<void> _loadServers() async {
    servers = ((await guild.call('servers')) as List).cast<Json>();
    rail = ((await guild.call('rail')) as List).cast<Json>();
  }

  Future<void> _loadTree() async {
    if (serverId == null) return;
    tree = await guild.call('channels', {'server': serverId}) as Json;
    if (isHome) await homeChats.load();
    events = isHome ? [] : ((await guild.call('events', {'server': serverId})) as List).cast<Json>();
    animatedEmoji = isHome ? {} : ((await guild.call('animated_emoji', {'server': serverId})) as List).cast<String>().toSet();
    await _checkOnboarding();
    // Keep the open channel's view (unread, can_send) fresh.
    if (channel != null) {
      for (final ch in allChannels) {
        if (ch['group'] == channel!['group']) channel = ch;
      }
      _slowFrom(channel!);
    }
    _stageFromTree();
    await _loadFollowTargets();
  }

  /// The stage we're on: who its speakers are now, and whether we moderate.
  void _stageFromTree() {
    if (!calls.stage || !calls.inGroup) return;
    final ch = allChannels.where((c) => c['group'] == calls.group).firstOrNull;
    if (ch == null) return;
    calls.stageChanged(((ch['speakers'] as List?) ?? const []).cast<String>(), moderator: ch['stage_moderator'] == true);
  }

  /// Invite [aci] up to [stage]'s speakers, or move them to its audience.
  Future<void> setSpeaker(Json stage, String aci, bool on) =>
      run(() => guild.call('set_speaker', {'server': serverId, 'channel': stage['id'], 'aci': aci, 'on': on}));

  /// End [stage]: nobody's on it any more.
  Future<void> endStage(Json stage) => run(() => guild.call('end_stage', {'server': serverId, 'channel': stage['id']}));

  /// A call link someone tapped (home.dart offers to join it); taken once.
  String? callLinkOffer;

  void offerCallLink(String link) {
    callLinkOffer = link;
    notifyListeners();
  }

  /// A server whose onboarding questions to show (home.dart takes it):
  /// required ones we haven't answered, or optional ones we've neither
  /// answered nor skipped. Offered once per server per run.
  String? onboardOffer;
  final _onboardChecked = <String>{};

  /// Bots' forms for us (ModalViews) waiting to be shown; home.dart shows
  /// them one at a time.
  final formOffers = <Json>[];

  /// The open server's onboarding questions, as we see them (null at home).
  Json? onboarding;
  bool get hasOnboarding => ((onboarding?['questions'] as List?) ?? []).isNotEmpty;

  /// Where the open announcement channel could be followed into.
  List<Json> followTargets = [];

  Future<void> _checkOnboarding() async {
    final sid = serverId;
    if (sid == null || isHome) {
      onboarding = null;
      return;
    }
    try {
      onboarding = await guild.call('onboarding', {'server': sid}) as Json;
    } catch (_) {
      onboarding = null;
    }
    if (_onboardChecked.contains(sid)) return;
    if (tree?['must_onboard'] == true) {
      _onboardChecked.add(sid);
      onboardOffer = sid;
    } else if (!can('manage_server') && hasOnboarding) {
      _onboardChecked.add(sid);
      if (onboarding?['done'] != true) onboardOffer = sid;
    }
  }

  Future<void> _loadFollowTargets() async {
    final ch = channel;
    // Core says where Follow goes: nowhere but from an announcement channel.
    followTargets = ch == null ? [] : (((await guild.call('follow_targets', {'group': ch['group']})) as List?) ?? const []).cast<Json>();
  }

  void _slowFrom(Json ch) {
    final wait = (ch['slowmode_wait'] as int?) ?? 0;
    slowUntil = wait > 0 ? DateTime.now().add(Duration(seconds: wait)) : null;
  }

  Future<void> _loadMembers() async {
    if (serverId == null || serverId == 'home') {
      members = null;
      return;
    }
    members = await guild.call('members', {'server': serverId}) as Json;
  }

  Future<void> _loadEmoji() async {
    if (serverId == null || serverId == 'home') {
      emoji = [];
      return;
    }
    emoji = ((await guild.call('emoji', {'server': serverId})) as List).cast<Json>();
  }

  /// Which of the open channel's messages are here, null with none open;
  /// scrolling to the top shows a page more (core's page, the desktop's
  /// too: as many as members share in one).
  HeldMessages? _held;
  HeldMessages _holding(String g) => HeldMessages(g, (method, params) => guild.call(method, params));

  /// Where a NEW line is.
  static Far _farOf(Json line) => (depth: (line['depth'] as int?) ?? 0, sentAt: line['sent_at'] as int);

  /// The newest of them aren't: what the list wants to know of those
  /// (jump.dart).
  MoreBelow? get moreBelow {
    final h = _held;
    return h == null || !h.moreBelow ? null : (newestAt: h.newestAt, came: h.came, toNewest: () => _show((h) => h.present()));
  }

  Future<void> _show(Future<List<Json>?> Function(HeldMessages h) go) async {
    await _loadMessages(go: go);
    notifyListeners();
  }

  /// Scrolled down to the last message here, with newer ones let go: a page
  /// of those.
  Future<void> reachedBottom() async {
    if (_paging || moreBelow == null) return;
    _paging = true;
    try {
      await _show((h) => h.newer(scrollSpots.reading));
    } finally {
      _paging = false;
    }
  }

  /// Older shared history for the open channel: 'asking' just after asking
  /// for the page before the oldest shown, 'done' if nothing came.
  String? historyState;
  final _historyAsked = <String, int>{};

  /// How long to wait for an older page before saying that's everything
  /// (core's, the desktop's too).
  late Duration historyWait = Duration(seconds: Pure.limits['history_wait_secs'] as int);
  Timer? _historyTimer;

  /// Scrolled to the top: show more of what's kept here, or else (when the
  /// oldest message is shared history) ask for the page before it.
  bool _paging = false;
  Future<void> reachedTop() async {
    if (_paging) return;
    _paging = true;
    try {
      await _reachedTop();
    } finally {
      _paging = false;
    }
  }

  Future<void> _reachedTop() async {
    final g = group;
    if (g == null || historyState == 'asking') return;
    if (_held?.full == true) return _show((h) => h.older(scrollSpots.reading));
    final oldest = messages.firstOrNull;
    if (isHome || oldest == null || oldest['imported'] != true) return;
    final before = oldest['sent_at'] as int;
    bool asked;
    try {
      asked = await guild.call('load_older_history', {'group': g, 'before': before}) == true;
    } catch (_) {
      return;
    }
    if (!asked) {
      // Just asked for this page, and it hasn't come.
      if (_historyAsked[g] == before && historyState == null) {
        historyState = 'done';
        notifyListeners();
      }
      return;
    }
    _historyAsked[g] = before;
    _held?.room();
    historyState = 'asking';
    notifyListeners();
    _historyTimer?.cancel();
    _historyTimer = Timer(historyWait, () async {
      if (group != g) return;
      await _loadMessages();
      final now = messages.firstOrNull;
      historyState = now != null && (now['sent_at'] as int) < before ? null : 'done';
      notifyListeners();
    });
  }

  /// [go]: other ones of them than are held now (held_messages.dart).
  Future<void> _loadMessages({bool markRead = false, Future<List<Json>?> Function(HeldMessages h)? go}) async {
    final g = group, h = _held;
    if (g == null || h == null) return;
    final now = await (go == null ? h.now(scrollSpots.reading) : go(h));
    // Another chat was opened meanwhile: these aren't its messages.
    if (now == null || group != g || _held != h) return;
    messages = now;
    await _forgetMarkerOnAct(g);
    // What's on screen is read, unless it was marked unread during this
    // visit (core's read_open; DESIGN.md, Navigation: Mark Unread).
    if (markRead && inFront) await _read(g);
    _watchRinging();
  }

  /// The open chat's colour is another (chat_style.dart).
  void restyled() => notifyListeners();

  // ---- when a chat is read (DESIGN.md, Navigation: When a chat is read)

  /// "Mark as read only at the newest message" (core's, on this device).
  bool readAtNewest = false;

  void setReadAtNewest(bool on) {
    readAtNewest = on;
    notifyListeners();
    unawaited(guild.call('set_read_at_newest', {'on': on}).then((_) => _loadMessages(markRead: true)).then((_) => notifyListeners()).catchError((_) {}));
  }

  /// The open chat stays unread until its newest message is in view: the
  /// list says when ([reachedNewest]).
  bool readWaits = false;

  Future<void> _read(String g, {bool atNewest = false}) async {
    final r = await guild.call('read_open', {'group': g, 'at_newest': atNewest});
    if (group != g) return;
    readWaits = r == 'waits';
  }

  /// The open chat's list is at its newest message, on screen. [scrolled]:
  /// the reader took it there (it didn't open there), so the unread bar has
  /// nothing left to offer and goes.
  Future<void> reachedNewest({bool scrolled = false}) async {
    final g = group;
    if (!readWaits || g == null || !inFront) return;
    // Not asked over and over, should that fail: the next load asks.
    await _read(g, atNewest: true).catchError((_) {
      readWaits = false;
    });
    if (scrolled && !readWaits && group == g) unreadDismissed = true;
    notifyListeners();
  }

  /// Whether the app is in front, where the open chat is seen. Android
  /// (Stay connected, a notification's button) and iOS (a notification's
  /// button) also run us in the background, with a chat open but unseen:
  /// what comes there stays unread, without read receipts, and notifies,
  /// until it shows again ([backInFront]). No lifecycle (tests): in front.
  static bool get inFront {
    try {
      final s = SchedulerBinding.instance.lifecycleState;
      return s == null || s == AppLifecycleState.resumed;
    } catch (_) {
      return true; // no Flutter binding: plain unit tests
    }
  }

  /// Back in front (Notifier sees it): the open chat shows again, so what
  /// came while we were away is read now, its NEW line taken first. At
  /// the newest, the chat goes to that line; scrolled up it stays where it
  /// was. [toLine]: its notification was tapped, which goes there anyway.
  Future<void> backInFront({bool toLine = false}) async {
    final g = group;
    if (g == null) return;
    final line = await guild.call('back_to_chat', {'group': g}).catchError((_) => null);
    if (group != g) return;
    if (line is Json) {
      final fresh = line['sent_at'] != unreadMarker?['sent_at'] || line['author'] != unreadMarker?['author'];
      unreadMarker = line;
      if (fresh) {
        unreadDismissed = false;
        back++;
      }
    }
    // Scrolled up past a few pages, what's read there stays.
    final reach = line is Json && (toLine || moreBelow == null);
    await _loadMessages(markRead: true, go: reach ? (h) => h.to(_farOf(line)) : null);
    if (toLine && group == g) {
      jumpTarget = null;
      visit++;
    }
    notifyListeners();
  }

  /// Counts returns to the app that found something new in the open chat.
  int back = 0;

  /// A ringing call's line turns into a missed one after 60 s, when
  /// messages are next fetched: fetch them then, if nothing else does.
  Timer? _ringing;
  void _watchRinging() {
    _ringing?.cancel();
    _ringing = null;
    final rings = [
      for (final m in messages)
        if (m['call'] is Json && (m['call'] as Json)['state'] == 'ringing') m['sent_at'] as int? ?? 0
    ];
    if (rings.isEmpty) return;
    final due = rings.reduce((a, b) => a < b ? a : b) + 61000 - DateTime.now().millisecondsSinceEpoch;
    _ringing = Timer(Duration(milliseconds: due.clamp(1000, 61000)), () {
      _ringing = null;
      _dirty.add('messages');
      _flush ??= Timer(Duration.zero, _refresh);
    });
  }

  Future<void> _loadTyping() async {
    final g = group;
    if (g == null) return;
    typing = ((await guild.call('typing', {'group': g})) as List).cast<String>();
    // The core lets typing lapse after 15 s, but says nothing when it does:
    // look again while anyone shows, or a lost "stopped typing" (never
    // sent, or undecryptable) would leave it up for good.
    _typingCheck?.cancel();
    _typingCheck = typing.isEmpty
        ? null
        : Timer(const Duration(seconds: 2), () => _loadTyping().then((_) => notifyListeners(), onError: (_) {}));
  }

  Timer? _typingCheck;

  List<Json> get allChannels =>
      [for (final cat in ((tree?['categories'] as List?) ?? []).cast<Json>()) ...((cat['channels'] as List).cast<Json>())];

  /// The chat being opened, until it shows: what comes in it meanwhile is
  /// loaded after.
  String? _opening;

  /// Counts moves between chats and servers: one overtaken by a newer stops.
  int _move = 0;

  /// Nothing redraws while a move is under way: the old chat stays up until
  /// the new one is there whole. Its header had come over the old one's
  /// messages, or "No chat open" between servers.
  int _moving = 0;
  bool _drawAfter = false;

  /// But not for long: a slow one held up everything else on screen too, as
  /// if the app had stopped. Till the move is over, what's drawn then is
  /// the old chat still.
  static const moveHold = Duration(milliseconds: 500);
  Timer? _hold;

  @override
  void notifyListeners() {
    if (_hold?.isActive ?? false) {
      _drawAfter = true;
      return;
    }
    super.notifyListeners();
  }

  Future<void> _moved(Future<void> Function() move) async {
    if (_moving++ == 0) _hold = Timer(moveHold, _drawHeld);
    try {
      await move();
    } finally {
      if (--_moving == 0) {
        _hold?.cancel();
        _drawHeld();
      }
    }
  }

  void _drawHeld() {
    if (!_drawAfter || _disposed) return;
    _drawAfter = false;
    notifyListeners();
  }

  /// Go to a server: to its chat [open] (a group) if it's there, else to its
  /// first with [openFirst], else to none.
  Future<void> selectServer(String id, {bool openFirst = false, String? open}) => _moved(() async {
        final move = ++_move;
        serverId = id;
        await _loadTree();
        await _loadMembers();
        await _loadEmoji();
        if (move != _move) return;
        var to = open == null ? null : allChannels.where((c) => c['group'] == open).firstOrNull;
        if (openFirst) to ??= (isHome ? homeChats.chats : allChannels).where((c) => c['joined'] == true).firstOrNull;
        if (to != null) {
          await selectChannel(to);
        } else {
          channel = null;
          backTo = null;
          messages = [];
          editing = null;
        }
        await _warm();
        notifyListeners();
      });

  Future<void> selectChannel(Json ch) => _moved(() => _selectChannel(ch));

  Future<void> _selectChannel(Json ch) async {
    final move = ++_move;
    final g = ch['group'] as String?;
    final fresh = g != channel?['group'];
    final jump = fresh && _jumping?.group == g ? _jumping : null;
    // Tapped again, what's here stays; and it's a new visit, which opens at
    // its own line, not at the last one's jump (a jump within the chat sets
    // its own after this).
    final held = fresh || _held == null ? (g == null ? null : _holding(g)) : _held;
    // Before reading it marks it read. A tap on the open chat is coming
    // to it again too: what was marked unread there is read now, and its
    // line is core's anew (none once read), as on the computer.
    _opening = g;
    Json? line;
    List<Json>? now;
    final styles = ChatStyles.of(this);
    final look = await styles.read(g);
    await styles.ready(look);
    try {
      line = await _lineAt(g);
      // Enough to show its line, or a message jumped to that's further back.
      final its = line == null ? null : _farOf(line);
      if (jump?.at ?? its case final there?) {
        now = await held?.to(there, also: its);
      } else if (fresh) {
        now = await held?.now(null);
      }
    } finally {
      if (move == _move) _opening = null;
    }
    if (move != _move) return;
    styles.show(g, look);
    if (now != null || fresh) messages = now ?? [];
    if (held != _held) {
      _held?.left();
      _held = held;
    }
    if (fresh) {
      historyState = null;
      _historyTimer?.cancel();
      // Opened by hand: Back opens the channel list again (a jump sets
      // it after its own open).
      backTo = null;
      _jumping = null;
    }
    jumpTarget = jump?.key;
    unreadMarker = line;
    unreadDismissed = false;
    readWaits = false;
    channel = ch;
    replyTo = null;
    editing = null;
    typing = [];
    _slowFrom(ch);
    // Tapped again, it opens at a new line, else stays where it is.
    if (fresh || line != null) visit++;
    await _loadMessages(markRead: true);
    await _loadFollowTargets();
    await _warm();
    notifyListeners();
  }

  // ---- the NEW line and jumps (jump.dart)

  /// Discord's NEW line in the open chat, as it was when the chat was
  /// opened ({author, sent_at, count, more, depth}; null: nothing was
  /// unread). It stays where it is until another chat is opened.
  Json? unreadMarker;

  /// Mark as read put the bar away; the line stays.
  bool unreadDismissed = false;

  /// Counts chats opened, so the list knows to start at the NEW line (or
  /// the newest message) again.
  int visit = 0;

  /// Where each chat was left this run (jump.dart), to open there again.
  final scrollSpots = ScrollSpots();

  /// What each chat's box holds, not sent (drafts.dart).
  final drafts = ChatDrafts();

  /// [text] waits in [group]'s box, after what's there: a reply typed in a
  /// notification while App lock had sigcord locked (notify.dart).
  void addToDraft(String group, String text) {
    drafts.add(group, text);
    notifyListeners();
  }

  /// A visit to [g] starts (`open_chat`, in core): its NEW line, before
  /// reading it marks it read. The open chat tapped again is a new visit
  /// too, so its line is the one core gives now: none once it's been read
  /// (DESIGN.md, Navigation: Mark Unread).
  Future<Json?> _lineAt(String? g) async {
    if (g == null) return null;
    try {
      return await guild.call('open_chat', {'group': g}) as Json?;
    } catch (_) {
      return null;
    }
  }

  /// We acted in the open chat since it opened: its line and bar go
  /// (jump.dart's [actedSince]).
  Future<void> _forgetMarkerOnAct(String g) async {
    if (unreadMarker == null) return;
    final acted = await guild.call('acted_in', {'group': g}).catchError((_) => null);
    if (group == g && actedSince(unreadMarker, acted)) unreadMarker = null;
  }

  /// The unread bar's Mark as read.
  Future<void> dismissUnread() async {
    unreadDismissed = true;
    notifyListeners();
    final g = group;
    if (g != null) await guild.call('mark_read', {'group': g}).catchError((_) => null);
  }

  // ---- jumps from elsewhere: the inbox, the quick switcher, a notification

  /// The message the open chat opened at, flashed, instead of its NEW line
  /// (the inbox's Jump). Set for one visit.
  String? jumpTarget;

  /// The jump on its way: the chat, the message, and how far back it is.
  ({String group, String key, Far at})? _jumping;

  /// Where Back goes from a chat reached by a jump: the chat we were in.
  /// One step; any chat opened by hand clears it.
  ({String group, String server})? backTo;

  /// Open a chat from elsewhere (the inbox, the quick switcher, a
  /// notification), so Back returns to the chat we were in.
  Future<void> jumpToChat(String group, {String? server}) async {
    final from = this.group;
    final fromServer = serverId ?? 'home';
    await openGroup(group, server: server);
    if (from != null && from != group && this.group == group) backTo = (group: from, server: fromServer);
  }

  /// A chat's notification was tapped. Whether its chat is open now: one
  /// that's gone since leaves us where we were, and says so.
  Future<bool> openNotified(String group, {String? server, int? message}) async {
    if (this.group == group && message == null) {
      // On screen behind the shade: only its line may be new.
      await backInFront(toLine: true);
      return true;
    }
    final from = this.group, fromServer = serverId;
    if (message == null) {
      await jumpToChat(group, server: server);
    } else {
      await jumpToMessage(group, me, message, server: server);
    }
    if (this.group == group) return true;
    if (from != null) await openGroup(from, server: fromServer);
    showNotice(Pure.chatWords['chat_gone'] as String);
    return false;
  }

  /// Back from a chat reached by a jump: to the chat we came from. False
  /// when there's none (Back opens the channel list then).
  Future<bool> jumpBack() async {
    final b = backTo;
    if (b == null) return false;
    backTo = null;
    await openGroup(b.group, server: b.server);
    return true;
  }

  /// The inbox's Jump: open [group] at a message and flash it, or say why
  /// not (gone, in a thread, or too far back).
  Future<void> jumpToMessage(String group, String author, int sentAt, {String? server}) async {
    int? depth;
    try {
      depth = await guild.call('message_depth', {'group': group, 'author': author, 'sent_at': sentAt}) as int?;
    } catch (_) {}
    final key = '$author:$sentAt';
    final already = this.group == group;
    _jumping = depth == null ? null : (group: group, key: key, at: (depth: depth, sentAt: sentAt));
    try {
      await jumpToChat(group, server: server);
    } finally {
      _jumping = null;
    }
    if (this.group != group) return;
    if (depth == null) {
      showNotice(Pure.notice('too_far_back'));
      return;
    }
    if (already) {
      // The chat was open: no new visit, so make one that reaches it.
      // Far enough back to show it with read ones above (core's count).
      await reachBack(author, sentAt);
      jumpTarget = key;
      visit++;
      notifyListeners();
    }
  }

  /// Show enough of the open chat to reach a message that isn't among those
  /// shown (a reply's original). False if the chat doesn't show it.
  Future<bool> reachBack(String author, int sentAt) async {
    final g = group;
    bool here() => rowOf('$author:$sentAt', messages) != null;
    if (g == null) return false;
    if (here()) return true;
    final int? depth;
    try {
      depth = await guild.call('message_depth', {'group': g, 'author': author, 'sent_at': sentAt}) as int?;
    } catch (_) {
      return false;
    }
    if (depth == null || group != g) return false;
    final far = (depth: depth, sentAt: sentAt);
    await _show((h) => h.to(far));
    return here();
  }

  /// Put away a bot's answer that only we could see.
  Future<void> dismissEphemeral(Json msg) => run(() async {
        await guild.call('dismiss_ephemeral', {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at']});
      });

  /// Press a bot's button under [msg], or pick [values] from its select
  /// menu [id]; its app answers in the channel.
  Future<void> pressButton(Json msg, String id, {List<String> values = const []}) => run(() async {
        await guild.call('press_button', {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at'], 'id': id, 'values': values});
      });

  /// A message command from [msg]'s Apps: "/command", replying to it.
  Future<void> useOnMessage(Json msg, String command) => run(() async {
        await guild.call('use_on_message', {
          'group': msg['group'],
          'target': {'author': msg['author'], 'sent_at': msg['sent_at']},
          'command': command,
        });
        await _afterSend();
      });

  /// A user command from a member's Apps: "/command @them", in this channel.
  Future<void> useOnMember(String aci, String command) => run(() async {
        final g = group;
        if (g == null) return;
        await guild.call('send_text', {'group': g, 'text': '/$command <@$aci>'});
        await _afterSend();
      });

  /// The server's commands used from Apps menus: [kind] "message" or "user".
  Future<List<Json>> menuCommands(String kind) async {
    final server = serverId;
    if (isHome || server == null) return const [];
    // Only those we may use in this channel (a command's roles and channels).
    final all = ((await guild.call('commands', {'server': server, 'prefix': '', 'group': group})) as List).cast<Json>();
    return all.where((c) => c['kind'] == kind).toList();
  }

  /// Drag and drop in the channel list: [ch] into [category] (null: the
  /// loose channels at the top), before the channel [before] (null: last).
  Future<void> moveChannel(Json ch, {String? category, String? before}) => run(() async {
        try {
          await guild.call('move_channel', {
            'server': serverId,
            'channel': ch['id'],
            'category': category,
            'before': before,
          });
        } finally {
          await _loadTree();
          notifyListeners();
        }
      });

  Future<void> renameCategory(String category, String name) => run(() async {
        try {
          await guild.call('rename_category', {'server': serverId, 'category': category, 'name': name});
        } finally {
          await _loadTree();
          notifyListeners();
        }
      });

  /// Its channels move to the uncategorised ones.
  Future<void> deleteCategory(String category) => run(() async {
        try {
          await guild.call('delete_category', {'server': serverId, 'category': category});
        } finally {
          await _loadTree();
          notifyListeners();
        }
      });

  /// A category before [before] (null: last).
  Future<void> moveCategory(String category, {String? before}) => run(() async {
        try {
          await guild.call('move_category', {'server': serverId, 'category': category, 'before': before});
        } finally {
          await _loadTree();
          notifyListeners();
        }
      });

  /// Pass the open announcement channel's new posts on into [target]'s
  /// channel (one of [followTargets]).
  Future<void> followInto(Json target) => run(() async {
        await guild.call('follow_into', {'group': channel!['group'], 'server': target['server'], 'channel': target['channel']});
        notice = Pure.following('${target['label']}');
        await _loadFollowTargets();
        notifyListeners();
      });

  // ---------------------------------------------------------------- actions

  Future<void> run(Future<dynamic> Function() f) => _run(f, (why) => notice = why);

  /// [run], for a form that stays until it's saved: null once it is, else
  /// what it says itself, as a notice would lie under it.
  Future<String?> tried(Future<dynamic> Function() f) async {
    String? refused;
    await _run(f, (why) => refused = why);
    return refused;
  }

  Future<void> _run(Future<dynamic> Function() f, void Function(String why) say) async {
    try {
      await f();
    } on NativeError catch (e) {
      // Core's words for a refusal (as the desktop's); the code says what
      // else to do.
      say(e.text ?? e.toString());
      switch (e.code) {
        case 'slowmode':
          slowUntil = DateTime.now().add(Duration(seconds: e.wait ?? 0));
        // The view was behind what core holds us to: catch up.
        case 'timed_out' || 'no_send' || 'rules_first' || 'onboard_first' || 'not_joined' || 'admins_only':
          await _loadTree();
      }
      notifyListeners();
    } catch (e) {
      say(e.toString());
      notifyListeners();
    }
  }

  /// [group]'s chat as its channel list has it, with its 'server' (null:
  /// under Signal), from whichever server it's in; null if we don't have it.
  Future<Json?> channelOfGroup(String group) async {
    final here = allChannels.where((c) => c['group'] == group).firstOrNull;
    if (here != null) return {...here, 'server': isHome ? null : serverId};
    try {
      final sid = await guild.call('server_of_group', {'group': group}) as String?;
      final t = await guild.call('channels', {'server': sid ?? 'home'}) as Json;
      for (final cat in ((t['categories'] as List?) ?? const []).cast<Json>()) {
        for (final c in (cat['channels'] as List).cast<Json>()) {
          if (c['group'] == group) return {...c, 'server': sid};
        }
      }
    } catch (_) {}
    return null;
  }

  /// Open a chat by its group (a server channel, or under Signal).
  Future<void> openGroup(String group, {String? server}) async {
    final sid = (server == null || server.isEmpty) ? 'home' : server;
    if (serverId != sid) {
      await selectServer(sid, open: group);
      if (this.group == group) return;
    }
    var ch = allChannels.where((c) => c['group'] == group).firstOrNull;
    if (ch == null) {
      await _loadTree();
      ch = allChannels.where((c) => c['group'] == group).firstOrNull;
    }
    if (ch != null) await selectChannel(ch);
    notifyListeners();
  }

  /// Start or go to a 1:1 chat with [aci].
  /// [jump]: from the quick switcher, so Back returns (see [jumpToChat]).
  Future<void> openDm(String aci, {bool jump = false}) => run(() async {
        final g = await guild.call('open_dm', {'member': aci}) as String;
        await (jump ? jumpToChat(g) : openGroup(g));
      });

  Future<List<Json>> contacts() async =>
      _contacts ??= ((await guild.call('contacts')) as List).cast<Json>().where((c) => c['aci'] != me).toList();

  /// Send [text], in reply to [replyTo] if that's showing; whether core
  /// took it. Refused (AutoMod, a timeout, no permission), the reply stays
  /// and the composer puts the text back (docs/design/composing.md, A
  /// refused send loses nothing typed).
  Future<bool> send(String text) async {
    var taken = false;
    await run(() async {
      final g = group;
      if (g == null || text.trim().isEmpty) return;
      final r = replyTo;
      // Shows at once; a failure stays in the chat to retry (sending.dart).
      await guild.call('start_text', {
        'group': g,
        'text': text,
        if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
      });
      taken = true;
      if (identical(replyTo, r)) replyTo = null;
      await _afterSend();
    });
    return taken;
  }

  /// Send a favourite GIF (looped, as Signal does), in reply to [replyTo]
  /// if that's showing, as [send] does; so do a found one and a sticker.
  Future<void> sendGif(String id) => run(() async {
        final g = group;
        if (g == null) return;
        final r = replyTo;
        await guild.call('send_gif', {
          'group': g,
          'id': id,
          if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
        });
        if (identical(replyTo, r)) replyTo = null;
        await _afterSend();
      });

  /// Send a GIF found on GIPHY (downloading it can take a moment).
  Future<void> sendFoundGif(Json gif) => run(() async {
        final g = group;
        if (g == null) return;
        final r = replyTo;
        await guild.callApart('send_found_gif', {
          'group': g,
          'gif': gif,
          if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
        });
        if (identical(replyTo, r)) replyTo = null;
        await _afterSend();
      });

  /// Send [file] with an optional caption, in reply to [replyTo] if that's
  /// showing. Core makes the caption as it makes a text.
  /// Whether core took it: refused, the composer puts it back ([send]).
  Future<bool> sendAttachment(PickedFile file, String caption) async {
    var taken = false;
    await run(() async {
      final g = group;
      if (g == null) return;
      final r = replyTo;
      await guild.call('send_attachment', {
        'group': g,
        'path': file.path,
        'caption': caption,
        if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
      });
      taken = true;
      if (identical(replyTo, r)) replyTo = null;
      await _afterSend();
    });
    return taken;
  }

  /// Send the files waiting above the composer: a message each, [caption]
  /// with the first and the reply on it, sent through core
  /// (start_attachments), as the computer sends them. Whether core took
  /// them: a refusal queues none, and the composer puts them all back
  /// ([send]).
  Future<bool> sendAttachments(List<PickedFile> files, String caption) async {
    final photos = PhotoQualityRow.picked(files);
    if (files.length == 1 && photos == null) return sendAttachment(files.single, caption);
    var taken = false;
    await run(() async {
      final g = group;
      if (g == null) return;
      final r = replyTo;
      await guild.call('send_attachments', {
        'group': g,
        'paths': [for (final f in files) f.path],
        'caption': caption,
        if (photos != null) 'photos': photos,
        if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
      });
      taken = true;
      if (identical(replyTo, r)) replyTo = null;
      await _afterSend();
    });
    return taken;
  }

  /// Send a photo or video to be opened once, with no caption, nor the
  /// reply (as Signal's): that stays for the next message. Nothing of it is
  /// kept here.
  /// Whether core took it: refused, the composer puts it back ([send]).
  Future<bool> sendViewOnce(PickedFile file) async {
    var taken = false;
    await run(() async {
      final g = group;
      if (g == null) return;
      final ext = viewOnceExtOf(file);
      if (ext == null) throw Pure.notice('view_once_only');
      final path = await pathWithExtension(file, ext);
      try {
        await guild.call('send_view_once', {'group': g, 'path': path, if (file.photos != null) 'photos': file.photos});
      } catch (_) {
        // Refused, it goes back above the composer, under its own name.
        if (path != file.path && await File(path).exists()) await File(path).rename(file.path);
        rethrow;
      }
      taken = true;
      await _afterSend();
    });
    return taken;
  }

  /// Send a recorded voice message (an .m4a), in reply to [replyTo] if
  /// that's showing, as the computer does. Whether core took it, and its
  /// file: refused, both are still here ([send]).
  Future<bool> sendVoice(String path) async {
    var taken = false;
    await run(() async {
      final g = group;
      if (g == null) return;
      final r = replyTo;
      await guild.call('send_voice', {
        'group': g,
        'path': path,
        if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
      });
      taken = true;
      if (identical(replyTo, r)) replyTo = null;
      await _afterSend();
    });
    return taken;
  }

  /// Messages and, for slowmode, the channel's wait.
  /// A notification's Mark read: that chat is read, wherever we are.
  /// [reported]: only once it's saved and our other devices and the senders
  /// are told (FFI mark_read_reported), for a notification's press, whose
  /// background time ends when we return (Notifier._action).
  Future<void> markReadIn(String group, {bool reported = false}) async {
    await guild.call(reported ? 'mark_read_reported' : 'mark_read', {'group': group});
    await _loadTree();
    notifyListeners();
  }

  /// Mark Unread on someone else's message (mark_unread.dart): in the open
  /// chat its NEW line and bar move there, as Discord's do.
  Future<void> markUnread(Json msg) async {
    final g = msg['group'] as String;
    await guild.call('mark_unread', {'group': g, 'author': msg['author'], 'sent_at': msg['sent_at']});
    if (g == group) {
      final m = await guild.call('unread_marker', {'group': g}) as Json?;
      if (g == group && m != null) {
        unreadMarker = m;
        unreadDismissed = false;
      }
    }
    await _loadTree();
    notifyListeners();
  }

  /// Mark Unread in a chat's or channel's menu (mark_unread.dart).
  Future<void> markChatUnread(String group) async {
    await guild.call('mark_chat_unread', {'group': group});
    await _loadTree();
    notifyListeners();
  }

  /// A notification's Reply: send to that chat without opening it, then
  /// mark it read, as Signal does. Null when sent, else why not (one that
  /// failed on its way stays in the chat with Retry: sending.dart).
  Future<String?> replyIn(String group, String text) async {
    final why = await replyThrough(guild, group, text, shown: () async {
      if (group == this.group) await _loadMessages();
    });
    if (why != null) return why;
    await markReadIn(group, reported: true);
    return null;
  }

  Future<void> _afterSend() async {
    await _loadMessages();
    if (((channel?['slowmode'] as int?) ?? 0) > 0) await _loadTree();
    notifyListeners();
  }

  /// A message's attachments (guild-core keeps our own copies too).
  List<Json> attachmentsOf(Json msg) => ((msg['attachments'] as List?) ?? const []).cast<Json>();

  void setEditing(Json? msg) {
    editing = msg;
    if (msg != null) replyTo = null;
    notifyListeners();
  }

  /// Whether [text] is what [msg] already says: nothing to send.
  static bool unchanged(Json msg, String text) {
    final source = msg['source'] as String? ?? '';
    return text.trimRight() == (source.isEmpty ? msg['body'] as String? ?? '' : source).trimRight();
  }

  Future<void> editMessage(Json msg, String text) => run(() async {
        editing = null;
        if (text.trim().isEmpty || unchanged(msg, text)) {
          notifyListeners();
          return;
        }
        // As typed: core makes it as it does a new message.
        await guild.call('edit', {'group': msg['group'], 'sent_at': msg['sent_at'], 'text': text});
        await _loadMessages();
        notifyListeners();
      });

  /// Bytes of an attachment (from guild-core, which keeps them on disk), or
  /// null if they can't be had.
  Future<Uint8List?> attachmentBytes(Json a) {
    final local = a['local_path'] as String?;
    final key = local ?? a['id'] as String? ?? '';
    return _files.putIfAbsent(key, () async {
      try {
        if (local != null) return await File(local).readAsBytes();
        final b64 = await guild.call('attachment', {'id': a['id']});
        final b = base64Decode(b64 as String);
        Downloads.of(this).here(a);
        return b;
      } catch (e) {
        // File servers that don't answer here: it stays failed, a calm note,
        // until a retry or the connection's back (retryFiles). Asked again on
        // every redraw, it flashed the spinner and started another download.
        // Anything else is asked again next time.
        final held = e is NativeError && e.code == 'unreachable';
        if (e is NativeError && e.code == 'gone') await Downloads.of(this).look(a['id'] as String?);
        if (!held) _files.remove(key);
        _fileFailed(e, held ? () => _files.remove(key) : () {});
        return null;
      }
    });
  }

  /// Deleted from this phone ([Downloads.deleted]).
  Future<void> forgetFiles(List<String> ids) async {
    ids.forEach(_files.remove);
    await dropCopies(await NativeFiles.tempDir(), ids);
  }

  void _fileFailed(Object e, void Function() forget) {
    _failedFiles.add(forget);
    if (e is NativeError && e.code == 'unreachable' && !filesUnreachable) {
      filesUnreachable = true;
      notifyListeners();
    }
  }

  /// Try failed pictures and stickers again now: someone tapped retry
  /// ([ask]: tell guild-core to try at once too), or the connection is back.
  Future<void> retryFiles({bool ask = true}) async {
    if (ask) {
      try {
        await guild.call('files_retry');
      } catch (_) {}
    }
    filesUnreachable = false;
    for (final forget in _failedFiles) {
      forget();
    }
    _failedFiles.clear();
    notifyListeners();
  }

  /// Open an attachment in another app (or Quick Look), or share it.
  Future<void> openAttachment(Json a, {bool share = false}) => run(() async {
        final f = await localFile(a);
        final mime = attachmentMime(a);
        if (share || !await NativeFiles.open(f.path, mime)) await NativeFiles.share(f.path, mime);
      });

  /// An attachment as a file in the cache directory the native side shares
  /// and plays from (downloaded once).
  Future<File> localFile(Json a) async {
    final dir = await NativeFiles.tempDir();
    final local = a['local_path'] as String?;
    final raw = a['id'] as String? ?? 'sent-${local.hashCode.toUnsigned(32)}';
    final name = attachmentName(a).replaceAll(RegExp(r'[/\\\x00]'), '_');
    final f = File('$dir/${copyFolder(raw)}/$name');
    if (!await f.exists()) {
      final b = await attachmentBytes(a);
      if (b == null) throw Pure.notDownloaded(name);
      await f.parent.create(recursive: true);
      await f.writeAsBytes(b, flush: true);
    }
    return f;
  }

  /// In demo mode, have the demo's bots post an image and a file, a poll, a
  /// pinned link mentioning you, a message request and events, so these
  /// show without a Signal account.
  Future<void> seedDemoAttachments() async {
    try {
      final dir = await NativeFiles.tempDir();
      final hoot = File('$dir/owl-hoot.m4a');
      if (!await hoot.exists()) {
        final b = await rootBundle.load('assets/demo/owl-hoot.m4a');
        await hoot.writeAsBytes(b.buffer.asUint8List(b.offsetInBytes, b.lengthInBytes), flush: true);
      }
      await guild.call('demo.attachments', {'dir': dir});
    } catch (_) {}
    try {
      await guild.call('demo.extras');
    } catch (_) {}
  }

  /// Someone's profile photo, fetched once (guild-core caches it too).
  Future<Uint8List?> avatarOf(String aci) {
    if (aci.isEmpty) return Future.value(null);
    if (_noAvatar[aci] case final at? when DateTime.now().difference(at) > const Duration(seconds: 20)) {
      _noAvatar.remove(aci);
      _avatars.remove(aci);
    }
    return _avatars.putIfAbsent(aci, () async {
      try {
        if (await guild.call('avatar', {'member': aci}) case final String b) return base64Decode(b);
      } catch (_) {}
      _noAvatar[aci] = DateTime.now();
      return null;
    });
  }

  /// Reload our presence; back from the background, say we're here again.
  Future<void> refreshPresence({bool resume = false}) async {
    try {
      myPresence = await guild.call('my_presence') as Json;
      // Do Not Disturb: calls ring silently (MyPresence::do_not_disturb).
      calls.dnd = myPresence['dnd'] == true;
      final until = myPresence['until'] as int?;
      _statusRunsOut?.cancel();
      _statusRunsOut = until == null ? null : Timer(DateTime.fromMillisecondsSinceEpoch(until).difference(DateTime.now()), refreshPresence);
      if (resume && myPresence['share'] == true) {
        await guild.call('set_presence', {'state': myPresence['state'] ?? 'online'});
      }
      notifyListeners();
    } catch (_) {}
  }

  Future<void> setPresence({bool? share, String? state}) => run(() async {
        if (share != null) await guild.call('set_share_presence', {'share': share});
        if (state != null) await guild.call('set_presence', {'state': state});
        await refreshPresence();
        if (members != null && !isHome) members = await guild.call('members', {'server': serverId}) as Json;
        notifyListeners();
      });

  Future<void> setCustomStatus(String? text, String? emoji, int? until) => run(() async {
        await guild.call('set_custom_status', {'text': text, 'emoji': emoji, 'until': until});
        await refreshPresence();
      });

  Future<void> follow(Json ch, bool on) => run(() async {
        await guild.call('follow_channel', {'server': serverId, 'channel': ch['id'], 'follow': on});
        await _loadTree();
        notifyListeners();
      });

  /// Name, description, icon, owner, our nickname, top role position and bans.
  Future<Json> serverSettings() async => await guild.call('server_settings', {'server': serverId}) as Json;

  /// Leave the open server, or [id] (the rail's long-press), staying in
  /// the open one then.
  Future<void> leaveServer([String? id]) => run(() async {
        final server = id ?? serverId;
        await guild.call('leave_server', {'server': server});
        if (server != serverId) {
          await _loadServers();
          notifyListeners();
          return;
        }
        serverId = null;
        tree = null;
        channel = null;
        members = null;
        messages = [];
        await _loadServers();
        final next = servers.firstWhere((s) => s['id'] != 'home', orElse: () => servers.isEmpty ? {} : servers.first);
        if (next.isNotEmpty) await selectServer(next['id'] as String, openFirst: true);
        notifyListeners();
      });

  /// Delete the open server (the owner's alone): it leaves the list at
  /// once, and we go Home.
  Future<void> deleteServer() => run(() async {
        final server = serverId;
        await guild.call('delete_server', {'server': server});
        await _loadServers();
        if (serverId == server) await selectServer('home');
        notifyListeners();
      });

  /// A server's channels and our permissions there, without opening it
  /// (the rail's long-press).
  Future<Json?> serverTree(String id) async => await guild.call('channels', {'server': id}) as Json?;

  /// Every channel of [server] read, asked of core (mark_server_read, Shift+Esc
  /// on the computer): each one we're in with something unread.
  Future<void> markServerRead(String server) => run(() async {
        await guild.call('mark_server_read', {'server': server});
        await _loadServers();
        await _loadTree();
        notifyListeners();
      });

  /// Leave the open channel if it's gone (deleted) and open another.
  Future<void> deleteChannel(Json ch) => run(() async {
        await guild.call('delete_channel', {'server': serverId, 'channel': ch['id']});
        await _loadTree();
        if (channel?['id'] == ch['id']) {
          channel = null;
          messages = [];
          final rest = allChannels.where((c) => c['joined'] == true).toList();
          if (rest.isNotEmpty) await selectChannel(rest.first);
        }
        notifyListeners();
      });

  /// React (or take it back); [burst] for a super reaction (server
  /// channels only).
  Future<void> react(Json msg, Json emoji, bool add, {bool burst = false}) => run(() async {
        await guild.call(burst ? 'super_react' : 'react', {
          'group': msg['group'],
          'author': msg['author'],
          'sent_at': msg['sent_at'],
          'emoji': emoji,
          'add': add,
        });
        await _loadMessages();
        notifyListeners();
      });

  Future<void> deleteMessage(Json msg) => run(() async {
        await guild.call('delete_for_everyone', {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at']});
        await _loadMessages();
        notifyListeners();
      });

  Future<void> pin(Json msg, bool on) => run(() async {
        await guild.call('pin', {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at'], 'pinned': on});
        await _loadMessages();
        notifyListeners();
      });

  /// The open chat's pinned messages, newest pin first.
  Future<List<Json>> pinned() async => ((await guild.call('pinned', {'group': group})) as List).cast<Json>();

  Future<void> sendPoll(String question, List<String> options, bool multiple) => run(() async {
        await guild.call('send_poll', {'group': group, 'question': question, 'options': options, 'allow_multiple': multiple});
        await _afterSend();
      });

  /// A contact card (share_contact.dart) to a chat, or a thread: [to] says
  /// which. The form says what went wrong.
  Future<void> shareContact(Json to, Json draft) async {
    await guild.call('share_contact', {...to, 'draft': draft});
    await _afterSend();
  }

  /// Our vote in a poll: [options] replaces any earlier one (empty withdraws it).
  Future<void> vote(Json msg, List<int> options) => run(() async {
        await guild.call('vote', {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at'], 'options': options});
        await _loadMessages();
        notifyListeners();
      });

  Future<void> endPoll(Json msg) => run(() async {
        await guild.call('end_poll', {'group': msg['group'], 'sent_at': msg['sent_at']});
        await _loadMessages();
        notifyListeners();
      });

  /// Answer the open chat's message request: accept, block, delete or block_and_delete.
  Future<void> answerRequest(String answer) => run(() async {
        final g = group;
        if (g == null) return;
        await guild.call('answer_request', {'group': g, 'answer': answer});
        await _loadTree();
        await _callsBlocked();
        if (answer != 'accept' && answer != 'block') await _leaveGone();
        notifyListeners();
      });

  Future<void> setBlocked(String aci, bool on) => run(() async {
        await guild.call('set_blocked', {'member': aci, 'blocked': on});
        await _loadTree();
        await _callsBlocked();
        notifyListeners();
      });

  /// Whom we've blocked, for the calls: their rings never show.
  Future<void> _callsBlocked() async {
    try {
      calls.blocked = {for (final b in await blockedList()) b['aci'] as String};
    } catch (_) {}
  }

  /// Everyone we've blocked: {aci, name}.
  Future<List<Json>> blockedList() async => ((await guild.call('blocked')) as List).cast<Json>();

  Future<void> deleteChat(String g) => run(() async {
        await guild.call('delete_chat', {'group': g});
        await _loadTree();
        if (group == g) await _leaveGone();
        notifyListeners();
      });

  /// The open chat is gone: open another, or none.
  Future<void> _leaveGone() async {
    if (allChannels.any((c) => c['group'] == group)) return;
    channel = null;
    messages = [];
    final rest = allChannels.where((c) => c['joined'] == true).toList();
    if (rest.isNotEmpty) await selectChannel(rest.first);
  }

  /// Disappearing messages in the open 1:1 chat: seconds, or null for off.
  Future<void> setDmTimer(int? seconds) => run(() async {
        await guild.call('set_dm_timer', {'group': group, 'seconds': seconds});
        await _loadTree();
        notifyListeners();
      });

  Future<List<Json>> search(String query, String? scope) async =>
      ((await guild.call('search', {'query': query, if (scope != null) 'scope': scope})) as List).cast<Json>();

  /// {level, muted_until?, forever, muted} for a server id or a group.
  Future<Json> notifySetting(String target) async => await guild.call('notify_setting', {'target': target}) as Json;

  Future<void> setNotify(String target, {required String level, int? mutedUntil, bool forever = false}) => run(() async {
        await guild.call('set_notify', {'target': target, 'level': level, 'muted_until': mutedUntil, 'forever': forever});
        await _loadServers();
        await _loadTree();
        notifyListeners();
      });

  Future<void> setMemberNickname(String aci, String? nickname) => run(() async {
        await guild.call('set_member_nickname', {'server': serverId, 'member': aci, 'nickname': nickname});
        await _loadMembers();
        notifyListeners();
      });

  /// Time [aci] out until [until], or lift it with null; [reason] is the
  /// moderator's, for the audit log (core cleans it).
  Future<void> timeoutMember(String aci, DateTime? until, {String reason = ''}) => run(() async {
        await guild.call('timeout_member',
            {'server': serverId, 'member': aci, 'until': until?.millisecondsSinceEpoch, if (reason.isNotEmpty) 'reason': reason});
        await _loadMembers();
        notifyListeners();
      });

  /// A channel's threads (the open one's by default).
  Future<List<Json>> threads({String? group}) async => ((await guild.call('threads', {'group': group ?? this.group})) as List).cast<Json>();

  Future<void> reload() => run(() async {
        await _loadTree();
        notifyListeners();
      });

  /// We're 18 or older: age-restricted channels show (in this app).
  Future<void> confirmAge() => run(() async {
        await guild.call('confirm_age');
        await _loadTree();
        await _loadMessages(markRead: true);
        notifyListeners();
      });

  /// A sticker pack's title, author and stickers (cached).
  Future<Json?> stickerPack(String packId, String packKey) => _packs.putIfAbsent('$packId:$packKey', () async {
        try {
          return await guild.call('sticker_pack', {'pack_id': packId, 'pack_key': packKey}) as Json;
        } catch (_) {
          _packs.remove('$packId:$packKey');
          return null;
        }
      });

  /// One tap: it shows at once, as a text does, and is sent behind
  /// (sending.dart); it goes to the front of Recents.
  Future<void> sendSticker(Json seg) => run(() async {
        final g = group;
        if (g == null) return;
        final r = replyTo;
        await guild.call('start_sticker', {
          'group': g,
          'pack_id': seg['pack_id'],
          'pack_key': seg['pack_key'],
          'sticker_id': seg['sticker_id'],
          'emoji': seg['fallback'] ?? seg['emoji'] ?? '',
          if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
        });
        if (identical(replyTo, r)) replyTo = null;
        await _afterSend();
      });

  DateTime? _lastTyping;
  void typed() {
    final g = group;
    if (g == null) return;
    final now = DateTime.now();
    if (_lastTyping != null && now.difference(_lastTyping!) < const Duration(seconds: 5)) return;
    _lastTyping = now;
    guild.call('typing_started', {'group': g, 'started': true}).catchError((_) => null);
  }

  /// The reply to [m] went: done with, unless it's another's by now.
  void replied(Json m) {
    if (identical(replyTo, m)) setReply(null);
  }

  void setReply(Json? m) {
    replyTo = m;
    notifyListeners();
  }

  /// Invite [member] to [server], and show the answer.
  Future<void> invite(String server, String member) => run(() async {
        final said = await guild.call('invite', {'server': server, 'member': member, 'sync': true}) as String?;
        if (said != null) showNotice(said);
      });

  void showNotice(String text) {
    notice = text;
    notifyListeners();
  }

  void clearNotice() {
    notice = null;
    notifyListeners();
  }

  /// Image bytes for a custom emoji segment or sticker, cached; fetched
  /// and decoded off the UI isolate.
  Future<Uint8List?> image(String packId, String packKey, int stickerId) {
    final key = '$packId:$stickerId';
    return _images.putIfAbsent(key, () async {
      try {
        return await guild.bytes('sticker_image', {'pack_id': packId, 'pack_key': packKey, 'sticker_id': stickerId});
      } catch (e) {
        _fileFailed(e, () => _images.remove(key));
        return null;
      }
    });
  }

  // ------------------------------------------------------------------ emoji

  Future<void> loadCatalog() async {
    if (_catalog != null) return;
    final c = await guild.call('emoji.catalog') as Json;
    final entries = (c['entries'] as List).cast<Json>();
    _categories = (c['categories'] as List).cast<String>();
    _byEmoji = {for (final e in entries) e['emoji'] as String: e};
    _byCategory = {};
    for (final e in entries) {
      (_byCategory[e['category'] as String] ??= []).add(e);
    }
    _catalog = entries;
  }

  List<Json> get emojiCatalog => _catalog ?? const [];
  List<String> get emojiCategories => _categories;
  List<Json> catalogIn(String category) => _byCategory[category] ?? const [];

  /// [text] split into text / Twemoji segments by guild-core, or null while
  /// that's in flight (callers draw placeholders, then get notified).
  List<Json>? segmentsOf(String text) {
    if (!maybeHasEmoji(text)) {
      return [
        {'t': 'text', 'text': text}
      ];
    }
    final hit = _byEmoji[text];
    if (hit != null) {
      return [
        {'t': 'emoji', 'text': text, 'files': hit['files']}
      ];
    }
    final cached = _segs[text];
    if (cached != null) return cached;
    _fetchSegments(text).then((_) => _segNotify ??= Timer(const Duration(milliseconds: 16), () {
          _segNotify = null;
          notifyListeners();
        }));
    return null;
  }

  Future<void> _fetchSegments(String text) => _segFetches.putIfAbsent(text, () async {
        try {
          final v = await guild.call('emoji.segment', {'text': text});
          if (_segs.length > 4000) _segs.clear();
          _segs[text] = (v as List).cast<Json>();
        } catch (_) {
          _segs[text] = [
            {'t': 'text', 'text': text}
          ];
        }
        _segFetches.remove(text);
      });

  /// Segments the names, labels and badges about to be shown before the
  /// rebuild, so they don't appear as placeholders first.
  Future<void> _warm() async {
    final strings = <String>{
      for (final s in servers) ...[s['name'] as String? ?? '', s['icon_emoji'] as String? ?? ''],
      tree?['name'] as String? ?? '',
      for (final cat in ((tree?['categories'] as List?) ?? []).cast<Json>()) cat['name'] as String? ?? '',
      for (final ch in allChannels) ...[ch['name'] as String? ?? '', ch['topic'] as String? ?? ''],
      for (final s in ((members?['sections'] as List?) ?? []).cast<Json>()) ...[
        s['title'] as String? ?? '',
        for (final m in (s['members'] as List).cast<Json>()) ...[m['name'] as String? ?? '', m['label'] as String? ?? ''],
      ],
      for (final r in ((members?['roles'] as List?) ?? []).cast<Json>()) r['emoji'] as String? ?? '',
      for (final m in messages) ...[
        m['author_name'] as String? ?? '',
        (m['quote'] as Json?)?['text'] as String? ?? '',
        if (m['poll'] != null) ...[
          (m['poll'] as Json)['question'] as String? ?? '',
          for (final o in ((m['poll'] as Json)['options'] as List).cast<Json>()) o['text'] as String? ?? '',
        ],
        for (final p in ((m['previews'] as List?) ?? []).cast<Json>()) ...[p['title'] as String? ?? '', p['description'] as String? ?? ''],
      ],
      for (final e in events) ...[e['name'] as String? ?? '', e['description'] as String? ?? ''],
      ...typing,
    };
    await Future.wait([
      for (final t in strings)
        if (maybeHasEmoji(t) && !_byEmoji.containsKey(t) && !_segs.containsKey(t)) _fetchSegments(t),
    ]);
  }

  // ---------------------------------------------------------------- calls

  final _names = <String, String>{};
  bool _askedContacts = false;

  /// Someone's name, from what we've seen (the open server's members, our
  /// DMs, our contacts); "Someone" until it's known.
  String nameOf(String aci) {
    for (final m in memberList) {
      if (m['aci'] == aci) return _names[aci] = m['name'] as String? ?? Pure.notice('someone');
    }
    for (final c in allChannels) {
      if (c['kind'] == 'dm' && c['peer'] == aci) return _names[aci] = c['name'] as String? ?? Pure.notice('someone');
    }
    final known = _names[aci] ?? _contacts?.where((c) => c['aci'] == aci).firstOrNull?['name'] as String?;
    if (known != null) return known;
    if (!_askedContacts) {
      _askedContacts = true;
      contacts().then((_) => notifyListeners()).catchError((_) {});
    }
    return Pure.notice('someone');
  }

  /// Whether [group] is a voice channel's (in the open server).
  bool isVoiceGroup(String? group) => group != null && allChannels.any((c) => c['group'] == group && isCallChannel(c['kind'] as String?));

  /// Who's in each group's call, from peeks.
  final _peeked = <String, List<String>>{};
  final _peeks = PeekPacer();

  /// Who's in [group]'s call: [{aci, muted}], us first when we're in it.
  List<Json> inVoice(String group) {
    if (calls.inGroup && calls.group == group) {
      if (calls.groupPhase != 'joined') return const [];
      return [
        {'aci': me, 'muted': calls.muted, 'video': calls.sendingVideo, 'presenting': calls.screenOn},
        ...calls.people,
      ];
    }
    return [
      for (final a in _peeked[group] ?? const <String>[]) {'aci': a, 'muted': false},
    ];
  }

  Future<void> _peek(String group, {bool force = false}) async {
    if (!_peeks.take(group, force: force)) return;
    try {
      final who = await calls.service.peekGroup(group);
      _peeks.answered(group, ok: true);
      final before = _peeked[group];
      _peeked[group] = who;
      if (!listEquals(before, who)) notifyListeners();
    } catch (_) {
      _peeks.answered(group, ok: false);
    }
  }

  /// Peek the open server's voice channels (at most every 30 s each, less
  /// often while they fail: [PeekPacer]; [force]: now). Nothing for DMs
  /// and plain groups.
  Future<void> peekVoice({bool force = false}) async {
    if (!calls.service.available || isHome) return;
    await Future.wait([
      for (final c in allChannels)
        if (isCallChannel(c['kind'] as String?) && c['joined'] == true) _peek(c['group'] as String, force: force),
    ]);
  }

  /// Peek a group chat's call (for its Start / Join call button).
  Future<void> peekGroupChat(String group) async {
    if (calls.service.available) await _peek(group);
  }

  /// Set by [dispose]: a refresh already on its way when the account
  /// closed (its timer had fired) mustn't notify.
  bool _disposed = false;

  @override
  void dispose() {
    _disposed = true;
    _hold?.cancel();
    calls.removeListener(_callChanged);
    calls.removeListener(_ringNotice);
    calls.removeListener(lockCall.changed);
    // No account here now to answer it: a ring up goes, and its screen.
    if (_ringKey != null) NativeBackground.ring(null);
    lockCall.dispose();
    calls.dispose();
    notifyProfiles.dispose();
    updates.dispose();
    _notes.close();
    _sub.cancel();
    _statusRunsOut?.cancel();
    _flush?.cancel();
    _typingCheck?.cancel();
    _ringing?.cancel();
    _segNotify?.cancel();
    super.dispose();
  }
}
