// The names on the map: streets, places, parks. Which show, and where, is
// guild_map::labels' (asked as `map_names`), asked again as the map
// settles and now and then while it moves; between answers each stays on
// its spot. New ones fade in and old ones out.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

import 'map_draw.dart' show MapLook, land;
import 'map_stage.dart';

/// The names' typeface: none on a phone, which gives them its own. A test
/// draws words that name none as boxes, and the stores' pictures are drawn
/// by one (listing/shots.dart).
String? mapTypeface;

class _Name {
  _Name(Map j)
      : text = j['text'] as String,
        x = (j['x'] as num).toDouble(),
        y = (j['y'] as num).toDouble(),
        angle = (j['angle'] as num).toDouble(),
        size = (j['size'] as num).toDouble(),
        color = j['color'] as int,
        dot = j['dot'] == true,
        along = j['along'] == true;
  final String text;
  final double x, y, angle, size;
  final int color;
  final bool dot, along;

  /// How far it has faded in, and whether it's going.
  double shown = 0;
  bool going = false;

  MapLook? _look;
  late TextPainter _edge, _fill;
  late Color ink, under;

  void dress(MapLook look) {
    if (identical(look, _look)) return;
    if (_look != null) dispose();
    _look = look;
    ink = look.of(Color(0xFF000000 | (color >> 8)));
    under = look.of(land).withAlpha(0xD9);
    TextPainter of(TextStyle s) => TextPainter(
          text: TextSpan(text: text, style: s.merge(TextStyle(fontFamily: mapTypeface, fontSize: size, height: 1.15, fontWeight: size >= 13 ? FontWeight.w700 : FontWeight.w600))),
          textAlign: TextAlign.center,
          textDirection: TextDirection.ltr,
        )..layout();
    _edge = of(TextStyle(
        foreground: Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2.6
          ..strokeJoin = StrokeJoin.round
          ..color = under));
    _fill = of(TextStyle(color: ink));
  }

  void dispose() {
    if (_look == null) return;
    _look = null;
    _edge.dispose();
    _fill.dispose();
  }

  void paint(Canvas canvas) {
    final at = Offset(-_fill.width / 2, dot ? 6 : -_fill.height / 2);
    if (dot) {
      canvas.drawCircle(Offset.zero, 4.2, Paint()..color = under);
      canvas.drawCircle(Offset.zero, 2.8, Paint()..color = ink);
    }
    _edge.paint(canvas, at);
    _fill.paint(canvas, at);
  }

  Rect get box => Rect.fromCenter(center: Offset.zero, width: _fill.width + 8, height: 2 * _fill.height + 24);
}

class MapNames extends ChangeNotifier {
  MapNames(this.stage, this._ask, TickerProvider vsync) {
    _fade = vsync.createTicker(_faded);
    stage.addListener(_moved);
  }

  final MapStage stage;
  final Future<dynamic> Function(Map<String, dynamic> view) _ask;
  late final Ticker _fade;
  final _names = <int, _Name>{};
  bool _asking = false, _gone = false;
  Timer? _soon;
  final _since = Stopwatch()..start();
  (double, double, double, double, Size, String)? _asked;
  int _tiles = 0;

  /// Tiles came in: there may be more to name.
  void more() {
    _asked = null;
    _moved();
  }

  void _moved() {
    final c = stage.camera;
    // Friends move too, and their words with them.
    final over = stage.taken.map((o) => o.map((v) => (v / 8).round()).join(' ')).join(',');
    if (!stage.ready || stage.tiles.isEmpty || _asked == (c.lat, c.lon, c.zoom, c.bearing, stage.size, over) && _tiles == stage.tiles.length) return;
    final wait = 200 - _since.elapsedMilliseconds;
    if (_asking || wait > 0) {
      _soon ??= Timer(Duration(milliseconds: math.max(wait, 40)), () {
        _soon = null;
        if (!_gone) _moved();
      });
      return;
    }
    _asked = (c.lat, c.lon, c.zoom, c.bearing, stage.size, over);
    _tiles = stage.tiles.length;
    _asking = true;
    _since.reset();
    _ask({
      'tiles': [for (final t in stage.tiles) [t.z, t.x, t.y, t.left, t.top, t.size]],
      'w': stage.size.width,
      'h': stage.size.height,
      'zoom': c.zoom,
      'turn': -c.bearing,
      'over': stage.taken,
      'keep': [for (final e in _names.entries) if (!e.value.going) e.key],
    }).then((r) {
      if (!_gone && r is List) _take(r.cast<Map>());
    }).catchError((_) {}).whenComplete(() => _asking = false);
  }

  void _take(List<Map> now) {
    final ids = {for (final j in now) j['id'] as int};
    for (final e in _names.entries) {
      e.value.going = !ids.contains(e.key);
    }
    for (final j in now) {
      _names.putIfAbsent(j['id'] as int, () => _Name(j));
    }
    if (stage.still) return _step(1);
    if (!_fade.isActive && _names.values.any((n) => n.going || n.shown < 1)) {
      _last = Duration.zero;
      _fade.start();
    }
  }

  Duration _last = Duration.zero;
  void _faded(Duration at) {
    final d = (at - _last).inMicroseconds / 160000;
    _last = at;
    _step(d);
    if (!_names.values.any((n) => n.going || n.shown < 1)) _fade.stop();
  }

  void _step(double by) {
    _names.removeWhere((_, n) {
      n.shown = (n.shown + (n.going ? -by : by)).clamp(0.0, 1.0);
      if (n.going && n.shown == 0) {
        n.dispose();
        return true;
      }
      return false;
    });
    notifyListeners();
  }

  @override
  void dispose() {
    _gone = true;
    _soon?.cancel();
    stage.removeListener(_moved);
    _fade.dispose();
    for (final n in _names.values) {
      n.dispose();
    }
    super.dispose();
  }
}

class MapNamesView extends StatelessWidget {
  const MapNamesView({super.key, required this.names, required this.look});
  final MapNames names;
  final MapLook look;

  @override
  Widget build(BuildContext context) => IgnorePointer(child: RepaintBoundary(child: CustomPaint(painter: _Names(names, look), size: Size.infinite)));
}

class _Names extends CustomPainter {
  _Names(this.names, this.look) : super(repaint: Listenable.merge([names, names.stage]));
  final MapNames names;
  final MapLook look;

  @override
  void paint(Canvas canvas, Size size) {
    final c = names.stage.camera;
    for (final n in names._names.values) {
      final at = c.onScreen(n.x, n.y, size);
      if (at.dx < -120 || at.dy < -60 || at.dx > size.width + 120 || at.dy > size.height + 60) continue;
      n.dress(look);
      canvas.save();
      canvas.translate(at.dx, at.dy);
      if (n.along) {
        // Read from below, whichever way the street now runs.
        var a = (n.angle - c.bearing) % 180;
        if (a > 90) a -= 180;
        canvas.rotate(a * math.pi / 180);
      }
      final fading = n.shown < 1;
      if (fading) canvas.saveLayer(n.box, Paint()..color = Color.fromRGBO(0, 0, 0, n.shown));
      n.paint(canvas);
      if (fading) canvas.restore();
      canvas.restore();
    }
  }

  @override
  bool shouldRepaint(_Names old) => !identical(old.look, look) || !identical(old.names, names);
}
