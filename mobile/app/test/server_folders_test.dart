// The rail's folders (server_folders.dart) on core's own demo: dragging one
// server onto another makes a folder, its tile opens and closes it, what's
// held and let go is the menu's, and all of it goes without dragging too.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/server_folders.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core, this.changed);
  final CoreDemo core;
  final VoidCallback changed;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    final Object? out;
    try {
      out = core.call(method, params);
    } on StateError catch (e) {
      throw NativeError(e.message);
    }
    changed();
    return out;
  }
}

class _Store extends Fake implements GuildStore {
  _Store(this.core) {
    _read();
  }
  final CoreDemo core;
  final tick = ValueNotifier(0);
  final notices = <String>[];

  void _read() {
    servers = (core.call('servers') as List).cast<Json>();
    rail = (core.call('rail') as List).cast<Json>();
    tick.value++;
  }

  @override
  late final Guild guild = _Guild(core, _read);
  @override
  List<Json> servers = [];
  @override
  List<Json> rail = [];
  @override
  String? serverId;
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  void showNotice(String text) => notices.add(text);
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    try {
      await f();
    } catch (e) {
      notices.add('$e');
    }
  }

  String name(String id) => servers.firstWhere((s) => s['id'] == id)['name'] as String;

  /// "Ants, [Bees, Cats]".
  String get drawn => [
        for (final r in rail)
          r['type'] == 'folder' ? '[${(r['servers'] as List).cast<String>().map(name).join(', ')}]' : name(r['id'] as String),
      ].join(', ');
}

void main() {
  late CoreDemo core;
  late _Store store;
  late List<String> menus;

  setUp(() {
    core = CoreDemo.start();
    store = _Store(core);
    // Only ours, by names that sort: the demo's own go in front of nothing.
    for (final n in ['Zebras 1', 'Zebras 2', 'Zebras 3']) {
      core.call('create_server', {'name': n});
    }
    store._read();
    menus = [];
  });
  tearDown(() => core.stop());

  Future<void> rail(WidgetTester tester) async {
    tester.view.physicalSize = const Size(400, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
        body: SizedBox(
          width: 72,
          child: ValueListenableBuilder(
            valueListenable: store.tick,
            builder: (context, _, __) => ListView(children: [
              RailItems(
                store: store,
                onServerMenu: (s) => menus.add(s['name'] as String),
                tile: (s) => Padding(
                  padding: const EdgeInsets.symmetric(vertical: 4),
                  child: SizedBox(key: ValueKey('tile-${s['name']}'), width: 48, height: 48, child: Text(s['name'] as String)),
                ),
              ),
            ]),
          ),
        ),
      ),
    ));
    await tester.pumpAndSettle();
  }

  Finder tile(String name) => find.byKey(ValueKey('tile-$name'));
  Finder keyed(String start) => find.byWidgetPredicate((w) => w.key is ValueKey<String> && (w.key! as ValueKey<String>).value.startsWith(start));
  Finder folder() => keyed('rail-folder-');
  Finder end() => keyed('rail-end-');

  /// Hold [what], and let go over [on], [dy] from its middle.
  Future<void> drag(WidgetTester tester, Finder what, Finder on, {double dy = 0, String? shows}) async {
    final g = await tester.startGesture(tester.getCenter(what));
    await tester.pump(const Duration(milliseconds: 600));
    final to = tester.getCenter(on) + Offset(0, dy);
    await g.moveTo(to - const Offset(0, 5));
    await tester.pump();
    await g.moveTo(to);
    await tester.pump();
    if (shows != null) expect(find.byKey(ValueKey('drop-$shows')), findsOneWidget);
    await g.up();
    await tester.pumpAndSettle();
  }

  testWidgets('one server dropped on another makes a folder, to open, reorder and empty', (tester) async {
    await rail(tester);
    final before = store.drawn;
    expect(before, endsWith('Zebras 1, Zebras 2, Zebras 3'));

    await drag(tester, tile('Zebras 3'), tile('Zebras 1'), shows: 'on');
    expect(store.drawn, endsWith('[Zebras 1, Zebras 3], Zebras 2'));
    expect(folder(), findsOneWidget);
    expect(tile('Zebras 1'), findsNothing, reason: 'closed, it has small icons of them');
    expect(find.bySemanticsLabel('Zebras 1, Zebras 3, folder, 2 servers, closed'), findsOneWidget);

    await tester.tap(folder());
    await tester.pumpAndSettle();
    expect(tile('Zebras 1'), findsOneWidget);
    expect(find.bySemanticsLabel('Zebras 1, Zebras 3, folder, 2 servers, open'), findsOneWidget);

    // Above the first in it. Then under them all, the last on the rail:
    // out; and low on the folder's tile: in again.
    await drag(tester, tile('Zebras 2'), tile('Zebras 1'), dy: -10, shows: 'before');
    expect(store.drawn, endsWith('[Zebras 2, Zebras 1, Zebras 3]'));
    await drag(tester, tile('Zebras 1'), end(), shows: 'after');
    expect(store.drawn, endsWith('[Zebras 2, Zebras 3], Zebras 1'));
    await drag(tester, tile('Zebras 1'), folder(), dy: 22, shows: 'on');
    expect(store.drawn, endsWith('[Zebras 2, Zebras 3, Zebras 1]'));
    for (final z in ['Zebras 1', 'Zebras 3', 'Zebras 2']) {
      await drag(tester, tile(z), folder(), dy: -24, shows: 'before');
    }
    expect(store.drawn, isNot(contains('[')), reason: 'the last one out takes the folder along');
    expect(folder(), findsNothing);
    expect(menus, isEmpty);
    expect(store.notices, isEmpty);
  });

  testWidgets('a whole folder goes beside, never into another', (tester) async {
    await rail(tester);
    await drag(tester, tile('Zebras 3'), tile('Zebras 2'));
    expect(store.drawn, endsWith('Zebras 1, [Zebras 2, Zebras 3]'));
    await drag(tester, folder(), tile('Zebras 1'), dy: -4, shows: 'before');
    expect(store.drawn, endsWith('[Zebras 2, Zebras 3], Zebras 1'));
    await tester.tap(folder());
    await tester.pumpAndSettle();
    await drag(tester, folder(), tile('Zebras 3'));
    expect(find.byKey(const ValueKey('drop-on')), findsNothing);
    await drag(tester, folder(), end());
    expect(store.drawn, endsWith('[Zebras 2, Zebras 3], Zebras 1'), reason: 'dropped on one of its own, or under them: nothing');
  });

  testWidgets('held and let go is the menu', (tester) async {
    await rail(tester);
    final before = store.drawn;
    await tester.longPress(tile('Zebras 2'));
    await tester.pumpAndSettle();
    expect(menus, ['Zebras 2']);
    expect(store.drawn, before);
  });

  testWidgets('a folder’s menu: its name and colour, its place, and taking it apart', (tester) async {
    await rail(tester);
    await drag(tester, tile('Zebras 3'), tile('Zebras 2'));
    await tester.longPress(folder());
    await tester.pumpAndSettle();
    await tester.tap(find.text('Folder Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Zebras 2, Zebras 3'), findsOneWidget, reason: 'what it’s called without a name');
    await tester.enterText(find.byType(TextField), 'Stripes');
    await tester.tap(find.byKey(const ValueKey('folder-color-3066993')));
    await tester.pump();
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    final f = store.rail.firstWhere((r) => r['type'] == 'folder');
    expect((f['title'], f['color']), ('Stripes', 3066993));

    await tester.longPress(folder());
    await tester.pumpAndSettle();
    expect(find.text('Stripes'), findsOneWidget);
    await tester.tap(find.text('Move Up'));
    await tester.pumpAndSettle();
    expect(store.drawn, endsWith('[Zebras 2, Zebras 3], Zebras 1'));

    await tester.longPress(folder());
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove Folder'));
    await tester.pumpAndSettle();
    expect(store.drawn, endsWith('Zebras 2, Zebras 3, Zebras 1'));
  });

  testWidgets('a server’s menu makes a folder and takes it out again', (tester) async {
    final item = {'server': store.servers.firstWhere((s) => s['name'] == 'Zebras 2')['id']};
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => showModalBottomSheet<void>(
              context: context,
              builder: (sheet) => Column(children: arrangeTiles(context, sheet, store, item)),
            ),
            child: const Text('menu'),
          ),
        ),
      ),
    ));
    Future<void> menu(List<String> rows) async {
      await tester.tap(find.text('menu'));
      await tester.pumpAndSettle();
      for (final r in rows) {
        await tester.tap(find.text(r));
        await tester.pumpAndSettle();
      }
    }

    await menu(['Add to Folder', 'New Folder']);
    expect(store.drawn, endsWith('Zebras 1, [Zebras 2], Zebras 3'));
    await menu(['Remove from Folder']);
    expect(store.drawn, endsWith('Zebras 1, Zebras 2, Zebras 3'));
    expect(store.notices, isEmpty);
  });
}
