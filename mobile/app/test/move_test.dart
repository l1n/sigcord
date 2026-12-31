// sigcord's move to com.noblejury.sigcord (lib/move.dart, Move.kt): the old app once
// it has moved, the new app moving in, and the restore it hands over. The
// old app's move screen is in updates_test.dart, beside the banner, and
// move_offer_test.dart; the new app's own side in move_in_test.dart.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/backups.dart';
import 'package:signal_guilds/main.dart' show appNavigator;
import 'package:signal_guilds/move.dart';
import 'package:signal_guilds/move_in.dart' show MoveNative;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/updates.dart';

class _Native extends UpdateNative {
  final asked = <String>[];
  Json state = {'old': true, 'moved': true, 'installed': true, 'pinned': true};
  VoidCallback? moved;

  @override
  Future<Json> moveState() async => state;
  @override
  Future<bool> openNew() async {
    asked.add('open new');
    return true;
  }

  @override
  Future<bool> appInfo() async {
    asked.add('app info');
    return true;
  }

  /// What the new app says of itself (null: it can't).
  Json? says = {'linked': true};
  bool runs = true;
  @override
  Future<Json?> newState() async => says;
  @override
  Future<String?> moveWanted() async => null;
  @override
  Future<void> moveStop() async {}
  @override
  Future<bool> moveAgain() async {
    asked.add('again');
    return runs;
  }

  @override
  void onMoved(VoidCallback f) => moved = f;
  @override
  Future<({String name, int code})?> installed() async => null;
}

class _Guild extends Fake implements Guild {
  final calls = <String>[];
  Object? error;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add(method == 'restore_backup' ? '$method ${params['path']} ${params['key']}' : method);
    if (error != null) throw error!;
    return null;
  }

  @override
  Future<void> stop() async => calls.add('stop');
}

class _Store extends Fake implements GuildStore {
  _Store(this.updates);
  @override
  final UpdateWatcher updates;
  @override
  final _Guild guild = _Guild();
  @override
  bool get demo => false;
  @override
  String get me => 'ACI';
}

UpdateWatcher _watcher(_Native n) => UpdateWatcher(
    call: (m, [p = const {}]) async => null,
    callApart: (m, [p = const {}]) async => null,
    changes: const Stream.empty(),
    native: n,
    config: () async => UpdateConfig.off);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('the old app, moved', () {
    testWidgets('says where sigcord went, opens the new app or App info', (tester) async {
      final n = _Native();
      await tester.pumpWidget(MaterialApp(home: MovedScreen(native: n)));
      await tester.pumpAndSettle();
      expect(find.text('sigcord moved'), findsOneWidget);
      expect(find.text('Open the new app, then uninstall this one.'), findsOneWidget);
      await tester.tap(find.text('Open the new sigcord'));
      await tester.tap(find.text('Open App info'));
      await tester.pump();
      expect(n.asked, ['open new', 'app info']);
    });

    testWidgets('without the new app here, or with no account in it, this copy can be used again', (tester) async {
      final n = _Native()
        ..state = {'old': true, 'moved': true, 'installed': false, 'pinned': false}
        ..runs = false;
      await tester.pumpWidget(MaterialApp(home: MovedScreen(native: n)));
      await tester.pumpAndSettle();
      expect(find.text('Open the new sigcord'), findsNothing);
      expect(find.text('Open App info'), findsOneWidget);
      expect(find.textContaining('isn’t on this phone any more'), findsOneWidget);
      // Installed and set up again meanwhile: natively refused, and shown.
      n.state = {'old': true, 'moved': true, 'installed': true, 'pinned': true};
      await tester.tap(find.text('Use this copy again'));
      await tester.pumpAndSettle();
      expect(n.asked, ['again']);
      expect(find.text('Use this copy again'), findsNothing);
      expect(find.text('Open the new sigcord'), findsOneWidget);
      // Cleared: the only copy of everything is this one.
      n.says = {'linked': false};
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(MaterialApp(home: MovedScreen(native: n)));
      await tester.pumpAndSettle();
      expect(find.textContaining('has no account'), findsOneWidget);
      expect(find.text('Use this copy again'), findsOneWidget);
      expect(find.textContaining('then uninstall this one'), findsNothing);
      // Too old to say: as before.
      n.says = null;
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(MaterialApp(home: MovedScreen(native: n)));
      await tester.pumpAndSettle();
      expect(find.text('Use this copy again'), findsNothing);
    });

    testWidgets('an open account stops once the new app has restored, whatever is open', (tester) async {
      final n = _Native();
      final w = _watcher(n);
      addTearDown(w.dispose);
      final store = _Store(w);
      await tester.pumpWidget(MaterialApp(navigatorKey: appNavigator, home: const Text('home')));
      appNavigator.currentState!.push(MaterialPageRoute<void>(builder: (_) => const Text('a chat')));
      await tester.pumpAndSettle();
      watchForMove(store);
      await tester.runAsync(() => w.start());
      expect(store.guild.calls, isEmpty);
      n.moved!();
      await tester.pumpAndSettle();
      expect(find.text('sigcord moved'), findsOneWidget);
      expect(find.text('a chat'), findsNothing);
      expect(store.guild.calls, ['scheduled_leaving', 'stop']);
      // Said twice: stopped once.
      w.stopped();
      await tester.pumpAndSettle();
      expect(store.guild.calls, ['scheduled_leaving', 'stop']);
      expect(appNavigator.currentState!.canPop(), false, reason: 'nothing to go back to');
    });
  });

  testWidgets('asked by the new app, the old one shows its move screen: as it opens, or while it runs; one, over what was open', (tester) async {
    var show = true;
    final m = tester.binding.defaultBinaryMessenger;
    m.setMockMethodCallHandler(MoveNative.ch, (c) async {
      if (c.method != 'show') return null;
      final s = show;
      show = false;
      return s;
    });
    addTearDown(() => m.setMockMethodCallHandler(MoveNative.ch, null));
    final w = _watcher(_Native()..state = {'old': true, 'moved': false, 'installed': true, 'pinned': true, 'takes': true}
      ..says = {'linked': false, 'waiting': false});
    addTearDown(w.dispose);
    await tester.pumpWidget(MaterialApp(navigatorKey: appNavigator, home: const Text('home')));
    watchForMove(_Store(w));
    await tester.pumpAndSettle();
    expect(find.byType(MoveScreen), findsOneWidget);
    appNavigator.currentState!.pop();
    await tester.pumpAndSettle();
    expect(find.byType(MoveScreen), findsNothing);
    MoveNative.show.say();
    await tester.pumpAndSettle();
    expect(find.byType(MoveScreen), findsNothing, reason: 'taken already');
    for (var i = 0; i < 2; i++) {
      show = true;
      MoveNative.show.say();
      await tester.pumpAndSettle();
    }
    expect(find.byType(MoveScreen, skipOffstage: false), findsOneWidget);
  });

  group('the new app, moving in', () {
    testWidgets('with a copy from before it was linked: links, or sets up without it', (tester) async {
      final did = <String>[];
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: MoveInCard(onLink: () => did.add('link'), onSkip: () => did.add('skip')))));
      expect(find.text('Moving in'), findsOneWidget);
      await tester.tap(find.text('Link your Signal account'));
      await tester.tap(find.text('Set up without it'));
      expect(did, ['link', 'skip']);
    });

    // Handed over by an old app of before the new one is linked first: what
    // came between isn't in it, so it doesn't go in by itself.
    final early = (file: PickedFile(path: '/data/move-in/backup.sgbackup', name: 'sigcord-move.sgbackup', size: 4096, mime: ''), key: 'ABCD-EFGH', early: true);

    Future<({_Guild g, List<String> did, bool? Function() done})> open(WidgetTester tester) async {
      final g = _Guild(), did = <String>[], arrives = ValueNotifier<HandedOver?>(early);
      addTearDown(arrives.dispose);
      bool? done;
      await tester.pumpWidget(MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => done = await Navigator.of(context).push<bool>(MaterialPageRoute(
                builder: (_) => RestoreScreen(
                      guild: g,
                      arrives: arrives,
                      onRestoring: (on) async => did.add('restoring $on'),
                      onRestored: () async => did.add('restored'),
                    ))),
            child: const Text('go'),
          ),
        ),
      ));
      await tester.tap(find.text('go'));
      await tester.pumpAndSettle();
      return (g: g, did: did, done: () => done);
    }

    testWidgets('the restore screen has that copy and its key, says what isn’t in it, and says so once restored', (tester) async {
      final (:g, :did, :done) = await open(tester);
      expect(find.text('Your backup from the old sigcord'), findsOneWidget);
      expect(find.widgetWithText(TextField, 'ABCD-EFGH'), findsOneWidget);
      expect(find.textContaining('what came since isn’t in it'), findsOneWidget);
      expect(g.calls, isEmpty, reason: 'only when asked');
      // A wrong account: refused, and the old app isn't told.
      g.error = Exception('that backup is of another account');
      await tester.tap(find.text('Restore and continue'));
      await tester.pumpAndSettle();
      expect(did, ['restoring true']);
      expect(done(), null);
      expect(find.textContaining('another account'), findsOneWidget);
      g.error = null;
      did.clear();
      await tester.tap(find.text('Restore and continue'));
      await tester.pumpAndSettle();
      expect(g.calls.last, 'restore_backup /data/move-in/backup.sgbackup ABCD-EFGH');
      expect(did, ['restoring true', 'restored']);
      expect(done(), true);
    });

    testWidgets('Start fresh instead doesn\'t tell the old app', (tester) async {
      final (:g, :did, :done) = await open(tester);
      await tester.tap(find.text('Start fresh instead'));
      await tester.pumpAndSettle();
      expect(g.calls, ['skip_restore']);
      expect(did, ['restoring false']);
      expect(done(), true);
    });
  });
}
