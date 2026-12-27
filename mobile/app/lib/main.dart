import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show kReleaseMode;
import 'package:flutter/services.dart' show appFlavor;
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
import 'friend_map.dart' show FriendMapHub;
import 'map_extras.dart' show MapExtrasHub;
import 'home.dart';
import 'link_screen.dart';
import 'move.dart';
import 'native.dart';
import 'scheduled_alarms.dart';
import 'screen_reader.dart' show ReaderOn;
import 'shake.dart';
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

/// This build's Android package: app.sigcord, or the old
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
  return 'app.sigcord';
}

class StartScreen extends StatefulWidget {
  const StartScreen({super.key, this.release = kReleaseMode, this.flavor = appFlavor, this.linkNow = false});

  /// Straight to a code: the person chose Link Again (link_again.dart).
  final bool linkNow;

  /// The build's mode and Android flavour (tests set them).
  final bool release;
  final String? flavor;

  @override
  State<StartScreen> createState() => _StartScreenState();
}

/// Whether the first screen offers the demo. Development builds lead with
/// it; release builds only link, except Google Play's, whose reviewers
/// can't link a Signal account (docs/release/google-play.md, App access).
bool demoOnStartScreen({required bool release, String? flavor}) => !release || flavor == 'play';

class _StartScreenState extends State<StartScreen> {
  bool busy = false;
  String? error;

  /// Shared to us before an account is open: it waits for one.
  void _shareWaits() {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
        content: Text('Link your Signal account (or open the demo) to share there. What you shared waits until then.')));
  }

  @override
  void dispose() {
    NativeFiles.shareReady.removeListener(_shareWaits);
    UpdateNative().onMoveIn(null);
    super.dispose();
  }

  @override
  void initState() {
    super.initState();
    NativeFiles.shareReady.addListener(_shareWaits);
    // The old app opening us again, already running, with its backup.
    UpdateNative().onMoveIn(() => unawaited(_takeMoveIn()));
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
    if (await _takeMoveIn()) return;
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
      unawaited(_demo());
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

  /// The old app, moved to app.sigcord: only where it went (move.dart).
  bool moved = false;

  /// The new app, opened by the old one with its backup: {path, name,
  /// size, key, me, demo} (Move.kt), until it's restored or set aside.
  Json? moveIn;

  PickedFile? get _moveFile {
    final m = moveIn;
    if (m == null) return null;
    return PickedFile(path: m['path'] as String, name: m['name'] as String, size: (m['size'] as num).toInt(), mime: 'application/octet-stream');
  }

  /// The old app's backup, if it handed one over: true if this screen now
  /// offers it (nothing linked here yet, so it can go in).
  Future<bool> _takeMoveIn() async {
    if (moved || busy) return false;
    final native = UpdateNative();
    final m = await native.takeMoveIn();
    if (m == null || !mounted) return false;
    if (FileSystemEntity.typeSync('${appDataDir()}/signal/presage.db') != FileSystemEntityType.notFound) {
      // Linked already, so it has data of its own: a backup can't go in.
      await native.moveInDone(restored: false);
      return false;
    }
    debugPrint('sigcord: moving in from the old app');
    unawaited(NativeBackground.idle());
    setState(() => moveIn = m);
    return true;
  }

  /// After the restore: the old app hears, and stops.
  Future<void> _movedIn() async {
    final heard = await UpdateNative().moveInDone(restored: true);
    debugPrint('sigcord: moved in; the old app ${heard ? 'has stopped' : 'didn’t answer'}');
    moveIn = null;
  }

  Future<void> _skipMoveIn() async {
    await UpdateNative().moveInDone(restored: false);
    if (mounted) setState(() => moveIn = null);
  }

  /// Moving in, on the demo (debug and profile builds; no account to link
  /// in a test): an install just "linked" as the old app's demo account,
  /// which restores its backup for real (guild-ffi's move_demo.rs).
  Future<void> _moveDemo() async {
    final m = moveIn;
    if (m == null) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final g = await Guild.start({'mode': 'demo', 'data_dir': await NativeFiles.tempDir(), 'linked_as': m['me'], ...await NativeFiles.picks()});
      if (!mounted) return;
      var restored = false;
      await Navigator.of(context).push<bool>(MaterialPageRoute(
          builder: (_) => RestoreScreen(
                guild: g,
                file: _moveFile,
                recoveryKey: m['key'] as String?,
                onRestored: () async {
                  restored = true;
                  await _movedIn();
                },
              )));
      if (!restored) await _skipMoveIn();
      await _open(GuildStore(g, demo: true));
    } catch (e) {
      setState(() {
        busy = false;
        error = '$e';
      });
    }
  }

  /// Open the linked account, if this phone has one; otherwise stay here.
  Future<void> _resume() async {
    final db = '${appDataDir()}/signal/presage.db';
    if (FileSystemEntity.typeSync(db) == FileSystemEntityType.notFound) {
      unawaited(NativeBackground.idle());
      unawaited(LaterAlarms.stop());
      return;
    }
    setState(() => busy = true);
    try {
      final g = await Guild.start({'mode': 'presage', 'db_path': db, 'device_name': 'sigcord', ...await NativeFiles.picks()});
      await _filesOpen(g);
      final status = await g.call('status') as Map<String, dynamic>;
      if (status['ready'] == true) {
        await _open(GuildStore(g));
        return;
      }
      // Never linked (or unlinked): nothing to open, nothing sent.
      await g.stop();
      unawaited(NativeBackground.idle());
      unawaited(LaterAlarms.stop());
    } catch (e) {
      error = '$e';
    }
    if (mounted) setState(() => busy = false);
  }

  Future<void> _open(GuildStore store) async {
    await store.init();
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
    // The old app: stop once sigcord has moved (move.dart).
    watchForMove(store);
    // Locked, the account is open (messages come, calls ring) and its home
    // isn't there yet: nothing of it is in what the phone could show.
    AppLock.instance.onceOpen(() {
      if (mounted) Navigator.of(context).pushReplacement(MaterialPageRoute(builder: (_) => HomeScreen(store: store)));
    });
  }

  Future<void> _demo() async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      // The demo keeps "your" data in the cache (fresh each start), so
      // backups can be tried too.
      final g = await Guild.start({'mode': 'demo', 'live': true, 'data_dir': await NativeFiles.tempDir(), ...await NativeFiles.picks()});
      final store = GuildStore(g, demo: true);
      await _open(store);
      // The demo's bots share a photo and a file, so attachments show too.
      unawaited(store.seedDemoAttachments());
    } catch (e) {
      setState(() {
        busy = false;
        error = '$e';
      });
    }
  }

  Future<void> _link() async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final dir = Directory('${appDataDir()}/signal');
      await dir.create(recursive: true);
      final g = await Guild.start({'mode': 'presage', 'db_path': '${dir.path}/presage.db', 'device_name': 'sigcord', ...await NativeFiles.picks()});
      await _filesOpen(g);
      final status = await g.call('status') as Map<String, dynamic>;
      if (status['ready'] == true) {
        await _open(GuildStore(g));
        return;
      }
      if (!mounted) return;
      final linked = await Navigator.of(context).push<bool>(MaterialPageRoute(builder: (_) => LinkScreen(call: g.call, changes: g.changes)));
      if (linked == true) {
        // A fresh install: offer to restore a backup before it starts (the
        // old app's, when it handed one over).
        final st = await g.call('status') as Map<String, dynamic>;
        var restored = false;
        if (st['restore'] == true && mounted) {
          final done = await Navigator.of(context).push<bool>(MaterialPageRoute(
              builder: (_) => RestoreScreen(
                    guild: g,
                    file: _moveFile,
                    recoveryKey: moveIn?['key'] as String?,
                    onRestored: moveIn == null
                        ? null
                        : () async {
                            restored = true;
                            await _movedIn();
                          },
                  )));
          if (done != true) await g.call('skip_restore');
        }
        if (moveIn != null && !restored) await _skipMoveIn();
        await _open(GuildStore(g));
      } else {
        await g.stop();
        setState(() => busy = false);
      }
    } catch (e) {
      setState(() {
        busy = false;
        error = '$e';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    if (moved) return const MovedScreen();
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
                    Text('sigcord',
                        textAlign: TextAlign.center, style: TextStyle(fontSize: 28, fontWeight: FontWeight.w800, color: Palette.header)),
                    const SizedBox(height: 10),
                    Text(
                      'Servers, channels, roles and custom emoji, on top of ordinary Signal groups. '
                      'Everything stays end-to-end encrypted by Signal.',
                      textAlign: TextAlign.center,
                      style: TextStyle(color: Palette.muted, height: 1.4),
                    ),
                    const SizedBox(height: 36),
                    if (opening != null)
                      OpeningCard(opening: opening!, onDo: (what) => _openingGuild?.call('at_rest_do', {'do': what}).ignore())
                    else if (moveIn != null)
                      MoveInCard(
                        busy: busy,
                        onLink: _link,
                        onDemo: !kReleaseMode && moveIn?['demo'] == true ? _moveDemo : null,
                        onSkip: _skipMoveIn,
                      )
                    // The demo server is for development: release builds
                    // (what people install) only link (SG_AUTODEMO still
                    // opens it, for smoke tests), and Play's offer it
                    // second, under linking.
                    else if (!widget.release) ...[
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
                      if (demoOnStartScreen(release: widget.release, flavor: widget.flavor)) ...[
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
                        Text('No Signal account needed: made-up servers and friends, and nothing leaves this phone.',
                            textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, fontSize: 12)),
                      ],
                    ],
                    const SizedBox(height: 20),
                    if (busy && opening == null) const Center(child: CircularProgressIndicator()),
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
