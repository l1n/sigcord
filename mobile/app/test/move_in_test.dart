// The new sigcord with the old one on the phone (lib/move_in.dart): its
// first screen's offer, a backup handed over in every order, and what's
// left of the old one once an account is open here.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/app_lock.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/backups.dart';
import 'package:signal_guilds/main.dart' show StartScreen, appNavigator;
import 'package:signal_guilds/move_in.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notify.dart' show NativeNotify, Notifier;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;

/// "signal_guilds/move" (MoveIn.kt).
class _Phone {
  _Phone(WidgetTester tester, {Size size = const Size(393, 852)}) {
    tester.view
      ..physicalSize = size
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final m = tester.binding.defaultBinaryMessenger;
    m.setMockMethodCallHandler(MoveNative.ch, _answer);
    addTearDown(() => m.setMockMethodCallHandler(MoveNative.ch, null));
    // The others the start screen waits for: nothing to say (without this
    // they answer in real time, which a widget test doesn't wait for).
    for (final name in ['update', 'background', 'later', 'widgets']) {
      final ch = MethodChannel('signal_guilds/$name');
      m.setMockMethodCallHandler(ch, (_) async => null);
      addTearDown(() => m.setMockMethodCallHandler(ch, null));
    }
  }

  Json old = {'here': true, 'knows': true, 'closed': null};
  Json? says = {'linked': true, 'moved': false};

  /// The backup the old app hands over, once.
  Json? handed;
  bool show = false;
  String openProblem = '';
  Json? wants = {'ok': true};
  final asked = <String>[];

  /// App lock was on in the old app.
  bool unlocked = false;

  Future<Object?> _answer(MethodCall c) async {
    final a = c.arguments as Map?;
    if (!const {'old', 'ask', 'take', 'account', 'show', 'unlocked'}.contains(c.method)) asked.add([c.method, ...?a?.values].join(' '));
    switch (c.method) {
      case 'old':
        return old;
      case 'ask':
        return says;
      case 'take':
        final h = handed;
        if (h?['refused'] != null) handed = null;
        return h;
      case 'refuse' || 'done':
        handed = null;
        return true;
      case 'show':
        final s = show;
        show = false;
        return s;
      case 'openOld':
        return openProblem;
      case 'unlocked':
        return unlocked;
      case 'want':
        return wants;
      case 'close':
        old = {...old, 'closed': a!['what']};
    }
    return null;
  }
}

const _backup = {'path': '/data/move-in/backup.sgbackup', 'name': 'sigcord-move.sgbackup', 'size': 4096, 'key': 'KEY', 'me': 'ACI', 'demo': false, 'early': true};

class _Guild extends Fake implements Guild {
  int stopped = 0;
  final calls = <String>[];
  Object? error;
  Completer<void>? holds;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add([method, ...params.values].join(' '));
    await holds?.future;
    if (error != null) throw error!;
    return null;
  }

  @override
  Future<void> stop() async => stopped++;
}

class _Notifier extends Fake implements Notifier {
  int stopped = 0;
  @override
  void stop() => stopped++;
}

class _Store extends Fake implements GuildStore {
  _Store({this.demo = false});
  @override
  final _Notifier notifier = _Notifier();
  @override
  final bool demo;
  @override
  final _Guild guild = _Guild();
  @override
  String get me => 'ACI';
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  Widget app(Widget home, {double text = 1}) => MaterialApp(
        navigatorKey: appNavigator,
        builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(textScaler: TextScaler.linear(text)), child: child!),
        home: home,
      );

  group('the first screen', () {
    const start = StartScreen(release: true, flavour: 'play');
    const link = 'Start with Signal', welcome = 'Welcome back!', alone = 'Start fresh instead';

    testWidgets('offers the move before its own buttons, and links first', (tester) async {
      final phone = _Phone(tester);
      await tester.pumpWidget(app(start));
      await tester.pumpAndSettle();
      expect(find.text(welcome), findsOneWidget);
      expect(find.textContaining('your servers, settings and history'), findsOneWidget);
      expect(find.textContaining('Add this one to your Signal account first'), findsOneWidget);
      expect(find.text('Bring everything over'), findsOneWidget);
      expect(find.text(link), findsNothing);
      expect(find.text('Link to its demo account'), findsNothing, reason: 'nor does a release build have it');
      expect(find.text('Open the old sigcord'), findsNothing, reason: 'not before this one is linked');
      expect(phone.asked, isEmpty);
    });

    testWidgets('Start fresh instead: the usual start, and it stays', (tester) async {
      _Phone(tester);
      await tester.pumpWidget(app(start));
      await tester.pumpAndSettle();
      await tester.tap(find.text(alone));
      await tester.pumpAndSettle();
      expect(find.text(welcome), findsNothing);
      expect(find.text(link), findsOneWidget);
      MoveNative.changed.say();
      await tester.pumpAndSettle();
      expect(find.text(link), findsOneWidget);
    });

    testWidgets('the old one is too old to know this: update it there first', (tester) async {
      final phone = _Phone(tester)
        ..old = {'here': true, 'knows': false}
        ..says = null;
      await tester.pumpWidget(app(start));
      await tester.pumpAndSettle();
      expect(find.textContaining('once it’s up to date'), findsOneWidget);
      await tester.tap(find.text('Open the old sigcord'));
      await tester.pumpAndSettle();
      expect(phone.asked, ['openOld']);
      phone.openProblem = 'It can’t be opened.';
      await tester.tap(find.text('Open the old sigcord'));
      await tester.pumpAndSettle();
      expect(find.text('The old sigcord: It can’t be opened.'), findsOneWidget);
    });

    testWidgets('the old one never opened (no account), or not here: the usual start', (tester) async {
      final phone = _Phone(tester)..says = {'linked': false, 'moved': false};
      await tester.pumpWidget(app(start));
      await tester.pumpAndSettle();
      expect(find.text(link), findsOneWidget);
      expect(find.text(welcome), findsNothing);
      // Linked meanwhile: offered on coming back.
      phone.says = {'linked': true, 'moved': false};
      MoveNative.changed.say();
      await tester.pumpAndSettle();
      expect(find.text(welcome), findsOneWidget);
      phone.old = {'here': false, 'knows': false};
      MoveNative.changed.say();
      await tester.pumpAndSettle();
      expect(find.text(link), findsOneWidget);
    });

    testWidgets('started over after a move: the old one has stopped, and can run again', (tester) async {
      _Phone(tester).says = {'linked': false, 'moved': true};
      await tester.pumpWidget(app(start));
      await tester.pumpAndSettle();
      expect(find.textContaining('stopped when you moved before'), findsOneWidget);
    });

    testWidgets('its backup comes; twice: the later one; no room, or it failed: why', (tester) async {
      const here = 'from the old sigcord are here';
      final phone = _Phone(tester);
      await tester.pumpWidget(app(start));
      await tester.pumpAndSettle();
      phone.handed = {'refused': 'failed', 'need': 0};
      MoveNative.arrived.say();
      await tester.pumpAndSettle();
      expect(find.textContaining('didn’t arrive'), findsOneWidget);
      for (var i = 0; i < 2; i++) {
        phone.handed = {..._backup};
        MoveNative.arrived.say();
        await tester.pumpAndSettle();
        expect(find.textContaining(here), findsOneWidget);
        expect(find.textContaining('didn’t arrive'), findsNothing);
        expect(find.text(link), findsOneWidget, reason: 'it goes in after linking');
      }
      await tester.ensureVisible(find.text(alone));
      await tester.pumpAndSettle();
      await tester.tap(find.text(alone));
      await tester.pumpAndSettle();
      expect(phone.asked, ['done false']);
      expect(find.textContaining(here), findsNothing);
      expect(find.text(link), findsOneWidget);
    });

    testWidgets('the old app, asked to move with no account: nothing to move, unless it’s used after all', (tester) async {
      _Phone(tester)
        ..old = {'here': false}
        ..show = true;
      await tester.pumpWidget(app(start));
      await tester.pumpAndSettle();
      expect(find.text('There’s nothing to move here'), findsOneWidget);
      expect(find.text(link), findsNothing);
      await tester.tap(find.text('Use this one after all'));
      await tester.pumpAndSettle();
      expect(find.text(link), findsOneWidget);
    });

    testWidgets('with very large text it all fits, scrolled', (tester) async {
      _Phone(tester, size: const Size(320, 568));
      await tester.pumpWidget(app(start, text: 3.1));
      await tester.pumpAndSettle();
      expect(tester.takeException(), null);
      await tester.ensureVisible(find.text(alone));
      await tester.pumpAndSettle();
      await tester.tap(find.text(alone));
      await tester.pumpAndSettle();
      expect(find.text(link), findsOneWidget);
    });

    testWidgets('a test’s build can stand for its demo account', (tester) async {
      _Phone(tester).old = {'here': true, 'knows': true, 'demo_account': 'ACI'};
      await tester.pumpWidget(app(const StartScreen(release: false)));
      await tester.pumpAndSettle();
      expect(find.text('Link to its demo account'), findsOneWidget);
      await tester.tap(find.text(alone));
      await tester.pumpAndSettle();
      expect(find.text('Link to its demo account'), findsNothing);
    });
  });

  group('linked, before it starts', () {
    late _Guild g;
    late ValueNotifier<HandedOver?> arrives;
    late ValueNotifier<Json?> old;
    late List<String> did;
    String? why;
    bool? done;
    HandedOver copy(String key) => (file: PickedFile(path: '/data/move-in/b', name: 'b.sgbackup', size: 4096, mime: ''), key: key, early: false);
    setUp(() {
      g = _Guild();
      arrives = ValueNotifier(null);
      old = ValueNotifier({'here': true, 'knows': true, 'linked': true, 'moved': false, 'same': true});
      did = [];
      why = done = null;
    });

    Future<void> open(WidgetTester tester, {double text = 1, Size size = const Size(393, 852)}) async {
      _Phone(tester, size: size);
      addTearDown(arrives.dispose);
      addTearDown(old.dispose);
      await tester.pumpWidget(app(
          Builder(
            builder: (context) => TextButton(
              onPressed: () async => done = await Navigator.of(context).push<bool>(MaterialPageRoute(
                  builder: (_) => RestoreScreen(
                        guild: g,
                        arrives: arrives,
                        old: old,
                        onBring: () async {
                          did.add('bring');
                          return why;
                        },
                        onRestoring: (on) async => did.add('restoring $on'),
                        onRestored: () async => did.add('restored'),
                      ))),
              child: const Text('go'),
            ),
          ),
          text: text));
      await tester.tap(find.text('go'));
      await tester.pumpAndSettle();
    }

    // Not pumpAndSettle where a spinner turns.
    Future<void> some(WidgetTester tester) async {
      for (var i = 0; i < 4; i++) {
        await tester.pump(const Duration(milliseconds: 200));
      }
    }

    Finder bring = find.widgetWithText(FilledButton, 'Bring everything over');

    testWidgets('it asks for everything from the old one, which comes and goes in by itself; then the old one hears', (tester) async {
      await open(tester);
      expect(find.text('Bring everything over?'), findsOneWidget);
      expect(find.textContaining('so nothing is missed'), findsOneWidget);
      expect(find.text(Pure.moveNew('stays_behind')), findsOneWidget);
      await tester.tap(bring);
      await tester.pumpAndSettle();
      expect(did, ['bring']);
      expect(find.textContaining('Carry on in the old sigcord'), findsOneWidget);
      expect(g.calls, isEmpty);
      g.holds = Completer();
      arrives.value = copy('KEY-2');
      await some(tester);
      expect(find.text('Putting everything in place…'), findsOneWidget);
      expect(find.text('Start fresh instead'), findsNothing, reason: 'too late for that');
      expect([g.calls, did], [
        ['restore_backup /data/move-in/b KEY-2'],
        ['bring', 'restoring true']
      ]);
      // The phone's back button answers nothing.
      await tester.binding.handlePopRoute();
      await some(tester);
      expect(done, null);
      g.holds!.complete();
      await tester.pumpAndSettle();
      expect(did, ['bring', 'restoring true', 'restored']);
      expect(done, true);
    });

    testWidgets('here before the screen is: it goes in too', (tester) async {
      arrives.value = copy('KEY-1');
      await open(tester);
      expect(g.calls, ['restore_backup /data/move-in/b KEY-1']);
      expect(done, true);
    });

    testWidgets('it can’t go in: why, again, or another copy; the old one isn’t told', (tester) async {
      g.error = 'No space left on device';
      arrives.value = copy('KEY-1');
      await open(tester);
      expect(find.text('That didn’t work'), findsOneWidget);
      expect(find.text('No space left on device'), findsOneWidget);
      expect(find.textContaining('The old sigcord still has everything'), findsOneWidget);
      await tester.tap(find.text('Ask the old sigcord again'));
      await tester.pumpAndSettle();
      expect(did, ['restoring true', 'bring']);
      expect(find.text('Putting everything in place…'), findsNothing, reason: 'nothing is, yet');
      expect(find.textContaining('Carry on in the old sigcord'), findsOneWidget);
      g.error = null;
      arrives.value = copy('KEY-2');
      await tester.pumpAndSettle();
      expect((g.calls.last, done), ('restore_backup /data/move-in/b KEY-2', true));
      expect(did.last, 'restored');
    });

    testWidgets('the old one says no, or doesn’t answer: why', (tester) async {
      for (final w in ['account', 'nothing', null]) {
        expect(Pure.moveWontBring(w), isNotEmpty);
      }
      why = Pure.moveWontBring('account');
      await open(tester);
      await tester.tap(bring);
      await tester.pumpAndSettle();
      expect(find.text(why!), findsOneWidget);
      expect(find.textContaining('Carry on in the old sigcord'), findsNothing);
    });

    testWidgets('starting without it is asked twice, since it can’t be undone', (tester) async {
      await open(tester);
      await tester.tap(find.text('Start fresh instead'));
      await tester.pumpAndSettle();
      expect(find.text('Start without it?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(g.calls, isEmpty);
      expect(done, null);
      await tester.tap(find.text('Start fresh instead'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Start fresh'));
      await tester.pumpAndSettle();
      expect(g.calls, ['skip_restore']);
      expect(did, ['restoring false']);
      expect(done, true);
    });

    testWidgets('a backup’s file instead, and back; the old one of another account, or gone: only the file', (tester) async {
      await open(tester);
      await tester.tap(find.text('Restore a backup file instead'));
      await tester.pumpAndSettle();
      expect(find.text('Pick the backup file'), findsOneWidget);
      await tester.tap(find.text('Bring it over from the old sigcord'));
      await tester.pumpAndSettle();
      expect(bring, findsOneWidget);
      for (final Json? o in [{...old.value!, 'same': false}, null]) {
        old.value = o;
        await tester.pumpAndSettle();
        expect(bring, findsNothing, reason: '$o');
        expect(find.text('Pick the backup file'), findsOneWidget);
        expect(find.text('Bring it over from the old sigcord'), findsNothing);
        expect(find.text(Pure.moveWontBring('account')), o == null ? findsNothing : findsOneWidget, reason: 'why not');
      }
    });

    testWidgets('with very large text on a small phone it all fits, scrolled', (tester) async {
      await open(tester, text: 3.1, size: const Size(320, 568));
      expect(tester.takeException(), null);
      await tester.scrollUntilVisible(find.text('Start fresh instead'), 200);
      await tester.pumpAndSettle();
      expect(find.text('Start fresh instead').hitTestable(), findsOneWidget);
      g.error = 'No space left on device';
      arrives.value = copy('KEY');
      await tester.pumpAndSettle();
      await tester.drag(find.byType(ListView), const Offset(0, 5000));
      await tester.pumpAndSettle();
      expect(tester.takeException(), null);
      expect(find.text('That didn’t work'), findsOneWidget);
    });
  });

  group('with an account open here', () {
    late OldApp o;
    Future<void> open(WidgetTester tester, _Store store, {double text = 1}) async {
      o = OldApp();
      addTearDown(o.stop);
      await tester.pumpWidget(app(Scaffold(body: Column(children: [OldAppBanner(old: o), OldAppTile(old: o), const Text('chat')])), text: text));
      o.start(store);
      await tester.pumpAndSettle();
    }

    testWidgets('the old one hands its backup over: refused, it hears, and both ways out are said', (tester) async {
      final phone = _Phone(tester)..handed = {..._backup};
      await open(tester, _Store());
      expect(phone.asked, ['refuse linked']);
      expect(find.textContaining('What the old one has can’t go in here'), findsOneWidget);
      expect(find.text('Keep this one as it is'), findsOneWidget);
      expect(find.text('Bring everything over instead'), findsOneWidget);
      await tester.tap(find.text('Open App info'));
      await tester.pumpAndSettle();
      expect(phone.asked.last, 'info false');
      // Again, while it's running: refused natively before anything's
      // copied, and said on one page, not two.
      phone.handed = {'refused': 'linked', 'need': 0};
      MoveNative.arrived.say();
      await tester.pumpAndSettle();
      expect(find.byType(OldAppScreen, skipOffstage: false), findsOneWidget);
      expect(phone.asked.where((a) => a.startsWith('refuse')).length, 1);
    });

    testWidgets('App lock was on in the old one: it’s said to be off here, until it’s on or that’s fine', (tester) async {
      addTearDown(() => AppLock.instance.view = const {});
      final phone = _Phone(tester)..unlocked = true;
      phone.says = {'linked': true, 'moved': true};
      await open(tester, _Store());
      expect(find.textContaining('It’s off here'), findsOneWidget);
      expect(find.textContaining('You’ve moved'), findsNothing, reason: 'one thing at a time');
      await tester.tap(find.text('Leave it off'));
      await tester.pumpAndSettle();
      expect(phone.asked, ['unlockedSaid']);
      expect(find.textContaining('It’s off here'), findsNothing);
      expect(find.textContaining('has stopped, so you can uninstall it'), findsOneWidget);
      o.stop();

      // Turned on: it isn't said again when it's turned off later.
      phone.asked.clear();
      await tester.pumpWidget(const SizedBox());
      await open(tester, _Store());
      expect(find.textContaining('It’s off here'), findsOneWidget);
      for (final on in [true, false]) {
        AppLock.instance.view = {'on': on};
        // ignore: invalid_use_of_protected_member, invalid_use_of_visible_for_testing_member
        AppLock.instance.notifyListeners();
        await tester.pumpAndSettle();
        expect(find.textContaining('It’s off here'), findsNothing);
      }
      expect(phone.asked, ['unlockedSaid']);

      // The demo stands for nobody.
      await tester.pumpWidget(const SizedBox());
      o.stop();
      await open(tester, _Store(demo: true));
      expect(find.textContaining('It’s off here'), findsNothing);
    });

    testWidgets('both running: the banner says so until it’s closed; then the old one stops, and it says that', (tester) async {
      final phone = _Phone(tester);
      await open(tester, _Store());
      expect(find.textContaining('still running beside this one'), findsOneWidget);
      await tester.tap(find.text('What to do'));
      await tester.pumpAndSettle();
      expect(find.textContaining('It still runs beside this one'), findsOneWidget);
      await tester.tap(find.text('Open the old sigcord'));
      await tester.pumpAndSettle();
      expect(phone.asked, ['openOld']);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      expect(find.text('What to do'), findsNothing);
      expect(find.text('The old sigcord'), findsOneWidget, reason: 'Settings has it still');
      phone.says = {'linked': false, 'moved': true};
      MoveNative.changed.say();
      await tester.pumpAndSettle();
      expect(find.text('You’ve moved. The old sigcord has stopped, so you can uninstall it.'), findsOneWidget);
      await tester.tap(find.text('Uninstall it'));
      await tester.pumpAndSettle();
      expect(phone.asked.last, 'info true');
      phone.old = {'here': false};
      MoveNative.changed.say();
      await tester.pumpAndSettle();
      expect(find.text('Uninstall it'), findsNothing);
      expect(find.text('Uninstall the old sigcord'), findsNothing);
    });

    testWidgets('an old one with no account says nothing', (tester) async {
      _Phone(tester).says = {'linked': false, 'moved': false};
      await open(tester, _Store());
      expect(find.byType(MoveLine), findsNothing);
      expect(find.text('The old sigcord'), findsNothing);
    });

    testWidgets('only the demo was open: it closes, and the first screen takes the backup', (tester) async {
      final phone = _Phone(tester);
      final store = _Store(demo: true);
      final said = <String>[];
      final m = tester.binding.defaultBinaryMessenger;
      m.setMockMethodCallHandler(NativeNotify.ch, (c) async {
        said.add(c.method);
        return null;
      });
      addTearDown(() => m.setMockMethodCallHandler(NativeNotify.ch, null));
      await open(tester, store);
      expect(said, isNot(contains('forget')));
      phone.handed = {..._backup};
      MoveNative.arrived.say();
      await tester.pumpAndSettle();
      expect(store.guild.stopped, 1);
      expect(store.notifier.stopped, 1, reason: 'the demo’s notifications stop coming');
      expect(said, contains('forget'), reason: 'and those up go');
      expect(find.textContaining('from the old sigcord are here'), findsOneWidget);
      expect(phone.asked, isEmpty, reason: 'nothing refused');
    });

    testWidgets('with very large text the banner fits', (tester) async {
      _Phone(tester, size: const Size(320, 568));
      o = OldApp();
      addTearDown(o.stop);
      await tester.pumpWidget(app(Scaffold(body: Column(children: [OldAppBanner(old: o), const Expanded(child: Text('chat'))])), text: 3.1));
      o.start(_Store());
      await tester.pumpAndSettle();
      expect(tester.takeException(), null);
      await tester.tap(find.text('What to do'));
      await tester.pumpAndSettle();
      expect(tester.takeException(), null);
      expect(find.byType(OldAppScreen), findsOneWidget);
    });
  });
}
