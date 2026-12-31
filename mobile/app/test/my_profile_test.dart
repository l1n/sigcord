// "My profile". The native library isn't loaded under `flutter test`: core's
// commands are faked with the JSON they return (guild-ffi tests the real
// ones, Signal's rules included).
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/my_profile.dart';
import 'package:signal_guilds/native.dart' show NativeError;

/// A 1×1 PNG, for pictures the tests show.
const dot = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

void main() {
  test('the crop is the square the viewer shows', () {
    // 1600 × 900 covering a 300 square: 533⅓ × 300, centred.
    const w = 1600 * 300 / 900;
    var c = cropOf(width: 1600, height: 900, viewport: 300, scale: 1, tx: -(w - 300) / 2, ty: 0);
    expect(c['x'], closeTo((1 - 900 / 1600) / 2, 1e-9));
    expect((c['y'], c['size']), (0.0, 1.0));
    // Moved all the way left, then right.
    expect(cropOf(width: 1600, height: 900, viewport: 300, scale: 1, tx: 0, ty: 0)['x'], 0);
    expect(cropOf(width: 1600, height: 900, viewport: 300, scale: 1, tx: -(w - 300), ty: 0)['x'], closeTo(1 - 900 / 1600, 1e-9));
    // Zoomed in twice, at the bottom right: half the short side.
    c = cropOf(width: 1600, height: 900, viewport: 300, scale: 2, tx: -(2 * w - 300), ty: -300);
    expect(c['size'], 0.5);
    expect(c['x'], closeTo(1 - 450 / 1600, 1e-9));
    expect(c['y'], closeTo(0.5, 1e-9));
    // Dragged past the edge: held inside.
    c = cropOf(width: 800, height: 800, viewport: 300, scale: 1, tx: 50, ty: -900);
    expect((c['x'], c['y']), (0.0, 0.0));
  });

  testWidgets('the form loads, saves what was typed, and shows Signal’s rules', (tester) async {
    final calls = <(String, Map<String, dynamic>)>[];
    Object? refuse;
    var saved = 0;
    Future<dynamic> core(String m, [Map<String, dynamic> p = const {}]) async {
      calls.add((m, p));
      switch (m) {
        case 'my_profile':
          return {'given_name': 'Ada', 'family_name': '', 'about': 'Engines', 'about_emoji': '⚙️', 'has_avatar': true};
        case 'avatar':
          return dot;
        case 'set_my_profile':
          if (refuse != null) throw refuse;
          return null;
      }
      return null;
    }

    await tester.pumpWidget(MaterialApp(home: MyProfileScreen(call: core, me: 'a' * 36, onSaved: () => saved++)));
    await tester.pumpAndSettle();
    expect(find.text('Ada'), findsOneWidget);
    expect(find.text('Engines'), findsOneWidget);
    expect(calls.map((c) => c.$1), ['my_profile', 'own_username', 'avatar']);
    expect(find.text('Change photo'), findsOneWidget);

    // Signal's rule comes back from core and shows; nothing closes.
    // The last name is the second field.
    await tester.enterText(find.byType(TextField).at(1), 'Lovelace');
    refuse = NativeError('About is too long: Signal allows 140 characters.');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('About is too long: Signal allows 140 characters.'), findsOneWidget);
    expect(saved, 0);

    // Remove the photo and save.
    refuse = null;
    await tester.tap(find.text('Remove photo'));
    await tester.pump();
    expect(find.text('The photo will be removed when you save.'), findsOneWidget);
    expect(find.text('Add photo'), findsOneWidget);
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(calls.last.$1, 'set_my_profile');
    expect(calls.last.$2, {
      'given_name': 'Ada',
      'family_name': 'Lovelace',
      'about': 'Engines',
      'about_emoji': '⚙️',
      'photo': {'kind': 'remove'},
    });
    expect(saved, 1);
  });

  testWidgets('no first name, no saving; names stop at 26 characters', (tester) async {
    Future<dynamic> core(String m, [Map<String, dynamic> p = const {}]) async =>
        m == 'my_profile' ? {'given_name': 'Ada', 'family_name': '', 'about': '', 'about_emoji': '', 'has_avatar': false} : null;
    await tester.pumpWidget(MaterialApp(home: MyProfileScreen(call: core, me: 'a' * 36)));
    await tester.pumpAndSettle();
    final save = find.widgetWithText(TextButton, 'Save');
    expect(tester.widget<TextButton>(save).onPressed, isNotNull);
    await tester.enterText(find.text('Ada'), '  ');
    await tester.pump();
    expect(tester.widget<TextButton>(save).onPressed, isNull);
    await tester.enterText(find.byType(TextField).first, 'x' * 30);
    await tester.pump();
    expect(find.text('x' * 26), findsOneWidget);
    expect(find.text('26/26'), findsOneWidget);
  });

  testWidgets('a picked photo is cropped, previewed, and sent with its square', (tester) async {
    final calls = <(String, Map<String, dynamic>)>[];
    Future<dynamic> core(String m, [Map<String, dynamic> p = const {}]) async {
      calls.add((m, p));
      switch (m) {
        case 'my_profile':
          return {'given_name': 'Ada', 'family_name': '', 'about': '', 'about_emoji': '', 'has_avatar': false};
        case 'photo_open':
          return {'width': 1200, 'height': 600, 'preview': dot};
        case 'photo_prepare':
          return dot;
      }
      return null;
    }

    await tester.pumpWidget(MaterialApp(home: MyProfileScreen(call: core, me: 'a' * 36, pickPhoto: () async => '/picked/wide.png')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add photo'));
    await tester.pumpAndSettle();
    expect(find.text('Move and scale'), findsOneWidget);
    await tester.tap(find.text('Use photo'));
    await tester.pumpAndSettle();

    final prepare = calls.firstWhere((c) => c.$1 == 'photo_prepare').$2;
    expect(prepare['path'], '/picked/wide.png');
    final crop = prepare['crop'] as Map<String, double>;
    // Untouched: the largest square, centred.
    expect(crop['size'], 1.0);
    expect(crop['x'], closeTo(0.25, 1e-6));
    expect(crop['y'], 0.0);
    expect(find.text('Change photo'), findsOneWidget);

    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(calls.last.$1, 'set_my_profile');
    expect(calls.last.$2['photo'], {'kind': 'set', 'path': '/picked/wide.png', 'crop': crop});
  });

  testWidgets('a photo that couldn\'t be picked says why', (tester) async {
    Future<dynamic> core(String m, [Map<String, dynamic> p = const {}]) async =>
        m == 'my_profile' ? {'given_name': 'Ada', 'family_name': '', 'about': '', 'about_emoji': '', 'has_avatar': false} : null;
    await tester.pumpWidget(MaterialApp(home: MyProfileScreen(call: core, me: 'a' * 36, pickPhoto: () async => throw 'No room for the copy')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add photo'));
    await tester.pumpAndSettle();
    expect(find.text('No room for the copy'), findsOneWidget);
  });
}
