// Screenshots and timings of chat colours and wallpapers on the demo
// (`sg_open` chat-style, chat-color, wallpaper-…; docs/design/
// chat-colours.md): the page, the colour editor, #general on a wallpaper in
// a theme ("wallpaper-photo-light"), and SGPERF lines in the log for
// scrolling with none, a gradient and a photo ("wallpaper-perf").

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

  await set('set_chat_color', {'color': {'kind': 'preset', 'id': 'fluorescent'}});
  switch (open) {
    case 'chat-style':
      await photo('hills');
      if (context.mounted) unawaited(showChatStyle(context, store, place));
    case 'chat-color':
      final draft = await store.guild.call('color_draft', const {}) as Json;
      if (!context.mounted) return;
      unawaited(Navigator.of(context).push<void>(MaterialPageRoute(
          builder: (_) => ColorEditorPage(store: store, place: place, draft: {...draft, 'gradient': true}))));
    case 'wallpaper-perf':
      await _scrolls(store, screen, set, photo);
    default:
      final [_, kind, ...theme] = open.split('-');
      if (theme.isNotEmpty) Appearance.instance.choose(theme.join('-'));
      switch (kind) {
        case 'photo' || 'blur':
          await photo('hills', blur: kind == 'blur');
        case 'white' || 'black' || 'noise':
          await photo(kind);
        default:
          await set('set_wallpaper', {'paper': {'kind': 'preset', 'id': kind}});
      }
  }
}

/// A picture as big as the [screen]: hills at dusk, or something hard to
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
      fill(const Color(0xFF274690), const Color(0xFFF6AE2D));
      c.drawCircle(Offset(screen.width * .7, screen.height * .3), screen.width * .12, Paint()..color = const Color(0xFFFFF3C4));
      for (final (i, color) in const [Color(0xFF7D4E57), Color(0xFF3F612D), Color(0xFF14281D)].indexed) {
        final top = screen.height * (.55 + i * .13);
        final hill = Path()..moveTo(0, screen.height);
        for (var x = 0.0; x <= screen.width; x += 8) {
          hill.lineTo(x, top + math.sin(x / screen.width * (5 + i * 2) + i * 2) * screen.height * .05 + at.nextDouble() * 6);
        }
        c.drawPath(hill..lineTo(screen.width, screen.height), Paint()..color = color);
      }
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
      ('a photo', () => photo('hills')),
      ('a blurred photo', () => photo('hills', blur: true)),
    ];
    for (final (what, put) in round.isOdd ? papers : papers.reversed) {
      await put();
      await Future<void>.delayed(const Duration(seconds: 2));
      debugPrint('SGPERF scrolling on $what (round $round): ${await frames(flings)}');
    }
  }
  debugPrint('SGPERF scrolling done');
}
