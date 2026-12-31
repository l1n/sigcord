// Screenshots and timings of chat colours and wallpapers on the demo
// (`sg_open` chat-style, chat-color, wallpaper-…; docs/design/
// chat-colours.md): the page, the colour editor, #general on a wallpaper in
// a theme ("wallpaper-scene-light"), on cards ("wallpaper-scene-cards-dark"),
// and SGPERF lines in the log for scrolling with none, a gradient, a photo
// and cards ("wallpaper-perf").

import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'appearance.dart';
import 'attachments.dart' show NativeFiles;
import 'chat_style_page.dart';
import 'jump.dart' show JumpList, messageKey;
import 'sticker_perf.dart' show frames;
import 'store.dart';

Future<void> openChatStyleShot(BuildContext context, GuildStore store, String open) async {
  final general = store.allChannels.where((c) => c['name'] == 'general').firstOrNull;
  if (general == null) return;
  await store.selectChannel(general);
  final place = 'chat:${general['group']}';
  Future<void> set(String method, Json params) => store.guild.call(method, {'place': place, ...params});
  if (!context.mounted) return;
  final screen = View.of(context).physicalSize;
  Future<void> photo(String kind, {bool blur = false}) async {
    final path = await _picture(kind, screen);
    await set('set_wallpaper_photo', {'path': path, 'width': screen.width.round(), 'height': screen.height.round()});
    await set('set_wallpaper_switch', {'which': 'blur', 'on': blur});
    await File(path).delete();
  }

  switch (open) {
    case 'chat-style' || 'chat-style-cards':
      await photo('scene');
      await set('set_wallpaper_switch', {'which': 'dim', 'on': open == 'chat-style'});
      if (context.mounted) unawaited(showChatStyle(context, store, place));
    case 'chat-color':
      final draft = await store.guild.call('color_draft', const {}) as Json;
      if (!context.mounted) return;
      unawaited(Navigator.of(context).push<void>(MaterialPageRoute(
          builder: (_) => ColorEditorPage(store: store, place: place, draft: {...draft, 'gradient': true}))));
    case 'wallpaper-perf':
      await _scrolls(store, screen, set, photo);
    default:
      final [_, kind, ...rest] = open.split('-');
      final cards = rest.firstOrNull == 'cards';
      final theme = cards ? rest.sublist(1) : rest;
      if (theme.isNotEmpty) Appearance.instance.choose(theme.join('-'));
      switch (kind) {
        case 'scene' || 'blur':
          await photo('scene', blur: kind == 'blur');
        case 'white' || 'black' || 'noise':
          await photo(kind);
        default:
          await set('set_wallpaper', {'paper': {'kind': 'preset', 'id': kind}});
      }
      await set('set_wallpaper_switch', {'which': 'dim', 'on': !cards});
      await Future<void>.delayed(const Duration(seconds: 2));
      if (context.mounted) await _toQuestion(context);
  }
}

/// #general at Grace's question, as in the desktop's pictures
/// (shots/chat_style.rs).
Future<void> _toQuestion(BuildContext context) async {
  JumpList? list;
  void look(Element e) => e.widget is JumpList ? list = e.widget as JumpList : e.visitChildren(look);
  context.visitChildElements(look);
  final question = list?.messages.where((m) => (m['body'] as String? ?? '').contains('2am build')).firstOrNull;
  if (question != null) await list!.jumps.reveal(messageKey(question), top: true, animate: false);
}

/// A picture as big as the [screen]: a lake at dusk, or something hard to
/// read on.
Future<String> _picture(String kind, Size screen) async {
  final rec = ui.PictureRecorder();
  final (c, all) = (Canvas(rec), Offset.zero & screen);
  final at = math.Random(7);
  void fill(Color a, Color b) => c.drawRect(all, Paint()..shader = ui.Gradient.linear(Offset.zero, all.bottomLeft, [a, b]));
  switch (kind) {
    case 'white' || 'black':
      final one = kind == 'white' ? Colors.white : Colors.black;
      fill(one, one);
    case 'noise':
      const side = 6.0;
      for (var y = 0.0; y < screen.height; y += side) {
        for (var x = 0.0; x < screen.width; x += side) {
          c.drawRect(Rect.fromLTWH(x, y, side, side), Paint()..color = Color(0xFF000000 | at.nextInt(0x1000000)));
        }
      }
    default:
      // As the desktop's shots draw it (shots/chat_style.rs), out of 430
      // by 560.
      final scale = math.max(screen.width / 430, screen.height / 560);
      c.translate((screen.width - 430 * scale) / 2, (screen.height - 560 * scale) / 2);
      c.scale(scale);
      Paint down(double from, double to, List<int> colors, [List<double>? at]) =>
          Paint()..shader = ui.Gradient.linear(Offset(0, from), Offset(0, to), [for (final x in colors) Color(x)], at);
      void shape(int color, List<double> xy) => c.drawPath(
          Path()..addPolygon([for (var i = 0; i < xy.length; i += 2) Offset(xy[i], xy[i + 1])], true), Paint()..color = Color(color));
      c.drawRect(const Rect.fromLTWH(0, 0, 430, 560), down(0, 560, const [0xFF3B5FA8, 0xFFE79A8D, 0xFFFFD59B], const [0, .42, .62]));
      c.drawCircle(const Offset(300, 292), 34, Paint()..color = const Color(0xFFFFF3CF));
      shape(0xFF7D6A93, const [0, 330, 70, 250, 120, 300, 190, 214, 262, 310, 330, 262, 430, 340, 430, 400, 0, 400]);
      shape(0xFF4A4A78, const [0, 360, 60, 318, 140, 352, 230, 300, 320, 356, 430, 316, 430, 400, 0, 400]);
      c.drawRect(const Rect.fromLTWH(0, 380, 430, 180), down(380, 560, const [0xFFE8A489, 0xFF28446F]));
      for (final r in const [Rect.fromLTWH(270, 392, 60, 3), Rect.fromLTWH(262, 410, 76, 3), Rect.fromLTWH(278, 430, 46, 3)]) {
        c.drawRect(r, Paint()..color = const Color(0xCCFFE6B8));
      }
      shape(0xFF1C2742, const [0, 560, 0, 452, 22, 392, 40, 442, 60, 368, 84, 448, 100, 408, 122, 470, 142, 442, 166, 502, 206, 522, 266, 560]);
      shape(0xFF1C2742, const [430, 560, 430, 470, 410, 418, 394, 462, 372, 404, 352, 478, 326, 494, 286, 560]);
  }
  final picture = await rec.endRecording().toImage(screen.width.round(), screen.height.round());
  final png = await picture.toByteData(format: ui.ImageByteFormat.png);
  final path = '${await NativeFiles.tempDir()}/wallpaper-shot.png';
  await File(path).writeAsBytes(png!.buffer.asUint8List(), flush: true);
  return path;
}

/// The same flings over a long chat, on each wallpaper in turn, six times,
/// there and back: on an emulator a round is slow now and then whatever is
/// drawn, so one alone says little.
Future<void> _scrolls(GuildStore store, Size screen, Future<void> Function(String, Json) set, Future<void> Function(String, {bool blur}) photo) async {
  for (var i = 0; i < 150; i++) {
    await store.send(i % 3 == 0 ? 'Message $i, a longer one: it goes over more than one line, as people’s do, with a link to https://example.org/$i in it.' : 'Message $i **here** 🦉');
  }
  await Future<void>.delayed(const Duration(seconds: 2));
  final ratio = ui.PlatformDispatcher.instance.views.first.devicePixelRatio;
  final middle = Offset(screen.width / ratio / 2, screen.height / ratio / 2);
  var pointer = 900;
  Future<void> fling(double by) async {
    final (id, clock) = (pointer++, Stopwatch()..start());
    var now = middle - Offset(0, by / 2);
    GestureBinding.instance.handlePointerEvent(PointerDownEvent(pointer: id, position: now));
    for (var i = 0; i < 12; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 8));
      final step = Offset(0, by / 12);
      now += step;
      GestureBinding.instance.handlePointerEvent(PointerMoveEvent(pointer: id, position: now, delta: step, timeStamp: clock.elapsed));
    }
    GestureBinding.instance.handlePointerEvent(PointerUpEvent(pointer: id, position: now, timeStamp: clock.elapsed));
    await Future<void>.delayed(const Duration(milliseconds: 900));
  }

  Future<void> flings() async {
    for (final by in [400.0, 400.0, 400.0, 400.0, -400.0, -400.0, -400.0, -400.0]) {
      await fling(by);
    }
  }

  await flings();
  for (var round = 1; round <= 6; round++) {
    final papers = [
      ('no wallpaper', () => set('set_wallpaper', {'paper': {'kind': 'none'}})),
      ('a gradient', () => set('set_wallpaper', {'paper': {'kind': 'preset', 'id': 'sunset'}})),
      ('a photo', () => photo('scene')),
      ('a blurred photo', () => photo('scene', blur: true)),
      ('cards on a photo', () => photo('scene')),
    ];
    for (final (what, put) in round.isOdd ? papers : papers.reversed) {
      await put();
      await set('set_wallpaper_switch', {'which': 'dim', 'on': !what.startsWith('cards')});
      await Future<void>.delayed(const Duration(seconds: 2));
      debugPrint('SGPERF scrolling on $what (round $round): ${await frames(flings)}');
    }
  }
  debugPrint('SGPERF scrolling done');
}
