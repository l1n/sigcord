// The panel's pictures (panel_image.dart): a shape until each is drawn,
// loaded a few at a time in the order shown, not at all once scrolled
// past, and there in the first frame when the panel opens again.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/panel_image.dart';
import 'package:signal_guilds/store.dart' show GuildStore;

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Store extends ChangeNotifier implements GuildStore {
  final asked = <int>[];
  final _loads = <int, Completer<Uint8List?>>{};

  /// As the store does: one load for each, kept.
  @override
  Future<Uint8List?> image(String packId, String packKey, int stickerId) => _loads.putIfAbsent(stickerId, () {
        asked.add(stickerId);
        return Completer<Uint8List?>();
      }).future;
  void loaded(int id) => _loads[id]!.complete(_png);
  @override
  dynamic noSuchMethod(Invocation i) => super.noSuchMethod(i);
}

Widget _grid(_Store store, Iterable<int> ids) => MaterialApp(
      home: Wrap(children: [for (final i in ids) PanelImage(store: store, packId: 'p', packKey: 'k', stickerId: i, size: 40)]),
    );

final _shape = find.byWidgetPredicate((w) => w is DecoratedBox && w.decoration is BoxDecoration && (w.decoration as BoxDecoration).shape == BoxShape.circle);

void main() {
  testWidgets('a still one opened again is there in the first frame too', (tester) async {
    final store = _Store();
    Widget one() => MaterialApp(home: Center(child: PanelImage(store: store, packId: 'p', packKey: 'k', stickerId: 7, size: 28, still: true)));
    await tester.pumpWidget(one());
    expect(_shape, findsOneWidget);
    store.loaded(7);
    await tester.pump();
    await tester.pump();
    await tester.pump();
    // The decode is the engine's: let it finish.
    await tester.runAsync(() async {
      while (find.byType(RawImage).evaluate().isEmpty) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
        await tester.pump();
      }
    });
    expect(_shape, findsNothing);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(one());
    expect(_shape, findsNothing);
    expect(find.byType(RawImage), findsOneWidget);
  });

  testWidgets('in the order shown, a few at once, and not what was scrolled past', (tester) async {
    final store = _Store();
    await tester.pumpWidget(_grid(store, [for (var i = 0; i < 8; i++) i]));
    expect(store.asked, [0, 1, 2, 3]);
    expect(_shape, findsNWidgets(8));
    store.loaded(1);
    await tester.pump();
    expect(store.asked, [0, 1, 2, 3, 4]);
    // A jump: the rest of those never load; the new ones are next.
    await tester.pumpWidget(_grid(store, [20, 21]));
    store.loaded(0);
    store.loaded(2);
    await tester.pump();
    expect(store.asked, [0, 1, 2, 3, 4, 20, 21]);
  });

  testWidgets('opened again, what was loaded is there in the first frame', (tester) async {
    final store = _Store();
    await tester.runAsync(() async {
      await tester.pumpWidget(_grid(store, [0, 1]));
      store.loaded(0);
      store.loaded(1);
      // The load, then its turn, then the picture's widget.
      await tester.pump();
      await tester.pump();
      await tester.pump();
      expect(find.byType(Image), findsNWidgets(2));
      for (final e in find.byType(Image).evaluate()) {
        await precacheImage((e.widget as Image).image, e);
      }
    });
    await tester.pump();
    expect(_shape, findsNothing);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(_grid(store, [0, 1]));
    expect(_shape, findsNothing);
    expect(find.byType(Image), findsNWidgets(2));
    expect(store.asked, [0, 1]);
  });

  testWidgets('one that can’t be had doesn’t hold up the rest', (tester) async {
    final store = _Store();
    await tester.pumpWidget(_grid(store, [0, 1, 2, 3, 4]));
    store._loads[0]!.complete(null);
    store._loads[1]!.completeError('gone');
    await tester.pump();
    await tester.pump();
    expect(store.asked, [0, 1, 2, 3, 4]);
  });
}
