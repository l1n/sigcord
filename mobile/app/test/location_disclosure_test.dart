// The friend map's location questions, in Google Play's order: while-in-use
// first, then our background disclosure, then the system's "Allow all the
// time"; saying no keeps sharing while open. And Play builds offering the
// demo on the first screen, for reviewers.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/location_disclosure.dart';
import 'package:signal_guilds/main.dart' show StartScreen, demoOnStartScreen;

import 'friend_map_test.dart' show FakeSource, enabledView;

/// The phone's permissions, and every question asked of it, in order.
class FakePhone {
  FakePhone({this.fine = false, this.background = false, this.allows = true});
  bool fine, background;

  /// What the person answers in the system's prompts.
  bool allows;
  final log = <String>[];

  Future<Map<String, dynamic>> state() async {
    log.add('state');
    return {'precise': fine, 'coarse': fine, 'background': background};
  }

  Future<bool> ask(String which) async {
    log.add('ask $which');
    if (allows) which == 'foreground' ? fine = true : background = true;
    return allows;
  }
}

/// A button that runs [askForLocation]; its answer lands in [result].
Widget harness(FakePhone phone, Completer<bool> result, {bool demo = false}) => MaterialApp(
      home: Builder(
        builder: (context) => Scaffold(
          body: Center(
            child: TextButton(
              onPressed: () async => result.complete(await askForLocation(context, demo: demo, state: phone.state, ask: phone.ask, ios: false)),
              child: const Text('Share'),
            ),
          ),
        ),
      ),
    );

void main() {
  final disclosure = find.byType(BackgroundLocationDisclosure);
  final whileOpen = find.text('Your location, while you use the app');

  testWidgets('in order: while in use, then the disclosure, then all the time', (tester) async {
    final phone = FakePhone();
    final result = Completer<bool>();
    await tester.pumpWidget(harness(phone, result));
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    // First the while-in-use explanation; nothing asked yet, no disclosure.
    expect(whileOpen, findsOneWidget);
    expect(disclosure, findsNothing);
    expect(phone.log, ['state']);
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    // Android's while-in-use prompt came and went; now our screen, and
    // nothing about the background has been asked.
    expect(phone.log, ['state', 'ask foreground', 'state']);
    expect(disclosure, findsOneWidget);
    expect(find.text(backgroundLocationSentence), findsOneWidget);
    expect(find.text('Next, Android asks: choose “Allow all the time”.'), findsOneWidget);
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    expect(phone.log, ['state', 'ask foreground', 'state', 'ask background']);
    expect(disclosure, findsNothing);
    expect(await result.future, isTrue);
    expect(phone.background, isTrue);
  });

  testWidgets('Not now on the disclosure: no background question, sharing still starts', (tester) async {
    final phone = FakePhone(fine: true);
    final result = Completer<bool>();
    await tester.pumpWidget(harness(phone, result));
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    // While-in-use already allowed: straight to the disclosure.
    expect(whileOpen, findsNothing);
    expect(disclosure, findsOneWidget);
    await tester.tap(find.text('Not now'));
    await tester.pumpAndSettle();
    expect(phone.log, ['state']);
    expect(await result.future, isTrue, reason: 'foreground-only sharing goes on');
  });

  testWidgets('leaving the disclosure with back is not consent', (tester) async {
    final phone = FakePhone(fine: true);
    final result = Completer<bool>();
    await tester.pumpWidget(harness(phone, result));
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    expect(disclosure, findsOneWidget);
    await tester.binding.handlePopRoute(); // Android's back
    await tester.pumpAndSettle();
    expect(disclosure, findsNothing);
    expect(phone.log, ['state']);
    expect(await result.future, isTrue);
  });

  testWidgets('no to while-in-use: nothing asked, no disclosure, no sharing', (tester) async {
    final phone = FakePhone();
    final result = Completer<bool>();
    await tester.pumpWidget(harness(phone, result));
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Not now'));
    await tester.pumpAndSettle();
    expect(phone.log, ['state']);
    expect(disclosure, findsNothing);
    expect(await result.future, isFalse);
  });

  testWidgets('Android’s prompt refused: no disclosure, no sharing', (tester) async {
    final phone = FakePhone(allows: false);
    final result = Completer<bool>();
    await tester.pumpWidget(harness(phone, result));
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    expect(phone.log, ['state', 'ask foreground']);
    expect(disclosure, findsNothing);
    expect(await result.future, isFalse);
  });

  testWidgets('all allowed already: nothing shown', (tester) async {
    final phone = FakePhone(fine: true, background: true);
    final result = Completer<bool>();
    await tester.pumpWidget(harness(phone, result));
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    expect(disclosure, findsNothing);
    expect(await result.future, isTrue);
    expect(phone.log, ['state']);
  });

  testWidgets('Android 9 and older: one grant covers both, so the disclosure comes first', (tester) async {
    // Before Android 10 the background needs no grant of its own.
    for (final agree in [true, false]) {
      final phone = FakePhone(background: true);
      final result = Completer<bool>();
      await tester.pumpWidget(harness(phone, result));
      await tester.tap(find.text('Share'));
      await tester.pumpAndSettle();
      expect(whileOpen, findsNothing);
      expect(disclosure, findsOneWidget);
      expect(find.text('Next, Android asks: choose “Allow”.'), findsOneWidget);
      final button = find.text(agree ? 'Continue' : 'Not now');
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(phone.log, agree ? ['state', 'ask foreground'] : ['state']);
      expect(await result.future, agree);
    }
  });

  testWidgets('the disclosure says what Play asks, and nothing else', (tester) async {
    // Tall enough that the whole list is built.
    tester.view.physicalSize = const Size(1080, 6000);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const MaterialApp(home: BackgroundLocationDisclosure(demo: false, ios: false)));
    // Play's own sentence pattern, with "location" and "closed or not in use".
    expect(backgroundLocationSentence, startsWith('sigcord collects location data to enable '));
    expect(backgroundLocationSentence, endsWith(' even when the app is closed or not in use.'));
    expect(backgroundLocationSentence, contains('friend map'));
    final all = tester.widgetList<Text>(find.byType(Text)).map((t) => t.data ?? '').join('\n');
    for (final words in [
      'end-to-end encrypted through Signal',
      'Open-Meteo',
      'OpenFreeMap',
      'Sharing your location',
      'Sharing still works while sigcord is open'
    ]) {
      expect(all, contains(words));
    }
    expect(all, isNot(contains('demo')));
    // The demo says its location stays on the phone; iOS names its own button.
    await tester.pumpWidget(const MaterialApp(home: BackgroundLocationDisclosure(demo: true, ios: true)));
    final demo = tester.widgetList<Text>(find.byType(Text)).map((t) => t.data ?? '').join('\n');
    expect(demo, contains('your location stays on this phone'));
    expect(demo, contains('Change to Always Allow'));
  });

  group('on the map', () {
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    late FakePhone phone;
    setUp(() {
      phone = FakePhone();
      FriendMapHub.demoLocation = false;
      messenger.setMockMethodCallHandler(Whereabouts.ch, (call) async {
        switch (call.method) {
          case 'state':
            return phone.state();
          case 'ask':
            return phone.ask((call.arguments as Map)['which'] as String);
        }
        return null;
      });
    });
    tearDown(() => messenger.setMockMethodCallHandler(Whereabouts.ch, null));

    Future<FakeSource> openTrip(WidgetTester tester) async {
      tester.view.physicalSize = const Size(1080, 2200);
      tester.view.devicePixelRatio = 2.5;
      addTearDown(tester.view.reset);
      final src = FakeSource(enabledView(), people: [
        {'aci': 'ada', 'name': 'Ada'}
      ]);
      await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      await tester.tap(find.byKey(const ValueKey('map-pin-ada')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('map-card-more')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('On My Way'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Start'));
      await tester.pumpAndSettle();
      return src;
    }

    testWidgets('On My Way in the demo: the questions come first, then the trip', (tester) async {
      final src = await openTrip(tester);
      expect(whileOpen, findsOneWidget);
      expect(src.calls.any((c) => c.$1 == 'map_start_trip'), isFalse, reason: 'nothing starts before the questions');
      await tester.tap(find.text('Continue'));
      await tester.pumpAndSettle();
      expect(disclosure, findsOneWidget);
      await tester.scrollUntilVisible(find.text('This is the demo'), 200,
          scrollable: find.descendant(of: disclosure, matching: find.byType(Scrollable)).first);
      await tester.tap(find.text('Continue'));
      await tester.pumpAndSettle();
      expect(phone.log, ['state', 'ask foreground', 'state', 'ask background']);
      expect(src.calls.where((c) => c.$1 == 'map_start_trip').single.$2['to'], ['ada']);
      expect(FriendMapHub.demoLocation, isTrue, reason: 'the demo may now read the location');
      await tester.pumpWidget(const SizedBox());
      await tester.pump(const Duration(seconds: 7));
    });

    testWidgets('On My Way refused at the first question: no trip, no location', (tester) async {
      final src = await openTrip(tester);
      await tester.tap(find.text('Not now'));
      await tester.pumpAndSettle();
      expect(src.calls.any((c) => c.$1 == 'map_start_trip'), isFalse);
      expect(FriendMapHub.demoLocation, isFalse);
      expect(phone.log, ['state']);
      await tester.pumpWidget(const SizedBox());
      await tester.pump(const Duration(seconds: 7));
    });
  });

  test('the demo is on the first screen in development and Play builds only', () {
    expect(demoOnStartScreen(release: false), isTrue);
    expect(demoOnStartScreen(release: false, flavor: 'direct'), isTrue);
    expect(demoOnStartScreen(release: true, flavor: 'play'), isTrue);
    expect(demoOnStartScreen(release: true, flavor: 'direct'), isFalse);
    expect(demoOnStartScreen(release: true), isFalse);
  });

  testWidgets('a Play release build: link first, then Try the demo server', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: StartScreen(release: true, flavor: 'play')));
    final link = find.text('Link your Signal account'), demo = find.text('Try the demo server');
    expect(link, findsOneWidget);
    expect(demo, findsOneWidget);
    expect(tester.getTopLeft(link).dy, lessThan(tester.getTopLeft(demo).dy));
    expect(find.textContaining('No Signal account needed'), findsOneWidget);
    await tester.pumpWidget(const MaterialApp(home: StartScreen(release: true, flavor: 'direct')));
    expect(find.text('Link your Signal account'), findsOneWidget);
    expect(find.text('Try the demo server'), findsNothing);
  });
}
