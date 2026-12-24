// The friend map's drawing: draw lists from guild-map (OpenFreeMap tiles,
// styled in Rust; see crates/guild-map/src/draw.rs for the format), the
// web-mercator camera, and a CustomPainter. No map packages.

import 'dart:convert' show utf8;
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show mergeSort;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

/// Tile units across a tile.
const extent = 4096.0;

/// OpenMapTiles' data stops at zoom 14; nearer in, tiles are drawn larger.
const maxDataZoom = 14;
const minZoom = 2.0;
const topZoom = 19.0;

/// What's painted under everything (guild_map::style::LAND).
const land = Color(0xFFF5F1E8);

/// How the map's own colours show: as styled (light themes), or each
/// swapped for its night colour (dark themes; the table comes from
/// guild_map::style::NIGHT through `map_look`).
class MapLook {
  const MapLook.day() : night = null;
  const MapLook.night(Map<int, int> this.night);

  /// RGB → RGB.
  final Map<int, int>? night;

  bool get dark => night != null;

  Color of(Color c) {
    final table = night;
    if (table == null) return c;
    final rgb = c.toARGB32() & 0xFFFFFF;
    // One the table doesn't know: inverted and dimmed, as in Rust.
    int ch(int shift) => 0x18 + (0xFF - ((rgb >> shift) & 0xFF)) ~/ 4;
    final n = table[rgb] ?? (ch(16) << 16 | ch(8) << 8 | ch(0));
    return Color((c.toARGB32() & 0xFF000000) | n);
  }
}

class DrawItem {
  DrawItem(this.fill, this.color, this.width, this.growth, this.paths);
  final bool fill;
  final Color color;
  final double width;
  final double growth;
  final List<Int16List> paths;

  /// Built once, in tile units.
  late final Path path = _build();

  Path _build() {
    final p = Path()..fillType = PathFillType.nonZero;
    for (final pts in paths) {
      if (pts.length < 4) continue;
      p.moveTo(pts[0].toDouble(), pts[1].toDouble());
      for (var i = 2; i + 1 < pts.length; i += 2) {
        p.lineTo(pts[i].toDouble(), pts[i + 1].toDouble());
      }
      if (fill) p.close();
    }
    return p;
  }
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
    if (u8() != 1) throw const FormatException('unknown draw list version');
    final z = u8(), x = u32(), y = u32();
    final items = <DrawItem>[];
    for (var n = u16(); n > 0; n--) {
      final fill = u8() == 0;
      final color = _color(u32());
      final width = f32(), growth = f32();
      final paths = <Int16List>[];
      for (var m = u32(); m > 0; m--) {
        final pts = u32();
        need(pts * 4);
        final out = Int16List(pts * 2);
        for (var k = 0; k < pts * 2; k++) {
          out[k] = b.getInt16(i, Endian.little);
          i += 2;
        }
        paths.add(out);
      }
      items.add(DrawItem(fill, color, width, growth, paths));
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

/// A tile to draw and where it lands.
class Placed {
  Placed(this.z, this.x, this.y, this.left, this.top, this.size);
  final int z, x, y;
  final double left, top, size;
  String get key => '$z/$x/$y';
}

class Camera {
  Camera(this.lat, this.lon, this.zoom);
  double lat, lon, zoom;

  double get _world => 256 * math.pow(2, zoom).toDouble();

  (double, double) get _centre {
    final (x, y) = tileXY(lat, lon, 0);
    return (x * _world, y * _world);
  }

  Offset toScreen(double la, double lo, Size s) {
    final (cx, cy) = _centre;
    final (x, y) = tileXY(la, lo, 0);
    var dx = x * _world - cx;
    if (dx > _world / 2) dx -= _world;
    if (dx < -_world / 2) dx += _world;
    return Offset(s.width / 2 + dx, s.height / 2 + y * _world - cy);
  }

  (double, double) fromScreen(Offset p, Size s) {
    final (cx, cy) = _centre;
    final (la, lo) = tileLatLon((cx + p.dx - s.width / 2) / _world, (cy + p.dy - s.height / 2) / _world, 0);
    return (la, _wrap(lo));
  }

  /// Move the map with a finger by [d].
  void pan(Offset d) {
    final (cx, cy) = _centre;
    final y = ((cy - d.dy) / _world).clamp(0.0, 1.0);
    final (la, lo) = tileLatLon((cx - d.dx) / _world, y, 0);
    lat = la.clamp(-85.0, 85.0);
    lon = _wrap(lo);
  }

  /// Zoom by [dz] levels about [focus], which stays put.
  void zoomAt(double dz, Offset focus, Size s) {
    final (la, lo) = fromScreen(focus, s);
    zoom = (zoom + dz).clamp(minZoom, topZoom);
    final after = toScreen(la, lo, s);
    pan(focus - after);
  }

  double get metresPerPixel => 156543.03392 * math.cos(lat * math.pi / 180) / math.pow(2, zoom);

  /// The tiles covering a view, nearest the centre first.
  List<Placed> tiles(Size s) {
    final z = zoom.round().clamp(0, maxDataZoom);
    final n = 1 << z;
    final size = 256 * math.pow(2, zoom - z).toDouble();
    final (cx, cy) = tileXY(lat, lon, z);
    final left = s.width / 2 - cx * size, top = s.height / 2 - cy * size;
    final x0 = (-left / size).floor(), x1 = ((s.width - left) / size).ceil();
    final y0 = math.max(0, (-top / size).floor()), y1 = math.min(n, ((s.height - top) / size).ceil());
    final out = <Placed>[];
    for (var ty = y0; ty < y1; ty++) {
      for (var tx = x0; tx < x1; tx++) {
        out.add(Placed(z, tx % n, ty, left + tx * size, top + ty * size, size));
      }
    }
    final mid = Offset(s.width / 2, s.height / 2);
    double d(Placed p) => (Offset(p.left + p.size / 2, p.top + p.size / 2) - mid).distanceSquared;
    out.sort((a, b) => d(a).compareTo(d(b)));
    return out;
  }

  /// The zoom-[z] tile range a view covers: x0, y0, x1, y1.
  (int, int, int, int) tileBox(int z, Size s) {
    final (la0, lo0) = fromScreen(Offset.zero, s);
    final (la1, lo1) = fromScreen(Offset(s.width, s.height), s);
    final (x0, y0) = tileXY(la0, lo0, z);
    final (x1, y1) = tileXY(la1, lo1, z);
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

class MapPainter extends CustomPainter {
  MapPainter({
    required this.camera,
    required this.tiles,
    this.fog,
    this.circles = const [],
    this.route,
    this.labels = true,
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
    for (final t in tiles) {
      _tile(canvas, t);
    }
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
    for (final item in t.list.items) {
      final paint = Paint()
        ..color = look.of(item.color)
        ..isAntiAlias = true;
      if (item.fill) {
        paint.style = PaintingStyle.fill;
      } else {
        final w = math.max(0.5, item.width * math.pow(item.growth, camera.zoom - t.list.z));
        paint
          ..style = PaintingStyle.stroke
          ..strokeWidth = w / k
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round;
      }
      canvas.drawPath(item.path, paint);
    }
    canvas.restore();
  }

  void _labels(Canvas canvas, Size size) {
    final taken = <Rect>[];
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
      final at = Offset(p.left + l.x / extent * p.size, p.top + l.y / extent * p.size);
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
      if (b.dx < 0 || b.dy < 0 || a.dx > size.width || a.dy > size.height) continue;
      path.addRect(Rect.fromPoints(a, b));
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
