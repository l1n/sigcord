// The map's ground as pictures: each part of a tile is drawn once, a little
// larger than it's shown, and that picture is moved, scaled and turned
// with the map (docs/design/friend-map.md, Frames). Drawing a city's
// streets anew each frame took a phone longer than a frame has.

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show kReleaseMode, visibleForTesting;
import 'package:flutter/painting.dart';

import 'map_draw.dart';
import 'map_meter.dart';

/// A square of the world: level, across, down (web-mercator tiles, further
/// in than the data goes), and how large it's drawn (half zooms).
typedef _Cell = (int, int, int, int);

class MapCells {
  MapCells(this._list, [this._wider]);

  /// A tile's own list, if it's here.
  final DrawList? Function(int z, int x, int y) _list;

  /// The nearest wider tile, for one that isn't here.
  final (Placed, DrawList)? Function(int z, int x, int y)? _wider;

  /// Drawn from a wider tile: made again if their own comes.
  final _coarse = <_Cell>{};

  /// Made while something rougher stood there: since when, and what, if
  /// it was their own. They come in over it, so the map sharpens and
  /// doesn't jump.
  final _born = <_Cell, (double, ui.Image?)>{};
  static const _fade = 180.0;

  /// Pictures, the one last used last.
  final _have = <_Cell, ui.Image>{};
  int _bytes = 0;
  MapLook? _look;
  double _dpr = 1;

  /// What may be kept beyond what's on screen: some five screens of a
  /// tall phone.
  static const _most = 96 << 20;

  /// Around each picture, so the next one's edge never shows the land
  /// between two.
  static const _gutter = 1.0;

  @visibleForTesting
  int get bytes => _bytes;
  @visibleForTesting
  int get count => _have.length;

  void clear() {
    for (final i in _have.values) {
      i.dispose();
    }
    _have.clear();
    _coarse.clear();
    for (final (_, old) in _born.values) {
      old?.dispose();
    }
    _born.clear();
    _bytes = 0;
  }

  ui.Image? _use(_Cell c) {
    final i = _have.remove(c);
    if (i != null) _have[c] = i;
    return i;
  }

  /// Paints [placed] (north up; the canvas is turned already) and says
  /// whether more is to be drawn: pictures are made a few a frame, what's
  /// here already standing in for them.
  bool paint(Canvas canvas, Size size, double turn, List<Placed> placed, MapLook look, double dpr, {double now = 0}) {
    if (!identical(look, _look) || dpr != _dpr) {
      clear();
      _look = look;
      _dpr = dpr;
    }
    // What a turned view covers, north up; and a little more, made while
    // there's time, so it's there when the map moves.
    final (sn, cs) = (math.sin(turn).abs(), math.cos(turn).abs());
    final mid = size.center(Offset.zero);
    final view = Rect.fromCenter(center: mid, width: size.width * cs + size.height * sn, height: size.width * sn + size.height * cs);
    final near = view.inflate(96);
    final missing = <(_Cell, Placed, Rect, bool)>[];
    final shown = <(_Cell, Rect)>[];
    for (final p in placed) {
      final scale = math.log(p.size / 256) / math.ln2;
      final deeper = math.max(0, scale.floor()), n = 1 << deeper, side = p.size / n;
      // Drawn at the next half zoom up, and shown up to a third smaller.
      final half = ((scale - deeper) * 2 - 1e-6).ceil();
      int from(double v) => v.floor().clamp(0, n - 1);
      final (x0, x1) = (from((near.left - p.left) / side), from((near.right - p.left) / side));
      final (y0, y1) = (from((near.top - p.top) / side), from((near.bottom - p.top) / side));
      for (var iy = y0; iy <= y1; iy++) {
        for (var ix = x0; ix <= x1; ix++) {
          final at = Rect.fromLTWH(p.left + ix * side, p.top + iy * side, side, side);
          if (!at.overlaps(near)) continue;
          final _Cell c = (p.z + deeper, (p.x << deeper) + ix, (p.y << deeper) + iy, half);
          final seen = at.overlaps(view);
          if (seen) shown.add((c, at));
          if (!_have.containsKey(c) || _coarse.contains(c) && _list(p.z, p.x, p.y) != null) missing.add((c, p, at, seen));
        }
      }
    }
    // The middle first, what's off the screen last.
    double far(Rect r) => (r.center - mid).distanceSquared;
    missing.sort((a, b) => a.$4 != b.$4 ? (a.$4 ? -1 : 1) : far(a.$3).compareTo(far(b.$3)));
    final clock = Stopwatch()..start();
    final first = _have.isEmpty;
    var made = 0, left = false;
    for (final (c, p, _, seen) in missing) {
      final own = _list(p.z, p.x, p.y);
      final (from, list) = own != null ? (p, own) : _wider?.call(p.z, p.x, p.y) ?? (p, null);
      if (list == null) continue;
      if (!first && made > 0 && (clock.elapsedMicroseconds > 4000 || made >= (seen ? 4 : 1))) {
        left = true;
        break;
      }
      if (first && !seen) {
        left = true;
        break;
      }
      final rough = _have.remove(c);
      if (rough != null) _bytes -= rough.width * rough.height * 4;
      _born.remove(c)?.$2?.dispose();
      _make(c, from, list, look);
      if (seen && !first && (rough != null || _under(c))) {
        _born[c] = (now, rough);
      } else {
        rough?.dispose();
      }
      own == null ? _coarse.add(c) : _coarse.remove(c);
      made++;
    }
    for (final (c, at) in shown) {
      final own = _use(c);
      if (own != null) {
        final born = _born[c];
        final t = born == null ? 1.0 : ((now - born.$1) / _fade).clamp(0.0, 1.0);
        if (t < 1) {
          left = true;
          born!.$2 == null ? _standIn(canvas, c, at) : _put(canvas, born.$2!, at);
          _put(canvas, own, at, t: t);
        } else {
          _born.remove(c)?.$2?.dispose();
          _put(canvas, own, at);
        }
        if (!kReleaseMode) MapMeter.shown++;
      } else {
        _standIn(canvas, c, at);
        if (!kReleaseMode) MapMeter.standIns++;
      }
    }
    if (!kReleaseMode) {
      MapMeter.made += made;
      MapMeter.bytes = _bytes;
    }
    while (_bytes > _most && _have.length > shown.length) {
      final gone = _have.keys.first, old = _have.remove(gone)!;
      _coarse.remove(gone);
      _born.remove(gone)?.$2?.dispose();
      _bytes -= old.width * old.height * 4;
      old.dispose();
    }
    return left;
  }

  void _make(_Cell c, Placed p, DrawList list, MapLook look) {
    final (level, x, y, half) = c;
    final deeper = level - p.z, n = 1 << deeper, part = extent / n;
    final zoom = level + half / 2;
    final side = 256 * math.pow(2, half / 2) * _dpr;
    final px = side.ceil() + 2 * _gutter.toInt();
    final rec = ui.PictureRecorder();
    final canvas = Canvas(rec);
    final k = side / part;
    final corner = Offset((x - (p.x << deeper)) * part, (y - (p.y << deeper)) * part);
    canvas.drawRect(Rect.fromLTWH(0, 0, px.toDouble(), px.toDouble()), Paint()..color = look.of(land));
    canvas.translate(_gutter, _gutter);
    canvas.scale(k);
    canvas.translate(-corner.dx, -corner.dy);
    // Widths are in the screen's points, k in its pixels.
    paintList(canvas, list, (corner & Size.square(part)).inflate(2 / k), zoom, k / _dpr, look);
    final pic = rec.endRecording();
    final image = pic.toImageSync(px, px);
    pic.dispose();
    _have[c] = image;
    _bytes += px * px * 4;
  }

  /// [part] of the picture (0 to 1 each way) onto [at].
  void _put(Canvas canvas, ui.Image i, Rect at, {Rect part = const Rect.fromLTWH(0, 0, 1, 1), double t = 1}) {
    final side = i.width - 2 * _gutter;
    var src = Rect.fromLTWH(_gutter + part.left * side, _gutter + part.top * side, part.width * side, part.height * side);
    final k = at.width / src.width;
    src = src.inflate(_gutter / 2);
    canvas.drawImageRect(i, src, at.inflate(_gutter / 2 * k), Paint()..color = Color.fromRGBO(0, 0, 0, t)..filterQuality = FilterQuality.low..isAntiAlias = false);
  }

  /// Whether anything would stand in for it.
  bool _under(_Cell c) {
    final (level, x, y, half) = c;
    if (_any(level, x, y, but: half) != null) return true;
    for (var up = 1; up <= math.min(6, level); up++) {
      if (_any(level - up, x >> up, y >> up) != null) return true;
    }
    return false;
  }

  ui.Image? _any(int level, int x, int y, {int? but}) {
    for (var h = 2; h >= -1; h--) {
      if (h == but) continue;
      final i = _use((level, x, y, h));
      if (i != null) return i;
    }
    return null;
  }

  /// The same square drawn for another zoom, a part of a larger one, or
  /// the smaller ones in it.
  void _standIn(Canvas canvas, _Cell c, Rect at) {
    final (level, x, y, half) = c;
    if (_any(level, x, y, but: half) case final i?) return _put(canvas, i, at);
    for (var up = 1; up <= math.min(6, level); up++) {
      final i = _any(level - up, x >> up, y >> up);
      if (i == null) continue;
      final f = 1 / (1 << up), mask = (1 << up) - 1;
      _put(canvas, i, at, part: Rect.fromLTWH((x & mask) * f, (y & mask) * f, f, f));
      break;
    }
    final s = at.width / 2;
    for (final (dx, dy) in const [(0, 0), (1, 0), (0, 1), (1, 1)]) {
      if (_any(level + 1, x * 2 + dx, y * 2 + dy) case final i?) _put(canvas, i, Rect.fromLTWH(at.left + dx * s, at.top + dy * s, s, s));
    }
  }
}
