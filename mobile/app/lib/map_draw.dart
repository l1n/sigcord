// The friend map's drawing: draw lists from guild-map (OpenFreeMap tiles,
// styled in Rust; see crates/guild-map/src/draw.rs for the format), the
// web-mercator camera, and a CustomPainter. No map packages.

import 'dart:convert' show utf8;
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show kReleaseMode, mergeSort;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'map_meter.dart';

/// Tile units across a tile.
const extent = 4096.0;

/// OpenMapTiles' data stops at zoom 14; nearer in, tiles are drawn larger.
const maxDataZoom = 14;

/// What's painted under everything (guild_map::style::LAND).
const land = Color(0xFFF5F1E8);

/// How the map's own colours show: as styled, or each swapped for a
/// palette's own (guild_map::palette, through `map_look`).
class MapLook {
  const MapLook.day()
      : colors = null,
        dark = false;
  const MapLook(Map<int, int> this.colors, {required this.dark});

  /// RGB → RGB.
  final Map<int, int>? colors;

  /// Light words on dark land.
  final bool dark;

  Color of(Color c) {
    final n = colors?[c.toARGB32() & 0xFFFFFF];
    return n == null ? c : Color((c.toARGB32() & 0xFF000000) | n);
  }
}

class DrawItem {
  DrawItem(this.fill, this.color, this.width, this.growth, this.from, this.paths);
  final bool fill;
  final Color color;
  final double width;
  final double growth;

  /// Not drawn further out than this.
  final double from;
  final List<Int16List> paths;

  /// What must be drawn as one (a line; an outline and its holes), so a
  /// part of the tile is drawn without the rest of it.
  late final List<_Piece> _pieces = _cut();

  List<_Piece> _cut() {
    final out = <_Piece>[];
    for (var i = 0; i < paths.length; i++) {
      final p = paths[i];
      if (p.length < 4) continue;
      var (x0, y0, x1, y1) = (p[0], p[1], p[0], p[1]);
      var area = 0;
      for (var k = 2; k + 1 < p.length; k += 2) {
        final x = p[k], y = p[k + 1];
        if (x < x0) x0 = x;
        if (x > x1) x1 = x;
        if (y < y0) y0 = y;
        if (y > y1) y1 = y;
        if (fill) area += p[k - 2] * y - x * p[k - 1];
      }
      if (fill && area < 0 && out.isNotEmpty) {
        // A hole, in the outline before it.
        out.last.to = i + 1;
      } else {
        out.add(_Piece(i, i + 1, x0, y0, x1, y1));
      }
    }
    return out;
  }

  /// What of it comes into [box] (tile units), or null.
  Path? within(Rect box) {
    Path? p;
    for (final c in _pieces) {
      if (c.x1 < box.left || c.x0 > box.right || c.y1 < box.top || c.y0 > box.bottom) continue;
      p ??= Path()..fillType = PathFillType.nonZero;
      for (var i = c.from; i < c.to; i++) {
        final pts = paths[i];
        if (pts.length < 4) continue;
        p.moveTo(pts[0].toDouble(), pts[1].toDouble());
        for (var k = 2; k + 1 < pts.length; k += 2) {
          p.lineTo(pts[k].toDouble(), pts[k + 1].toDouble());
        }
        if (fill) p.close();
      }
    }
    return p;
  }
}

class _Piece {
  _Piece(this.from, this.to, this.x0, this.y0, this.x1, this.y1);
  final int from;
  int to;
  final int x0, y0, x1, y1;
}

class DrawLabel {
  DrawLabel(this.x, this.y, this.size, this.color, this.rank, this.text);
  final double x, y, size;
  final Color color;
  final int rank;
  final String text;
}

class DrawList {
  DrawList(this.z, this.x, this.y, this.items, this.labels);
  final int z, x, y;
  final List<DrawItem> items;
  final List<DrawLabel> labels;

  /// RRGGBBAA, as Rust writes it, to a Flutter colour.
  static Color _color(int rgba) => Color(((rgba & 0xFF) << 24) | (rgba >> 8));

  // Not translated: for the log.
  /// Throws [FormatException] on anything malformed.
  static DrawList decode(Uint8List bytes) {
    final b = ByteData.sublistView(bytes);
    var i = 0;
    void need(int n) {
      if (i + n > bytes.length) throw const FormatException('truncated draw list');
    }

    int u8() {
      need(1);
      return b.getUint8(i++);
    }

    int u16() {
      need(2);
      final v = b.getUint16(i, Endian.little);
      i += 2;
      return v;
    }

    int u32() {
      need(4);
      final v = b.getUint32(i, Endian.little);
      i += 4;
      return v;
    }

    int i16() {
      need(2);
      final v = b.getInt16(i, Endian.little);
      i += 2;
      return v;
    }

    double f32() {
      need(4);
      final v = b.getFloat32(i, Endian.little);
      i += 4;
      return v;
    }

    need(4);
    if (bytes[0] != 0x53 || bytes[1] != 0x47 || bytes[2] != 0x4D || bytes[3] != 0x54) throw const FormatException('not a draw list');
    i = 4;
    if (u8() != 2) throw const FormatException('unknown draw list version');
    final z = u8(), x = u32(), y = u32();
    final items = <DrawItem>[];
    for (var n = u16(); n > 0; n--) {
      final fill = u8() == 0;
      final color = _color(u32());
      final width = f32(), growth = f32(), from = f32();
      final paths = <Int16List>[];
      for (var m = u32(); m > 0; m--) {
        final pts = u32();
        need(pts * 4);
        final out = Int16List(pts * 2);
        // As they lie: every phone and Mac is little-endian too.
        out.buffer.asUint8List().setRange(0, pts * 4, bytes, i);
        i += pts * 4;
        paths.add(out);
      }
      items.add(DrawItem(fill, color, width, growth, from, paths));
    }
    final labels = <DrawLabel>[];
    for (var n = u16(); n > 0; n--) {
      final lx = i16(), ly = i16();
      final size = u8(), color = _color(u32()), rank = u8(), len = u16();
      need(len);
      final text = utf8.decode(Uint8List.sublistView(bytes, i, i + len), allowMalformed: true);
      i += len;
      labels.add(DrawLabel(lx.toDouble(), ly.toDouble(), size.toDouble(), color, rank, text));
    }
    return DrawList(z, x, y, items, labels);
  }
}

// ------------------------------------------------------------------ camera

/// Web-mercator tile x, y (fractional) at zoom [z].
(double, double) tileXY(double lat, double lon, num z) {
  final l = lat.clamp(-85.05112878, 85.05112878) * math.pi / 180;
  final n = math.pow(2, z).toDouble();
  final y = (1 - math.log(math.tan(l) + 1 / math.cos(l)) / math.pi) / 2 * n;
  return ((lon + 180) / 360 * n, y);
}

(double, double) tileLatLon(double x, double y, num z) {
  final n = math.pow(2, z).toDouble();
  final s = math.pi * (1 - 2 * y / n);
  final lat = math.atan((math.exp(s) - math.exp(-s)) / 2) * 180 / math.pi;
  return (lat, x / n * 360 - 180);
}

double _wrap(double lon) => (lon + 180) % 360 - 180;

/// A tile to draw and where it lands, as if north were up: the map is then
/// turned about the view's middle.
class Placed {
  Placed(this.z, this.x, this.y, this.left, this.top, this.size);
  final int z, x, y;
  final double left, top, size;
  String get key => '$z/$x/$y';
}

/// Where the map looks. How it moves is guild_core::map_stage's; this only
/// places things in it, for the painters.
class Camera {
  Camera(this.lat, this.lon, this.zoom, [this.bearing = 0]);
  final double lat, lon, zoom;

  /// Degrees clockwise from north that point up the screen.
  final double bearing;

  /// How far the map is turned on screen, in radians clockwise.
  double get turn => -bearing * math.pi / 180;

  late final double _world = 256 * math.pow(2, zoom).toDouble();
  late final (double, double) _centre = tileXY(lat, lon, 0);
  late final (double, double) _sinCos = (math.sin(turn), math.cos(turn));

  Offset toScreen(double la, double lo, Size s) {
    final (x, y) = tileXY(la, lo, 0);
    return onScreen(x, y, s);
  }

  /// Of a spot in the world's own measure, 0 to 1 each way.
  Offset onScreen(double x, double y, Size s) {
    final (cx, cy) = _centre;
    // The shorter way round the world.
    final dx = ((x - cx + 0.5) % 1.0 - 0.5) * _world, dy = (y - cy) * _world;
    final (sn, cs) = _sinCos;
    return Offset(s.width / 2 + dx * cs - dy * sn, s.height / 2 + dx * sn + dy * cs);
  }

  (double, double) fromScreen(Offset p, Size s) {
    final (cx, cy) = _centre;
    final (sn, cs) = _sinCos;
    final dx = p.dx - s.width / 2, dy = p.dy - s.height / 2;
    final (la, lo) = tileLatLon(cx + (dx * cs + dy * sn) / _world, (cy + (dy * cs - dx * sn) / _world).clamp(0.0, 1.0), 0);
    return (la, _wrap(lo));
  }

  double get metresPerPixel => 156543.03392 * math.cos(lat * math.pi / 180) / math.pow(2, zoom);

  /// The zoom-[z] tile range a view covers: x0, y0, x1, y1.
  (int, int, int, int) tileBox(int z, Size s) {
    var (x0, y0, x1, y1) = (double.infinity, double.infinity, 0.0, 0.0);
    for (final p in [Offset.zero, Offset(s.width, 0), Offset(0, s.height), Offset(s.width, s.height)]) {
      final (la, lo) = fromScreen(p, s);
      final (x, y) = tileXY(la, lo, z);
      (x0, y0, x1, y1) = (math.min(x0, x), math.min(y0, y), math.max(x1, x), math.max(y1, y));
    }
    final max = (1 << z) - 1;
    int c(double v) => v.floor().clamp(0, max);
    return (c(x0), c(y0), c(x1), c(y1));
  }
}

// ------------------------------------------------------------------ painter

/// A tile to paint: its own list, or an ancestor's part until it arrives
/// (fx, fy, frac: where in the ancestor, and how much of it).
class TileDraw {
  TileDraw(this.placed, this.list, [this.part]);
  final Placed placed;
  final DrawList list;
  final (double, double, double)? part;
}

/// What of [list] lies in [box] (tile units), as it's drawn at [zoom] with
/// [k] pixels to a unit.
void paintList(Canvas canvas, DrawList list, Rect box, double zoom, double k, MapLook look) {
  for (final item in list.items) {
    if (zoom < item.from) continue;
    final w = item.fill ? 0.0 : math.max(0.5, item.width * math.pow(item.growth, zoom - list.z)) / k;
    final path = item.within(box.inflate(w + 1 / k));
    if (path == null) continue;
    final paint = Paint()..color = look.of(item.color);
    if (!item.fill) {
      paint
        ..style = PaintingStyle.stroke
        ..strokeWidth = w
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round;
    }
    canvas.drawPath(path, paint);
    if (!kReleaseMode) MapMeter.paths++;
  }
}

class MapPainter extends CustomPainter {
  MapPainter({
    required this.camera,
    required this.tiles,
    this.fog,
    this.circles = const [],
    this.route,
    this.labels = true,
    this.ground,
    this.look = const MapLook.day(),
    this.fogColor = const Color(0x992B2D31),
    this.routeColor = const Color(0xE63A76F0),
    super.repaint,
  });
  final Camera camera;
  final List<TileDraw> tiles;

  /// Explored zoom-15 cells, when the footprint is shown.
  final List<(int, int)>? fog;

  /// Accuracy rings: lat, lon, metres, colour.
  final List<(double, double, double, Color)> circles;
  final ((double, double), (double, double))? route;
  final bool labels;

  /// Paints the ground in place of [tiles].
  final void Function(Canvas canvas, Size size)? ground;
  final MapLook look;

  /// The theme's: unexplored land under its window colour, the On My Way
  /// line in its accent.
  final Color fogColor;
  final Color routeColor;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(Offset.zero & size, Paint()..color = look.of(land));
    canvas.save();
    canvas.clipRect(Offset.zero & size);
    canvas.save();
    if (camera.bearing != 0) {
      canvas.translate(size.width / 2, size.height / 2);
      canvas.rotate(camera.turn);
      canvas.translate(-size.width / 2, -size.height / 2);
    }
    ground?.call(canvas, size);
    for (final t in tiles) {
      _tile(canvas, t);
    }
    canvas.restore();
    if (labels) _labels(canvas, size);
    if (fog != null) _fog(canvas, size, fog!);
    for (final (la, lo, r, c) in circles) {
      final p = camera.toScreen(la, lo, size);
      final px = r / camera.metresPerPixel;
      if (px < 4) continue;
      canvas.drawCircle(p, px, Paint()..color = c);
    }
    if (route != null) {
      final a = camera.toScreen(route!.$1.$1, route!.$1.$2, size), b = camera.toScreen(route!.$2.$1, route!.$2.$2, size);
      final paint = Paint()
        ..color = routeColor
        ..strokeWidth = 3
        ..strokeCap = StrokeCap.round;
      // Dashed: 8 on, 6 off.
      final len = (b - a).distance;
      if (len > 0) {
        final dir = (b - a) / len;
        for (var d = 0.0; d < len; d += 14) {
          canvas.drawLine(a + dir * d, a + dir * math.min(d + 8, len), paint);
        }
      }
    }
    canvas.restore();
  }

  void _tile(Canvas canvas, TileDraw t) {
    final p = t.placed;
    var (left, top, size) = (p.left, p.top, p.size);
    if (t.part != null) {
      final (fx, fy, frac) = t.part!;
      size = p.size / frac;
      left = p.left - fx * size;
      top = p.top - fy * size;
    }
    final k = size / extent;
    canvas.save();
    // Unsmoothed: two smoothed edges side by side let the land through, a
    // pale line across the sea.
    canvas.clipRect(Rect.fromLTWH(p.left, p.top, p.size, p.size), doAntiAlias: false);
    canvas.translate(left, top);
    canvas.scale(k);
    paintList(canvas, t.list, Rect.fromLTWH((p.left - left) / k, (p.top - top) / k, p.size / k, p.size / k), camera.zoom, k, look);
    canvas.restore();
  }

  void _labels(Canvas canvas, Size size) {
    final taken = <Rect>[];
    // Upright, wherever the map has turned their spot to.
    final mid = size.center(Offset.zero);
    final (sn, cs) = (math.sin(camera.turn), math.cos(camera.turn));
    var count = 0;
    // The most important first, whichever tile they're in: a country isn't
    // crowded out by the next tile's towns.
    final wanted = [
      for (final t in tiles)
        if (t.part == null)
          for (final l in t.list.labels) (t.placed, l),
    ];
    mergeSort(wanted, compare: (a, b) => a.$2.rank.compareTo(b.$2.rank));
    for (final (p, l) in wanted) {
      if (count >= 50) return;
      final flat = Offset(p.left + l.x / extent * p.size, p.top + l.y / extent * p.size) - mid;
      final at = mid + Offset(flat.dx * cs - flat.dy * sn, flat.dx * sn + flat.dy * cs);
      if (!(Offset.zero & size).contains(at)) continue;
      final tp = TextPainter(
        text: TextSpan(
            text: l.text,
            style: TextStyle(
              color: look.of(l.color),
              fontSize: l.size,
              fontWeight: FontWeight.w500,
              shadows: [Shadow(color: look.of(land).withAlpha(0xCC), blurRadius: 3)],
            )),
        textDirection: TextDirection.ltr,
        maxLines: 1,
      )..layout();
      final r = Rect.fromCenter(center: at, width: tp.width, height: tp.height);
      if (!(Offset.zero & size).contains(r.topLeft) || !(Offset.zero & size).contains(r.bottomRight)) continue;
      if (taken.any((q) => q.inflate(6).overlaps(r))) continue;
      taken.add(r);
      tp.paint(canvas, r.topLeft);
      count++;
    }
  }

  void _fog(Canvas canvas, Size size, List<(int, int)> cells) {
    final path = Path()
      ..fillType = PathFillType.evenOdd
      ..addRect(Offset.zero & size);
    for (final (x, y) in cells) {
      final (la0, lo0) = tileLatLon(x.toDouble(), y.toDouble(), 15);
      final (la1, lo1) = tileLatLon(x + 1.0, y + 1.0, 15);
      final a = camera.toScreen(la0, lo0, size), b = camera.toScreen(la1, lo1, size);
      if (!Rect.fromPoints(a, b).inflate((b - a).distance).overlaps(Offset.zero & size)) continue;
      if (camera.bearing == 0) {
        path.addRect(Rect.fromPoints(a, b));
      } else {
        path.addPolygon([a, camera.toScreen(la0, lo1, size), b, camera.toScreen(la1, lo0, size)], true);
      }
    }
    canvas.drawPath(path, Paint()..color = fogColor);
  }

  @override
  bool shouldRepaint(covariant MapPainter oldDelegate) => true;
}

/// For tests: a picture of a painter at a size.
Future<ui.Image> paintToImage(CustomPainter p, Size s) {
  final rec = ui.PictureRecorder();
  p.paint(Canvas(rec), s);
  return rec.endRecording().toImage(s.width.ceil(), s.height.ceil());
}
