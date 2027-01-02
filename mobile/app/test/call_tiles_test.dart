// A group call's tiles (call_tiles.dart, call_ui.dart): nobody cut off by the
// buttons while there's room to show everyone, and every name in its tile.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show FontLoader;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/activities.dart' show ActivityTray;
import 'package:signal_guilds/call_tiles.dart';
import 'package:signal_guilds/call_ui.dart' show CallScreen, InCallBar;
import 'package:signal_guilds/emoji_use.dart' show defaultQuickReactions;
import 'package:signal_guilds/language.dart' show AppLanguage;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart' show Pure;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  final told = StreamController<Json>.broadcast(sync: true);
  @override
  Stream<Json> get changes => told.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => method.endsWith('activities') || method == 'activities_here' ? const [] : null;
}

final _group = base64Encode(List.filled(32, 1));

void main() {
  // The widths are a real font's.
  setUpAll(() async {
    final roboto = FontLoader('Roboto');
    for (final weight in ['Regular', 'Medium', 'Bold']) {
      final bytes = File('${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts/Roboto-$weight.ttf').readAsBytesSync();
      roboto.addFont(Future.value(ByteData.sublistView(bytes)));
    }
    await roboto.load();
  });

  /// The call screen with [n] people beside us, on a phone of [size] points,
  /// for [look] to look at.
  Future<void> call(WidgetTester tester, int n, Size size, FutureOr<void> Function() look, {List<String> asking = const []}) async {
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
    if (asking.isNotEmpty) guild.told.add({'type': 'call', 'event': 'join_requests', 'group': _group, 'who': asking});
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: CallScreen(store: store)));
    await tester.pump();
    expect(store.calls.people.length, n);
    expect(tester.takeException(), isNull);
    await look();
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

  /// Our own paragraphs: what's cut in each.
  bool cut(WidgetTester tester, Finder f) => tester
      .renderObjectList<RenderParagraph>(find.descendant(of: f, matching: find.byType(RichText), matchRoot: true))
      .any((p) => p.didExceedMaxLines);

  /// How many lines [f]'s words take.
  int lines(WidgetTester tester, Finder f) {
    final p = tester.renderObject<RenderParagraph>(find.descendant(of: f, matching: find.byType(RichText), matchRoot: true));
    final all = TextSelection(baseOffset: 0, extentOffset: p.text.toPlainText().length);
    return {for (final box in p.getBoxesForSelection(all)) box.top.round()}.length;
  }

  /// Words a third longer than English, and bracketed.
  void longWords() {
    final dir = Directory.systemTemp.createTempSync('sg-call-words');
    Pure.startLanguage(dir.path, ['en-US']);
    AppLanguage.instance
      ..load(dir.path)
      ..choose('en-XA');
    addTearDown(() {
      AppLanguage.instance.choose('en');
      dir.deleteSync(recursive: true);
    });
  }

  testWidgets('a small phone, and words a third longer: the buttons stay alike, and say them whole', (tester) async {
    longWords();
    await call(tester, 1, const Size(320, 700), () {
      final circles = find.byWidgetPredicate((w) => w is InkWell && w.customBorder is CircleBorder);
      expect({for (final c in circles.evaluate()) tester.getRect(find.byElementPredicate((e) => e == c)).width.round()}, hasLength(1));
      for (final w in ['speaker', 'mute', 'react', 'activities', 'leave']) {
        final label = find.text(Pure.chat('calls', w));
        expect(label, findsOneWidget, reason: w);
        expect(cut(tester, label), isFalse, reason: w);
        // One word each: never its last letter on a line of its own.
        expect(lines(tester, label), 1, reason: w);
        expect(tester.getTopLeft(label).dy, tester.getTopLeft(find.text(Pure.chat('calls', 'leave'))).dy, reason: 'in a row');
      }
    });
  });

  testWidgets('letters twice as large, and long words: nothing pushes the buttons out', (tester) async {
    longWords();
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await call(tester, 1, const Size(384, 820), asking: ['ada', 'bo', 'cy'], () async {
      final controls = tester.getTopLeft(find.byIcon(Icons.call_end_rounded)).dy;
      for (final w in ['speaker', 'mute', 'react', 'activities', 'leave']) {
        expect(lines(tester, find.text(Pure.chat('calls', w))), 1, reason: w);
      }
      // Everyone's answer is whole, over the buttons, and can be pressed.
      for (final w in ['refuse_all', 'let_all_in']) {
        final answer = find.text(Pure.callLinkWords[w] as String);
        final box = tester.getRect(answer);
        expect((box.left >= 0, box.right <= 384, box.bottom < controls), (true, true, true), reason: '$w $box');
        expect(answer.hitTestable(), findsOneWidget, reason: w);
      }
    });
    // Alone in it, on a small phone, with either tray open.
    final heart = Pure.spokenDoes('react_with', defaultQuickReactions.first);
    final reactions = find.byWidgetPredicate((w) => w is Semantics && w.properties.label == heart);
    for (final (circle, tray) in [(Icons.add_reaction_outlined, reactions), (Icons.rocket_launch_rounded, find.byType(ActivityTray))]) {
      await call(tester, 0, const Size(360, 640), asking: ['ada', 'bo', 'cy'], () async {
        expect(tray, findsNothing);
        await tester.tap(find.byIcon(circle));
        await tester.pump();
        await tester.pump();
        expect(tray, findsOneWidget);
        expect(tester.takeException(), isNull, reason: '$circle');
      });
    }
  });

  /// The bar back to a call with a long name, on a phone 320 wide.
  Future<void> bar(WidgetTester tester, void Function(Finder name, Finder when) look) async {
    tester.view
      ..physicalSize = const Size(320, 700)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final guild = _Guild();
    final store = GuildStore(guild, demo: true)..me = 'me';
    await store.calls.join(_group, title: 'Everyone who watches owls by the old lighthouse');
    guild.told.add({'type': 'call', 'event': 'group', 'group': _group, 'phase': 'joined'});
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: InCallBar(store: store))));
    await tester.pump();
    expect(tester.takeException(), isNull);
    look(find.textContaining('Everyone who'), find.textContaining(Pure.chatLine('in_call', {'n': 1})));
    await store.calls.hangup();
    await tester.pumpWidget(const SizedBox());
    store.dispose();
  }

  testWidgets('the bar back to a call: a long name is cut, never the time', (tester) async {
    await bar(tester, (name, when) {
      expect((cut(tester, when), cut(tester, name)), (false, true));
      expect(tester.getTopLeft(when).dy, tester.getTopLeft(name).dy, reason: 'on one line');
    });
  });

  testWidgets('the bar back to a call in large letters: the name over the time, both there', (tester) async {
    longWords();
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await bar(tester, (name, when) {
      expect(cut(tester, when), isFalse);
      expect(tester.getSize(name).width, greaterThan(100));
      expect(tester.getBottomLeft(name).dy, lessThanOrEqualTo(tester.getTopLeft(when).dy));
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
