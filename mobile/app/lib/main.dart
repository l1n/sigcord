import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show kReleaseMode;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'app_lock.dart';
import 'app_lock_view.dart';
import 'appearance.dart';
import 'at_rest.dart';
import 'attachments.dart';
import 'background.dart';
import 'backups.dart';
import 'call_link_keys.dart' show linkKeysSelftest;
import 'calls.dart';
import 'copied.dart' show learnAndroidApi;
import 'debug_log.dart';
import 'emoji.dart';
import 'flavour.dart';
import 'friend_map.dart' show FriendMapHub;
import 'map_extras.dart' show MapExtrasHub;
import 'home.dart';
import 'link_screen.dart';
import 'move.dart';
import 'move_in.dart';
import 'move_restore.dart' show wantWords;
import 'native.dart';
import 'pure.dart';
import 'scheduled_alarms.dart';
import 'screen_reader.dart' show ReaderOn;
import 'shake.dart';
import 'slow_wait.dart';
import 'store.dart';
import 'system_bars.dart';
import 'theme.dart';
import 'updates.dart' show UpdateNative;

Future<void> main() async {
  SigcordBinding.ensureInitialized();
  // Dart's errors into the debug log (started natively, before this).
  installDebugLog();
  // Before anything can draw, or open an account: locked, if it's on.
  AppLock.instance
    ..start(appDataDir())
    ..onSay = _say;
  // Before the first frame, so the app opens in its theme.
  Appearance.instance.load(File('${appDataDir()}/appearance.json'));
  // Shaking opens Debug log, from wherever the app is (shake.dart).
  ShakeToOpen.instance.start(File('${appDataDir()}/shake.json'), appNavigator);
  Twemoji.registerLicense();
  await Twemoji.load();
  NativeFiles.listen();
  MoveNative.listen();
  // Whether Android confirms a copy itself (copied.dart).
  unawaited(learnAndroidApi());
  edgeToEdge();
  runApp(const SignalGuildsApp());
}

/// Something App lock has to say, over whatever's open.
void _say(String text) => WidgetsBinding.instance
  ..addPostFrameCallback((_) {
    final context = appNavigator.currentContext;
    if (context != null) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text), duration: const Duration(seconds: 8)));
  })
  ..scheduleFrame();

/// The app's navigator: the old app, once it has moved, replaces whatever
/// is open with where sigcord went (move.dart).
final appNavigator = GlobalKey<NavigatorState>();

class SignalGuildsApp extends StatelessWidget {
  const SignalGuildsApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      navigatorKey: appNavigator,
      navigatorObservers: [ShakeToOpen.instance.routes],
      onNavigationNotification: AppLock.instance.navigation,
      title: 'sigcord',
      debugShowCheckedModeBanner: false,
      // Rebuilt in the new colours when the theme changes (appearance.dart);
      // at once, as everything else that reads Palette is.
      theme: buildTheme(),
      themeAnimationDuration: Duration.zero,
      builder: (context, child) => ReaderOn(child: SystemBars(child: AppLockGate(lock: AppLock.instance, child: child!))),
      home: const StartScreen(),
    );
  }
}

/// Where presage keeps its database: the app's private storage.
String appDataDir() {
  if (Platform.isAndroid) return '/data/data/${androidPackage()}/files';
  if (Platform.isIOS) {
    // No plugin needed: the system temp dir is <app container>/tmp, and
    // HOME isn't always in the environment. Keys belong in Application
    // Support, not the user-visible Documents folder.
    return '${Directory.systemTemp.parent.path}/Library/Application Support/signal-guilds';
  }
  final home = Platform.environment['HOME'] ?? Directory.systemTemp.path;
  return '$home/.signal-guilds';
}

/// This build's Android package: com.noblejury.sigcord, or the old
/// org.signalguilds.signal_guilds for the bridge build (app/build.gradle).
/// Read from the system temp folder, which Flutter's engine puts in the
/// package's own folder (code_cache), else from the process's name (the
/// package's, ours having no others), so it needs no plugin and works
/// before the first frame. Getting it wrong would lose the account, so
/// both are tried.
String androidPackage() {
  final m = RegExp(r'^/data/(?:data|user/\d+)/([A-Za-z][\w.]*)/').firstMatch('${Directory.systemTemp.path}/');
  if (m != null) return m[1]!;
  try {
    final name = File('/proc/self/cmdline').readAsStringSync().split('\u0000').first.split(':').first;
    if (RegExp(r'^[A-Za-z][\w]*(\.[A-Za-z][\w]*)+$').hasMatch(name)) return name;
  } catch (_) {}
  return 'com.noblejury.sigcord';
}

class StartScreen extends StatefulWidget {
  const StartScreen({super.key, this.release = kReleaseMode, this.flavour = buildFlavour, this.linkNow = false});

  /// Straight to a code: the person chose Link Again (link_again.dart).
  final bool linkNow;

  /// The build's mode and flavour (tests set them).
  final bool release;
  final String flavour;

  @override
  State<StartScreen> createState() => _StartScreenState();
}

class _StartScreenState extends State<StartScreen> {
  bool busy = false;
  String? error;

  /// What [busy] waits for (null: something on top of this screen).
  String? waiting;

  static const _openingFiles = 'Opening sigcord’s files on this phone…', _startingDemo = 'Starting the demo…';
  static const _notStarted = 'sigcord didn’t start in time. Try again, or close sigcord and open it again. The debug log below says more.';

  /// A session a button asked for. An account that opens by itself (_resume)
  /// takes the time it takes.
  Future<Guild> _start(Map<String, dynamic> config) => orSay(Guild.start(config), _notStarted, late: (g) => g.stop().ignore());

  /// What went wrong, for the person, and for the debug log they may send.
  String _why(Object e) {
    NativeLog.log(1, 'start', describeError(e, null));
    return '$e';
  }

  /// Shared to us before an account is open: it waits for one.
  void _shareWaits() {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
        content: Text('Link your Signal account (or open the demo) to share there. What you shared waits until then.')));
  }

  @override
  void dispose() {
    NativeFiles.shareReady.removeListener(_shareWaits);
    MoveNative.arrived.removeListener(_takeMoveIn);
    MoveNative.show.removeListener(_nothingToMove);
    MoveNative.changed.removeListener(_lookForOld);
    _look?.dispose();
    handed.dispose();
    old.dispose();
    super.dispose();
  }

  @override
  void initState() {
    super.initState();
    NativeFiles.shareReady.addListener(_shareWaits);
    // The old app opening us again, already running, with its backup.
    MoveNative.arrived.addListener(_takeMoveIn);
    // Moving from the old app, if it's here (move_in.dart).
    MoveNative.show.addListener(_nothingToMove);
    MoveNative.changed.addListener(_lookForOld);
    _look = AppLifecycleListener(onResume: _lookForOld);
    unawaited(_lookForOld());
    // `--dart-define=SG_CALL_SELFTEST=true`: the calls glue's self-test (two
    // RingRTC call managers in this process call each other; Android and
    // iOS). It logs "SGLoopback: LOOPBACK PASS" or FAIL.
    if (const bool.fromEnvironment('SG_CALL_SELFTEST')) {
      NativeCalls.loopback().then((r) => debugPrint('call loopback: $r'), onError: (Object e) => debugPrint('call loopback failed: $e'));
    }
    // `--dart-define=SG_TLS_SELFTEST=true`: Rust's HTTPS (link previews)
    // against good and bad certificates. Logs "tls selftest: …".
    if (const bool.fromEnvironment('SG_TLS_SELFTEST')) {
      tlsSelftest().then((r) => debugPrint('tls selftest: $r'), onError: (Object e) => debugPrint('tls selftest failed: $e'));
    }
    // `--dart-define=SG_AT_REST_SELFTEST=true`: this phone's key store, and a
    // made-up account encrypted with it, in a folder of its own that goes
    // after. Logs "at-rest selftest: PASS …".
    if (const bool.fromEnvironment('SG_AT_REST_SELFTEST')) {
      atRestSelftest(appDataDir()).then((r) => debugPrint('at-rest selftest: $r'), onError: (Object e) => debugPrint('at-rest selftest failed: $e'));
    }
    // `--dart-define=SG_LINKKEYS_SELFTEST=true`: moves the passkeys put in
    // this phone's preferences by hand into a made-up account's core. Logs
    // "link keys selftest: PASS …". Never on a linked phone.
    if (const bool.fromEnvironment('SG_LINKKEYS_SELFTEST')) {
      linkKeysSelftest(appDataDir()).then((r) => debugPrint('link keys selftest: $r'), onError: (Object e) => debugPrint('link keys selftest failed: $e'));
    }
    unawaited(_begin());
  }

  /// The account's files aren't open yet: what core says (at_rest.dart).
  Json? opening;
  Guild? _openingGuild;

  Future<void> _filesOpen(Guild g) => filesOpen(
        call: (m, [args = const {}]) => g.call(m, args),
        changes: g.changes,
        show: (o) {
          _openingGuild = g;
          if (mounted) setState(() => opening = o);
        },
      );

  /// sigcord's move (move.dart) first: the old app, once moved, opens
  /// nothing; the new one, handed a backup, links and restores it.
  Future<void> _begin() async {
    final native = UpdateNative();
    if ((await native.moveState())['moved'] == true) {
      debugPrint('sigcord moved: this copy stays stopped');
      unawaited(NativeBackground.setStay(false));
      if (mounted) setState(() => moved = true);
      return;
    }
    // The old app's hand-over, if it opened us with one.
    await _takeMoveIn();
    if (!mounted) return;
    if (!widget.release && _standsIn.existsSync()) return _standIn(_standsIn.readAsStringSync(), resume: true);
    if (!mounted) return;
    // After the awaits above the first frame may be drawn already: ask for
    // another, or these would wait for whatever drew next.
    void afterFrame(VoidCallback f) {
      WidgetsBinding.instance.addPostFrameCallback((_) => f());
      WidgetsBinding.instance.scheduleFrame();
    }

    // `--dart-define=SG_AUTODEMO=true` opens the demo straight away (used for
    // screenshots and smoke tests). Not after a frame, as a linked account
    // isn't: a start for a notification's press may draw none (Android's
    // doesn't), and the press waited for the app to be opened.
    if (const bool.fromEnvironment('SG_AUTODEMO')) {
      // Not beside an old app running it: the update test moves from there.
      await _lookForOld();
      if (old.value?['demo_account'] == null) unawaited(_demo());
    } else if (widget.linkNow || const bool.fromEnvironment('SG_AUTOLINK')) {
      // `--dart-define=SG_AUTOLINK=true` goes straight to linking (presage
      // builds; for simulators without input injection).
      afterFrame(_link);
    } else {
      // A linked account opens by itself, as Signal's app does (and when
      // Android starts us in the background to stay connected).
      _resume();
    }
  }

  /// The old app, moved to com.noblejury.sigcord: only where it went (move.dart).
  bool moved = false;

  /// The new app, opened by the old one with its copy of everything: {path,
  /// name, size, key, me, demo, early, theme} (MoveIn.kt), until it's restored or
  /// set aside. It comes once this one is linked and has asked for it; an old
  /// app from before that hands it over first ([early]).
  Json? moveIn;
  final handed = ValueNotifier<HandedOver?>(null);

  /// The account, or the demo, is opening: what the old app hands over now
  /// comes too late for this screen (move_in.dart's OldApp has it).
  bool _opening = false;

  /// The old app's copy, if it handed one over: the restore screen has it,
  /// now or after linking.
  Future<void> _takeMoveIn() async {
    if (moved || _opening) return;
    final m = await MoveNative().take();
    if (m == null || !mounted || _opening) return;
    if (m['refused'] != null) {
      // Linked: the account opens, and says so.
      if (m['refused'] == 'linked') {
        OldApp.instance.refused = true;
      } else {
        handed.value = null;
        setState(() {
          moveIn = null;
          error = notTakenWords(m);
        });
      }
      return;
    }
    debugPrint('sigcord: moving in from the old app');
    final early = m['early'] == true;
    if (early && busy && !(ModalRoute.of(context)?.isCurrent ?? true)) {
      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
          content: Text('Your backup from the old sigcord is here. You can restore it once this one is linked.'), duration: Duration(seconds: 8)));
    }
    setState(() {
      moveIn = m;
      error = null;
    });
    handed.value = (
      file: PickedFile(path: m['path'] as String, name: m['name'] as String, size: (m['size'] as num).toInt(), mime: 'application/octet-stream'),
      key: m['key'] as String,
      early: early,
    );
  }

  /// Its copy is about to go in (or something else is): its theme with it.
  Future<void> _restoring(bool on) async {
    if (on) Appearance.instance.choose(moveIn?['theme'] as String? ?? '');
    await MoveNative().restoring(on);
  }

  /// After the restore: the old app hears, and stops.
  Future<void> _movedIn() async {
    // If it hangs, it hears later: MoveIn.kt keeps saying it.
    final heard = await MoveNative().done(restored: true).timeout(const Duration(seconds: 20), onTimeout: () => false);
    debugPrint('sigcord: moved in; the old app ${heard ? 'has stopped' : 'didn’t answer'}');
    moveIn = null;
  }

  Future<void> _skipMoveIn() async {
    await MoveNative().done(restored: false);
    if (!mounted) return;
    handed.value = null;
    setState(() {
      moveIn = null;
      _without = true;
    });
  }

  /// The old app, on this phone too: {knows, moved} (move_in.dart), so this
  /// first screen offers to move from it. Not if it has no account.
  final old = ValueNotifier<Json?>(null);

  /// Set up without it.
  bool _without = false;
  AppLifecycleListener? _look;

  Future<void> _lookForOld() async {
    final o = await MoveNative().old();
    if (!mounted) return;
    void now(Json? v) => setState(() => old.value = v);
    if (o['here'] != true) return now(null);
    // Shown before it has answered: it may have to be started for that.
    if (old.value == null || o['knows'] != true) now(o);
    if (o['knows'] != true) return;
    final at = await MoveNative().ask();
    if (!mounted || at == null) return;
    now(at['linked'] == true || at['moved'] == true ? {...o, ...at} : null);
  }

  Future<void> _openOld() async {
    final why = await MoveNative().openOld();
    if (mounted) setState(() => error = why.isEmpty ? null : 'The old sigcord: $why');
  }

  /// The old app, asked by the new one for its move screen, but with no
  /// account here.
  bool _nothing = false;

  /// No account opens here after all, so a backup refused for one could go in
  /// now (it isn't kept: the old app has to hand it over again).
  void _noAccount() {
    unawaited(MoveNative().account(false));
    if (OldApp.instance.refused) {
      OldApp.instance.refused = false;
      if (mounted) setState(() => error = notTakenWords(const {}));
    }
    unawaited(_nothingToMove());
  }

  Future<void> _nothingToMove() async {
    if (moved || _opening || busy || !await MoveNative().shows() || !mounted) return;
    setState(() => _nothing = true);
  }

  /// Linked, and what this one starts with is still to be answered:
  /// everything from the old app, a backup's, or nothing. Then the account
  /// opens. After linking, and at every start until it's answered, whoever
  /// started the app: till then nothing is received, and Signal keeps what
  /// comes (guild_core::linking::restore).
  Future<void> _ask(Guild g, String me, {bool demo = false}) async {
    debugPrint('sigcord: linked, and asks what to start with');
    unawaited(NativeBackground.idle());
    await MoveNative().account(false, waiting: true, who: me, demo: demo);
    // An old one that hangs mustn't keep the question away.
    await _lookForOld().timeout(const Duration(seconds: 10), onTimeout: () {});
    if (mounted) setState(() => waiting = null);
    bool? done;
    // Only its own buttons answer it.
    while (done != true) {
      if (!mounted) return;
      done = await Navigator.of(context).push<bool>(MaterialPageRoute(
          builder: (_) => RestoreScreen(
                guild: g,
                arrives: handed,
                old: old,
                onBring: _bring,
                onRestoring: _restoring,
                onRestored: _movedIn,
              )));
    }
    if (mounted) setState(() => waiting = _openingFiles);
    if (moveIn != null) await _skipMoveIn();
    await _open(GuildStore(g, demo: demo));
  }

  /// Bring everything over: the old app is asked, and opened, where it
  /// happens. Null, or why not.
  Future<String?> _bring() async {
    final a = await MoveNative().want();
    if (a?['ok'] != true) return wantWords(a?['why'] as String?);
    final why = await MoveNative().openOld();
    return why.isEmpty ? null : 'The old sigcord: $why';
  }

  /// Debug and profile builds, which a test can't link: stand for an install
  /// linked to the old app's demo account, on a demo of its own that takes
  /// the copy in for real (guild-ffi's move_demo.rs). With [resume], as it
  /// was left.
  Future<void> _standIn(String account, {bool resume = false}) async {
    setState(() {
      busy = true;
      waiting = _startingDemo;
      error = null;
    });
    try {
      final g = await _start({'mode': 'demo', 'data_dir': appDataDir(), 'linked_as': account, 'resume': resume, ...await NativeFiles.picks()});
      _standsIn.writeAsStringSync(account);
      // As the account it stands for would be.
      OldApp.standsForAccount = true;
      await _linked(g, demo: true);
    } catch (e) {
      setState(() {
        busy = false;
        error = _why(e);
      });
    }
  }

  static final _standsIn = File('${appDataDir()}/sg-demo-moved.account');

  /// An account is linked: it opens, or its question comes first.
  Future<void> _linked(Guild g, {bool demo = false}) async {
    final st = await g.call('status') as Map<String, dynamic>;
    if (st['restore'] == true) return _ask(g, st['me'] as String, demo: demo);
    // Ended after the restore, before the old app heard.
    if (await MoveNative().begun()) await _movedIn();
    await _open(GuildStore(g, demo: demo));
  }

  /// Open the linked account, if this phone has one; otherwise stay here.
  Future<void> _resume() async {
    final db = '${appDataDir()}/signal/presage.db';
    if (FileSystemEntity.typeSync(db) == FileSystemEntityType.notFound) {
      unawaited(NativeBackground.idle());
      unawaited(LaterAlarms.stop());
      _noAccount();
      return;
    }
    setState(() {
      busy = true;
      waiting = _openingFiles;
    });
    try {
      final g = await Guild.start({'mode': 'presage', 'db_path': db, 'device_name': 'sigcord', ...await NativeFiles.picks()});
      await _filesOpen(g);
      final status = await g.call('status') as Map<String, dynamic>;
      if (status['ready'] == true || status['restore'] == true) return await _linked(g);
      // Never linked (or unlinked): nothing to open, nothing sent.
      await g.stop();
      unawaited(NativeBackground.idle());
      unawaited(LaterAlarms.stop());
      if (mounted) setState(() => busy = false);
      _noAccount();
      return;
    } catch (e) {
      error = _why(e);
    }
    if (mounted) setState(() => busy = false);
  }

  Future<void> _open(GuildStore store) async {
    _opening = true;
    try {
      await store.init();
    } catch (_) {
      _opening = false;
      rethrow;
    }
    // Notifications, and (Android) staying connected for a linked account,
    // start with it: the home screen may not be built yet when Android
    // started us in the background.
    store.notifier.start();
    AppLock.instance.account.value = store;
    FriendMapHub.start(store);
    MapExtrasHub.start(store);
    if (!store.demo) NativeBackground.defaultOn();
    // After it: whether we stay connected is said to the alarms' words.
    LaterAlarms.start(store);
    // The old app: offer the move, and stop once it's done (move.dart).
    watchForMove(store);
    // The new one: what's left of the old (move_in.dart).
    OldApp.instance.start(store);
    // Locked, the account is open (messages come, calls ring) and its home
    // isn't there yet: nothing of it is in what the phone could show.
    AppLock.instance.onceOpen(() {
      if (mounted) Navigator.of(context).pushReplacement(MaterialPageRoute(builder: (_) => HomeScreen(store: store)));
    });
  }

  Future<void> _demo() async {
    setState(() {
      busy = true;
      waiting = _startingDemo;
      error = null;
    });
    try {
      // The demo keeps "your" data in the cache (fresh each start), so
      // backups can be tried too.
      final g = await _start({'mode': 'demo', 'live': true, 'data_dir': await NativeFiles.tempDir(), ...await NativeFiles.picks()});
      final store = GuildStore(g, demo: true);
      await _open(store);
      // The demo's bots share a photo and a file, so attachments show too.
      unawaited(store.seedDemoAttachments());
    } catch (e) {
      setState(() {
        busy = false;
        error = _why(e);
      });
    }
  }

  Future<void> _link() async {
    setState(() {
      busy = true;
      waiting = _openingFiles;
      error = null;
    });
    try {
      final dir = Directory('${appDataDir()}/signal');
      await dir.create(recursive: true);
      final g = await _start({'mode': 'presage', 'db_path': '${dir.path}/presage.db', 'device_name': 'sigcord', ...await NativeFiles.picks()});
      await _filesOpen(g);
      final status = await orSay(g.call('status'), _notStarted).onError<NeverCame>((e, _) {
        g.stop().ignore();
        throw e;
      }) as Map<String, dynamic>;
      if (status['ready'] == true || status['restore'] == true) return await _linked(g);
      if (!mounted) return;
      setState(() => waiting = null);
      final linked = await Navigator.of(context).push<bool>(MaterialPageRoute(builder: (_) => LinkScreen(call: g.call, changes: g.changes)));
      if (linked == true) {
        // A fresh install: what it starts with comes first.
        if (mounted) setState(() => waiting = _openingFiles);
        await _linked(g);
      } else {
        await g.stop();
        setState(() => busy = false);
      }
    } catch (e) {
      setState(() {
        busy = false;
        error = _why(e);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    if (moved) return const MovedScreen();
    final shows = flavourShows(name: widget.flavour, release: widget.release);
    return Scaffold(
      backgroundColor: Palette.rail,
      body: SafeArea(
        child: Center(
          // Scrolls when a small phone (or large text) has no room.
          child: SingleChildScrollView(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Padding(
                padding: const EdgeInsets.all(28),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    // Centred: the column stretches its children.
                    Center(
                      child: Container(
                        width: 84,
                        height: 84,
                        alignment: Alignment.center,
                        decoration: BoxDecoration(color: const Color(0xFFE8503A), borderRadius: BorderRadius.circular(26)),
                        child: Image.asset('assets/brand/glyph.png', width: 60, height: 60, semanticLabel: 'sigcord'),
                      ),
                    ),
                    const SizedBox(height: 24),
                    // Smaller rather than broken in two, with the largest text.
                    FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text('sigcord', style: TextStyle(fontSize: 28, fontWeight: FontWeight.w800, color: Palette.header)),
                    ),
                    const SizedBox(height: 10),
                    Text(
                      'Servers, channels, roles and custom emoji, on top of ordinary Signal groups. '
                      'Everything stays end-to-end encrypted by Signal.',
                      textAlign: TextAlign.center,
                      style: TextStyle(color: Palette.muted, height: 1.4),
                    ),
                    const SizedBox(height: 12),
                    // Before anyone links: this isn't Signal's app.
                    Text(Pure.independence['short'] as String,
                        textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, fontSize: 12, height: 1.4)),
                    const SizedBox(height: 28),
                    if (opening != null)
                      OpeningCard(opening: opening!, onDo: (what) => _openingGuild?.call('at_rest_do', {'do': what}).ignore())
                    else if (moveIn?['early'] == true && !busy)
                      MoveInCard(onLink: _link, onSkip: _skipMoveIn)
                    else if (old.value != null && !_without && !busy)
                      MoveFromOldCard(
                        old: old.value!,
                        onLink: _link,
                        onDemo: !widget.release && old.value!['demo_account'] != null ? () => _standIn(old.value!['demo_account'] as String) : null,
                        onOpen: _openOld,
                        onSkip: () => setState(() => _without = true),
                      )
                    // Development builds lead with the demo; the stores'
                    // offer it under linking, as their reviewers can't link;
                    // ours only link (SG_AUTODEMO still opens it, for smoke
                    // tests).
                    else if (shows['demo'] == 'first') ...[
                      FilledButton(
                        onPressed: busy ? null : _demo,
                        style: FilledButton.styleFrom(backgroundColor: Palette.blurple, padding: const EdgeInsets.symmetric(vertical: 16)),
                        child: const Text('Try the demo server'),
                      ),
                      const SizedBox(height: 12),
                      OutlinedButton(
                        onPressed: busy ? null : _link,
                        style: OutlinedButton.styleFrom(
                            foregroundColor: Palette.header,
                            side: BorderSide(color: Palette.divider),
                            padding: const EdgeInsets.symmetric(vertical: 16)),
                        child: const Text('Link your Signal account'),
                      ),
                    ] else ...[
                      FilledButton(
                        onPressed: busy ? null : _link,
                        style: FilledButton.styleFrom(backgroundColor: Palette.blurple, padding: const EdgeInsets.symmetric(vertical: 16)),
                        child: const Text('Link your Signal account'),
                      ),
                      if (shows['demo'] == 'second') ...[
                        const SizedBox(height: 12),
                        OutlinedButton(
                          onPressed: busy ? null : _demo,
                          style: OutlinedButton.styleFrom(
                              foregroundColor: Palette.header,
                              side: BorderSide(color: Palette.divider),
                              padding: const EdgeInsets.symmetric(vertical: 16)),
                          child: const Text('Try the demo server'),
                        ),
                        const SizedBox(height: 6),
                        Text(shows['demo_note'] as String,
                            textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, fontSize: 12)),
                      ],
                    ],
                    if (_nothing) ...[
                      const SizedBox(height: 16),
                      Text(
                        'There’s nothing to move from this sigcord: it has no account. Set the new one up by itself, then uninstall this one.',
                        textAlign: TextAlign.center,
                        style: TextStyle(color: Palette.text, height: 1.35),
                      ),
                    ],
                    const SizedBox(height: 20),
                    if (busy && opening == null)
                      waiting == null ? const Center(child: CircularProgressIndicator()) : SlowWait(waiting!, key: ValueKey(waiting)),
                    if (error != null) Text(error!, textAlign: TextAlign.center, style: TextStyle(color: Palette.danger)),
                    // Side by side: a small phone has no room for another line.
                    Wrap(alignment: WrapAlignment.center, children: [
                      TextButton(
                        onPressed: () => showAbout(context),
                        child: Text('About & licences', style: TextStyle(color: Palette.muted)),
                      ),
                      // Linking trouble is the first a tester may need to share.
                      TextButton(
                        onPressed: () => showDebugLog(context, backend: notLinked),
                        child: Text('Debug log', style: TextStyle(color: Palette.muted)),
                      ),
                    ]),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
