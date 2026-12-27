// Android updates through the update group (lib/updates.dart): core's
// watcher offers and downloads (guild_core::updates, whose tests cover
// joining, reading posts, choosing, the stall limit and refused offers);
// here, offer → check → install against a fake of it and a fake
// Updater.kt.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/move.dart';
import 'package:signal_guilds/updates.dart';

const pub = '0f9a3b5c-1d2e-4f60-8a7b-9c0d1e2f3a4b';
const link = 'https://signal.group/#CjQKIAbc';
final cfg = UpdateConfig(jsonEncode({'invite_link': link, 'publishers': [pub]}));

/// Core's offer (its OfferView) of an APK.
Map<String, dynamic> update(String name, int code, {int at = 1}) => {
      'key': '$pub:$at:$code',
      'platform': 'android',
      'name': name,
      'build': '$code',
      'build_text': '$code',
      'code': code,
      'file': {'id': 'a$code', 'content_type': 'application/vnd.android.package-archive', 'file_name': 'app-arm64-v8a-release.apk', 'size': 5},
      'author': pub,
      'sent_at': at,
    };

/// Core's watcher, as far as the updater uses it (guild-ffi's updates.rs).
class FakeBridge {
  final log = <String>[];
  final changes = StreamController<Map<String, dynamic>>.broadcast(sync: true);

  /// Other chats' messages (our uploads' chats), by group.
  final chats = <String, List<Map<String, dynamic>>>{};

  /// update_watch's parameters, once asked; whether update.json is on.
  Map<String, dynamic>? watched;
  bool enabled = true;

  /// What core says now.
  Map<String, dynamic> view = {'phase': 'idle', 'group': 'G', 'offer': null, 'path': null, 'error': null};

  /// Each offer's APK, by key; a download that fails; one held until completed.
  final files = <String, List<int>>{};
  Object? fetchError;
  Completer<void>? hold;

  /// update_refuse's, and update_auto's last.
  final refused = <String>[];
  bool? fetching;

  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    log.add(method);
    switch (method) {
      case 'update_watch':
        watched = params;
        fetching = params['fetch'] as bool?;
        return {'enabled': enabled, ...view};
      case 'update_fetch':
        await hold?.future;
        if (fetchError != null) throw fetchError!;
        final o = view['offer'] as Map<String, dynamic>?;
        if (o == null || o['key'] != params['key']) throw 'that update isn’t offered any more';
        final path = '${watched!['dir']}/signal-guilds-${o['code']}-${o['sent_at']}.apk';
        File(path).writeAsBytesSync(files[o['key']] ?? [1]);
        return path;
      case 'update_refuse':
        refused.add('${params['key']} ${params['why']}');
        return null;
      case 'update_auto':
        fetching = params['on'] as bool?;
        return null;
      case 'update_off':
        return null;
      case 'messages':
        return chats[params['group']] ?? [];
    }
    fail('unexpected call $method');
  }

  Future<dynamic> apart(String method, [Map<String, dynamic> params = const {}]) {
    log.add('apart');
    return call(method, params);
  }

  /// What core offers ([phase]: its download's): its first answer before
  /// it watches, a change after. [bytes]: the APK.
  void offer(Map<String, dynamic>? o, {List<int>? bytes, String phase = 'idle'}) {
    if (o != null && bytes != null) files[o['key'] as String] = bytes;
    view = {...view, 'phase': phase, 'offer': o};
    if (watched != null) changes.add({'type': 'update', ...view});
  }
}

/// Updater.kt: says what it's asked, answers what the test says.
class FakeNative extends UpdateNative {
  FakeNative(this.dirPath);
  final String dirPath;
  final asked = <String>[];
  int code = 2001;
  int? launch;
  String problem = '';
  bool allowed = false;

  /// Settings → Install updates automatically, and whether this Android
  /// can (off here unless a test turns it on: the rest test the Install
  /// flow); what an install by itself answers.
  bool autoOn = false;
  bool autoCan = true;
  String autoAnswer = '';
  void Function(Map<String, dynamic>)? result;

  @override
  Future<({String name, int code})?> installed() async => (name: '1.2.2', code: code);
  @override
  Future<String?> dir() async => dirPath;
  @override
  Future<void> notify(UpdateOffer o) async => asked.add('notify ${o.name} ${o.code}');
  @override
  Future<int?> takeLaunch() async {
    final l = launch;
    launch = null;
    return l;
  }

  @override
  Future<String> check(String path, int code) async {
    asked.add('check ${path.split('/').last} $code');
    return problem;
  }

  @override
  Future<bool> canInstall() async => allowed;
  @override
  Future<void> allowInstalls() async => asked.add('settings');
  @override
  Future<String> install(String path, int code, {bool auto = false}) async {
    asked.add('install ${path.split('/').last} $code${auto ? ' by itself' : ''}');
    return auto ? autoAnswer : '';
  }

  @override
  Future<({bool on, bool can})> autoInstall() async => (on: autoOn, can: autoCan);
  @override
  Future<void> setAutoInstall(bool on) async {
    asked.add('auto $on');
    autoOn = on;
  }

  @override
  Future<void> resumed() async {}
  @override
  void onResult(void Function(Map<String, dynamic> r) f) => result = f;

  @override
  Future<bool> appInfo() async {
    asked.add('app info');
    return true;
  }

  // The move (Move.kt).
  Map<String, dynamic> moveState_ = {'old': true, 'moved': false, 'installed': false, 'pinned': false};
  String moveProblem = '';
  String openProblem = '';
  VoidCallback? movedCb;
  @override
  Future<Map<String, dynamic>> moveState() async => moveState_;
  @override
  Future<String> moveInstall(String path, int code) async {
    asked.add('move install ${path.split('/').last} $code');
    return moveProblem;
  }

  @override
  Future<String> moveOpen({required String backup, required String key, required String me, required bool demo}) async {
    asked.add('move open $backup $key $me $demo');
    return openProblem;
  }

  @override
  Future<void> moveStop() async => asked.add('move stop');
  @override
  Future<bool> openNew() async {
    asked.add('open new');
    return true;
  }

  @override
  void onMoved(VoidCallback f) => movedCb = f;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('the watcher', () {
    late Directory dir;
    late FakeBridge bridge;
    late FakeNative native;
    late UpdateWatcher w;

    UpdateWatcher watcher([UpdateConfig? config]) => UpdateWatcher(
          call: bridge.call,
          callApart: bridge.apart,
          changes: bridge.changes.stream,
          native: native,
          config: () async => config ?? cfg,
        );

    setUp(() {
      dir = Directory.systemTemp.createTempSync('sg-updates-test');
      bridge = FakeBridge();
      native = FakeNative(dir.path);
      w = watcher();
    });

    tearDown(() {
      w.dispose();
      dir.deleteSync(recursive: true);
    });

    /// Until [ok], letting timers and isolates run.
    Future<void> until(bool Function() ok) async {
      for (var i = 0; i < 200 && !ok(); i++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
      expect(ok(), isTrue);
    }

    test('empty config: nothing watched, asked or shown; core told updates are off', () async {
      w = watcher(UpdateConfig.off);
      await w.start();
      expect(bridge.log, ['update_off'], reason: 'an update group a build before hid is a group again');
      expect(native.asked, isEmpty);
      expect((w.group, w.offer, w.watching), (null, null, false));
    });

    test('a config core reads as off: nothing watched or shown', () async {
      bridge.enabled = false;
      bridge.offer(update('1.2.3', 2045));
      await w.start();
      expect(bridge.log, ['update_watch']);
      expect((w.offer, w.watching), (null, false));
    });

    test('no updater here (iOS): not even the link is used', () async {
      native = _NoNative(dir.path);
      w = watcher();
      await w.start();
      expect(bridge.log, isEmpty);
    });

    test('core watches the group and offers what it finds', () async {
      bridge.offer(update('1.2.3', 2045, at: 7));
      await w.start();
      expect(bridge.log, ['update_watch']);
      expect(bridge.watched, {'config': cfg.text, 'platform': 'android', 'installed': 2001, 'dir': dir.path, 'fetch': false},
          reason: 'not installing by itself: nothing downloaded until Install');
      expect((w.group, w.offer?.code, w.watching), ('G', 2045, true));
      expect(native.asked, ['notify 1.2.3 2045']);

      // The same offer, its download moving: nothing new.
      bridge.offer(update('1.2.3', 2045, at: 7), phase: 'downloading');
      expect(native.asked, ['notify 1.2.3 2045']);
      // A newer post: the offer now.
      bridge.offer(update('1.3.0', 2050, at: 9));
      await until(() => w.offer?.code == 2050);
      expect(native.asked.last, 'notify 1.3.0 2050');
      // Its post deleted: nothing.
      bridge.offer(null);
      expect(w.offer, isNull);
      expect(bridge.log, ['update_watch'], reason: 'core says; nothing asked');
    });

    test('the demo\'s update group stands in for assets/update.json', () async {
      w = watcher(UpdateConfig.off);
      bridge.offer(update('1.2.3', 2045));
      await w.start(demo: cfg);
      expect(w.config, same(cfg));
      expect(bridge.watched!['config'], cfg.text);
      expect((w.group, w.offer?.code), ('G', 2045));
    });

    test('install: download, check, "Install unknown apps" first, then Android asks', () async {
      bridge.offer(update('1.2.3', 2045, at: 7), bytes: [80, 75, 3, 4, 9]);
      await w.start();
      await w.install();
      final file = File('${dir.path}/signal-guilds-2045-7.apk');
      expect(file.readAsBytesSync(), [80, 75, 3, 4, 9]);
      expect(bridge.log, ['update_watch', 'apart', 'update_fetch'], reason: 'core downloads it, on an isolate of its own');
      expect(native.asked.skip(1), ['check signal-guilds-2045-7.apk 2045', 'settings']);
      expect(w.phase, 'permission');

      // Back without allowing it: say what's needed.
      w.didChangeAppLifecycleState(AppLifecycleState.resumed);
      await until(() => w.phase == 'failed');
      expect(w.error, contains('Install unknown apps” for sigcord'), reason: 'the name Android lists it under');

      // Allowed: the same file (core has it: not downloaded again) goes to Android.
      native.allowed = true;
      bridge.log.clear();
      await w.install();
      expect(bridge.log, ['apart', 'update_fetch']);
      expect(native.asked.last, 'install signal-guilds-2045-7.apk 2045',
          reason: 'the code goes too: Updater.kt notes it, and the new version says it updated only if it is that one');
      expect(w.phase, 'confirming');

      // Cancel on Android's question; then a failure, with Android's words.
      native.result!({'status': 'aborted'});
      expect(w.phase, 'idle');
      native.result!({'status': 'failed', 'message': 'INSTALL_FAILED_UPDATE_INCOMPATIBLE'});
      expect((w.phase, w.error), ('failed', 'Android didn’t install it: INSTALL_FAILED_UPDATE_INCOMPATIBLE.'));
      // Success reaches the new version, whose notification says so; its
      // Dart, if already running, has nothing left to show.
      native.result!({'status': 'success'});
      expect((w.phase, w.error), ('idle', null));
    });

    test('a file that fails the checks is never handed to Android, and core skips it', () async {
      bridge.offer(update('1.2.3', 2045));
      native.allowed = true;
      native.problem = 'The file is signed with a different key from this app, so Android won’t install it over this one.';
      await w.start();
      await w.install();
      expect((w.phase, w.error), ('failed', native.problem));
      expect(native.asked.where((a) => a.startsWith('install')), isEmpty);
      expect(bridge.refused, ['$pub:1:2045 ${native.problem}']);
      // Try again: fetched (core offers a refused one again when asked) and checked again.
      native.problem = '';
      await w.install();
      expect((w.phase, native.asked.last), ('confirming', 'install signal-guilds-2045-1.apk 2045'));
    });

    test('a refusal stays on the banner until it is closed; then core’s next best, unless something newer came', () async {
      bridge.offer(update('1.2.4', 2046, at: 2));
      native.allowed = true;
      native.problem = 'The file isn’t newer than the sigcord installed here.';
      await w.start();
      await w.install();
      expect(w.phase, 'failed');
      // Core moves on to an older post: the refusal still shows.
      bridge.offer(update('1.2.3', 2045, at: 1));
      expect((w.offer?.code, w.phase, w.error), (2046, 'failed', native.problem));
      // Closed: that one is the offer.
      w.dismiss();
      await until(() => w.offer?.code == 2045);
      expect((w.phase, w.dismissed), ('idle', false));
      expect(native.asked.last, 'notify 1.2.3 2045');
      // Refused too; then a newer post replaces the refusal at once.
      native.problem = 'is another app';
      await w.install();
      expect(w.phase, 'failed');
      bridge.offer(update('1.3.0', 2050, at: 3));
      await until(() => w.offer?.code == 2050);
      expect((w.phase, w.error), ('idle', null));
    });

    test('the new app, offered to the old one: the move, not an update', () async {
      bridge.offer(update('1.2.3', 2045, at: 3));
      native.allowed = true;
      native.problem = UpdateNative.move;
      await w.start();
      w.dismiss();
      await w.install();
      expect((w.phase, w.error, w.dismissed, w.newApp), ('move', null, false, null), reason: 'shown again: it came from Install');
      expect(w.moveApk, endsWith('/signal-guilds-2045-3.apk'));
      expect(native.asked.where((a) => a.startsWith('install') || a.startsWith('move') || a == 'settings'), isEmpty,
          reason: 'nothing is installed until the person asks, on the move screen');
      // Install again from the notification: the same answer.
      native.launch = 2045;
      w.didChangeAppLifecycleState(AppLifecycleState.resumed);
      await until(() => native.asked.where((a) => a.startsWith('check')).length == 2);
      await until(() => w.phase == 'move');
    });

    test('the move\'s install: Install unknown apps first, then Android installs the new app beside this one', () async {
      bridge.offer(update('1.2.3', 2045, at: 3));
      native.problem = UpdateNative.move;
      await w.start();
      await w.install();
      expect(w.phase, 'move');
      await w.installNewApp();
      expect((w.newApp, native.asked.last), ('permission', 'settings'));
      // Back, allowed.
      native.allowed = true;
      w.didChangeAppLifecycleState(AppLifecycleState.resumed);
      await until(() => w.newApp == 'confirming');
      expect(native.asked.last, 'move install signal-guilds-2045-3.apk 2045');
      expect(native.asked.where((a) => a.startsWith('install')), isEmpty, reason: 'never as an update of this app');
      // Cancel on Android's question, then again.
      native.result!({'status': 'aborted'});
      expect((w.phase, w.newApp), ('move', null));
      await w.installNewApp();
      native.result!({'status': 'success'});
      expect((w.phase, w.newApp, w.moveError), ('move', 'installed', null));
      await w.installNewApp();
      expect(native.asked.where((a) => a.startsWith('move install')).length, 2, reason: 'installed: not again');
    });

    test('the move\'s install refused (checked again natively) or failed says why', () async {
      bridge.offer(update('1.2.3', 2045, at: 3));
      native.allowed = true;
      native.problem = UpdateNative.move;
      await w.start();
      await w.install();
      native.moveProblem = 'The file says it’s the new sigcord (app.sigcord), but isn’t signed with sigcord’s key.';
      await w.installNewApp();
      expect((w.newApp, w.moveError), ('failed', native.moveProblem));
      native.moveProblem = '';
      await w.installNewApp();
      native.result!({'status': 'failed', 'message': 'INSTALL_FAILED_INSUFFICIENT_STORAGE'});
      expect((w.phase, w.newApp, w.moveError), ('move', 'failed', 'Android didn’t install it: INSTALL_FAILED_INSUFFICIENT_STORAGE.'));
    });

    test('the new app has restored: this copy has moved', () async {
      await w.start();
      expect(w.moved, false);
      native.movedCb!();
      expect(w.moved, true);
    });

    test('tapping the notification installs that version', () async {
      bridge.offer(update('1.2.3', 2045));
      native.allowed = true;
      native.launch = 2045;
      await w.start();
      await until(() => w.phase == 'confirming');
    });

  });

  group('installing by itself', () {
    late Directory dir;
    late FakeBridge bridge;
    late FakeNative native;
    late UpdateWatcher w;
    late ValueNotifier<bool> calling;
    late List<String> logged;

    setUp(() {
      dir = Directory.systemTemp.createTempSync('sg-updates-auto');
      bridge = FakeBridge()..offer(update('1.2.3', 2045, at: 7), bytes: [80, 75, 3, 4, 9]);
      native = FakeNative(dir.path)
        ..autoOn = true
        ..allowed = true;
      calling = ValueNotifier(false);
      logged = [];
      w = UpdateWatcher(
        call: bridge.call,
        callApart: bridge.apart,
        changes: bridge.changes.stream,
        native: native,
        config: () async => cfg,
        inCall: () => calling.value,
        calls: calling,
        log: logged.add,
      );
      // The app on screen, as when an account opens.
      w.didChangeAppLifecycleState(AppLifecycleState.resumed);
      UpdateWatcher.settle = const Duration(milliseconds: 30);
    });

    tearDown(() {
      w.dispose();
      dir.deleteSync(recursive: true);
      UpdateWatcher.settle = const Duration(seconds: 5);
      UpdateWatcher.lookAgain = const Duration(minutes: 1);
      UpdateWatcher.holdNotice = const Duration(hours: 1);
    });

    Future<void> until(bool Function() ok) async {
      for (var i = 0; i < 300 && !ok(); i++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
      expect(ok(), isTrue);
    }

    Future<void> idle([int ms = 120]) => Future<void>.delayed(Duration(milliseconds: ms));
    Iterable<String> quietly() => native.asked.where((a) => a.endsWith('by itself'));

    test('downloaded and checked at once; installed once the app has left the screen, with nothing to tap', () async {
      await w.start();
      expect(bridge.watched!['fetch'], isTrue, reason: 'core downloads each offer as it comes');
      await until(() => w.phase == 'ready');
      expect(File('${dir.path}/signal-guilds-2045-7.apk').readAsBytesSync(), [80, 75, 3, 4, 9]);
      expect(native.asked, ['check signal-guilds-2045-7.apk 2045'],
          reason: 'checked now; nothing installed while the app is on screen, and no notification while it can go by itself');
      // The shade pulled over it: still on screen.
      w.didChangeAppLifecycleState(AppLifecycleState.inactive);
      await idle();
      // Away for a glance, and back.
      w.didChangeAppLifecycleState(AppLifecycleState.hidden);
      w.didChangeAppLifecycleState(AppLifecycleState.resumed);
      await idle();
      expect(w.phase, 'ready');
      expect(quietly(), isEmpty);
      // Gone: installed by itself (Updater.kt checks it all again first).
      w.didChangeAppLifecycleState(AppLifecycleState.hidden);
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await until(() => w.phase == 'installing');
      expect(quietly(), ['install signal-guilds-2045-7.apk 2045 by itself']);
      expect(native.asked.where((a) => a.startsWith('notify')), isEmpty);
      // Android installs it and ends the app; the new version says so.
      native.result!({'status': 'success'});
      expect(w.phase, 'idle');
    });

    test('started without a window (Stay connected): installed as soon as it is checked', () async {
      w.didChangeAppLifecycleState(AppLifecycleState.detached);
      await w.start();
      await until(() => w.phase == 'installing');
      expect(quietly().length, 1);
    });

    test('not during a call: once it ends', () async {
      calling.value = true;
      await w.start();
      await until(() => w.phase == 'ready');
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await idle();
      expect(w.phase, 'ready');
      expect(quietly(), isEmpty);
      calling.value = false;
      await until(() => w.phase == 'installing');
    });

    // A phone's call state once stayed "ringing" for five hours (a lost
    // end, fixed in core since), and the update waited all that time with
    // nothing to see but the banner inside the app.
    test('held by a call: why goes in the debug log once, not at every look; no notification within the hour', () async {
      UpdateWatcher.lookAgain = const Duration(milliseconds: 20);
      calling.value = true;
      await w.start();
      await until(() => w.phase == 'ready');
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await idle(200);
      expect(w.phase, 'ready');
      expect(native.asked.where((a) => a.startsWith('notify') || a.startsWith('install')), isEmpty);
      expect(logged, [
        'offered 1.2.3 (2045), to install by itself',
        '1.2.3 (2045) checked: it installs by itself when nothing needs the app',
        '1.2.3 (2045) waits to install by itself: the app is on screen',
        '1.2.3 (2045) waits to install by itself: a call is ringing or under way',
      ]);
      calling.value = false;
      await until(() => w.phase == 'installing');
      expect(logged.last, 'installing 1.2.3 (2045) by itself');
    });

    test('held past holdNotice with the app away: the person is told, once; it still goes by itself when it can', () async {
      UpdateWatcher.lookAgain = const Duration(milliseconds: 20);
      UpdateWatcher.holdNotice = Duration.zero;
      calling.value = true;
      await w.start();
      await until(() => w.phase == 'ready');
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await until(() => native.asked.contains('notify 1.2.3 2045'));
      // More looks: still one notification, and still waiting to go by itself.
      await idle(150);
      expect(native.asked.where((a) => a.startsWith('notify')).length, 1);
      expect((w.phase, quietly().isEmpty), ('ready', true));
      expect(logged.where((l) => l.endsWith('(a call is ringing or under way): notifying')).length, 1);
      // Its tap would install now, Android asking (as "tapping the
      // notification installs that version"); here the call ends first.
      calling.value = false;
      await until(() => w.phase == 'installing');
      expect(quietly(), ['install signal-guilds-2045-7.apk 2045 by itself']);
    });

    test('held while the app is on screen: no notification, however long (the banner says it)', () async {
      UpdateWatcher.lookAgain = const Duration(milliseconds: 20);
      UpdateWatcher.holdNotice = Duration.zero;
      await w.start();
      await until(() => w.phase == 'ready');
      await idle(150);
      expect(native.asked.where((a) => a.startsWith('notify') || a.startsWith('install')), isEmpty);
      expect(logged.last, '1.2.3 (2045) waits to install by itself: the app is on screen');
    });

    test('not while one of our messages uploads: once it has gone', () async {
      await w.start();
      await until(() => w.phase == 'ready');
      bridge.changes.add({
        'type': 'upload',
        'group': 'F',
        'sent_at': 5,
        'sending': {'stage': 'uploading'}
      });
      // Another, which failed: that one holds nothing up.
      bridge.changes.add({
        'type': 'upload',
        'group': 'H',
        'sent_at': 6,
        'sending': {'stage': 'failed'}
      });
      bridge.chats['F'] = [
        {
          'group': 'F',
          'sent_at': 5,
          'sending': {'stage': 'uploading'}
        }
      ];
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await idle();
      expect(w.phase, 'ready');
      expect(quietly(), isEmpty);
      // Sent: only its message changes.
      bridge.chats['F'] = [
        {'group': 'F', 'sent_at': 5}
      ];
      bridge.changes.add({'type': 'messages', 'group': 'F'});
      await until(() => w.phase == 'installing');
    });

    test('Android wants the person after all: the offer waits for Install, as before', () async {
      await w.start();
      await until(() => w.phase == 'ready');
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await until(() => w.phase == 'installing');
      // Updater.kt dropped the session rather than show Android's question.
      native.result!({'status': UpdateNative.ask});
      expect(w.phase, 'idle');
      expect(native.asked.last, 'notify 1.2.3 2045', reason: 'today’s notification, whose tap installs');
      // Not by itself again this run.
      w.didChangeAppLifecycleState(AppLifecycleState.resumed);
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await idle();
      expect(quietly().length, 1);
      // Install: as before, and Android asks.
      await w.install();
      expect((native.asked.last, w.phase), ('install signal-guilds-2045-7.apk 2045', 'confirming'));
    });

    test('in front after all (a picker it opened), then later; or only the person can say yes', () async {
      UpdateWatcher.lookAgain = const Duration(milliseconds: 50);
      native.autoAnswer = UpdateNative.later;
      await w.start();
      await until(() => w.phase == 'ready');
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await until(() => quietly().isNotEmpty);
      await until(() => w.phase == 'ready');
      // Looked at again by itself. It looks every 50 ms, so under load it
      // may have tried (and been told later) more than once before this:
      // count from the switch, not from the start.
      native.autoAnswer = UpdateNative.ask;
      final tries = quietly().length;
      await until(() => w.phase == 'idle');
      expect(native.asked.last, 'notify 1.2.3 2045');
      expect(quietly().length, tries + 1);
      expect(quietly().length, greaterThanOrEqualTo(2));
    });

    test('"Install unknown apps" not yet on: as before, the person installs the first one', () async {
      native.allowed = false;
      await w.start();
      await until(() => native.asked.contains('notify 1.2.3 2045'));
      expect(w.phase, 'idle');
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await idle();
      expect(quietly(), isEmpty);
      await w.install();
      expect((native.asked.last, w.phase), ('settings', 'permission'));
    });

    test('a file that fails the checks is never installed, by itself or otherwise', () async {
      native.problem = 'The file is signed with a different key from this app, so Android won’t install it over this one.';
      await w.start();
      await until(() => w.phase == 'failed');
      expect(w.error, native.problem);
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await idle();
      expect(native.asked.where((a) => a.startsWith('install') || a.startsWith('notify')), isEmpty);
    });

    test('the new app offered to the old one: the move shows at once, nothing installs', () async {
      native.problem = UpdateNative.move;
      await w.start();
      await until(() => w.phase == 'move');
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await idle();
      expect(native.asked.where((a) => a.startsWith('install') || a.startsWith('move install')), isEmpty);
    });

    test('a download that failed is checked once core has it again', () async {
      bridge.fetchError = 'offline';
      await w.start();
      await until(() => w.phase == 'failed');
      expect(w.error, 'Couldn’t download 1.2.3: offline');
      bridge.fetchError = null;
      // Core tries again (at its next look, or on a reconnect) and has it.
      bridge.offer(update('1.2.3', 2045, at: 7), phase: 'downloaded');
      await until(() => w.phase == 'ready');
      expect(bridge.refused, isEmpty);
    });

    test('off: as before (notified, nothing fetched until Install); on again: fetched and checked', () async {
      native.autoOn = false;
      await w.start();
      expect((w.auto, w.phase, bridge.fetching), (false, 'idle', false));
      expect(native.asked, ['notify 1.2.3 2045']);
      expect(bridge.log, isNot(contains('update_fetch')));
      await w.setAuto(true);
      expect(bridge.fetching, isTrue, reason: 'core downloads offers as they come again');
      await until(() => w.phase == 'ready');
      expect(native.asked, ['notify 1.2.3 2045', 'auto true', 'check signal-guilds-2045-7.apk 2045']);
      // Off while it waits: back to Install.
      await w.setAuto(false);
      expect((w.phase, native.asked.last, bridge.fetching), ('idle', 'auto false', false));
      w.didChangeAppLifecycleState(AppLifecycleState.paused);
      await idle();
      expect(quietly(), isEmpty);
    });

    test('Android before 12 can’t: as before', () async {
      native.autoCan = false;
      await w.start();
      expect((w.auto, w.autoPossible, w.phase, bridge.fetching), (true, false, 'idle', false));
      expect(native.asked, ['notify 1.2.3 2045']);
    });
  });

  testWidgets('the banner while an update waits to install itself, and the setting', (tester) async {
    final dir = Directory.systemTemp.createTempSync('sg-updates-auto-banner');
    addTearDown(() => dir.deleteSync(recursive: true));
    final bridge = FakeBridge()..offer(update('1.2.3', 2045, at: 7));
    final native = FakeNative(dir.path)
      ..autoOn = true
      ..allowed = true;
    final w = UpdateWatcher(call: bridge.call, callApart: bridge.apart, changes: bridge.changes.stream, native: native, config: () async => cfg);
    addTearDown(w.dispose);
    w.didChangeAppLifecycleState(AppLifecycleState.resumed);
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(body: Column(children: [UpdateBanner(updates: w), AutoUpdateTile(updates: w)])),
    ));
    expect(find.byType(SwitchListTile), findsNothing, reason: 'no setting until it watches the update group');
    await tester.runAsync(() async {
      await w.start();
      for (var i = 0; i < 100 && w.phase != 'ready'; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
    });
    await tester.pump();
    expect(find.text('sigcord 1.2.3 installs by itself when you’re not using the app.'), findsOneWidget);
    expect(find.text('Install updates automatically'), findsOneWidget);
    expect(tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value, isTrue);

    // Install now: as before, and Android asks.
    await tester.runAsync(() => tester.tap(find.text('Install now')));
    await tester.runAsync(() async {
      for (var i = 0; i < 100 && w.phase != 'confirming'; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
    });
    await tester.pump();
    expect(native.asked.last, 'install signal-guilds-2045-7.apk 2045');
    expect(find.text('Confirm on Android’s screen to update to 1.2.3.'), findsOneWidget);

    // The setting, off.
    await tester.runAsync(() => tester.tap(find.byType(Switch)));
    await tester.pump();
    expect(native.asked.last, 'auto false');
    expect(tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value, isFalse);
  });

  testWidgets('the setting can’t be turned on before Android 12', (tester) async {
    final dir = Directory.systemTemp.createTempSync('sg-updates-auto-tile');
    addTearDown(() => dir.deleteSync(recursive: true));
    final bridge = FakeBridge();
    final native = FakeNative(dir.path)
      ..autoOn = true
      ..autoCan = false;
    final w = UpdateWatcher(call: bridge.call, callApart: bridge.apart, changes: bridge.changes.stream, native: native, config: () async => cfg);
    addTearDown(w.dispose);
    await tester.runAsync(() => w.start());
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: AutoUpdateTile(updates: w))));
    final tile = tester.widget<SwitchListTile>(find.byType(SwitchListTile));
    expect((tile.value, tile.onChanged), (false, null));
    expect(find.text('Needs Android 12 or later. Here you tap Install, and Android asks.'), findsOneWidget);
  });

  testWidgets('the banner: Install, progress, failure, Not now', (tester) async {
    final dir = Directory.systemTemp.createTempSync('sg-updates-banner');
    addTearDown(() => dir.deleteSync(recursive: true));
    final bridge = FakeBridge()
      ..offer(update('1.2.3', 2045))
      ..hold = Completer<void>();
    final native = FakeNative(dir.path)..problem = 'The file isn’t newer than the signal-guilds installed here.';
    final w = UpdateWatcher(call: bridge.call, callApart: bridge.apart, changes: bridge.changes.stream, native: native, config: () async => cfg);
    addTearDown(w.dispose);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: Column(children: [UpdateBanner(updates: w), const Text('chat')]))));
    expect(find.byIcon(Icons.system_update_rounded), findsNothing, reason: 'nothing until there is an offer');
    await tester.runAsync(() => w.start());
    await tester.pump();
    expect(find.text('Update available: 1.2.3'), findsOneWidget);
    expect(tester.widget<TextButton>(find.widgetWithText(TextButton, 'Install')).onPressed, w.install);

    // Downloading (the file and isolates need real time).
    late Future<void> installing;
    await tester.runAsync(() async {
      installing = w.install();
      await Future<void>.delayed(const Duration(milliseconds: 20));
    });
    await tester.pump();
    expect(find.text('Downloading 1.2.3…'), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    expect(find.text('Install'), findsNothing);
    expect(find.byTooltip('Not now'), findsNothing);

    // Checked and refused: why, and Try again.
    await tester.runAsync(() async {
      bridge.hold!.complete();
      await installing;
    });
    await tester.pump();
    expect(find.text(native.problem), findsOneWidget);
    expect(find.text('Try again'), findsOneWidget);

    await tester.tap(find.byTooltip('Not now'));
    await tester.pump();
    expect(find.byIcon(Icons.system_update_rounded), findsNothing);
    expect(find.text('chat'), findsOneWidget);
  });

  testWidgets('the move: the banner says so, and its screen backs up, installs the new app, opens it with the backup',
      (tester) async {
    // Tall enough for the whole move screen (its list builds what's on screen).
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final dir = Directory.systemTemp.createTempSync('sg-updates-move');
    addTearDown(() => dir.deleteSync(recursive: true));
    final bridge = FakeBridge()..offer(update('1.2.3', 2045, at: 4));
    final native = FakeNative(dir.path)
      ..allowed = true
      ..problem = UpdateNative.move;
    final w = UpdateWatcher(call: bridge.call, callApart: bridge.apart, changes: bridge.changes.stream, native: native, config: () async => cfg);
    addTearDown(w.dispose);
    var backups = 0;
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: Column(children: [
          UpdateBanner(
            updates: w,
            backup: (_) async {
              backups++;
              return (path: '/data/data/old/files/backups/b.sgbackup', key: 'KEY-$backups');
            },
            me: 'ACI',
            demo: true,
          ),
          const Text('chat'),
        ]),
      ),
    ));
    await tester.runAsync(() async {
      await w.start();
      await w.install();
    });
    await tester.pump();
    expect(find.text('sigcord 1.2.3 is a new app. Move to it, with your servers and history.'), findsOneWidget);
    expect(find.text('Install'), findsNothing);

    await tester.tap(find.text('Show me'));
    await tester.pumpAndSettle();
    expect(find.text('sigcord has moved'), findsOneWidget);
    for (final step in ['Back up', 'Install the new app', 'Open it', 'Link and restore there']) {
      await tester.scrollUntilVisible(find.text(step), 100);
      expect(find.text(step), findsOneWidget);
    }
    Finder button(String label) => find.ancestor(of: find.text(label), matching: find.byWidgetPredicate((w) => w is ButtonStyleButton));
    bool enabled(String label) => tester.widget<ButtonStyleButton>(button(label)).enabled;

    // Nothing to open yet: no backup, no new app.
    await tester.scrollUntilVisible(find.text('Open the new sigcord'), 100);
    expect(enabled('Open the new sigcord'), false);

    await tester.ensureVisible(find.text('Create backup'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Create backup'));
    await tester.pumpAndSettle();
    expect((backups, find.text('Backed up').evaluate().length), (1, 1));

    await tester.ensureVisible(find.text('Install'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Install'));
    await tester.pumpAndSettle();
    expect(native.asked.last, 'move install signal-guilds-2045-4.apk 2045');
    expect(find.text('Confirm on Android’s screen.'), findsOneWidget);
    native.result!({'status': 'success'});
    await tester.pumpAndSettle();
    expect(find.text('Installed'), findsOneWidget);
    expect(find.text('Install'), findsNothing);

    await tester.ensureVisible(find.text('Open the new sigcord'));
    await tester.pumpAndSettle();
    expect(enabled('Open the new sigcord'), true);
    await tester.tap(find.text('Open the new sigcord'));
    await tester.pumpAndSettle();
    expect(native.asked.last, 'move open /data/data/old/files/backups/b.sgbackup KEY-1 ACI true');
    expect(find.text('Opened: carry on there.'), findsOneWidget);
    expect(native.asked.where((a) => a.startsWith('install')), isEmpty);
  });

  testWidgets('the move: opening the new app can fail, and says why', (tester) async {
    // Tall enough for the whole move screen (its list builds what's on screen).
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final dir = Directory.systemTemp.createTempSync('sg-updates-move');
    addTearDown(() => dir.deleteSync(recursive: true));
    final native = FakeNative(dir.path)
      ..openProblem = 'The new sigcord isn’t installed yet, or isn’t signed with sigcord’s key.'
      ..moveState_ = {'old': true, 'moved': false, 'installed': true, 'pinned': true};
    final w = UpdateWatcher(call: FakeBridge().call, callApart: FakeBridge().apart, changes: const Stream.empty(), native: native, config: () async => cfg);
    addTearDown(w.dispose);
    await tester.pumpWidget(MaterialApp(
      home: MoveScreen(updates: w, backup: (_) async => (path: '/p', key: 'k'), me: 'ACI'),
    ));
    await tester.pumpAndSettle();
    expect(find.text('Installed'), findsOneWidget, reason: 'installed already (asked natively)');
    await tester.ensureVisible(find.text('Create backup'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Create backup'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Open the new sigcord'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open the new sigcord'));
    await tester.pumpAndSettle();
    expect(native.asked.last, 'move open /p k ACI false');
    expect(find.text(native.openProblem), findsOneWidget);
  });

  testWidgets('the move: Stop this copy now asks first, then stops it', (tester) async {
    // Tall enough for the whole move screen (its list builds what's on screen).
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final dir = Directory.systemTemp.createTempSync('sg-updates-move');
    addTearDown(() => dir.deleteSync(recursive: true));
    final native = FakeNative(dir.path);
    final w = UpdateWatcher(call: FakeBridge().call, callApart: FakeBridge().apart, changes: const Stream.empty(), native: native, config: () async => cfg);
    addTearDown(w.dispose);
    await tester.pumpWidget(MaterialApp(home: MoveScreen(updates: w)));
    await tester.pumpAndSettle();
    expect(find.text('Create backup'), findsNothing, reason: 'no backup offered without a store');
    await tester.ensureVisible(find.text('Stop this copy now'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Stop this copy now'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(native.asked, isEmpty);
    expect(w.moved, false);
    await tester.tap(find.text('Stop this copy now'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Stop this copy'));
    await tester.pumpAndSettle();
    expect((native.asked.last, w.moved), ('move stop', true));
  });

  // Do Not Disturb and notification profiles (the computer keeps to its
  // banner then).
  testWidgets('the notification is silent when notifications are held back', (tester) async {
    final said = <Object?>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(UpdateNative.ch, (c) async {
      said.add((c.arguments as Map)['quiet']);
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(UpdateNative.ch, null));
    final o = UpdateOffer.fromJson(update('1.2.3', 12));
    var on = false;
    final native = UpdateNative();
    await native.notify(o);
    native.quiet = () => on;
    await native.notify(o);
    on = true;
    await native.notify(o);
    expect(said, [false, false, true]);
  });
}

class _NoNative extends FakeNative {
  _NoNative(super.dirPath);
  @override
  Future<({String name, int code})?> installed() async => null;
}
