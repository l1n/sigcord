// Android updates through a Signal group. The publisher posts each new APK
// from their own Signal app into an "update group", with a line
//
//   sigcord update 1.2.3 (2045)
//
// (mobile/publish-update.sh prints it). With a linked account, core's
// watcher (guild_core::updates, the same as the Mac's) joins that group
// through its link, or asks to if the link needs approval, keeps it out of
// every list and silent, and watches it. A post is an update when it's
// from a publisher, carries an .apk, and names a versionCode above ours;
// core downloads it into the updater's folder. Here: Updater.kt checks
// it's this app, newer and signed with our key, and Android asks. Where it
// comes from is baked in (assets/update.json); empty, all of this is off
// and invisible. See
// DESIGN.md, "Updates". iOS Ad Hoc builds only hear of newer builds and open
// their install page (updates_ios.dart). The old package offered the new
// one, com.noblejury.sigcord, signed with sigcord's release key: that's sigcord
// moving, and the person is walked through it (move.dart). Google Play's
// build (--flavor play) has none of this: Play updates it.

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart' show NativeFiles;
import 'bring_over.dart' show MoveOut;
import 'debug_log.dart' show NativeLog;
import 'flavour.dart';
import 'move.dart';
import 'move_in.dart' show MoveNative;
import 'move_offer.dart';
import 'native.dart';
import 'store.dart' show Json;
import 'theme.dart';
import 'updates_ios.dart';

/// assets/update.json: the update group and who may publish in it. Core
/// reads it (guild_core::updates::Config), as the Mac does the same file.
class UpdateConfig {
  const UpdateConfig([this.text = '']);

  static const off = UpdateConfig();

  /// The file's text.
  final String text;

  static Future<UpdateConfig> load() async {
    try {
      return UpdateConfig(await rootBundle.loadString('assets/update.json'));
    } catch (_) {
      return off;
    }
  }
}

/// A publisher's post offering a version, as core's watcher chose it.
class UpdateOffer {
  UpdateOffer({required this.name, required this.code, required this.apk, this.link, required this.author, required this.sentAt, String? key})
      : key = key ?? '$author:$sentAt:$code';

  /// Core's OfferView.
  factory UpdateOffer.fromJson(Json j) => UpdateOffer(
      name: j['name'] as String? ?? '',
      code: (j['code'] as num?)?.toInt() ?? 0,
      apk: (j['file'] as Map?)?.cast<String, dynamic>() ?? const {},
      link: j['link'] as String?,
      author: j['author'] as String? ?? '',
      sentAt: (j['sent_at'] as num?)?.toInt() ?? 0,
      key: j['key'] as String?);

  final String name;
  final int code;

  /// The attachment core downloads.
  final Json apk;

  /// iOS: the install page to open instead (updates_ios.dart).
  final String? link;
  final String author;
  final int sentAt;

  /// Which post and version (core's).
  final String key;
}

/// Updater.kt, over "signal_guilds/update". Where there's none (iOS,
/// tests), [installed] is null and nothing else is asked, except on an iOS
/// Ad Hoc build, which knows its number and opens install pages.
class UpdateNative {
  static const ch = MethodChannel('signal_guilds/update');
  static const _none = 'This device can’t install updates.';

  /// What [check] says of the new app, com.noblejury.sigcord signed with sigcord's
  /// release key, offered to the old package: not an update but the move
  /// (Updater.kt's MOVE, Move.kt; move.dart).
  static const move = 'move';

  /// What [install] answers, installing by itself, while the app is in front
  /// (or a screen it opened is): not now (Updater.kt's LATER).
  static const later = 'later';

  /// ... and where only the person can say yes: Android before 12,
  /// "Install unknown apps" not allowed. Also a result's status, when
  /// Android wanted the person after all (Updater.kt's ASK).
  static const ask = 'ask';

  Future<T?> _call<T>(String method, [Object? args]) async {
    try {
      return await ch.invokeMethod<T>(method, args);
    } on MissingPluginException {
      return null;
    }
  }

  /// iOS: offers are install pages to open, not APKs.
  bool get opensLinks => Platform.isIOS;

  /// An install page, in Safari.
  Future<bool> open(String url) => NativeFiles.openUrl(url);

  /// The running app's version.
  Future<({String name, int code})?> installed() async {
    if (Platform.isIOS) return adhocBuild > 0 ? (name: '', code: adhocBuild) : null;
    final m = await _call<Map>('installed');
    if (m == null) return null;
    return (name: m['name'] as String? ?? '', code: (m['code'] as num).toInt());
  }

  /// A private folder for downloads.
  Future<String?> dir() => _call<String>('dir');

  /// Do Not Disturb, or a notification profile is on (the store says).
  bool Function()? quiet;

  /// "Update available", once per version; without a sound while it's
  /// [quiet]. It still shows: away from the app there's no other sign of it.
  Future<void> notify(UpdateOffer o) => _call('notify', {'name': o.name, 'code': o.code, 'quiet': quiet?.call() ?? false});

  /// The version whose notification opened us, once.
  Future<int?> takeLaunch() async => (await _call<num>('takeLaunch'))?.toInt();

  /// Why [path] isn't an update to [code] of this app ('' if it is).
  Future<String> check(String path, int code) async => await _call<String>('check', {'path': path, 'code': code}) ?? _none;

  /// Whether "Install unknown apps" is on for us.
  Future<bool> canInstall() async => await _call<bool>('canInstall') ?? false;

  /// Opens that setting.
  Future<void> allowInstalls() => _call('allowInstalls');

  /// Checks [path] again and hands it to Android, which asks: '' once it's
  /// asking, else why not. [auto]: installing by itself, with no question
  /// where Android allows it ('' once committed; [later] or [ask]).
  Future<String> install(String path, int code, {bool auto = false}) async =>
      await _call<String>('install', {'path': path, 'code': code, if (auto) 'auto': true}) ?? _none;

  /// Settings → Install updates automatically ([on]), and whether this
  /// Android can install without asking at all ([can]: 12 and later).
  Future<({bool on, bool can})> autoInstall() async {
    final m = await _call<Map>('auto');
    return (on: m?['on'] == true, can: m?['can'] == true);
  }

  Future<void> setAutoInstall(bool on) => _call('setAuto', {'on': on});

  /// Back in front: Android's question, if it came while we were away.
  Future<void> resumed() => _call('resumed');

  /// Android's App info for this app, where Uninstall is.
  Future<bool> appInfo() async => await _call<bool>('appInfo') ?? false;

  // ---- the move (Move.kt, move.dart)

  /// {old: this is the old package, moved: it has stopped for good,
  /// installed / pinned: the new app is here / signed with sigcord's key or
  /// Google's, takes: its build knows the move, play: Google Play installed
  /// it, code, later: when the banner was put off (ms), refused / need: why
  /// it couldn't take the last backup in, and the room it wanted}; empty
  /// where there's no updater.
  Future<Json> moveState() async => (await _call<Map>('moveState'))?.cast<String, dynamic>() ?? const {};

  /// How far the new app is, asked of it (it may have to be started):
  /// {linked: an account is open there, waiting: it's linked, and asks what
  /// to start with, same: it's our account, if it has one}; null if it
  /// doesn't say.
  Future<Json?> newState() async => (await _call<Map>('newState'))?.cast<String, dynamic>();

  /// The account of a new app that has asked for everything, once (it opens
  /// us next); null, it hasn't.
  Future<String?> moveWanted() => _call<String>('moveWanted');

  /// The person came back here: what was handed over is deleted.
  Future<void> moveBack() => _call('moveBack');

  /// The move's banner put off, at [at] (ms).
  Future<void> moveLater(int at) => _call('moveLater', {'at': at});

  /// Run this copy again: only while the new app is gone or has no account.
  /// Whether it may.
  Future<bool> moveAgain() async => await _call<bool>('moveAgain') ?? false;

  /// Checks [path] again as the move, and hands it to Android to install
  /// beside this app: '' once Android is asking, else why not.
  Future<String> moveInstall(String path, int code) async => await _call<String>('moveInstall', {'path': path, 'code': code}) ?? _none;

  /// Opens the new app, linked to account [me] ([demo]: the demo's) and
  /// waiting, with [backup] and its [key]: '' once it's open, else why not.
  /// [theme] and [lock] (App lock is on here) are for it to know.
  Future<String> moveOpen(
          {required String backup, required String key, required String me, required bool demo, required String theme, required bool lock}) async =>
      await _call<String>('moveOpen', {'backup': backup, 'key': key, 'me': me, 'demo': demo, 'theme': theme, 'lock': lock}) ?? _none;

  /// This copy stops for good (the person says the new app is set up).
  Future<void> moveStop() => _call('moveStop');

  /// The new app, from the stopped copy.
  Future<bool> openNew() async => await _call<bool>('openNew') ?? false;

  static void Function(Json r)? _result;
  static VoidCallback? _moved;
  static VoidCallback? _refused;

  /// How an install ended: {status: success, aborted or failed, message}.
  void onResult(void Function(Json r) f) {
    _result = f;
    _listen();
  }

  /// The new app has restored: this copy is to stop (Move.kt).
  void onMoved(VoidCallback f) {
    _moved = f;
    _listen();
  }

  /// The new app couldn't take the backup in: [moveState] says why.
  void onRefused(VoidCallback f) {
    _refused = f;
    _listen();
  }

  static void _listen() => ch.setMethodCallHandler((call) async {
        if (call.method == 'result' && call.arguments is Map) _result?.call((call.arguments as Map).cast<String, dynamic>());
        if (call.method == 'moved') _moved?.call();
        if (call.method == 'refused') _refused?.call();
      });
}

typedef GuildCall = Future<dynamic> Function(String method, [Map<String, dynamic> params]);

/// Core's update watcher for the app (guild-ffi's updates.rs): it joins and
/// watches the update group and downloads offers; here they're checked,
/// shown and installed.
class UpdateWatcher extends ChangeNotifier with WidgetsBindingObserver {
  UpdateWatcher(
      {required this.call,
      required this.callApart,
      required this.changes,
      UpdateNative? native,
      Future<UpdateConfig> Function()? config,
      bool Function()? inCall,
      this.calls,
      this.flavour = buildFlavour,
      void Function(String line)? log})
      : native = native ?? UpdateNative(),
        _config = config ?? UpdateConfig.load,
        inCall = inCall ?? _never,
        log = log ?? _debugLog {
    beside.addListener(_besideChanged);
  }

  /// For a session. Waiting for a download goes on an isolate of its own,
  /// so it doesn't hold up other calls. [inCall] and
  /// [calls]: the session's calls, which an update must not end.
  factory UpdateWatcher.of(Guild g, {bool Function()? inCall, Listenable? calls}) =>
      UpdateWatcher(call: g.call, callApart: g.callApart, changes: g.changes, inCall: inCall, calls: calls);

  final GuildCall call;
  final GuildCall callApart;
  final Stream<Json> changes;
  final UpdateNative native;
  final Future<UpdateConfig> Function() _config;

  /// This build's (tests set it).
  final String flavour;

  /// A call is ringing or under way: installing would end it.
  final bool Function() inCall;

  /// Says when calls change, so a call ending lets an update in.
  final Listenable? calls;

  static bool _never() => false;

  /// A line for the debug log (docs/design/debug-log.md): versions and
  /// why an update waits, so a tester's log says it. Nothing about anyone.
  final void Function(String line) log;

  static void _debugLog(String line) => NativeLog.log(3, 'updates', line);

  /// Installing by itself: how long the app must have been away from the
  /// screen first (a glance at another app and back costs nothing), how
  /// often to look again while an update waits (an upload or a call may
  /// have ended), and how long to wait for Android's answer before trying
  /// again.
  static Duration settle = const Duration(seconds: 5);
  static Duration lookAgain = const Duration(minutes: 1);
  static Duration noAnswer = const Duration(minutes: 3);

  /// ... and how long a checked update may wait, the app off screen, before
  /// the person hears of it ([_hold]).
  static Duration holdNotice = const Duration(hours: 1);

  UpdateConfig config = UpdateConfig.off;

  /// Our versionCode.
  int installed = 0;

  /// The update group's id, once its link has been used.
  String? group;

  UpdateOffer? offer;

  /// idle, downloading, checking, permission (sent to "Install unknown
  /// apps"), confirming (Android is asking), ready (downloaded and checked,
  /// to install by itself when it's safe), installing (handed to Android
  /// by itself), move (the new app, offered to the old one: [moveApk]
  /// downloaded; move.dart) or failed ([error] says why).
  String phase = 'idle';
  String? error;

  /// Settings → Install updates automatically (on unless turned off), and
  /// whether this Android can at all (12 and later).
  bool auto = false;
  bool autoPossible = false;

  /// Whether this install watches for updates (and so has the setting).
  bool get watching => _watching;

  /// The new app's APK (phase move).
  String? moveApk;

  /// The move's install of the new app, beside this one: null (not yet),
  /// permission, confirming, installed or failed ([moveError]).
  String? newApp;
  String? moveError;

  /// The new app has restored, and this copy has stopped (Move.kt).
  bool moved = false;

  /// The new app on this phone, however it got here (the old app:
  /// move_offer.dart).
  late final beside = MoveOffer(native);

  /// Uninstalled half-way: it can be installed again.
  void _besideChanged() {
    if (beside.gone && newApp == 'installed') {
      newApp = null;
      _changed();
    }
  }

  /// The banner was closed (until the next offer or the next start).
  bool dismissed = false;

  bool get busy => phase == 'downloading' || phase == 'checking' || phase == 'installing';

  bool get _byItself => auto && autoPossible;

  bool _started = false;
  bool _watching = false;

  // Installing by itself: the checked APK and its offer; versions Android
  // (or "Install unknown apps") wanted the person for, this run; our
  // uploads under way ("group:sent_at"); where the app is.
  (String, UpdateOffer)? _ready;
  final _asked = <int>{};
  final _uploads = <String, (Object?, Object?)>{};
  AppLifecycleState? _lifecycle;
  bool _trying = false;
  // Held back: when it was checked (by the clock: time asleep counts),
  // why (as last logged), and whether the person has been told.
  DateTime? _readyAt;
  String? _heldBy;
  bool _told = false;
  bool _downloadFailed = false;
  // The offer's failure is a refusal by our checks (core skips it now).
  bool _refusal = false;
  Timer? _settle;
  Timer? _look;
  Timer? _tick;
  Timer? _waiting;
  bool _disposed = false;
  bool _rescan = false;
  StreamSubscription<Json>? _sub;
  // What the watcher in core last said: {phase, group, offer, path, error}.
  Json? _view;
  (String, UpdateOffer)? _pending;
  int? _launchCode;

  /// With a linked account (never the demo), on Android, when configured.
  /// [demo]: the demo's own update group instead of assets/update.json
  /// (update_demo.dart).
  Future<void> start({UpdateConfig? demo}) async {
    if (_started) return;
    _started = true;
    // The old app, moved (Move.kt): heard whatever the update config says.
    native.onMoved(() {
      moved = true;
      _changed();
    });
    // A store updates its own build, and may be the only way it does
    // (guild_core::flavour). Google Play's has no Updater.kt either
    // (src/play/.../Flavour.kt).
    config = flavourShows(name: flavour)['updates'] != true ? UpdateConfig.off : demo ?? await _config();
    if (config.text.trim().isEmpty) {
      // Off in this build: an update group a build before hid is listed
      // again (core keeps which across restarts).
      try {
        await call('update_off');
      } catch (e) {
        debugPrint('updates: $e');
      }
      return;
    }
    final me = await native.installed();
    if (me == null || _disposed) return;
    installed = me.code;
    // iOS opens install pages: nothing it could install by itself.
    final ios = native.opensLinks;
    if (!ios) {
      final a = await native.autoInstall();
      auto = a.on;
      autoPossible = a.can;
    }
    final dir = ios ? null : await native.dir();
    if (_disposed) return;
    _sub = changes.listen(_onChange);
    try {
      // Installing by itself, core downloads each offer as it comes.
      final v = await call('update_watch', {
        'config': config.text,
        'platform': ios ? 'ios' : 'android',
        'installed': installed,
        if (dir != null) 'dir': dir,
        'fetch': _byItself,
      }) as Json;
      // update.json is empty or wrong (core says why in the log): off.
      if (v['enabled'] != true || _disposed) {
        await _sub?.cancel();
        _sub = null;
        return;
      }
      _view ??= v;
    } catch (e) {
      debugPrint('updates: $e');
      await _sub?.cancel();
      _sub = null;
      return;
    }
    _watching = true;
    _lifecycle ??= WidgetsBinding.instance.lifecycleState;
    calls?.addListener(_callsChanged);
    native.onResult(_onResult);
    WidgetsBinding.instance.addObserver(this);
    _changed();
    _apply();
    await _launched();
  }

  void _onChange(Json c) {
    if (c['type'] == 'update') {
      _view = c;
      return _apply();
    }
    if (c['type'] == 'upload') return _uploadChanged(c);
    if (c['type'] == 'messages' && phase == 'ready' && _uploads.values.any((u) => u.$1 == c['group'])) {
      // A finished upload says so only by its message changing.
      _look?.cancel();
      _look = Timer(const Duration(seconds: 1), () => unawaited(_whenSafe()));
    }
  }

  /// Ours under way (preparing, uploading, sending) or not (failed; done
  /// ones say nothing more, see [_uploading]).
  void _uploadChanged(Json c) {
    final key = '${c['group']}:${c['sent_at']}';
    final s = c['sending'];
    if (s is Map && s['stage'] != 'failed') {
      _uploads[key] = (c['group'], c['sent_at']);
    } else {
      _uploads.remove(key);
    }
  }

  /// Whether one of our messages is still on its way out: those we heard
  /// start, if their chat still shows them sending.
  Future<bool> _uploading() async {
    for (final g in {for (final u in _uploads.values) u.$1}) {
      final msgs = ((await call('messages', {'group': g, 'limit': 50})) as List).cast<Json>();
      final still = {
        for (final m in msgs)
          if (m['sending'] is Map && (m['sending'] as Map)['stage'] != 'failed') m['sent_at']
      };
      _uploads.removeWhere((_, u) => u.$1 == g && !still.contains(u.$2));
    }
    return _uploads.isNotEmpty;
  }

  void _callsChanged() {
    if (phase == 'ready' && !inCall()) unawaited(_whenSafe());
  }

  /// What the watcher in core says, applied: a new offer replaces the last one
  /// (after what's under way here); the same offer downloaded again after
  /// a failed download is checked now, installing by itself.
  void _apply() {
    final v = _view;
    if (v == null || _disposed || !_watching) return;
    if (busy) {
      _rescan = true;
      return;
    }
    group = v['group'] as String?;
    final j = v['offer'];
    final o = j is Map ? UpdateOffer.fromJson(j.cast<String, dynamic>()) : null;
    final shown = offer;
    if (o?.key != shown?.key) {
      // A refusal on the banner stays until it's closed, unless something
      // newer comes: core's next best is an older post.
      if (_refusal && !dismissed && shown != null && o != null && o.code <= shown.code) return;
      unawaited(_adopt(o));
      return;
    }
    if (o != null && v['phase'] == 'downloaded' && phase == 'failed' && _downloadFailed && _byItself) unawaited(_prepare());
  }

  Future<void> _adopt(UpdateOffer? o) async {
    offer = o;
    phase = 'idle';
    error = null;
    dismissed = false;
    _pending = null;
    _ready = null;
    _refusal = false;
    _downloadFailed = false;
    _readyAt = null;
    _heldBy = null;
    _told = false;
    _tick?.cancel();
    _tick = null;
    _changed();
    if (o == null) return;
    log('offered ${o.name} (${o.code})${_byItself && o.link == null ? ', to install by itself' : ''}');
    try {
      if (_byItself && o.link == null) {
        // Installing by itself: checked now (core is downloading it),
        // while the app runs; installed at the next safe moment, with no
        // notification unless the person is needed after all.
        unawaited(_prepare());
      } else {
        await native.notify(o);
        _installLaunched();
      }
    } catch (e) {
      debugPrint('updates: $e');
    }
  }

  /// Opened from the update's notification: install that one (once we've
  /// found it).
  Future<void> _launched() async {
    final code = await native.takeLaunch();
    if (code == null) return;
    _launchCode = code;
    _installLaunched();
  }

  void _installLaunched() {
    final o = offer;
    if (o == null || _launchCode != o.code || busy) return;
    _launchCode = null;
    install();
  }

  /// Download the offered APK, check it, and hand it to Android, which asks.
  /// iOS: open the install page, where iOS asks.
  Future<void> install() async {
    final o = offer;
    if (o == null || busy) return;
    final link = o.link;
    if (link != null) {
      // Nothing to wait for after: iOS asks from the page.
      if (await native.open(link)) {
        _set('idle');
      } else {
        _fail('Couldn’t open $link');
      }
      return;
    }
    _refusal = false;
    _set('downloading');
    final String path;
    try {
      path = await _fetch(o);
    } catch (e) {
      return _fail('Couldn’t download ${o.name}: $e');
    }
    await _hand(path, o);
  }

  Future<void> _hand(String path, UpdateOffer o) async {
    try {
      _set('checking');
      final why = await native.check(path, o.code);
      if (why == UpdateNative.move) return _move(path);
      if (why.isNotEmpty) return _refuse(o, why);
      if (!await native.canInstall()) {
        // The first time: Android's "Install unknown apps" for us. We go on
        // when the person comes back.
        _pending = (path, o);
        _set('permission');
        await native.allowInstalls();
        return;
      }
      final err = await native.install(path, o.code);
      if (err == UpdateNative.move) return _move(path);
      if (err.isNotEmpty) return _fail(err);
      _set('confirming');
    } catch (e) {
      _fail('$e');
    }
  }

  /// Installing by itself (docs/design/updates.md, Installing by itself):
  /// download and check the offer now, and hold it, checked, until it's
  /// safe to install ([_whenSafe]). The file stays in the downloads folder,
  /// so a restart finds it and checks it again rather than downloading.
  /// Core tries a download that failed again (at its next look, or on a
  /// reconnect); [_apply] checks it once it's there.
  Future<void> _prepare() async {
    final o = offer;
    if (o == null || busy) return;
    _downloadFailed = false;
    _set('downloading');
    final String path;
    try {
      path = await _fetch(o);
    } catch (e) {
      _downloadFailed = true;
      return _fail('Couldn’t download ${o.name}: $e');
    }
    try {
      _set('checking');
      final why = await native.check(path, o.code);
      if (why == UpdateNative.move) return _move(path);
      if (why.isNotEmpty) return _refuse(o, why);
      // "Install unknown apps" first needs the person: as before, then.
      if (!await native.canInstall()) return _needsYou(o, '“Install unknown apps” is off');
      _ready = (path, o);
      _readyAt ??= DateTime.now();
      log('${o.name} (${o.code}) checked: it installs by itself when nothing needs the app');
      _set('ready');
      unawaited(_whenSafe());
    } catch (e) {
      _fail('$e');
    }
  }

  /// Installing by itself: Android ends this app as it installs, so only
  /// when nobody would lose anything. Not while the app is on screen (or a
  /// screen it opened: Updater.kt looks too; with the screen off it's
  /// fine), in a call, or while one of our messages is uploading. Looked
  /// at again when the app leaves the screen, a call changes, an upload
  /// may have ended, and every [lookAgain]. Held back too long, the person
  /// hears of it ([_hold]).
  Future<void> _whenSafe() async {
    final r = _ready;
    if (r == null || phase != 'ready' || _trying || _disposed) return;
    final (path, o) = r;
    if (!_byItself || _asked.contains(o.code)) {
      return _needsYou(o, _byItself ? 'Android asked for the person before' : 'installing by itself is off');
    }
    if (_front) return _hold(o, 'the app is on screen');
    if (inCall()) return _hold(o, 'a call is ringing or under way');
    _trying = true;
    try {
      if (!await native.canInstall()) return _needsYou(o, '“Install unknown apps” is off');
      if (await _uploading()) return _hold(o, 'one of our messages is uploading');
      if (_ready != r || phase != 'ready' || _front || inCall() || _disposed) return;
      log('installing ${o.name} (${o.code}) by itself');
      _heldBy = null;
      _set('installing');
      final err = await native.install(path, o.code, auto: true);
      // Android's answer may have come first.
      if (phase != 'installing') return;
      switch (err) {
        case '':
          // Android installs it and ends this app; the new version says
          // so. No answer at all: try again later.
          _waiting = Timer(noAnswer, () {
            if (phase == 'installing') _set('ready');
          });
        case UpdateNative.later:
          _set('ready');
          _hold(o, 'a screen of ours is in front');
        case UpdateNative.ask:
          _needsYou(o, 'only the person can say yes on this phone');
        case UpdateNative.move:
          _move(path);
        default:
          log('${o.name} (${o.code}) didn’t install: $err');
          _fail(err);
      }
    } catch (e) {
      _fail('$e');
    } finally {
      _trying = false;
    }
  }

  bool get _front => _lifecycle == AppLifecycleState.resumed || _lifecycle == AppLifecycleState.inactive;

  /// Not now, installing by itself ([why]): said in the log when the
  /// reason changes, not at every look. Once it has waited [holdNotice]
  /// since it was checked, the app off screen, the person is told: the
  /// "Update available" notification, whose tap installs (Android asks).
  /// Otherwise a wait that never ends shows nowhere: a phone whose call
  /// state was stuck ringing (a lost end, since fixed in core) held an
  /// update for hours that way. It still goes by itself once it can, and
  /// the new version takes the notification down.
  void _hold(UpdateOffer o, String why) {
    if (why != _heldBy) {
      _heldBy = why;
      log('${o.name} (${o.code}) waits to install by itself: $why');
    }
    final waited = DateTime.now().difference(_readyAt ?? DateTime.now());
    if (_told || _front || waited < holdNotice) return;
    _told = true;
    log('${o.name} (${o.code}) has waited ${waited.inMinutes} min ($why): notifying');
    unawaited(native.notify(o));
  }

  /// It can't go by itself ([why]: Android wanted the person, or "Install
  /// unknown apps" isn't on yet): as before, the banner's and the
  /// notification's Install, and Android asks. Not tried by itself again
  /// this run.
  void _needsYou(UpdateOffer o, String why) {
    log('${o.name} (${o.code}) needs the person: $why');
    _asked.add(o.code);
    _set('idle');
    unawaited(native.notify(o));
  }

  /// Settings → Install updates automatically.
  Future<void> setAuto(bool on) async {
    auto = on;
    _changed();
    await native.setAutoInstall(on);
    if (_watching) {
      try {
        await call('update_auto', {'on': _byItself});
      } catch (e) {
        debugPrint('updates: $e');
      }
    }
    final o = offer;
    if (o == null || _disposed) return;
    if (_byItself && phase == 'idle' && o.link == null && !_asked.contains(o.code)) {
      unawaited(_prepare());
    } else if (!on && phase == 'ready') {
      // As before: the banner's Install, and Android asks.
      _set('idle');
    }
  }

  /// The offer's APK, from core: downloaded into the updater's folder (or
  /// there already), waiting for a download under way.
  Future<String> _fetch(UpdateOffer o) async => await callApart('update_fetch', {'key': o.key}) as String;

  /// Our checks refused it: core never offers it again this run (unless
  /// Install is tapped again), and the banner says why.
  void _refuse(UpdateOffer o, String why) {
    _refusal = true;
    unawaited(call('update_refuse', {'key': o.key, 'why': why}).catchError((Object e) {
      debugPrint('updates: $e');
      return null;
    }));
    _fail(why);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _lifecycle = state;
    if (state != AppLifecycleState.resumed) {
      // Off the screen (or the screen is off): an update waiting to
      // install itself goes once it has stayed away a moment.
      if (!_front) {
        _settle?.cancel();
        _settle = Timer(settle, () => unawaited(_whenSafe()));
      }
      return;
    }
    _settle?.cancel();
    native.resumed();
    if (phase == 'move' && newApp == 'permission') {
      native.canInstall().then((ok) =>
          ok ? installNewApp() : _newAppFailed('Allow “Install unknown apps” for sigcord in Android’s settings, then try again.'));
    }
    final p = _pending;
    if (phase == 'permission' && p != null) {
      _pending = null;
      native.canInstall().then((ok) =>
          ok ? _hand(p.$1, p.$2) : _fail('Allow “Install unknown apps” for sigcord in Android’s settings, then try again.'));
    }
    _launched();
  }

  void _onResult(Json r) {
    if (phase == 'move') {
      // The new app's install, beside this one.
      switch (r['status']) {
        case 'success':
          newApp = 'installed';
          _changed();
        case 'aborted':
          newApp = null;
          _changed();
        default:
          final m = r['message'] as String?;
          _newAppFailed('Android didn’t install it${m == null || m.isEmpty ? '' : ': $m'}.');
      }
      return;
    }
    // Installing by itself, Android wanted the person after all (the
    // session's dropped: Updater.kt), or gave up.
    final o = offer;
    if (o != null && (r['status'] == UpdateNative.ask || (r['status'] == 'aborted' && phase == 'installing'))) {
      return _needsYou(o, 'Android asks before installing it');
    }
    switch (r['status']) {
      case 'success' || 'aborted':
        // Aborted: Cancel on Android's question.
        _set('idle');
      default:
        final m = r['message'] as String?;
        log('${o?.name} (${o?.code}): Android didn’t install it: ${m ?? ''}');
        _fail('Android didn’t install it${m == null || m.isEmpty ? '' : ': $m'}.');
    }
  }

  /// The move: say so (the banner, then move.dart), even if the banner was
  /// closed, since this came from Install.
  void _move(String path) {
    moveApk = path;
    dismissed = false;
    _set('move');
  }

  /// The move's second step: the new app, installed beside this one.
  /// Updater.kt checks it all again before Android is asked.
  Future<void> installNewApp() async {
    final o = offer;
    final path = moveApk;
    if (o == null || path == null || phase != 'move' || newApp == 'confirming' || newApp == 'installed') return;
    try {
      if (!await native.canInstall()) {
        // As for an update: "Install unknown apps" first, then back here.
        newApp = 'permission';
        moveError = null;
        _changed();
        await native.allowInstalls();
        return;
      }
      final err = await native.moveInstall(path, o.code);
      if (err.isNotEmpty) return _newAppFailed(err);
      newApp = 'confirming';
      moveError = null;
      _changed();
    } catch (e) {
      _newAppFailed('$e');
    }
  }

  /// This copy has stopped for the move (the person said so: move.dart).
  void stopped() {
    moved = true;
    _changed();
  }

  void _newAppFailed(String why) {
    newApp = 'failed';
    moveError = why;
    _changed();
  }

  /// Hide the banner until the next offer. A refusal closed, the next best
  /// offer from core (if any) shows.
  void dismiss() {
    dismissed = true;
    _changed();
    if (_refusal) _apply();
  }

  void _set(String p) {
    phase = p;
    if (p != 'failed') error = null;
    if (p == 'ready') {
      _tick ??= Timer.periodic(lookAgain, (_) => unawaited(_whenSafe()));
    } else {
      _tick?.cancel();
      _tick = null;
    }
    if (p != 'installing') {
      _waiting?.cancel();
      _waiting = null;
    }
    _changed();
    if (!busy && _rescan) {
      _rescan = false;
      _apply();
    }
  }

  void _fail(String why) {
    error = why;
    _set('failed');
  }

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _sub?.cancel();
    for (final t in [_settle, _look, _tick, _waiting]) {
      t?.cancel();
    }
    calls?.removeListener(_callsChanged);
    if (_watching) WidgetsBinding.instance.removeObserver(this);
    beside.dispose();
    super.dispose();
  }
}

/// "Update available: 1.2.3 — Install", above the chat (home.dart). In the
/// old app, with the new one on this phone, the move instead
/// (move_offer.dart): the group's offer of it would only say so twice, or
/// again after Later.
class UpdateBanner extends StatelessWidget {
  const UpdateBanner({super.key, required this.updates, this.out});
  final UpdateWatcher updates;

  /// The account open here, for the move (bring_over.dart).
  final MoveOut? out;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: Listenable.merge([updates, updates.beside]),
        builder: (context, _) {
          final u = updates;
          final o = u.offer;
          void showMove() => openMove(context, u, out);
          if (u.beside.banner) return MoveBanner(offer: u.beside, onShow: showMove);
          if (o == null || u.dismissed || (u.phase == 'move' && u.beside.here)) return const SizedBox.shrink();
          final (String line, String? action) = switch (u.phase) {
            'downloading' => ('Downloading ${o.name}…', null),
            'checking' => ('Checking ${o.name}…', null),
            'permission' => ('Allow “Install unknown apps” for sigcord, then come back here.', 'Install'),
            'confirming' => ('Confirm on Android’s screen to update to ${o.name}.', 'Install'),
            'ready' => ('sigcord ${o.name} installs by itself when you’re not using the app.', 'Install now'),
            'installing' => ('Installing ${o.name}…', null),
            'move' => ('sigcord ${o.name} is a new app. Move to it, with your servers and history.', 'Show me'),
            'failed' => (u.error ?? 'The update didn’t install.', 'Try again'),
            _ when o.link != null => ('sigcord ${o.name} is available: install it from ${Uri.parse(o.link!).host}', 'Install'),
            _ => ('Update available: ${o.name}', 'Install'),
          };
          final failed = u.phase == 'failed';
          // On the accent: its own text colour; on a failed grey: the text's.
          final fg = failed ? Palette.header : Palette.onAccent;
          final white = TextStyle(color: fg);
          return Material(
            color: failed ? Palette.on(context).input : Palette.blurple,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(14, 2, 2, 2),
              child: Row(children: [
                Icon(Icons.system_update_rounded, size: 20, color: fg),
                const SizedBox(width: 10),
                Expanded(child: Text(line, maxLines: 3, overflow: TextOverflow.ellipsis, style: white)),
                if (action == null)
                  Padding(
                    padding: const EdgeInsets.all(14),
                    child: SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2, color: fg)),
                  )
                else ...[
                  TextButton(
                    onPressed: u.phase == 'move' ? showMove : u.install,
                    child: Text(action, style: white.copyWith(fontWeight: FontWeight.w700)),
                  ),
                  IconButton(
                    tooltip: 'Not now',
                    visualDensity: VisualDensity.compact,
                    icon: Icon(Icons.close_rounded, size: 18, color: fg),
                    onPressed: u.dismiss,
                  ),
                ],
              ]),
            ),
          );
        },
      );
}

/// Settings → Install updates automatically (home.dart's settings sheet),
/// shown where this install watches the update group. Off: as before, the
/// banner's Install, and Android asks. Google Play's build says Play updates
/// it, and nothing else does.
class AutoUpdateTile extends StatelessWidget {
  const AutoUpdateTile({super.key, required this.updates, this.store});
  final UpdateWatcher updates;

  /// Opening Play's page (tests set it).
  final Future<bool> Function()? store;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: updates,
        builder: (context, _) {
          final u = updates;
          if (u.flavour == 'play') {
            return ListTile(
              leading: const Icon(Icons.system_update_rounded),
              title: const Text('Updates'),
              subtitle: const Text('From Google Play'),
              onTap: store ?? MoveNative().store,
            );
          }
          if (!u.watching || u.native.opensLinks) return const SizedBox.shrink();
          return SwitchListTile(
            secondary: const Icon(Icons.system_update_rounded),
            title: const Text('Install updates automatically'),
            subtitle: Text(u.autoPossible
                ? 'When you’re not using the app or in a call. Off: you tap Install, and Android asks.'
                : 'Needs Android 12 or later. Here you tap Install, and Android asks.'),
            value: u.auto && u.autoPossible,
            onChanged: u.autoPossible ? u.setAuto : null,
          );
        },
      );
}
