// The panel in the keyboard's place (panel_dock.dart; DESIGN.md, The
// expression panel): between the two the message box stays where it is;
// back closes it; dragged up it's tall, dragged down it closes; and what it
// opens on and the keyboard's height are kept.
import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/expressions.dart' show Expression;
import 'package:signal_guilds/messages.dart' show PackImage;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/panel_dock.dart';
import 'package:signal_guilds/sticker_panel.dart' show ChatSticker;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  Json prefs = {'choice': 'stickers', 'keyboard': 0.0, 'keyboard_wide': 0.0};
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'set_panel_prefs') prefs = (params['prefs'] as Map).cast();
    return method == 'panel_prefs' ? prefs : null;
  }
}

class _Store extends Fake implements GuildStore {
  @override
  final _Guild guild = _Guild();
  @override
  Future<Uint8List?> image(String packId, String packKey, int stickerId) => Completer<Uint8List?>().future;
}

void main() {
  const box = ValueKey('box'), panel = ValueKey('panel');
  final dock = GlobalKey<PanelDockState>();

  Future<_Store> open(WidgetTester tester, {bool barKept = false, Widget Function(_Store)? chat}) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(400, 800);
    addTearDown(tester.view.reset);
    final store = _Store();
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
        body: SafeArea(
          top: false,
          bottom: barKept,
          child: PanelDock(
          key: dock,
          store: store,
          focus: focus,
          enabled: true,
          onChanged: () {},
          messages: chat?.call(store) ?? const Text('chat'),
          composer: SizedBox(key: box, height: 56, child: TextField(focusNode: focus)),
          panel: (_) => const ColoredBox(key: panel, color: Colors.black, child: SizedBox.expand()),
        ),
        ),
      ),
    ));
    await tester.pump();
    return store;
  }

  // The keyboard at [h], as the system animates it.
  Future<void> keyboard(WidgetTester tester, double h) async {
    tester.view.viewInsets = FakeViewPadding(bottom: h);
    await tester.pump();
  }

  double boxAt(WidgetTester tester) => tester.getBottomLeft(find.byKey(box)).dy;

  testWidgets('from the keyboard to the panel and back, the box doesn’t move', (tester) async {
    final store = await open(tester);
    await tester.tap(find.byType(TextField));
    await keyboard(tester, 300);
    await tester.pump(const Duration(milliseconds: 300));
    expect(boxAt(tester), 500);
    expect(store.guild.prefs['keyboard'], 300, reason: 'its height is kept');
    dock.currentState!.toggle();
    await tester.pump();
    for (final h in [300.0, 220.0, 90.0, 0.0]) {
      await keyboard(tester, h);
      expect(boxAt(tester), 500, reason: 'keyboard at $h');
    }
    expect(find.byKey(panel).hitTestable(), findsOneWidget);
    // The button again: the keyboard.
    dock.currentState!.toggle();
    await tester.pump();
    for (final h in [0.0, 120.0, 240.0, 300.0]) {
      await keyboard(tester, h);
      expect(boxAt(tester), 500, reason: 'keyboard at $h');
    }
    await tester.pumpAndSettle();
    expect(find.byKey(panel), findsNothing);
    expect(dock.currentState!.open, isFalse);
  });

  // The system's bar at the bottom, kept clear of by the chat itself or by
  // what's around it (as in the app).
  for (final barKept in [false, true]) {
    testWidgets('over the system’s bar the box doesn’t move either (kept clear outside: $barKept)', (tester) async {
      await open(tester, barKept: barKept);
      Future<void> at(double h) async {
        tester.view.viewPadding = const FakeViewPadding(bottom: 24);
        tester.view.padding = FakeViewPadding(bottom: h > 24 ? 0 : 24 - h);
        await keyboard(tester, h);
      }

      await at(0);
      expect(boxAt(tester), 776);
      await tester.tap(find.byType(TextField));
      await at(300);
      await tester.pump(const Duration(milliseconds: 300));
      expect(boxAt(tester), 500);
      dock.currentState!.toggle();
      await tester.pump();
      for (final h in [300.0, 90.0, 10.0, 0.0]) {
        await at(h);
        expect(boxAt(tester), 500, reason: 'keyboard at $h');
      }
    });
  }

  testWidgets('no keyboard comes: the panel goes by itself', (tester) async {
    await open(tester);
    dock.currentState!.show();
    await tester.pumpAndSettle();
    expect(boxAt(tester), lessThan(600));
    await tester.tap(find.byType(TextField));
    await tester.pump(const Duration(milliseconds: 700));
    await tester.pumpAndSettle();
    expect(dock.currentState!.open, isFalse);
    expect(boxAt(tester), 800);
  });

  testWidgets('back closes it, once', (tester) async {
    await open(tester);
    expect(PanelDock.back(), isFalse);
    dock.currentState!.show();
    await tester.pumpAndSettle();
    expect(PanelDock.back(), isTrue);
    await tester.pumpAndSettle();
    expect(find.byKey(panel), findsNothing);
    expect(PanelDock.back(), isFalse);
  });

  testWidgets('dragged up it’s tall, with some chat left; dragged down it closes', (tester) async {
    await open(tester);
    dock.currentState!.show();
    await tester.pumpAndSettle();
    final low = tester.getSize(find.byKey(panel)).height;
    await tester.timedDrag(find.byKey(const ValueKey('panel-grip')), const Offset(0, -350), const Duration(milliseconds: 900));
    await tester.pumpAndSettle();
    expect(tester.getSize(find.byKey(panel)).height, greaterThan(low + 200));
    expect(tester.getSize(find.text('chat')).height, greaterThan(0));
    await tester.timedDrag(find.byKey(const ValueKey('panel-grip')), const Offset(0, 620), const Duration(milliseconds: 900));
    await tester.pumpAndSettle();
    expect(find.byKey(panel), findsNothing);
  });

  // So what moves is what's being chosen from; the computer's too.
  testWidgets('the chat’s stickers hold still while the panel shows stickers', (tester) async {
    await open(tester, chat: (s) => ChatSticker(store: s, sticker: const {'pack': {'pack_id': 'p', 'pack_key': 'k'}, 'sticker_id': 1, 'emoji': '🦉'}));
    bool moving() => TickerMode.valuesOf(tester.element(find.byType(PackImage))).enabled;
    expect(moving(), isTrue);
    dock.currentState!.show();
    await tester.pumpAndSettle();
    expect(moving(), isFalse);
    dock.currentState!.showOn(Expression.emoji);
    await tester.pumpAndSettle();
    expect(moving(), isTrue, reason: 'the emoji don’t move');
    dock.currentState!.showOn(Expression.stickers);
    await tester.pumpAndSettle();
    expect(moving(), isFalse);
    dock.currentState!.close();
    await tester.pumpAndSettle();
    expect(moving(), isTrue);
  });

  testWidgets('it opens on the choice last used', (tester) async {
    final store = await open(tester);
    expect(dock.currentState!.choice, Expression.stickers);
    dock.currentState!.chose(Expression.gifs);
    expect(store.guild.prefs['choice'], 'gifs');
  });
}
