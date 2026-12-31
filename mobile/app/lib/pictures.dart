// Pictures decoded at the size they're shown, and what's kept of them let go
// when the phone is short of memory or the app goes to the background
// (docs/design/picture-memory.md, On the phones).

import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' show TargetImageSize;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'player.dart' show Videos;
import 'pure.dart';

/// [picture] for a square or circle [side] points across: as many pixels as
/// fill it, never more than it has.
ImageProvider filling(ImageProvider picture, double side, BuildContext context) =>
    Filling(picture, (side * MediaQuery.devicePixelRatioOf(context)).ceil());

/// [picture] for a box of [size] it's shown whole in.
ImageProvider within(ImageProvider picture, Size size, BuildContext context) {
  final d = MediaQuery.devicePixelRatioOf(context);
  int px(double p) => math.max(1, (p * d).ceil());
  return ResizeImage(picture, width: px(size.width), height: px(size.height), policy: ResizeImagePolicy.fit);
}

/// [picture] decoded so its shorter side is [px] pixels: ResizeImage's
/// `fit` has the longer one, which blurs a photo that fills its circle.
@immutable
class Filling extends ImageProvider<(Object, int)> {
  const Filling(this.picture, this.px);
  final ImageProvider picture;
  final int px;

  @override
  Future<(Object, int)> obtainKey(ImageConfiguration configuration) => picture.obtainKey(configuration).then((k) => (k, px));

  @override
  ImageStreamCompleter loadImage((Object, int) key, ImageDecoderCallback decode) => picture.loadImage(
        key.$1,
        (buffer, {getTargetSize}) => decode(buffer, getTargetSize: (w, h) {
          final by = key.$2 / math.max(1, math.min(w, h));
          return by >= 1 ? const TargetImageSize() : TargetImageSize(width: math.max(1, (w * by).round()), height: math.max(1, (h * by).round()));
        }),
      );

  @override
  bool operator ==(Object other) => other is Filling && other.picture == picture && other.px == px;
  @override
  int get hashCode => Object.hash(picture, px);
}

/// What was loaded and can be again, by name: the last used up to [most]
/// bytes and [count] of them. One let go is still given while something
/// holds its load, as whatever draws it does: a picture on the screen isn't
/// loaded twice, however little is kept.
class Kept<T extends Object> {
  Kept({required this.most, required this.count, required this.size}) {
    _all.removeWhere((k) => k.target == null);
    _all.add(WeakReference(this));
  }

  static Kept<Uint8List> bytes({required int most, required int count}) => Kept(most: most, count: count, size: (b) => b.length);

  final int most;
  final int count;
  final int Function(T) size;

  static final _all = <WeakReference<Kept>>[];
  final _have = <String, _Load<T>>{};
  final _gone = <String, WeakReference<Future<T?>>>{};
  int _held = 0;

  /// Bytes held.
  int get held => _held;

  /// [key]'s load, the last used from now on.
  Future<T?>? operator [](String key) {
    final one = _have.remove(key);
    if (one != null) {
      _have[key] = one;
      return one.load;
    }
    final load = _gone.remove(key)?.target;
    return load == null ? null : put(key, load);
  }

  Future<T?> put(String key, Future<T?> load) {
    remove(key);
    final one = _have[key] = _Load(load);
    load.then((got) {
      one.size = got == null ? 0 : size(got);
      if (identical(_have[key], one)) {
        _held += one.size!;
        _trim();
      }
    }, onError: (_) {});
    _trim();
    return load;
  }

  Future<T?> putIfAbsent(String key, Future<T?> Function() load) => this[key] ?? put(key, load());

  void remove(String key) {
    _held -= _have.remove(key)?.size ?? 0;
    _gone.remove(key);
  }

  void clear() {
    _have.clear();
    _gone.clear();
    _held = 0;
  }

  /// All that's here goes, but for what something holds. What's still
  /// loading stays, and that there was nothing.
  void letGo() => [
        for (final e in _have.entries)
          if ((e.value.size ?? 0) > 0) e.key
      ].forEach(_drop);

  void _trim() {
    while (_have.length > 1 && (_held > most || _have.length > count)) {
      _drop(_have.keys.first);
    }
  }

  void _drop(String key) {
    final one = _have.remove(key)!;
    _held -= one.size ?? 0;
    if (_gone.length >= 200) _gone.removeWhere((_, w) => w.target == null);
    _gone[key] = WeakReference(one.load);
  }
}

class _Load<T extends Object> {
  _Load(this.load);
  final Future<T?> load;

  /// Null until it's here.
  int? size;
}

/// Lets go of every [Kept], and with Flutter's own of the decoded pictures,
/// when the system is short of memory or the app isn't on the screen.
class PictureMemory with WidgetsBindingObserver {
  static final instance = PictureMemory();

  /// Others that let go then: the wallpapers', which aren't in the cache.
  static final also = <void Function()>{};

  void start() {
    WidgetsBinding.instance.addObserver(this);
    PaintingBinding.instance.imageCache.maximumSizeBytes = Pure.pictureBudget;
  }

  static void letGo() {
    // What's drawn is held by its widget, so coming back doesn't blink.
    PaintingBinding.instance.imageCache.clear();
    for (final k in Kept._all) {
      k.target?.letGo();
    }
    Videos.letGo();
    also.toList().forEach((f) => f());
  }

  /// Android's onTrimMemory and iOS's memory warning, through Flutter.
  @override
  void didHaveMemoryPressure() => letGo();

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.paused) letGo();
  }
}
