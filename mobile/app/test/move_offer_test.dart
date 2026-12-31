// The old sigcord offering to move to the new one it finds on this phone
// (lib/move_offer.dart, lib/move.dart's screen), in every order things can
// happen. Whether the new one is really sigcord is Kotlin's to say
// ("pinned": MoveTrustTest.kt).
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/app_lock.dart';
import 'package:signal_guilds/bring_over.dart' show MoveOut;
import 'package:signal_guilds/main.dart' show appNavigator;
import 'package:signal_guilds/move.dart';
import 'package:signal_guilds/move_in.dart';
import 'package:signal_guilds/move_offer.dart';
import 'package:signal_guilds/move_restore.dart' show staysBehind;
import 'package:signal_guilds/store.dart' show Json;
import 'package:signal_guilds/updates.dart';

import 'updates_test.dart' show FakeNative;

const absent = {'old': true, 'moved': false, 'installed': false, 'pinned': false, 'takes': false, 'play': false, 'later': 0};
const fromPlay = {'old': true, 'moved': false, 'installed': true, 'pinned': true, 'takes': true, 'play': true, 'later': 0};

class _Native extends FakeNative {
  _Native(Json state) : super('/nowhere') {
    moveState_ = state;
  }

  /// What the new app says of itself: null, nothing.
  Json? says = {'linked': false, 'waiting': false};
  VoidCallback? refusedCb;

  @override
  Future<Json?> newState() async {
    asked.add('new state?');
    return says;
  }

  @override
  Future<void> moveLater(int at) async {
    asked.add('later $at');
    moveState_ = {...moveState_, 'later': at};
  }

  @override
  void onRefused(VoidCallback f) => refusedCb = f;
}

class _Out extends Fake implements MoveOut {
  int asked = 0;
  @override
  Future<bool> ask(BuildContext context) async {
    asked++;
    return false;
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  (UpdateWatcher, _Native) old(Json state, {String flavour = 'direct'}) {
    final n = _Native(state);
    final w = UpdateWatcher(
        call: (m, [p = const {}]) async => null,
        callApart: (m, [p = const {}]) async => null,
        changes: const Stream.empty(),
        native: n,
        flavour: flavour,
        config: () async => UpdateConfig.off);
    addTearDown(w.dispose);
    return (w, n);
  }

  /// "signal_guilds/move" (MoveIn.kt): what's asked of it.
  List<String> nativeMove(WidgetTester tester) {
    final asked = <String>[];
    final m = tester.binding.defaultBinaryMessenger;
    m.setMockMethodCallHandler(MoveNative.ch, (c) async {
      final a = c.arguments as Map?;
      asked.add(a?['other'] == true ? '${c.method} other' : c.method);
      return c.method == 'info' || c.method == 'store';
    });
    addTearDown(() => m.setMockMethodCallHandler(MoveNative.ch, null));
    return asked;
  }

  void tall(WidgetTester tester) {
    // Tall enough for the whole move screen (its list builds what's on screen).
    tester.view.physicalSize = const Size(800, 3000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  const words = 'The new sigcord is on this phone. Move your servers and history to it.';

  Future<void> home(WidgetTester tester, UpdateWatcher w, {double text = 1}) => tester.pumpWidget(MaterialApp(
        navigatorKey: appNavigator,
        builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(textScaler: TextScaler.linear(text)), child: child!),
        home: Scaffold(
          body: Column(children: [
            UpdateBanner(updates: w, out: _Out()),
            const Expanded(child: Text('chat')),
          ]),
        ),
      ));

  group('the offer', () {
    test('only in the old app, and only of a new one that is really sigcord', () async {
      for (final (state, starts, banner) in [
        (const <String, dynamic>{}, false, false), // Play's build, iOS: no updater
        (const {'old': false, 'pinned': false}, false, false), // the new app itself
        (absent, true, false),
        ({...fromPlay, 'pinned': false}, true, false), // a stranger's
        (fromPlay, true, true),
        ({...fromPlay, 'play': false}, true, true), // ours
        ({...fromPlay, 'moved': true}, true, false),
      ]) {
        final (w, _) = old(state);
        expect((await w.beside.start(), w.beside.banner), (starts, banner), reason: '$state');
      }
    });

    test('Later: a day, over a restart, whatever the clock does', () async {
      var now = DateTime(2026, 7, 1, 12);
      final n = _Native(fromPlay);
      MoveOffer offer() {
        final o = MoveOffer(n, now: () => now);
        addTearDown(o.dispose);
        return o;
      }

      var o = offer();
      await o.start();
      expect(o.banner, true);
      await o.later();
      expect(o.banner, false);
      expect(n.asked.last, 'later ${now.millisecondsSinceEpoch}');
      now = now.add(const Duration(hours: 23));
      o = offer();
      await o.start();
      expect((o.banner, o.here), (false, true), reason: 'put off; Settings has it still');
      now = now.add(const Duration(hours: 2));
      await o.refresh();
      expect(o.banner, true, reason: 'a day later');
      now = DateTime(2025);
      expect(o.banner, true, reason: 'a clock set back a year doesn’t hide it for a year');
    });
  });

  group('the banner', () {
    testWidgets('at start; Show me opens the move with its install done, once', (tester) async {
      tall(tester);
      final (w, n) = old(fromPlay);
      await home(tester, w);
      expect(find.text(words), findsNothing);
      await tester.runAsync(w.beside.start);
      await tester.pump();
      expect(find.text(words), findsOneWidget);
      await tester.tap(find.text('Show me'));
      await tester.pumpAndSettle();
      expect(find.text('Installed, from Google Play'), findsOneWidget);
      expect(find.text('Install'), findsNothing);
      expect(find.textContaining('Your servers, settings and history go over to it.'), findsOneWidget);
      // Asked for again meanwhile: the one that's open stays.
      openMove(tester.element(find.byType(MoveScreen)), w, null);
      await tester.pumpAndSettle();
      expect(find.byType(MoveScreen, skipOffstage: false), findsOneWidget);
      // It's linked first, so it opens with nothing.
      await tester.tap(find.text('Open the new sigcord'));
      await tester.pumpAndSettle();
      expect(n.asked.last, 'open new');
      expect(n.asked.where((a) => a.startsWith('move install')), isEmpty);
    });

    testWidgets('it says so once the new one is linked and waits', (tester) async {
      final (w, n) = old(fromPlay);
      n.says = {'linked': false, 'waiting': true, 'same': true};
      await home(tester, w);
      await tester.runAsync(w.beside.start);
      await tester.pump();
      expect(find.text('The new sigcord is linked, and waits for your servers and history.'), findsOneWidget);
    });

    testWidgets('when it’s installed while this one runs, and on coming back', (tester) async {
      final (w, n) = old(absent);
      await home(tester, w);
      await tester.runAsync(w.beside.start);
      await tester.pump();
      expect(find.text(words), findsNothing);
      n.moveState_ = fromPlay;
      await tester.runAsync(() async => MoveNative.changed.say());
      await tester.pump();
      expect(find.text(words), findsOneWidget);
      // Uninstalled: gone again.
      n.moveState_ = absent;
      await tester.runAsync(() async => MoveNative.changed.say());
      await tester.pump();
      expect(find.text(words), findsNothing);
      n.moveState_ = fromPlay;
      await tester.runAsync(() async {
        tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
        tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      });
      await tester.pump();
      expect(find.text(words), findsOneWidget);
    });

    testWidgets('Later hides it, and not the way in Settings', (tester) async {
      final (w, _) = old(fromPlay);
      var opened = 0;
      await tester.pumpWidget(MaterialApp(
        home: Scaffold(
          body: Column(children: [UpdateBanner(updates: w), MoveTile(offer: w.beside, offered: false, onTap: () => opened++)]),
        ),
      ));
      await tester.runAsync(w.beside.start);
      await tester.pump();
      await tester.tap(find.text('Later'));
      await tester.pump();
      expect(find.text(words), findsNothing);
      await tester.tap(find.text('Move to the new sigcord'));
      expect(opened, 1);
    });

    testWidgets('Settings has the group’s offer too, and nothing without a new app', (tester) async {
      final (w, _) = old(absent);
      Widget tile(bool offered) => MaterialApp(home: Scaffold(body: MoveTile(offer: w.beside, offered: offered, onTap: () {})));
      await tester.pumpWidget(tile(true));
      expect(find.text('Move to the new sigcord'), findsOneWidget);
      await tester.pumpWidget(tile(false));
      expect(find.text('Move to the new sigcord'), findsNothing);
    });

    testWidgets('with very large text, all of it can be read and pressed; a screen reader says it', (tester) async {
      tester.view.physicalSize = const Size(320, 568);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final handle = tester.ensureSemantics();
      final (w, _) = old(fromPlay);
      await home(tester, w, text: 3.1);
      await tester.runAsync(w.beside.start);
      await tester.pump();
      expect(tester.takeException(), null, reason: 'nothing overflows');
      expect(tester.getSemantics(find.text(words)).flagsCollection.isLiveRegion, true);
      for (final b in ['Later', 'Show me']) {
        expect(tester.getRect(find.text(b)).bottom, lessThan(568), reason: b);
        await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
      }
      await tester.tap(find.text('Show me'));
      await tester.pumpAndSettle();
      expect(find.byType(MoveScreen), findsOneWidget);
      expect(tester.takeException(), null);
      handle.dispose();
    });
  });

  group('the move screen, when', () {
    const bring = 'Bring everything over', open = 'Open the new sigcord';
    late _Out out;
    Future<void> screen(WidgetTester tester, UpdateWatcher w) async {
      tall(tester);
      out = _Out();
      await tester.pumpWidget(MaterialApp(home: MoveScreen(updates: w, out: out)));
      await tester.pumpAndSettle();
    }

    Future<void> back(WidgetTester tester) async {
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pumpAndSettle();
    }

    Finder button(String label) => find.widgetWithText(FilledButton, label);
    bool enabled(WidgetTester tester, String label) =>
        tester.widget<ButtonStyleButton>(find.ancestor(of: find.text(label).last, matching: find.byWidgetPredicate((w) => w is ButtonStyleButton))).enabled;

    testWidgets('the new one isn’t linked yet, then it is: link first, then bring everything over', (tester) async {
      final (w, n) = old(fromPlay);
      await w.beside.start();
      await screen(tester, w);
      expect((enabled(tester, open), enabled(tester, bring)), (true, false));
      expect(find.textContaining('Nothing changes here yet: this copy keeps working.'), findsOneWidget);
      n.says = {'linked': false, 'waiting': true, 'same': true};
      await back(tester);
      expect(find.text('Linked'), findsOneWidget);
      expect(button(open), findsNothing);
      expect(enabled(tester, bring), true);
      await tester.tap(button(bring));
      await tester.pumpAndSettle();
      expect(out.asked, 1);
    });

    testWidgets('the new one is linked to another account: nothing goes to it', (tester) async {
      final (w, n) = old(fromPlay);
      n.says = {'linked': false, 'waiting': true, 'same': false};
      await screen(tester, w);
      expect(find.textContaining('linked to another Signal account'), findsOneWidget);
      expect(enabled(tester, bring), false);
    });

    testWidgets('the new one is in use already: how to start it over, or stop this one; then it goes on', (tester) async {
      final asked = nativeMove(tester);
      final (w, n) = old(fromPlay);
      n.says = {'linked': true, 'waiting': false};
      await screen(tester, w);
      expect(find.text('The new sigcord is set up already'), findsOneWidget);
      expect(find.textContaining('tap Storage, then Clear storage'), findsOneWidget);
      expect((enabled(tester, open), enabled(tester, bring)), (false, false));
      expect(find.text('Stop this copy now'), findsOneWidget);
      await tester.tap(find.text('App info of the new sigcord'));
      await tester.pump();
      expect(asked, ['info other']);
      // Cleared there, and back here.
      n.says = {'linked': false, 'waiting': false};
      await back(tester);
      expect(find.text('The new sigcord is set up already'), findsNothing);
      expect(enabled(tester, open), true);
    });

    testWidgets('it doesn’t answer: what it refused with stands', (tester) async {
      final (w, n) = old({...fromPlay, 'refused': 'linked'});
      n.says = null;
      await screen(tester, w);
      expect(find.text('The new sigcord is set up already'), findsOneWidget);
    });

    testWidgets('it’s not here, then installed; uninstalled half-way, then again', (tester) async {
      final (w, n) = old(absent);
      await tester.runAsync(w.beside.start);
      await screen(tester, w);
      expect(enabled(tester, open), false);
      expect(find.textContaining('It isn’t on this phone. Install it where you got it'), findsOneWidget);
      n.moveState_ = fromPlay;
      MoveNative.changed.say();
      await tester.pumpAndSettle();
      expect(enabled(tester, open), true);
      n.moveState_ = absent;
      MoveNative.changed.say();
      await tester.pumpAndSettle();
      expect(find.textContaining('It isn’t on this phone any more'), findsOneWidget);
      expect((enabled(tester, open), enabled(tester, bring)), (false, false));
    });

    testWidgets('the new one is too old to take anything: update it first', (tester) async {
      final asked = nativeMove(tester);
      final (w, n) = old({...fromPlay, 'takes': false});
      await screen(tester, w);
      expect(find.text('Update the new app'), findsOneWidget);
      expect(enabled(tester, open), false);
      expect(n.asked, isNot(contains('new state?')), reason: 'it couldn’t answer');
      await tester.tap(find.text('Open Google Play'));
      await tester.pump();
      expect(asked, ['store']);
    });

    testWidgets('App lock is on here: it says it doesn’t come along', (tester) async {
      final (w, _) = old(fromPlay);
      await screen(tester, w);
      expect(find.textContaining('App lock doesn’t come along'), findsNothing);
      expect(find.textContaining(staysBehind), findsOneWidget);
      AppLock.instance.view = const {'on': true};
      addTearDown(() => AppLock.instance.view = const {});
      await tester.pumpWidget(const SizedBox());
      await screen(tester, w);
      expect(find.textContaining('App lock doesn’t come along'), findsOneWidget);
    });
  });

  testWidgets('Google Play’s build: Updates says Play, and opens its page', (tester) async {
    var opened = 0;
    Widget tile(String flavour) {
      final w = old(const {}, flavour: flavour).$1;
      return MaterialApp(home: Scaffold(body: AutoUpdateTile(updates: w, store: () async => ++opened > 0)));
    }

    await tester.pumpWidget(tile('play'));
    expect(find.text('From Google Play'), findsOneWidget);
    expect(find.text('Install updates automatically'), findsNothing);
    await tester.tap(find.text('Updates'));
    expect(opened, 1);
    await tester.pumpWidget(tile('direct'));
    expect(find.text('Updates'), findsNothing, reason: 'not watching the group');
  });
}
