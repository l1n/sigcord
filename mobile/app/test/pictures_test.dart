// Pictures decoded at the size they're shown, and what's kept of them let go
// (pictures.dart; docs/design/picture-memory.md).

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart' hide within;
import 'package:signal_guilds/pictures.dart';
import 'package:signal_guilds/steady.dart';

/// A PNG [w] by [h].
Future<Uint8List> png(int w, int h) async {
  final r = ui.PictureRecorder();
  Canvas(r).drawRect(Rect.fromLTWH(0, 0, w.toDouble(), h.toDouble()), Paint()..color = const Color(0xFF8E6E53));
  final i = await r.endRecording().toImage(w, h);
  return (await i.toByteData(format: ui.ImageByteFormat.png))!.buffer.asUint8List();
}

/// The size [picture] is decoded at.
Future<Size> decoded(ImageProvider picture) async {
  final got = Completer<Size>();
  picture.resolve(ImageConfiguration.empty).addListener(ImageStreamListener((i, _) => got.complete(Size(i.image.width.toDouble(), i.image.height.toDouble())), onError: (e, _) => got.completeError(e)));
  return got.future;
}

void main() {
  testWidgets('a picture is decoded at the size it’s shown', (tester) async {
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    late BuildContext context;
    await tester.pumpWidget(Builder(builder: (c) {
      context = c;
      return const SizedBox();
    }));
    await tester.runAsync(() async {
      final wide = MemoryImage(await png(1600, 800)), small = MemoryImage(await png(40, 30));
      // A circle 48 points across, filled by the shorter side.
      expect(await decoded(filling(wide, 48, context)), const Size(192, 96));
      expect(await decoded(filling(small, 48, context)), const Size(40, 30));
      // Shown whole in 400 by 600.
      expect(await decoded(within(wide, const Size(400, 600), context)), const Size(800, 400));
      expect(await decoded(within(small, const Size(400, 600), context)), const Size(40, 30));
    });
    // The same picture at the same size is the same one to Flutter's cache.
    final b = Uint8List(4);
    expect(Filling(MemoryImage(b), 96), Filling(MemoryImage(b), 96));
    expect(Filling(MemoryImage(b), 96), isNot(Filling(MemoryImage(b), 48)));
  });

  group('what was loaded', () {
    // Nobody but the shelf holds these loads.
    Kept<Uint8List> filled(int n) {
      final k = Kept.bytes(most: 100, count: 8);
      for (var i = 0; i < n; i++) {
        k.put('$i', Future.value(Uint8List(30)));
      }
      return k;
    }

    test('is kept up to a number of bytes, the last used last to go', () async {
      final k = filled(3);
      await pumpEventQueue();
      expect(k.held, 90);
      final first = k['0'];
      final held = k.put('3', Future.value(Uint8List(30)));
      await pumpEventQueue();
      expect(k.held, 90);
      expect(k['0'], same(first));
      expect(k['3'], same(held));
    });

    test('isn’t loaded twice while something holds it', () async {
      final k = Kept.bytes(most: 100, count: 8);
      var loads = 0;
      Future<Uint8List?> load() => k.putIfAbsent('big', () async {
            loads++;
            return Uint8List(5000);
          });
      final shown = load();
      await pumpEventQueue();
      for (var i = 0; i < 20; i++) {
        k.put('$i', Future.value(Uint8List(30)));
        await pumpEventQueue();
        expect(load(), same(shown));
      }
      k.letGo();
      expect(k.held, 0);
      expect(load(), same(shown));
      expect(loads, 1);
    });

    test('goes when memory is short, but not what’s on its way', () async {
      final k = filled(3), coming = Completer<Uint8List?>();
      k.put('coming', coming.future);
      final none = k.put('none', Future.value(null));
      await pumpEventQueue();
      k.letGo();
      expect(k.held, 0);
      expect(k['coming'], same(coming.future));
      expect(k['none'], same(none));
      coming.complete(Uint8List(10));
      await pumpEventQueue();
      expect(k.held, 10);
      k.remove('coming');
      expect(k.held, 0);
    });
  });

  testWidgets('memory runs short: what isn’t shown goes, and what is doesn’t blink', (tester) async {
    PictureMemory.instance.start();
    addTearDown(() => WidgetsBinding.instance.removeObserver(PictureMemory.instance));
    final cache = PaintingBinding.instance.imageCache;
    expect(cache.maximumSizeBytes, 48 << 20);
    final k = Kept.bytes(most: 1 << 30, count: 100);
    final shown = (await tester.runAsync(() => png(64, 64)))!, other = (await tester.runAsync(() => png(64, 64)))!;
    await tester.runAsync(() => decoded(MemoryImage(other)));
    k.put('other', Future.value(other));
    var gaps = 0;
    Widget app() => Directionality(
        textDirection: TextDirection.ltr,
        child: Loaded<Uint8List>(
            future: k.putIfAbsent('shown', () async => shown),
            builder: (context, snap) {
              if (snap.data == null) gaps++;
              return snap.data == null ? const SizedBox() : Image.memory(snap.data!, gaplessPlayback: true);
            }));
    await tester.pumpWidget(app());
    bool shows() => tester.widgetList<RawImage>(find.byType(RawImage)).any((w) => w.image != null);
    for (var i = 0; i < 500 && !shows(); i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
      await tester.pump();
    }
    expect(shows(), isTrue);
    for (final short in <void Function()>[
      tester.binding.handleMemoryPressure,
      () => tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused),
    ]) {
      gaps = 0;
      short();
      expect(cache.currentSizeBytes, 0);
      expect(k.held, 0);
      await tester.pumpWidget(app());
      await tester.pump();
      expect(gaps, 0);
      expect(tester.widget<RawImage>(find.byType(RawImage)).image, isNotNull);
      k.put('other', Future.value(other));
      await tester.pump();
    }
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
  });

  test('none is decoded whole where it’s shown small', () {
    // A photo's bytes straight into a widget are decoded at the size the
    // camera made them: 48 MB for a face.
    final bare = RegExp(r'backgroundImage: [^,;]*?(?<!filling\()\b(MemoryImage|FileImage)\(');
    final bad = [
      for (final f in Directory('lib').listSync(recursive: true).whereType<File>())
        if (f.path.endsWith('.dart') && bare.hasMatch(f.readAsStringSync())) f.path
    ];
    expect(bad, isEmpty);
  });
}
