// Every step of the way in (lib/entry/view.dart), as core says it
// (guild_core::entry): all of it can be read and pressed on small phones, on
// their side, and with the largest text; a screen reader hears it in order;
// and the picture that moves stops when it should.

import 'dart:io';

import 'package:flutter/foundation.dart' show debugDefaultTargetPlatformOverride;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show ByteData, FontLoader;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/entry/moving.dart';
import 'package:signal_guilds/entry/view.dart';
import 'package:signal_guilds/pure.dart';

import 'screen_reader.dart';

const _steps = [
  'welcome', 'which', 'computer_send', 'computer_point', 'photo_take', 'photo_point', 'other_phone', 'only', 'no_signal', //
  'hello', 'help', 'not_valid', 'lost', 'ran_out', 'no_room', 'no_number', 'offline', 'failed',
];
const _code = 'sgnl://linkdevice?uuid=0123456789abcdef0123456789abcdef&pub_key=BQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&capabilities=backup5';

Map<String, dynamic> _facts(String on) =>
    {'on': on, 'demo': true, 'way': 'photo_point', 'name': 'Robin', 'history': true, 'error': 'the server said 418, which nobody expected'};

Widget _step(String at, {String on = 'android', void Function(Map<String, dynamic>)? onGo, int? until}) => MaterialApp(
      home: EntryView(
        screen: Pure.entryScreen(at, _facts(on)),
        onGo: onGo ?? (_) {},
        onBack: () {},
        url: _code,
        until: until ?? DateTime.now().millisecondsSinceEpoch + 60000,
        menu: [(label: 'Debug log', onTap: () {})],
      ),
    );

void _phone(WidgetTester t, Size size, {double text = 1, bool dark = false}) {
  t.view
    ..physicalSize = size
    ..devicePixelRatio = 1;
  t.platformDispatcher
    ..textScaleFactorTestValue = text
    ..platformBrightnessTestValue = dark ? Brightness.dark : Brightness.light;
  addTearDown(() {
    t.view.reset();
    t.platformDispatcher
      ..clearTextScaleFactorTestValue()
      ..clearPlatformBrightnessTestValue();
  });
}

/// Words wider than the room they have: broken in two, or cut off.
List<String> _broken(WidgetTester t) => [
      for (final p in t.renderObjectList<RenderParagraph>(find.byType(RichText)))
        if (p.didExceedMaxLines || p.getMinIntrinsicWidth(double.infinity) > p.size.width + .5) '"${p.text.toPlainText()}" in ${p.size.width}',
    ];

void main() {
  // A phone's letters: the tests' own are all as wide as they're tall, and
  // no word would fit.
  setUpAll(() async {
    final roboto = FontLoader('Roboto');
    for (final weight in ['Regular', 'Medium', 'Bold', 'Black']) {
      final bytes = File('${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts/Roboto-$weight.ttf').readAsBytesSync();
      roboto.addFont(Future.value(ByteData.sublistView(bytes)));
    }
    await roboto.load();
  });

  for (final (name, size, text) in [
    ('an ordinary phone', const Size(393, 852), 1.0),
    ('a phone 360 wide', const Size(360, 740), 1.0),
    ('a phone 360 wide, larger text', const Size(360, 740), 1.5),
    // Android's largest, and iOS's largest accessibility text (about).
    ('a phone 360 wide, Android’s largest text', const Size(360, 740), 2.0),
    ('a small phone with iOS’s largest text', const Size(320, 568), 3.1),
    ('a phone on its side', const Size(740, 360), 1.0),
    ('a phone on its side, Android’s largest text', const Size(740, 360), 2.0),
    ('a tablet', const Size(820, 1180), 1.0),
  ]) {
    testWidgets('every step can be read and pressed on $name', (t) async {
      for (final on in ['android', 'ios']) {
        for (final at in _steps) {
          _phone(t, size, text: text, dark: on == 'ios');
          final went = <String>[];
          await t.pumpWidget(_step(at, on: on, onGo: (g) => went.add(g['do'] as String)));
          await t.pump(const Duration(seconds: 1));
          expect(t.takeException(), null, reason: '$at on $on');
          expect(_broken(t), isEmpty, reason: '$at on $on');
          final s = Pure.entryScreen(at, _facts(on));
          final buttons = [
            for (final b in ['main', 'other', 'link'])
              if (s[b] != null) s[b] as Map,
            for (final c in s['choices'] as List) {'label': (c as Map)['title'], 'go': c['go']},
          ];
          for (final b in buttons) {
            final f = find.text(b['label'] as String);
            await t.ensureVisible(f);
            await t.pump();
            expect(f.hitTestable(), findsOneWidget, reason: '$at on $on: ${b['label']}');
            await t.tap(f);
          }
          expect(went, [for (final b in buttons) (b['go'] as Map)['do']], reason: '$at on $on');
          await t.pumpWidget(const SizedBox());
        }
      }
    });
  }

  testWidgets('where to tap: two and two, and one under the other before words break', (t) async {
    Future<Set<double>> columns(Size size, double text) async {
      _phone(t, size, text: text);
      await t.pumpWidget(_step('computer_point'));
      final steps = Pure.entryScreen('computer_point', _facts('android'))['steps'] as List;
      final left = {
        for (final (i, _) in steps.indexed) t.getTopLeft(find.text('${i + 1}')).dx,
      };
      await t.pumpWidget(const SizedBox());
      return left;
    }

    expect(await columns(const Size(360, 740), 1), hasLength(2));
    expect(await columns(const Size(360, 740), 1.5), hasLength(1));
    expect(await columns(const Size(320, 568), 1), hasLength(2));
    expect(await columns(const Size(320, 568), 3.1), hasLength(1));
  });

  group('read aloud', () {
    testWidgets('nothing is wrong with any step', (t) async {
      final reading = t.ensureSemantics();
      _phone(t, const Size(393, 852));
      for (final on in ['android', 'ios']) {
        for (final at in _steps) {
          await t.pumpWidget(_step(at, on: on));
          await t.pump(const Duration(seconds: 1));
          expect(wrong(t), isEmpty, reason: '$at on $on');
        }
      }
      reading.dispose();
    });

    testWidgets('the picture once, then each step as one sentence, in order', (t) async {
      final reading = t.ensureSemantics();
      _phone(t, const Size(393, 1400));
      await t.pumpWidget(_step('computer_point'));
      await t.pump();
      final lines = heardLines(t);
      int at(String s) {
        final i = lines.indexWhere((l) => l.contains(s));
        expect(i, isNonNegative, reason: '$s isn’t read, in $lines');
        expect(lines.where((l) => l.contains(s)), hasLength(1), reason: '$s is read once');
        return i;
      }

      final s = Pure.entryScreen('computer_point', _facts('android'));
      final scene = Pure.entryScene('computer', 1);
      final order = [
        at(scene['describes'] as String),
        at(s['title'] as String),
        for (final step in s['steps'] as List) at((step as Map)['aloud'] as String),
        at('Open Signal |'),
      ];
      expect(order, orderedEquals([...order]..sort()));
      for (final p in scene['phases'] as List) {
        expect(lines.any((l) => l.contains((p as Map)['says'] as String)), false, reason: 'its captions change by themselves');
      }
      // Round and round, and nothing in the tree changes for it.
      for (var i = 0; i < 30; i++) {
        await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
        await t.pump(const Duration(milliseconds: 34));
      }
      expect(heardLines(t), lines);
      reading.dispose();
    });

    testWidgets('the time left is said four times, not every second', (t) async {
      final said = <String>{};
      final until = DateTime(2026).millisecondsSinceEpoch;
      for (var ms = 90000; ms >= -5000; ms -= 1000) {
        said.add(Pure.entryLeft(until, until - ms)['aloud'] as String);
      }
      expect(said.length, lessThanOrEqualTo(4));
      final reading = t.ensureSemantics();
      await t.pumpWidget(_step('photo_point', until: DateTime.now().millisecondsSinceEpoch + 70000));
      final before = [for (final l in heardLines(t)) if (said.any(l.contains)) l];
      expect(before, hasLength(1));
      await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 1200)));
      await t.pump(const Duration(seconds: 1));
      expect([for (final l in heardLines(t)) if (said.any(l.contains)) l], before);
      reading.dispose();
    });
  });

  group('the picture that moves', () {
    MovingPictureState state(WidgetTester t) => t.state(find.byType(MovingPicture, skipOffstage: false));

    testWidgets('plays from where they are, and its words go along', (t) async {
      await t.pumpWidget(_step('photo_point'));
      expect(state(t).scene.phases, hasLength(2), reason: 'the photo is taken by now');
      expect(state(t).playing, true);
      expect(find.text(state(t).scene.phases[0].says), findsOneWidget);
    });

    testWidgets('stops behind another screen, in the background, and when scrolled away', (t) async {
      _phone(t, const Size(320, 480), text: 2);
      await t.pumpWidget(_step('computer_send'));
      expect(state(t).playing, true);
      final context = t.element(find.byType(EntryView));
      Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => const Scaffold()));
      await t.pump();
      await t.pump(const Duration(seconds: 1));
      expect(state(t).playing, false);
      Navigator.of(context).pop();
      await t.pump();
      await t.pump(const Duration(seconds: 1));
      expect(state(t).playing, true);

      for (final s in [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]) {
        t.binding.handleAppLifecycleStateChanged(s);
      }
      expect(state(t).playing, false);
      for (final s in [AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]) {
        t.binding.handleAppLifecycleStateChanged(s);
      }
      await t.pump();
      expect(state(t).playing, true);

      await t.drag(find.byType(SingleChildScrollView), const Offset(0, -5000));
      await t.pump();
      final frame = state(t).frame.value;
      await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 200)));
      await t.pump(const Duration(milliseconds: 100));
      expect(state(t).frame.value, frame, reason: 'nobody sees it');
    });

    testWidgets('with Reduce Motion it stands still, and a tap shows the next', (t) async {
      t.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(disableAnimations: true, reduceMotion: true);
      addTearDown(t.platformDispatcher.clearAccessibilityFeaturesTestValue);
      await t.pumpWidget(_step('computer_send'));
      final s = state(t);
      expect((s.still, s.playing), (true, false));
      for (final (i, p) in s.scene.phases.indexed) {
        expect(s.phase.value, i);
        expect(find.text(p.says), findsOneWidget);
        await t.tap(find.text(p.says));
        await t.pump();
      }
      expect(s.phase.value, 0, reason: 'and round again');
      await t.pumpWidget(_step('hello'));
      expect(t.hasRunningAnimations, false);
    });

    testWidgets('iOS’s Reduce Motion alone is enough', (t) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
      t.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(reduceMotion: true);
      addTearDown(t.platformDispatcher.clearAccessibilityFeaturesTestValue);
      await t.pumpWidget(_step('computer_send', on: 'ios'));
      final still = state(t).still;
      debugDefaultTargetPlatformOverride = null;
      expect(still, true);
    });
  });
}
