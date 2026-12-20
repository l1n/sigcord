// Sticker screenshots and timings on the demo (`sg_open` sticker-…; see
// DESIGN.md, Stickers): a chat of 24 stickers in #memes, the picker, its
// preview, Manage and a sticker's pack, and SGPERF lines in the log,
// the old way against ours where both can still run.

import 'dart:async';
import 'dart:convert';
import 'dart:io' show ProcessInfo;
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

import 'emoji.dart' show showEmojiPicker;
import 'sticker_pack.dart' show showStickerPack;
import 'sticker_panel.dart';
import 'store.dart';

void _perf(String line) => debugPrint('SGPERF $line');

double get _rssMb => ProcessInfo.currentRss / (1 << 20);

/// The longest the UI isolate was kept busy while [f] ran, in ms: a 2 ms
/// timer that fires late fired after a stall (a dropped frame past 16).
Future<(T, double)> _stalls<T>(Future<T> Function() f) async {
  var worst = 0.0;
  final gap = Stopwatch()..start();
  final t = Timer.periodic(const Duration(milliseconds: 2), (_) {
    final ms = gap.elapsedMicroseconds / 1000;
    if (ms > worst) worst = ms;
    gap.reset();
  });
  final r = await f();
  t.cancel();
  return (r, worst);
}

/// Frames drawn while [f] runs: how many, and the slow ones.
Future<String> _frames(Future<void> Function() f) async {
  final got = <FrameTiming>[];
  void on(List<FrameTiming> t) => got.addAll(t);
  SchedulerBinding.instance.addTimingsCallback(on);
  await f();
  // Timings come in batches; let the last one land.
  await Future<void>.delayed(const Duration(milliseconds: 1200));
  SchedulerBinding.instance.removeTimingsCallback(on);
  if (got.isEmpty) return 'no frames';
  final build = got.map((t) => t.buildDuration.inMicroseconds / 1000).toList()..sort();
  final raster = got.map((t) => t.rasterDuration.inMicroseconds / 1000).toList()..sort();
  final slow = got.where((t) => t.totalSpan.inMicroseconds > 16667).length;
  String q(List<double> v, double p) => v[((v.length - 1) * p).round()].toStringAsFixed(1);
  return '${got.length} frames, build p50 ${q(build, .5)} p90 ${q(build, .9)} max ${q(build, 1)} ms, '
      'raster p50 ${q(raster, .5)} p90 ${q(raster, .9)} max ${q(raster, 1)} ms, over 16 ms: $slow';
}

Future<void> openStickerShot(BuildContext context, GuildStore store, String open) async {
  final rss0 = _rssMb;
  final sw = Stopwatch()..start();
  await store.guild.call('demo.sticker_chat', {'count': 24});
  _perf('sticker packs and chat made in ${sw.elapsedMilliseconds} ms');
  final memes = store.allChannels.where((c) => c['name'] == 'memes').firstOrNull;
  if (memes == null) return;
  sw.reset();
  await store.selectChannel(memes);
  for (var i = 0; i < 80 && store.messages.where((m) => m['sticker'] != null).length < 24; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 100));
    await store.selectChannel(memes);
  }
  _perf('#memes open with ${store.messages.where((m) => m['sticker'] != null).length} stickers in ${sw.elapsedMilliseconds} ms');
  if (!context.mounted) return;
  switch (open) {
    case 'sticker-chat':
      // The chat's stickers loading and playing; the script scrolls it.
      final f = await _frames(() => Future<void>.delayed(const Duration(seconds: 10)));
      _perf('chat of stickers, loading, playing and scrolled for 10 s: $f; RSS ${rss0.round()} -> ${_rssMb.round()} MB');
    case 'sticker-picker' || 'sticker-preview':
      await Future<void>.delayed(const Duration(seconds: 2));
      if (!context.mounted) return;
      final rss = _rssMb;
      screenshotFlags.add('stickers');
      final f = await _frames(() async {
        unawaited(showEmojiPicker(context, store, allowStickers: true));
        await Future<void>.delayed(const Duration(seconds: 4));
      });
      _perf('picker opened and settled (4 s): $f; RSS ${rss.round()} -> ${_rssMb.round()} MB');
    case 'sticker-manage':
      unawaited(Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => StickerManagePage(store: store))));
    case 'sticker-card':
      // A sticker in the chat, tapped: its pack.
      final st = store.messages.lastWhere((m) => m['sticker'] != null)['sticker'] as Json;
      unawaited(showStickerPack(context, store, st['pack'] as Json, marked: st['sticker_id'] as int?));
    case 'sticker-perf':
      await _compare(store);
  }
}

/// The old ways against ours, on this device, both warm in the core.
Future<void> _compare(GuildStore store) async {
  final g = store.guild;
  final shelf = ((await g.call('sticker_shelf', {'server': store.serverId}) as List?) ?? const []).cast<Json>();
  final bouncy = shelf.firstWhere((p) => p['title'] == 'Bouncy')['pack'] as Json;
  final info = await g.call('sticker_pack', {'pack_id': bouncy['pack_id'], 'pack_key': bouncy['pack_key']}) as Json;
  final ids = [for (final s in (info['stickers'] as List).cast<Json>()) s['id'] as int];
  // 24 pictures, as a screen of the chat asks for; warm the core first.
  final asks = [for (var i = 0; i < 24; i++) {'pack_id': bouncy['pack_id'], 'pack_key': bouncy['pack_key'], 'sticker_id': ids[i % ids.length]}];
  for (final a in asks.take(ids.length)) {
    await g.bytes('sticker_image', a);
  }
  for (var round = 1; round <= 2; round++) {
    // Old: base64 in the JSON, through the one worker every call shares,
    // decoded on the UI isolate.
    var sw = Stopwatch()..start();
    var (n, stall) = await _stalls(() async {
      final got = await Future.wait([for (final a in asks) g.call('sticker_image', a).then((b) => base64Decode(b as String).length)]);
      return got.fold<int>(0, (x, y) => x + y);
    });
    _perf('24 sticker pictures (${(n / (1 << 20)).toStringAsFixed(1)} MB), old way: ${sw.elapsedMilliseconds} ms, UI isolate stalled up to ${stall.toStringAsFixed(1)} ms (round $round)');
    sw = Stopwatch()..start();
    (n, stall) = await _stalls(() async {
      final got = await Future.wait([for (final a in asks) g.bytes('sticker_image', a).then((b) => b.length)]);
      return got.fold<int>(0, (x, y) => x + y);
    });
    _perf('24 sticker pictures, now: ${sw.elapsedMilliseconds} ms, UI isolate stalled up to ${stall.toStringAsFixed(1)} ms (round $round)');

    // Old picker: every pack's details, one after another, before anything shows.
    sw = Stopwatch()..start();
    await g.call('manifest', {'server': store.serverId});
    final mine = ((await g.call('installed_sticker_packs') as List?) ?? const []).cast<Json>();
    final refs = [...shelf.where((p) => p['source'] == 'server').map((p) => p['pack'] as Json), ...mine.map((p) => p['pack'] as Json)];
    for (final r in refs) {
      await g.call('sticker_pack', {'pack_id': r['pack_id'], 'pack_key': r['pack_key']});
    }
    _perf('picker content, old way (${refs.length} packs, serially): ${sw.elapsedMilliseconds} ms (round $round)');
    sw = Stopwatch()..start();
    await Future.wait([g.call('sticker_shelf', {'server': store.serverId}), g.call('recent_stickers')]);
    await g.call('sticker_pack', {'pack_id': bouncy['pack_id'], 'pack_key': bouncy['pack_key']});
    _perf('picker content, now (shelf and Recents, then the pack shown): ${sw.elapsedMilliseconds} ms (round $round)');
  }

  // Decoding one animated sticker: every frame at full size against at
  // the size it's drawn in the chat.
  final bytes = await g.bytes('sticker_image', asks.first);
  final px = (chatStickerSize * ui.PlatformDispatcher.instance.views.first.devicePixelRatio).ceil();
  for (final (label, w) in [('full size', null), ('$px px (the chat)', px)]) {
    final sw = Stopwatch()..start();
    final c = await ui.instantiateImageCodec(bytes, targetWidth: w);
    var size = 0;
    for (var i = 0; i < c.frameCount; i++) {
      final f = await c.getNextFrame();
      size = f.image.width * f.image.height * 4;
      f.image.dispose();
    }
    _perf('one animated sticker, ${c.frameCount} frames at $label: ${sw.elapsedMilliseconds} ms, ${(size / 1024).round()} KB a frame');
    c.dispose();
  }
}
