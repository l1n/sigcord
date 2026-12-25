// A map to look at, not to touch: under a story, which moves it from place
// to place, and in the preview of what a friend sees. It's the friend map's
// own stage and canvas (map_stage.dart, map_canvas.dart), so it flies as
// that does, and with reduced motion is simply there.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../map_canvas.dart';
import '../map_host.dart' show MapSource;
import '../map_looks.dart';
import '../map_stage.dart';
import '../theme.dart';

class QuietMap extends StatefulWidget {
  const QuietMap({super.key, required this.src, required this.lat, required this.lon, this.zoom = 15.5, this.lift = 0, this.path = const [], this.circles = const [], this.over});
  final MapSource src;
  final double lat, lon, zoom;

  /// How far above the middle the place stands: words are below.
  final double lift;

  /// A way someone went, drawn in from its start.
  final List<(double, double)> path;

  /// Lat, lon, metres, colour.
  final List<(double, double, double, Color)> circles;

  /// What stands on it, given where a place is on screen, and how far
  /// along [path] it's drawn (null without one).
  final List<Widget> Function(Offset Function(double lat, double lon) at, Offset? along)? over;

  @override
  State<QuietMap> createState() => _QuietMapState();
}

class _QuietMapState extends State<QuietMap> with TickerProviderStateMixin {
  late final MapStage stage = MapStage(this);
  late final MapTiles tiles = MapTiles(widget.src.tile);
  late final AnimationController _draw = AnimationController(vsync: this, duration: const Duration(milliseconds: 2200));
  late final _looks = MapLooks.of(widget.src);

  @override
  void initState() {
    super.initState();
    _looks.addListener(_dressed);
    WidgetsBinding.instance.addPostFrameCallback((_) => _drawPath());
  }

  void _dressed() => setState(() {});

  void _drawPath() {
    if (!mounted) return;
    if (MediaQuery.disableAnimationsOf(context)) {
      _draw.value = 1;
    } else {
      _draw.forward(from: 0);
    }
  }

  @override
  void didUpdateWidget(QuietMap old) {
    super.didUpdateWidget(old);
    if ((old.lat, old.lon, old.zoom) == (widget.lat, widget.lon, widget.zoom)) return;
    stage.go(widget.lat, widget.lon, zoom: widget.zoom);
    _drawPath();
  }

  @override
  void dispose() {
    _looks.removeListener(_dressed);
    stage.dispose();
    tiles.dispose();
    _draw.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => IgnorePointer(
        child: ExcludeSemantics(
          child: LayoutBuilder(builder: (context, box) {
            final size = box.biggest;
            final covered = EdgeInsets.only(bottom: widget.lift * 2);
            if (!stage.ready && !size.isEmpty) {
              // It opens there, and flies only from then on.
              stage.go(widget.lat, widget.lon, zoom: widget.zoom);
              stage.layout(size, covered, still: true);
            }
            stage.layout(size, covered, still: MediaQuery.disableAnimationsOf(context));
            return ClipRect(
              child: Stack(children: [
                Positioned.fill(
                  child: MapCanvas(
                    stage: stage,
                    tiles: tiles,
                    ground: MapGround(
                        circles: widget.circles,
                        look: _looks.now,
                        fogColor: Palette.rail,
                        routeColor: Palette.accent),
                  ),
                ),
                if (widget.path.length > 1) Positioned.fill(child: CustomPaint(painter: _WayPainter(stage, widget.path, _draw, Palette.accent))),
                if (widget.over case final over?)
                  Positioned.fill(
                    child: ListenableBuilder(
                      listenable: Listenable.merge([stage, _draw]),
                      builder: (_, __) =>
                          Stack(clipBehavior: Clip.none, children: over((la, lo) => stage.camera.toScreen(la, lo, size), _along(stage, widget.path, _draw.value, size))),
                    ),
                  ),
              ]),
            );
          }),
        ),
      );
}

Path _wayOn(MapStage stage, List<(double, double)> way, Size size) {
  final p = [for (final (la, lo) in way) stage.camera.toScreen(la, lo, size)];
  final line = Path()..moveTo(p.first.dx, p.first.dy);
  for (var i = 1; i < p.length - 1; i++) {
    final mid = (p[i] + p[i + 1]) / 2;
    line.quadraticBezierTo(p[i].dx, p[i].dy, mid.dx, mid.dy);
  }
  return line..lineTo(p.last.dx, p.last.dy);
}

/// The end of what's drawn: whoever went stands there, and goes with it.
Offset? _along(MapStage stage, List<(double, double)> way, double drawn, Size size) {
  if (way.length < 2) return null;
  final m = _wayOn(stage, way, size).computeMetrics().firstOrNull;
  return m?.getTangentForOffset(m.length * Curves.easeInOut.transform(drawn))?.position ?? stage.camera.toScreen(way.last.$1, way.last.$2, size);
}

/// A way, drawn in from its start.
class _WayPainter extends CustomPainter {
  _WayPainter(this.stage, this.way, this.drawn, this.color) : super(repaint: Listenable.merge([stage, drawn]));
  final MapStage stage;
  final List<(double, double)> way;
  final Animation<double> drawn;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final line = _wayOn(stage, way, size), first = stage.camera.toScreen(way.first.$1, way.first.$2, size);
    Paint pen(Color c, double w) => Paint()
      ..color = c
      ..style = PaintingStyle.stroke
      ..strokeWidth = w
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    for (final m in line.computeMetrics()) {
      final part = m.extractPath(0, math.max(0.1, m.length * Curves.easeInOut.transform(drawn.value)));
      canvas
        ..drawPath(part, pen(const Color(0xCCFFFFFF), 9))
        ..drawPath(part, pen(color, 5));
    }
    canvas.drawCircle(first, 6, Paint()..color = color);
  }

  @override
  bool shouldRepaint(_WayPainter old) => old.way != way || old.color != color;
}
