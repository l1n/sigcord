// The friend map as it moves, driven from Dart: fingers in, frames out.
// What a frame holds (the camera, where each pin is, who's gathered, who's
// off the edge) is worked out by guild_core::map_stage, asked through
// Pure.mapFrame once for each frame drawn, and only while something moves.

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:flutter/scheduler.dart';

import 'map_draw.dart' show Camera, Placed;
import 'pure.dart';

/// Our own pin's key (guild_core::map_stage::ME).
const mapMe = 'me';

/// The side of a pin's photo its words are on (map_stage::Side).
enum MapSide { below, above, right, left, on }

/// Someone, or several gathered at one spot.
class MapSpot {
  MapSpot(Map<String, dynamic> j)
      : keys = (j['keys'] as List).cast<String>(),
        at = Offset((j['x'] as num).toDouble(), (j['y'] as num).toDouble()),
        from = j['from'] == null ? null : Offset(((j['from'] as List)[0] as num).toDouble(), ((j['from'] as List)[1] as num).toDouble()),
        heading = (j['heading'] as num?)?.toDouble(),
        side = MapSide.values.byName(j['side'] as String),
        line = j['line'] == true;
  final List<String> keys;
  final Offset at;

  /// Where they really are, when their spot is opened out.
  final Offset? from;

  /// Which way they're going, in degrees clockwise from up the screen.
  final double? heading;

  /// Where its words go, and whether there's room for more than the name.
  final MapSide side;
  final bool line;
  String get id => keys.join(' ');
}

/// Friends off the screen, at its edge.
class MapEdge {
  MapEdge(Map<String, dynamic> j)
      : keys = (j['keys'] as List).cast<String>(),
        at = Offset((j['x'] as num).toDouble(), (j['y'] as num).toDouble()),
        turn = (j['turn'] as num).toDouble(),
        away = j['away'] as String;
  final List<String> keys;
  final Offset at;
  final double turn;
  final String away;
}

class MapStage extends ChangeNotifier {
  MapStage(TickerProvider vsync) {
    _ticker = vsync.createTicker((_) => _tick());
  }

  /// How large the text on the map's own buttons gets, at most.
  static const buttonText = 1.6;

  late final Ticker _ticker;
  Timer? _later;
  Map<String, dynamic>? _stage;
  final _acts = <Map<String, dynamic>>[];
  List<Map<String, dynamic>> _pins = const [];

  Size size = Size.zero;
  EdgeInsets covered = EdgeInsets.zero;
  double corner = 0, text = 1;
  bool still = false;

  Camera camera = Camera(20, 0, 2);
  List<Placed> tiles = const [];
  List<MapSpot> spots = const [];
  List<MapEdge> edges = const [];

  /// What faces and their words cover: left, top, right, bottom.
  List<List<double>> taken = const [];

  /// Going somewhere, or under a finger.
  bool moving = false;

  /// Who the camera stays with.
  String? get following => _stage?['follow'] as String?;
  bool get ready => _stage != null;

  double get _now {
    final s = SchedulerBinding.instance;
    // Between frames there's no new frame time: the last one's.
    return s.currentFrameTimeStamp.inMicroseconds / 1000;
  }

  /// What the person did, in guild_core::map_stage::Act's words.
  void act(String what, [Map<String, dynamic> of = const {}]) {
    _acts.add({'do': what, ...of});
    _wake();
  }

  void go(double lat, double lon, {double? zoom}) => act('go', {'lat': lat, 'lon': lon, 'zoom': zoom});

  /// Everyone on the map: {key, lat, lon, heading?, name, line}.
  set pins(List<Map<String, dynamic>> now) {
    if (listEquals([for (final p in _pins) '$p'], [for (final p in now) '$p'])) return;
    _pins = now;
    if (ready) _wake();
  }

  /// The map's place on screen, what lies over its sides, and how far up
  /// from there the buttons in the lower corners reach. The first one
  /// is answered at once (it's called while building); a change moves the
  /// map from the next frame. [text] is how large text is set.
  void layout(Size size, EdgeInsets covered, {required bool still, double corner = 0, double text = 1}) {
    if (size.isEmpty || (ready && size == this.size && covered == this.covered && corner == this.corner && text == this.text && still == this.still)) return;
    this.size = size;
    this.covered = covered;
    this.corner = corner;
    this.text = text;
    this.still = still;
    if (ready) {
      _wake();
      return;
    }
    _stage = Pure.mapOpening(_pins, _view);
    _frame();
  }

  Map<String, dynamic> get _view => {
        'w': size.width,
        'h': size.height,
        'top': covered.top,
        'right': covered.right,
        'bottom': covered.bottom,
        'left': covered.left,
        // North's button stands over the others while the map's turned.
        'corner': camera.bearing == 0 ? corner : corner + 56,
        // The Sharing button, and the round ones.
        'corner_left': 168 + 60 * (text.clamp(1, buttonText) - 1),
        'corner_right': 92,
        'corner_left_up': 116,
        'text': text,
        'now': _now,
        'still': still,
      };

  void _wake() {
    _later?.cancel();
    if (ready && !_ticker.isActive) _ticker.start();
  }

  void _tick() {
    _frame();
    notifyListeners();
  }

  void _frame() {
    final r = Pure.mapFrame(_stage!, List.of(_acts), _pins, _view);
    _acts.clear();
    _stage = (r['stage'] as Map).cast<String, dynamic>();
    final f = (r['frame'] as Map).cast<String, dynamic>();
    final c = f['camera'] as Map;
    double n(Map m, String k) => (m[k] as num).toDouble();
    camera = Camera(n(c, 'lat'), n(c, 'lon'), n(c, 'zoom'), n(c, 'bearing'));
    tiles = [
      for (final t in (f['tiles'] as List).cast<Map>())
        Placed(t['z'] as int, t['x'] as int, t['y'] as int, n(t, 'left'), n(t, 'top'), n(t, 'size')),
    ];
    spots = [for (final s in f['spots'] as List) MapSpot((s as Map).cast())];
    taken = [for (final o in f['covered'] as List) [for (final v in o as List) (v as num).toDouble()]];
    edges = [for (final e in f['edges'] as List) MapEdge((e as Map).cast())];
    moving = f['moving'] == true;
    final next = (f['next'] as num?)?.toDouble();
    if (next == 0) return;
    _ticker.stop();
    if (next != null) _later = Timer(Duration(microseconds: (math.max(1, next) * 1000).round()), _wake);
  }

  @override
  void dispose() {
    _later?.cancel();
    _ticker.dispose();
    super.dispose();
  }
}
