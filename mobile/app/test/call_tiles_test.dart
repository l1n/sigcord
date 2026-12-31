// A group call's tiles (call_tiles.dart, call_ui.dart): nobody cut off by the
// buttons while there's room to show everyone, and every name in its tile.
import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/call_tiles.dart';
import 'package:signal_guilds/call_ui.dart' show CallScreen;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  final told = StreamController<Json>.broadcast(sync: true);
  @override
  Stream<Json> get changes => told.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => null;
}

final _group = base64Encode(List.filled(32, 1));

void main() {
  /// The call screen with [n] people beside us, on a phone of [size] points,
  /// for [look] to look at.
  Future<void> call(WidgetTester tester, int n, Size size, void Function() look) async {
    tester.view
      ..physicalSize = size * 2
      ..devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final guild = _Guild();
    final store = GuildStore(guild, demo: true)..me = 'me';
    await store.calls.join(_group, title: 'Tea Break');
    guild.told.add({'type': 'call', 'event': 'group', 'group': _group, 'phase': 'joined'});
    guild.told.add({
      'type': 'call',
      'event': 'group_people',
      'group': _group,
      'people': [for (var i = 0; i < n; i++) {'aci': 'person$i', 'demux': i + 1, 'muted': i.isOdd, 'video': false, 'presenting': false}],
    });
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: CallScreen(store: store)));
    await tester.pump();
    expect(store.calls.people.length, n);
    expect(tester.takeException(), isNull);
    look();
    // Its clock stops with it.
    await store.calls.hangup();
    await tester.pumpWidget(const SizedBox());
    store.dispose();
  }

  Finder tiles() => find.descendant(of: find.byType(SliverGrid), matching: find.byType(InkWell));

  testWidgets('three to a row at 384 wide: a face and its name fit the tile', (tester) async {
    await call(tester, 5, const Size(384, 820), () {
      expect(tiles(), findsNWidgets(6));
      expect(tester.getSize(tiles().first).width, 108);
    });
  });

  testWidgets('four people on a short screen: all four whole, over the buttons', (tester) async {
    await call(tester, 3, const Size(384, 570), () {
      expect(tiles(), findsNWidgets(4));
      final buttons = tester.getTopLeft(find.byIcon(Icons.call_end_rounded)).dy;
      for (final t in tiles().evaluate()) {
        final box = tester.getRect(find.byElementPredicate((e) => e == t));
        expect(box.bottom, lessThan(buttons), reason: '$box');
      }
    });
  });

  test('the tiles\' shape: as before with room, flatter to fit, scrolling when that\'s too flat', () {
    expect(callTiles(4, Size.infinite), (columns: 2, aspect: 0.95));
    expect(callTiles(4, const Size(384, 600)), (columns: 2, aspect: 0.95));
    final short = callTiles(4, const Size(384, 312));
    expect(short.columns, 2);
    expect(short.aspect, closeTo(168 / 144, 0.001));
    expect(callTiles(4, const Size(384, 200)), (columns: 2, aspect: 0.95));
    expect(callTiles(6, const Size(384, 500)).columns, 3);
    expect(callTiles(0, const Size(384, 500)).aspect, 0.95);
  });
}
