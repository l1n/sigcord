// The friend map's ground: its tiles as they come, painted for each of the
// stage's frames, and the fingers on it.

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show kReleaseMode;
import 'package:flutter/gestures.dart' show DeviceGestureSettings;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import 'map_cells.dart';
import 'map_draw.dart';
import 'map_meter.dart';
import 'map_stage.dart';

/// The tiles we have, and those asked for.
class MapTiles extends ChangeNotifier {
  MapTiles(this._get, {this.patience = const Duration(seconds: 5)});
  final Future<Uint8List?> Function(int z, int x, int y) _get;

  /// Before one that failed is asked for again (guild-map says when it
  /// really is).
  final Duration patience;
  final _have = <String, DrawList>{};
  final _loading = <String>{};
  final _failed = <String, DateTime>{};
  bool _gone = false;

  DrawList? _ready(int z, int x, int y) {
    // Kept in the order last used, so the oldest go first.
    final key = '$z/$x/$y', d = _have.remove(key);
    if (d != null) _have[key] = d;
    return d;
  }

  /// For a tile that isn't here: the nearest wider one that is.
  (Placed, DrawList)? _wider(int z, int x, int y) {
    for (var up = 1; up <= z; up++) {
      if (_ready(z - up, x >> up, y >> up) case final list?) return (Placed(z - up, x >> up, y >> up, 0, 0, 0), list);
    }
    return null;
  }

  /// Asks for those of [placed] that aren't here.
  void want(List<Placed> placed) {
    for (final p in placed) {
      if (_have.containsKey(p.key) || _loading.contains(p.key) || _loading.length >= 6) continue;
      final f = _failed[p.key];
      if (f != null && DateTime.now().difference(f) < patience) continue;
      _loading.add(p.key);
      _get(p.z, p.x, p.y).catchError((_) => null).then((bytes) {
        _loading.remove(p.key);
        if (_gone) return;
        DrawList? d;
        try {
          d = bytes == null ? null : DrawList.decode(bytes);
        } on FormatException {
          d = null;
        }
        if (d == null) {
          _failed[p.key] = DateTime.now();
          // Offline, or refused: the wider one it's in may well be here.
          if (p.z > 0) want([Placed(p.z - 1, p.x >> 1, p.y >> 1, 0, 0, 0)]);
          notifyListeners();
          return;
        }
        _failed.remove(p.key);
        _have[p.key] = d;
        if (_have.length > 160) _have.remove(_have.keys.first);
        notifyListeners();
      });
    }
  }

  /// The wider ones round those of [placed], had before they're needed:
  /// zoomed out or flung, the map has something to show at once.
  void ahead(List<Placed> placed) {
    for (final up in const [2, 4]) {
      final wider = {for (final p in placed) if (p.z >= up) (p.z - up, p.x >> up, p.y >> up)};
      want([for (final (z, x, y) in wider) Placed(z, x, y, 0, 0, 0)]);
    }
  }

  /// The tiles here of [placed], to be drawn as they are.
  List<TileDraw> drawn(List<Placed> placed) => [
        for (final p in placed)
          if (_ready(p.z, p.x, p.y) case final list?) TileDraw(p, list),
      ];

  /// The pictures made of them.
  late final cells = MapCells(_ready, _wider);

  /// More of the pictures are to be made: paint again.
  void again() {
    if (!_gone) notifyListeners();
  }

  @override
  void dispose() {
    _gone = true;
    cells.clear();
    super.dispose();
  }
}

/// What lies on the ground besides the tiles.
class MapGround {
  const MapGround({this.fog, this.circles = const [], this.route, required this.look, required this.fogColor, required this.routeColor});
  final List<(int, int)>? fog;
  final List<(double, double, double, Color)> circles;
  final ((double, double), (double, double))? route;
  final MapLook look;
  final Color fogColor, routeColor;
}

class MapCanvas extends StatelessWidget {
  const MapCanvas({super.key, required this.stage, required this.tiles, required this.ground});
  final MapStage stage;
  final MapTiles tiles;
  final MapGround ground;

  @override
  Widget build(BuildContext context) => RepaintBoundary(child: CustomPaint(painter: _Ground(stage, tiles, ground, MediaQuery.devicePixelRatioOf(context)), size: Size.infinite));
}

class _Ground extends CustomPainter {
  _Ground(this.stage, this.tiles, this.ground, this.dpr) : super(repaint: Listenable.merge([stage, tiles]));
  final MapStage stage;
  final MapTiles tiles;
  final MapGround ground;
  final double dpr;

  @override
  void paint(Canvas canvas, Size size) {
    // Asked for once the frame is out: an answer at hand notifies.
    final wanted = stage.tiles;
    scheduleMicrotask(() {
      if (tiles._gone) return;
      tiles.want(wanted);
      tiles.ahead(wanted);
    });
    if (!kReleaseMode) MapMeter.paints++;
    final anew = !kReleaseMode && !MapMeter.pictures;
    MapPainter(
      camera: stage.camera,
      tiles: anew ? tiles.drawn(wanted) : const [],
      labels: false,
      ground: (canvas, size) {
        if (anew) return;
        if (tiles.cells.paint(canvas, size, stage.camera.turn, wanted, ground.look, dpr, now: SchedulerBinding.instance.currentFrameTimeStamp.inMicroseconds / 1000)) {
          WidgetsBinding.instance.addPostFrameCallback((_) => tiles.again());
        }
      },
      fog: ground.fog,
      circles: ground.circles,
      route: ground.route,
      look: ground.look,
      fogColor: ground.fogColor,
      routeColor: ground.routeColor,
    ).paint(canvas, size);
  }

  @override
  bool shouldRepaint(_Ground old) => !identical(old.ground, ground) || old.dpr != dpr;
}

/// Fingers on the map, handed to the stage: drag, pinch and turn with two,
/// a flick, two taps to zoom in, and two taps with the second held and
/// slid to zoom with one thumb.
class MapTouch extends StatefulWidget {
  const MapTouch({super.key, required this.stage, required this.onTap, required this.onLongPress, required this.onTouch, required this.child});
  final MapStage stage;
  final VoidCallback onTap;

  /// Any finger at all.
  final VoidCallback onTouch;
  final void Function(Offset at) onLongPress;
  final Widget child;

  @override
  State<MapTouch> createState() => _MapTouchState();
}

class _MapTouchState extends State<MapTouch> {
  static const _twice = Duration(milliseconds: 280);
  int _down = 0;
  bool _scaling = false, _pinched = false;
  Timer? _tap;
  Offset? _tapAt;

  /// The spot a thumb zooms about.
  Offset? _thumb;

  /// How far a finger left over from a pinch has strayed.
  double _loose = double.infinity;

  MapStage get stage => widget.stage;

  @override
  void dispose() {
    _tap?.cancel();
    super.dispose();
  }

  void _release([Velocity v = Velocity.zero, double vz = 0, Offset at = Offset.zero]) =>
      stage.act('release', {'vx': v.pixelsPerSecond.dx, 'vy': v.pixelsPerSecond.dy, 'vz': vz, 'x': at.dx, 'y': at.dy});

  Offset _focal = Offset.zero;

  void _start(ScaleStartDetails d) {
    final again = _tap?.isActive ?? false;
    if (again && d.pointerCount == 1 && _tapAt != null && (d.localFocalPoint - _tapAt!).distance < 48) {
      _tap!.cancel();
      _thumb = d.localFocalPoint;
    }
    _loose = _pinched && d.pointerCount == 1 ? 0 : double.infinity;
    _pinched = _pinched || d.pointerCount > 1;
    _scaling = true;
    stage.act('hold');
  }

  void _update(ScaleUpdateDetails d) {
    _focal = d.localFocalPoint;
    if (_thumb case final at?) {
      stage.act('zoom', {'by': d.focalPointDelta.dy / 90, 'x': at.dx, 'y': at.dy});
      return;
    }
    if (d.pointerCount > 1) {
      _pinched = true;
      // With someone, a pinch stays about them.
      if (stage.following == null) stage.act('pan', {'dx': d.focalPointDelta.dx, 'dy': d.focalPointDelta.dy});
      stage.act('pinch', {'scale': d.scale, 'turn': d.rotation * 180 / math.pi, 'x': d.localFocalPoint.dx, 'y': d.localFocalPoint.dy});
      return;
    }
    if (_loose < 12) {
      _loose += d.focalPointDelta.distance;
      return;
    }
    stage.act('pan', {'dx': d.focalPointDelta.dx, 'dy': d.focalPointDelta.dy});
  }

  void _end(ScaleEndDetails d) {
    if (d.pointerCount > 0) return;
    final zoomed = _pinched || _thumb != null;
    // A thumb's zoom goes by its slide, a pinch's by its spread.
    final vz = _thumb != null ? d.velocity.pixelsPerSecond.dy / 90 : (_pinched ? d.scaleVelocity / math.ln2 : 0.0);
    _release(zoomed ? Velocity.zero : d.velocity, vz, _thumb ?? _focal);
    _thumb = null;
    _scaling = _pinched = false;
  }

  void _tapped(TapUpDetails d) {
    if ((_tap?.isActive ?? false) && _tapAt != null && (d.localPosition - _tapAt!).distance < 48) {
      _tap!.cancel();
      stage.act('zoom', {'by': 1.0, 'x': d.localPosition.dx, 'y': d.localPosition.dy, 'glide': true});
      return;
    }
    _tapAt = d.localPosition;
    _tap?.cancel();
    _tap = Timer(_twice, widget.onTap);
  }

  @override
  Widget build(BuildContext context) => Listener(
        onPointerDown: (_) {
          widget.onTouch();
          if (_down++ == 0) stage.act('hold');
        },
        onPointerUp: (_) => _up(),
        onPointerCancel: (_) => _up(),
        child: MediaQuery(
          // The map answers a finger sooner than a list does.
          data: MediaQuery.of(context).copyWith(gestureSettings: const DeviceGestureSettings(touchSlop: 6)),
          child: GestureDetector(
            // A picture of the map: who's on it is in the list below it.
            excludeFromSemantics: true,
            onScaleStart: _start,
            onScaleUpdate: _update,
            onScaleEnd: _end,
            onTapUp: _tapped,
            onLongPressStart: (d) {
              unawaited(HapticFeedback.mediumImpact());
              widget.onLongPress(d.localPosition);
            },
            child: widget.child,
          ),
        ),
      );

  void _up() {
    if (--_down > 0) return;
    _down = 0;
    if (!_scaling) _release();
  }
}
