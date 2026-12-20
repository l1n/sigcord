// sigcord's move to app.sigcord (lib/move.dart, Move.kt): the old app once
// it has moved, the new app moving in, and the restore it hands over. The
// old app's move screen is in updates_test.dart, beside the banner.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/backups.dart';
import 'package:signal_guilds/main.dart' show appNavigator;
import 'package:signal_guilds/move.dart';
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

    testWidgets('without the new app here, only App info', (tester) async {
      final n = _Native()..state = {'old': true, 'moved': true, 'installed': false, 'pinned': false};
      await tester.pumpWidget(MaterialApp(home: MovedScreen(native: n)));
      await tester.pumpAndSettle();
      expect(find.text('Open the new sigcord'), findsNothing);
      expect(find.text('Open App info'), findsOneWidget);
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
      expect(store.guild.calls, ['stop']);
      // Said twice: stopped once.
      w.stopped();
      await tester.pumpAndSettle();
      expect(store.guild.calls, ['stop']);
      expect(appNavigator.currentState!.canPop(), false, reason: 'nothing to go back to');
    });
  });

  group('the new app, moving in', () {
    testWidgets('links, or restores into the demo, or sets up without it', (tester) async {
      final did = <String>[];
      Widget card({bool demo = true}) => MaterialApp(
            home: Scaffold(
              body: MoveInCard(onLink: () => did.add('link'), onDemo: demo ? () => did.add('demo') : null, onSkip: () => did.add('skip')),
            ),
          );
      await tester.pumpWidget(card());
      expect(find.text('Moving in'), findsOneWidget);
      await tester.tap(find.text('Link your Signal account'));
      await tester.tap(find.text('Restore into the demo'));
      await tester.tap(find.text('Set up without it'));
      expect(did, ['link', 'demo', 'skip']);
      await tester.pumpWidget(card(demo: false));
      expect(find.text('Restore into the demo'), findsNothing, reason: 'release builds, or a real account');
    });

    testWidgets('the restore screen has the old app\'s backup and key, and says so once restored', (tester) async {
      final g = _Guild();
      var said = 0;
      bool? done;
      await tester.pumpWidget(MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => done = await Navigator.of(context).push<bool>(MaterialPageRoute(
                builder: (_) => RestoreScreen(
                      guild: g,
                      file: const PickedFile(path: '/data/move-in/backup.sgbackup', name: 'sigcord-move.sgbackup', size: 4096, mime: ''),
                      recoveryKey: 'ABCD-EFGH',
                      onRestored: () async => said++,
                    ))),
            child: const Text('go'),
          ),
        ),
      ));
      await tester.tap(find.text('go'));
      await tester.pumpAndSettle();
      expect(find.text('Your backup from the old sigcord'), findsOneWidget);
      expect(find.widgetWithText(TextField, 'ABCD-EFGH'), findsOneWidget);
      // A wrong account: refused, and the old app isn't told.
      g.error = Exception('that backup is of another account');
      await tester.tap(find.text('Restore and continue'));
      await tester.pumpAndSettle();
      expect((said, done), (0, null));
      expect(find.textContaining('another account'), findsOneWidget);
      g.error = null;
      await tester.tap(find.text('Restore and continue'));
      await tester.pumpAndSettle();
      expect(g.calls.last, 'restore_backup /data/move-in/backup.sgbackup ABCD-EFGH');
      expect((said, done), (1, true));
    });

    testWidgets('Start fresh instead doesn\'t tell the old app', (tester) async {
      final g = _Guild();
      var said = 0;
      bool? done;
      await tester.pumpWidget(MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => done = await Navigator.of(context).push<bool>(MaterialPageRoute(
                builder: (_) => RestoreScreen(
                      guild: g,
                      file: const PickedFile(path: '/b', name: 'b', size: 1, mime: ''),
                      recoveryKey: 'K',
                      onRestored: () async => said++,
                    ))),
            child: const Text('go'),
          ),
        ),
      ));
      await tester.tap(find.text('go'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Start fresh instead'));
      await tester.pumpAndSettle();
      expect(g.calls, ['skip_restore']);
      expect((said, done), (0, true));
    });
  });
}
