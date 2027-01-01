// The language the app's words are in (lib/language.dart), with core's real
// answers: its host build is a debug one, which has the made-up language.

import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/language.dart';
import 'package:signal_guilds/pure.dart';

const madeUp = 'en-XA';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  late Directory dir;
  final told = <String>[];

  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-language');
    told.clear();
    binding.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/notify'), (call) async {
      told.add(call.method);
      return null;
    });
    Pure.startLanguage(dir.path, ['en-US']);
    AppLanguage.instance.load(dir.path);
  });
  tearDown(() {
    AppLanguage.instance.choose('en');
    binding.platformDispatcher.clearLocalesTestValue();
    dir.deleteSync(recursive: true);
  });

  /// Everything drawn as text, and every label a screen reader has.
  Iterable<String> texts(WidgetTester t) => t.widgetList<Text>(find.byType(Text)).map((w) => w.data ?? '');

  testWidgets('a row in Settings, which opens the choices', (t) async {
    await t.pumpWidget(MaterialApp(
      home: Builder(
        builder: (context) => Scaffold(
          body: TextButton(
            onPressed: () => showModalBottomSheet<void>(context: context, builder: (_) => const LanguageTile()),
            child: const Text('open'),
          ),
        ),
      ),
    ));
    await t.tap(find.text('open'));
    await t.pumpAndSettle();
    expect(find.text('The same as the system'), findsOneWidget);
    await t.tap(find.byKey(const ValueKey('settings-language')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('language-$madeUp')));
    await t.pumpAndSettle();
    expect(AppLanguage.instance.code, madeUp);
  });

  testWidgets('made up: nothing bare in Appearance', (t) async {
    await t.pumpWidget(const MaterialApp(home: Scaffold(body: SingleChildScrollView(child: AppearancePicker()))));
    expect(texts(t), contains('Nested Light'));
    AppLanguage.instance.choose(madeUp);
    await t.pump();
    final now = texts(t).toList();
    expect(now.length, greaterThan(8));
    for (final s in now) {
      expect(s, allOf(startsWith('['), endsWith(']')));
    }
    expect(told, ['words'], reason: "the phone holds its notifications' buttons for us");
    // Kept, over what the phone asks for; and the system's again.
    expect(Pure.startLanguage(dir.path, ['en-US']), madeUp);
    AppLanguage.instance.choose(null);
    await t.pump();
    expect(texts(t), contains('Nested Light'));
  });

  testWidgets("the phone's languages change while the app is open", (t) async {
    await t.pumpWidget(const MaterialApp(home: Scaffold(body: SingleChildScrollView(child: AppearancePicker()))));
    binding.platformDispatcher.localesTestValue = const [Locale('en', 'XA'), Locale('en', 'US')];
    await t.pump();
    expect(AppLanguage.instance.code, madeUp);
    expect(texts(t), everyElement(startsWith('[')));
    // None for a moment, as Android says on its way out: as it was.
    binding.platformDispatcher.localesTestValue = const [];
    await t.pump();
    expect(AppLanguage.instance.code, madeUp);
    binding.platformDispatcher.localesTestValue = const [Locale('en', 'US')];
    await t.pump();
    expect(AppLanguage.instance.code, 'en');
  });

  testWidgets('the picker shows what there is, by its own name', (t) async {
    await t.pumpWidget(const MaterialApp(home: Scaffold(body: LanguagePicker())));
    expect(find.text('English'), findsOneWidget);
    await t.tap(find.byKey(const ValueKey('language-$madeUp')));
    await t.pump();
    expect(AppLanguage.instance.choices['choice'], madeUp);
    expect(find.byIcon(Icons.check_rounded), findsOneWidget);
  });

  /// Words asked of core once are kept in one place, which `forget` empties:
  /// a `??=` of its own would keep the old language.
  test('Pure keeps no words of its own', () {
    final kept = RegExp(r'^  static (?:Map<[^;]*|String)\? _\w+;', multiLine: true).allMatches(File('lib/pure.dart').readAsStringSync());
    expect(kept.map((m) => m[0]), isEmpty, reason: 'use Pure._once');
  });
}
