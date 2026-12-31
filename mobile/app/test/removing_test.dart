// The people still being taken out of Signal's groups, on the member list
// (removing.dart): core's words as they come, Try Again only where core
// offers it. guild-core tests who shows and when
// (crates/guild-core/tests/it/removals.rs).
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/members.dart' show MemberPanel;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/removing.dart';
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

Json members({Json? removing}) => {
      'sections': [
        {
          'title': 'Members',
          'members': [
            {'aci': 'ada', 'name': 'Ada', 'presence': 'online', 'sub_line': 'Moderator · sigcord'},
          ],
        },
      ],
      'roles': const [],
      if (removing != null) 'removing': removing,
    };

Json removing({String? retry = 'Try Again'}) => {
      'title': 'Still Being Removed',
      'people': [
        {'aci': 'zed', 'name': 'Zed', 'text': 'Still in the settings sync group, #general and #staff'},
        {'aci': 'kim', 'name': 'Kim', 'text': 'Making sure they’re out'},
      ],
      'more': 'and 2 more',
      'note': 'Signal didn’t take the change yet. sigcord keeps trying by itself.',
      if (retry != null) 'retry': retry,
    };

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return null;
  }
}

class _Store extends GuildStore {
  _Store(super.guild) {
    me = 'me';
    serverId = 'srv';
    tree = {'name': 'Night Owls'};
  }
}

const card = ValueKey('still-being-removed');
const again = ValueKey('retry-removals');

Future<void> _pump(WidgetTester tester, _Store store, {Key? key}) async {
  await tester.pumpWidget(MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: ThemeData(brightness: Palette.current.dark ? Brightness.dark : Brightness.light, colorSchemeSeed: Palette.accent),
    home: RepaintBoundary(key: key, child: Scaffold(backgroundColor: Palette.sidebar, body: MemberPanel(store: store))),
  ));
  await tester.pump();
}

/// The avatars' pending loads.
Future<void> done(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(seconds: 5));
}

void main() {
  for (final p in palettes) {
    testWidgets('core’s words show above the members, in ${p.id}', (tester) async {
      Palette.current = p;
      addTearDown(() => Palette.current = defaultPalette);
      final guild = _Guild();
      final store = _Store(guild)..members = members(removing: removing());
      await _pump(tester, store);
      for (final words in [
        'Still Being Removed',
        'Zed',
        'Still in the settings sync group, #general and #staff',
        'Kim',
        'and 2 more',
        'Signal didn’t take the change yet. sigcord keeps trying by itself.',
      ]) {
        expect(find.text(words), findsOneWidget, reason: words);
      }
      expect(tester.getBottomLeft(find.byKey(card)).dy, lessThan(tester.getTopLeft(find.text('Ada')).dy));
      await tester.tap(find.byKey(again));
      await tester.pump();
      expect(guild.calls.where((c) => c.$1 == 'retry_removals').map((c) => c.$2), [
        {'server': 'srv'}
      ]);
      await done(tester);
    });
  }

  testWidgets('on Home it’s our own changes, tried again there', (tester) async {
    final guild = _Guild();
    final store = _Store(guild)..serverId = 'home';
    final view = {
      'title': 'Not Finished Yet',
      'people': [
        {'aci': '', 'name': '#plans', 'text': 'Deleted from Night Owls, but its Signal group isn’t emptied yet'},
      ],
      'note': 'Signal didn’t take it yet. sigcord keeps trying by itself.',
      'retry': 'Try Again',
    };
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: RemovingCard(store: store, view: view))));
    expect(find.text('#plans'), findsOneWidget);
    expect(find.text('Deleted from Night Owls, but its Signal group isn’t emptied yet'), findsOneWidget);
    await tester.tap(find.byKey(again));
    await tester.pump();
    expect(guild.calls.map((c) => c.$1).where((m) => m.startsWith('retry')), ['retry_unfinished']);
    await done(tester);
  });

  testWidgets('no button unless core offers one, and nothing once they’re out', (tester) async {
    final store = _Store(_Guild())..members = members(removing: removing(retry: null));
    await _pump(tester, store);
    expect(find.byKey(card), findsOneWidget);
    expect(find.byKey(again), findsNothing);
    store.members = members();
    store.notifyListeners();
    await tester.pump();
    expect(find.byKey(card), findsNothing);
    expect(find.text('Ada'), findsOneWidget);
    await done(tester);
  });

  // Pictures in each theme, to look at:
  // SG_REMOVING_SHOTS=<dir> flutter test test/removing_test.dart
  final shots = Platform.environment['SG_REMOVING_SHOTS'];
  testWidgets('pictures in every theme', skip: shots == null, (tester) async {
    final flutter = Platform.environment['FLUTTER_ROOT'] ?? '';
    for (final (family, file) in [('Roboto', 'Roboto-Regular.ttf'), ('Roboto', 'Roboto-Bold.ttf'), ('MaterialIcons', 'MaterialIcons-Regular.otf')]) {
      final bytes = File('$flutter/bin/cache/artifacts/material_fonts/$file').readAsBytesSync();
      await (FontLoader(family)..addFont(Future.value(ByteData.sublistView(bytes)))).load();
    }
    await tester.binding.setSurfaceSize(const Size(320, 480));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    for (final p in palettes) {
      Palette.current = p;
      await _pump(tester, _Store(_Guild())..members = members(removing: removing()), key: ValueKey(p.id));
      await tester.pumpAndSettle();
      final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(ValueKey(p.id)));
      final image = await tester.runAsync(() => boundary.toImage(pixelRatio: 2));
      final png = await tester.runAsync(() => image!.toByteData(format: ui.ImageByteFormat.png));
      File('$shots/removing-${p.id}.png').writeAsBytesSync(png!.buffer.asUint8List());
      await done(tester);
    }
    Palette.current = defaultPalette;
  });
}
