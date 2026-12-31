// Themes: the picker recolours the app at once and the choice is kept on
// the device. The token values themselves are checked against the
// desktop's by apps/desktop/src/theme.rs's tests.
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/main.dart';
import 'package:signal_guilds/theme.dart';

double _luminance(Color c) {
  double ch(int v) {
    final s = v / 255;
    return s <= 0.03928 ? s / 12.92 : math.pow((s + 0.055) / 1.055, 2.4).toDouble();
  }

  return 0.2126 * ch((c.r * 255).round()) + 0.7152 * ch((c.g * 255).round()) + 0.0722 * ch((c.b * 255).round());
}

double _contrast(Color a, Color b) {
  final x = _luminance(a), y = _luminance(b);
  return (math.max(x, y) + 0.05) / (math.min(x, y) + 0.05);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late Directory dir;
  setUp(() => dir = Directory.systemTemp.createTempSync('sg-appearance'));
  tearDown(() {
    // Back to the app's own look, saving nothing.
    Appearance.instance.load(null);
    dir.deleteSync(recursive: true);
  });

  testWidgets('picking a theme recolours the app at once and is kept', (tester) async {
    final file = File('${dir.path}/appearance.json');
    Appearance.instance.load(file);
    await tester.pumpWidget(const SignalGuildsApp());
    // The picker's own title: the start screen behind it has its own look.
    Color title() => tester.widget<Text>(find.text('Appearance')).style!.color!;
    ThemeData theme() => Theme.of(tester.element(find.byType(StartScreen)));
    Color background() => theme().scaffoldBackgroundColor;
    // Nothing saved: the app's look before themes (Discord's Ash).
    expect(background(), ashPalette.chat);
    expect(theme().brightness, Brightness.dark);

    showAppearanceSettings(tester.element(find.byType(StartScreen)));
    await tester.pumpAndSettle();
    expect(title(), ashPalette.header);
    for (final c in Appearance.choices) {
      expect(find.byKey(ValueKey('theme-$c')), findsOneWidget);
    }
    await tester.tap(find.byKey(const ValueKey('theme-light')));
    await tester.pumpAndSettle();

    // Widgets that read Palette, and the Material theme under the rest.
    expect(title(), lightPalette.header);
    expect(background(), lightPalette.chat);
    expect(theme().brightness, Brightness.light);
    expect(theme().colorScheme.primary, lightPalette.accent);
    expect(jsonDecode(file.readAsStringSync()), {'theme': 'light'});

    // Nested: coral where Discord has blurple, ink behind the panes.
    await tester.tap(find.byKey(const ValueKey('theme-nested')));
    await tester.pumpAndSettle();
    expect(theme().colorScheme.primary, const Color(0xFFE8503A));
    expect(background(), nestedPalette.rail);
    expect(title(), nestedPalette.header);

    // What the next start reads.
    Appearance.instance.load(file);
    expect(Appearance.instance.choice, 'nested');
    expect(Palette.current, same(nestedPalette));
  });

  test('sync follows the system; an unknown or broken file falls back to Ash', () {
    expect(Appearance.resolve('system', Brightness.dark), same(darkPalette));
    expect(Appearance.resolve('system', Brightness.light), same(lightPalette));
    expect(Appearance.resolve('onyx', Brightness.light), same(onyxPalette));
    // The words the desktop saves too.
    expect(Appearance.choices, ['system', 'light', 'ash', 'dark', 'onyx', 'nested', 'nested-light']);
    final f = File('${dir.path}/appearance.json');
    Appearance.instance.load(f);
    expect(Appearance.instance.choice, 'ash');
    f.writeAsStringSync('{"theme": "midnight"}');
    Appearance.instance.load(f);
    expect(Appearance.instance.choice, 'ash');
    f.writeAsStringSync('not json');
    Appearance.instance.load(f);
    expect(Appearance.instance.choice, 'ash');
  });

  test('every theme reads: text 4.5:1 on its surfaces, text on the accent too', () {
    for (final p in palettes) {
      for (final bg in [p.chat, p.sidebar, p.modal]) {
        for (final fg in [p.text, p.header, p.muted]) {
          expect(_contrast(fg, bg), greaterThanOrEqualTo(4.5), reason: '${p.id}: $fg on $bg');
        }
      }
      expect(_contrast(p.link, p.chat), greaterThanOrEqualTo(4.5), reason: '${p.id} link');
      expect(_contrast(p.dangerText, p.chat), greaterThanOrEqualTo(4.5), reason: '${p.id} red text');
      expect(_contrast(p.onAccent, p.accent), greaterThanOrEqualTo(4.5), reason: '${p.id} on accent');
      expect(_contrast(Colors.white, p.danger), greaterThanOrEqualTo(4.5), reason: '${p.id} on red');
    }
  });

  testWidgets('a floating button is in the theme\'s own colour, not Material\'s purple', (tester) async {
    for (final p in palettes) {
      await tester.pumpWidget(MaterialApp(
          key: ValueKey(p.id),
          theme: buildTheme(p),
          home: Scaffold(floatingActionButton: FloatingActionButton.extended(onPressed: () {}, icon: const Icon(Icons.add), label: const Text('Create')))));
      final on = find.descendant(of: find.byType(FloatingActionButton), matching: find.byType(Material)).first;
      expect(tester.widget<Material>(on).color, p.accent, reason: p.id);
      expect(DefaultTextStyle.of(tester.element(find.text('Create'))).style.color, p.onAccent, reason: p.id);
    }
  });

  test('every theme keeps the look the app was made with across Flutter updates', () {
    for (final p in palettes) {
      final t = buildTheme(p);
      expect(t.useMaterial3, isTrue, reason: p.id);
      // Flutter 3.22's zoom, not newer Flutter's fade-forwards.
      expect(t.pageTransitionsTheme.builders[TargetPlatform.android], isA<ZoomPageTransitionsBuilder>(), reason: p.id);
      // Other platforms keep Flutter's own (Cupertino on iOS).
      expect(t.pageTransitionsTheme.builders[TargetPlatform.iOS], ThemeData.light().pageTransitionsTheme.builders[TargetPlatform.iOS],
          reason: p.id);
      expect(t.dialogTheme.backgroundColor, p.modal, reason: p.id);
    }
  });
}
