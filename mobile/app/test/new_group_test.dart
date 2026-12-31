// New Group and Introduce (new_group.dart): the screen only draws what
// core offers and suggests (guild-ffi new_group.rs); nothing is made
// before the button, once per press, and a failure keeps what was typed.
// Against a fake core; the words run in the host build of guild-ffi, as in
// vectors_test.
import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/dms.dart' show showChatMenu;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/new_group.dart';
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

import 'person_rows.dart';

const people = <Json>[
  {'aci': 'ada', 'name': 'Ada', 'me': false},
  {'aci': 'grace', 'name': 'Grace', 'me': false},
  {'aci': 'linus', 'name': 'Linus', 'me': false},
];

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  Json? existing;
  Json actions = const {};

  /// What making it answers; each is awaited in turn.
  Future<dynamic> Function() make = () async => {'group': 'g-new', 'notice': null};
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'new_group_key':
        return 'key-1';
      case 'group_people':
        final q = (params['query'] as String).toLowerCase();
        final without = params['without'] as List;
        return [
          for (final p in people)
            if (!without.contains(p['aci']) && (p['name'] as String).toLowerCase().contains(q)) p
        ];
      case 'find_group_person':
        return params['query'] == 'mo.42'
            ? {
                'person': {'aci': 'mo', 'name': 'Mo', 'me': false},
                'notice': null
              }
            : {'person': null, 'notice': 'No one on Signal has that username.'};
      case 'existing_group':
        return existing;
      case 'introduce_form':
        return {
          'key': 'key-2',
          'title': 'Introduce Ada to Linus',
          'name': 'Ada & Linus',
          'message': 'Ada, meet Linus! Linus, meet Ada!',
          'note': 'Core’s note about who sees what.',
          'existing': existing,
        };
      case 'create_plain_group':
        return make();
      case 'member_actions':
        return withRows(actions, inServer: false);
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': ''};
    }
    return null;
  }

  List<Map<String, dynamic>> sent(String method) => [for (final c in calls) if (c.$1 == method) c.$2];
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'home';
  }
  final opened = <String>[];
  @override
  Future<void> openGroup(String group, {String? server}) async => opened.add(group);
}

Future<void> show(WidgetTester tester, void Function(BuildContext) open) async {
  tester.view.physicalSize = const Size(1080, 2400);
  tester.view.devicePixelRatio = 2.5;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(MaterialApp(
    home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('start'))))),
  ));
  await tester.tap(find.text('start'));
  await tester.pumpAndSettle();
}

const go = ValueKey('new-group-go');
Finder field(String key) => find.byKey(ValueKey(key));
Finder row(String aci) => find.byKey(ValueKey('new-group-$aci'));
bool ready(WidgetTester tester) => tester.widget<FilledButton>(find.byKey(go)).onPressed != null;

void main() {
  testWidgets('a new group: people, a username, a name; made once and opened', (tester) async {
    final g = _Guild();
    final store = _Store(g);
    await show(tester, (ctx) => showNewGroup(ctx, store));
    expect(find.text('New Group'), findsOneWidget);
    expect(ready(tester), isFalse);
    // The first pick leaves the search box as it was, keyboard and all.
    await tester.enterText(field('new-group-search'), 'a');
    await tester.pumpAndSettle();
    final box = tester.state(find.descendant(of: field('new-group-search'), matching: find.byType(EditableText)));
    await tester.tap(row('ada'));
    await tester.pumpAndSettle();
    expect(tester.state(find.descendant(of: field('new-group-search'), matching: find.byType(EditableText))), same(box));
    await tester.enterText(field('new-group-username'), 'nobody.1');
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await tester.pumpAndSettle();
    expect(find.text('No one on Signal has that username.'), findsOneWidget);
    await tester.enterText(field('new-group-username'), 'mo.42');
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await tester.pumpAndSettle();
    expect(find.widgetWithText(InputChip, 'Mo'), findsOneWidget);
    expect(ready(tester), isFalse, reason: 'no name yet');
    await tester.enterText(field('new-group-name'), 'Moths');
    await tester.pump();
    expect(ready(tester), isTrue);
    expect(g.sent('create_plain_group'), isEmpty, reason: 'nothing before the button');

    // While it's made, a second press does nothing.
    final wait = Completer<Json>();
    g.make = () => wait.future;
    await tester.tap(find.byKey(go));
    await tester.pump();
    expect(ready(tester), isFalse);
    expect(find.text('Creating…'), findsOneWidget);
    await tester.tap(find.byKey(go), warnIfMissed: false);
    wait.complete({'group': 'g-new', 'notice': 'Mo was invited.'});
    await tester.pumpAndSettle();
    expect(g.sent('create_plain_group'), [
      {
        'key': 'key-1',
        'title': 'Moths',
        'members': ['ada', 'mo'],
      }
    ]);
    expect(store.opened, ['g-new']);
    expect(store.notice, 'Mo was invited.');
    expect(find.text('start'), findsOneWidget, reason: 'the screen closed');
  });

  testWidgets('an introduction: pick, edit, fail, try again with the same words and key', (tester) async {
    final g = _Guild();
    final store = _Store(g);
    await show(tester, (ctx) => showIntroduce(ctx, store, 'ada', 'Ada'));
    expect(find.text('Introduce Ada to…'), findsOneWidget);
    expect(row('ada'), findsNothing, reason: 'not to themselves');
    await tester.tap(row('linus'));
    await tester.pumpAndSettle();
    expect(find.text('Introduce Ada to Linus'), findsOneWidget);
    expect(find.text('Core’s note about who sees what.'), findsOneWidget);
    await tester.enterText(field('introduce-message'), 'You two both like moths.');
    g.make = () => Future.error(NativeError('x', text: 'Signal can’t be reached.'));
    await tester.tap(find.byKey(go));
    await tester.pumpAndSettle();
    expect(find.text('Signal can’t be reached.'), findsOneWidget);
    expect(find.text('You two both like moths.'), findsOneWidget, reason: 'nothing typed is lost');
    expect(store.opened, isEmpty);
    g.make = () async => {'group': 'g-new', 'notice': null};
    await tester.tap(find.byKey(go));
    await tester.pumpAndSettle();
    final sent = g.sent('create_plain_group');
    expect(sent, hasLength(2));
    expect(sent[0], sent[1]);
    expect(sent[0], {
      'key': 'key-2',
      'title': 'Ada & Linus',
      'members': ['ada', 'linus'],
      'message': 'You two both like moths.',
    });
    expect(store.opened, ['g-new']);
  });

  testWidgets('a group we three have already: used unless unticked; Back picks again', (tester) async {
    final g = _Guild()..existing = {'group': 'g-old', 'title': 'Old', 'label': 'You three are already in Old'};
    final store = _Store(g);
    await show(tester, (ctx) => showIntroduce(ctx, store, 'ada', 'Ada'));
    await tester.tap(row('linus'));
    await tester.pumpAndSettle();
    expect(field('new-group-name'), findsNothing, reason: 'no new group, no name');
    await tester.tap(field('introduce-existing'));
    await tester.pumpAndSettle();
    expect(field('new-group-name'), findsOneWidget);
    await tester.tap(field('introduce-existing'));
    await tester.pumpAndSettle();
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Introduce Ada to…'), findsOneWidget);
    await tester.tap(row('linus'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(go));
    await tester.pumpAndSettle();
    expect(g.sent('create_plain_group').single['existing'], 'g-old');

    // New Group says so too, and opens it.
    await show(tester, (ctx) => showNewGroup(ctx, store));
    await tester.tap(row('ada'));
    await tester.pumpAndSettle();
    expect(find.text('You three are already in Old'), findsOneWidget);
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(store.opened.last, 'g-old');
  });

  testWidgets('a 1:1 chat’s menu offers it where core says', (tester) async {
    for (final can in [true, false]) {
      final store = _Store(_Guild()..actions = {'introduce': can});
      await tester.pumpWidget(const SizedBox());
      await show(tester, (ctx) => showChatMenu(ctx, store, {'group': 'g', 'kind': 'dm', 'name': 'Ada', 'peer': 'ada'}));
      expect(find.text('Introduce to…'), can ? findsOneWidget : findsNothing);
      if (!can) continue;
      await tester.tap(find.text('Introduce to…'));
      await tester.pumpAndSettle();
      expect(find.text('Introduce Ada to…'), findsOneWidget);
    }
  });

  // Pictures in light and dark, to look at:
  // SG_NEW_GROUP_SHOTS=<dir> flutter test test/new_group_test.dart
  final shots = Platform.environment['SG_NEW_GROUP_SHOTS'];
  testWidgets('pictures', skip: shots == null, (tester) async {
    final flutter = Platform.environment['FLUTTER_ROOT'] ?? '';
    for (final (family, file) in [('Roboto', 'Roboto-Regular.ttf'), ('Roboto', 'Roboto-Bold.ttf'), ('MaterialIcons', 'MaterialIcons-Regular.otf')]) {
      final bytes = File('$flutter/bin/cache/artifacts/material_fonts/$file').readAsBytesSync();
      await (FontLoader(family)..addFont(Future.value(ByteData.sublistView(bytes)))).load();
    }
    await tester.binding.setSurfaceSize(const Size(400, 720));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    Future<void> picture(String name, Widget screen, Future<void> Function() act) async {
      for (final p in [defaultPalette, lightPalette]) {
        Palette.current = p;
        final key = GlobalKey();
        await tester.pumpWidget(const SizedBox());
        await tester.pumpWidget(RepaintBoundary(key: key, child: MaterialApp(debugShowCheckedModeBanner: false, theme: buildTheme(), home: screen)));
        await tester.pumpAndSettle();
        await act();
        await tester.pumpAndSettle();
        final boundary = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = await tester.runAsync(() => boundary.toImage(pixelRatio: 2));
        final png = await tester.runAsync(() => image!.toByteData(format: ui.ImageByteFormat.png));
        File('$shots/$name-${p.id}.png').writeAsBytesSync(png!.buffer.asUint8List());
      }
    }

    await picture('new-group', NewGroupScreen(store: _Store(_Guild())), () async {
      await tester.tap(row('ada'));
      await tester.tap(row('linus'));
      await tester.enterText(field('new-group-name'), 'Moths');
    });
    await picture('introduce-pick', NewGroupScreen(store: _Store(_Guild()), introducing: 'ada', name: 'Ada'), () async {});
    await picture('introduce', NewGroupScreen(store: _Store(_Guild()), introducing: 'ada', name: 'Ada'), () => tester.tap(row('linus')));
    await picture(
        'introduce-existing',
        NewGroupScreen(
            store: _Store(_Guild()..existing = {'group': 'g', 'title': 'Old', 'label': 'You three are already in “Old”: post it there'}),
            introducing: 'ada',
            name: 'Ada'),
        () => tester.tap(row('linus')));
    Palette.current = defaultPalette;
  });

  testWidgets('a photo that couldn\'t be picked says why', (tester) async {
    const files = MethodChannel('signal_guilds/files');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(files, (c) async => c.method == 'pick' ? throw PlatformException(code: 'pick_failed', message: 'No room for the copy') : null);
    addTearDown(() => messenger.setMockMethodCallHandler(files, null));
    final store = _Store(_Guild());
    await show(tester, (ctx) => showNewGroup(ctx, store));
    await tester.tap(find.byKey(const ValueKey('new-group-photo')));
    await tester.pumpAndSettle();
    expect(tester.widget<Text>(find.byKey(const ValueKey('new-group-said'))).data, 'No room for the copy');
  });
}
