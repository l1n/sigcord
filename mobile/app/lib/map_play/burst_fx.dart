// Emoji and stickers in the air: thrown from a finger, or from a friend's
// pin, they arc to a pin, hit it, bounce off and fall, with a count that
// grows beside it. One ticker and one painter draw them all (nothing is
// rebuilt while they fly), and each landing is one tap in the hand. With
// reduced motion nothing flies: the count alone shows, and still counts.

import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import '../emoji.dart' show Twemoji, twemojiDir;
import '../store.dart' show Json;
import 'feel.dart';

/// Where something flies from or to, asked each frame: pins move with the
/// map. Null: nowhere on screen just now.
typedef Whereat = Offset? Function();

/// The pictures that fly, decoded once at the size they're drawn.
class Sprites {
  Sprites({this.sticker});

  /// A Signal sticker's bytes, for an art with a `sticker`.
  final Future<Uint8List?> Function(Json sticker)? sticker;
  final _have = <String, ui.Image?>{};
  final _asked = <String, Future<void>>{};

  /// [art]: {emoji, files, sticker?}.
  static String keyOf(Json art) {
    final s = art['sticker'] as Map?;
    return s == null ? 'e${art['emoji']}' : 's${(s['pack'] as Map?)?['pack_id']}/${s['sticker_id']}';
  }

  ui.Image? operator [](String key) => _have[key];

  Future<void> load(Json art) => _asked.putIfAbsent(keyOf(art), () async {
        try {
          Uint8List? bytes;
          final s = art['sticker'] as Map?;
          if (s != null) bytes = await sticker?.call(s.cast<String, dynamic>());
          if (bytes == null) {
            final f = Twemoji.pick(art['files'] as List?);
            if (f == null) return;
            bytes = (await rootBundle.load('$twemojiDir$f')).buffer.asUint8List();
          }
          final codec = await ui.instantiateImageCodec(bytes, targetWidth: 120);
          _have[keyOf(art)] = (await codec.getNextFrame()).image;
          codec.dispose();
        } catch (_) {
          // Not to be had: the count still says it came.
        }
      });

  void dispose() {
    for (final i in _have.values) {
      i?.dispose();
    }
    _have.clear();
  }
}

class _Mote {
  _Mote(this.key, this.to, this.start, this.bend, this.spin, this.size, this.from, this.pin);
  final String key;
  final Whereat to;
  final Offset start;

  /// How far to the side of the straight way it swings, in points.
  final double bend;
  final double spin;
  final double size;

  /// A friend threw it.
  final bool from;
  final String pin;
  double t = 0;

  // Once it has hit: where it is, and how fast, as it bounces off.
  Offset? at;
  Offset speed = Offset.zero;
  double after = 0;
}

/// The count beside one pin.
class Tally {
  Tally(this.pin, this.art, this.at);
  final String pin;
  String art;
  Whereat at;
  int count = 0;

  /// Seconds since the last one landed.
  double quiet = 0;

  /// 1 as one lands, springing back to 0.
  double jolt = 0;
  double _joltSpeed = 0;
  TextPainter? _text;
  int _textFor = -1;
  Color? _textIn;
}

class BurstFx extends ChangeNotifier {
  BurstFx({required this.sprites, int? seed}) : _random = math.Random(seed);
  final Sprites sprites;
  final math.Random _random;
  final _motes = <_Mote>[];
  final tallies = <String, Tally>{};

  /// Nothing flies (reduced motion): what's thrown lands at once.
  bool still = false;

  /// Each landing, for the pin to give way under it.
  void Function(String pin)? onLand;

  /// A run that has ended, once its count has gone.
  void Function(String pin, int count)? onDone;

  static const flight = 0.62, linger = 1.5, fade = 0.35;

  /// More than this in the air says nothing more to the eye; the count does.
  static const most = 48;

  /// Seconds something has been in the air, and when one was last felt.
  double _time = 0, _felt = -1;

  bool get busy => _motes.isNotEmpty || tallies.isNotEmpty;
  int get flying => _motes.where((m) => m.at == null).length;

  /// Throw [art] at [pin], which is at [to]. [from]: a friend did.
  void toss(Json art, {required String pin, required Offset start, required Whereat to, bool from = false}) {
    unawaited(sprites.load(art));
    final key = Sprites.keyOf(art);
    if (still || flying >= most) {
      _landed(pin, key, to, from);
      notifyListeners();
      return;
    }
    final side = _random.nextBool() ? 1 : -1;
    _motes.add(_Mote(key, to, start, side * (30 + _random.nextDouble() * 80), (_random.nextDouble() - 0.5) * 5, 34 + _random.nextDouble() * 12, from, pin));
    notifyListeners();
  }

  void _landed(String pin, String key, Whereat at, bool from) {
    final t = tallies.putIfAbsent(pin, () => Tally(pin, key, at))
      ..art = key
      ..at = at
      ..count += 1
      ..quiet = 0;
    t._joltSpeed += 9;
    onLand?.call(pin);
    // Those closer together than a motor can tell apart are one.
    if (!still && _time - _felt < 0.03) return;
    _felt = _time;
    // Stronger as the run grows, so a long one is felt building.
    Feel.tap(0.3 + 0.7 * (1 - math.exp(-t.count / 14)), from: from);
  }

  /// [dt] seconds on.
  void step(double dt) {
    dt = math.min(dt, 0.05);
    _time += dt;
    for (final m in List.of(_motes)) {
      if (m.at == null) {
        m.t += dt / flight;
        final end = m.to();
        if (m.t >= 1 || end == null) {
          _landed(m.pin, m.key, m.to, m.from);
          if (end == null) {
            _motes.remove(m);
            continue;
          }
          m.at = end;
          final away = m.start.dx < end.dx ? 1.0 : -1.0;
          m.speed = Offset(away * (40 + _random.nextDouble() * 130), -(150 + _random.nextDouble() * 170));
        }
      } else {
        m.after += dt;
        m.speed += Offset(0, 900 * dt);
        m.at = m.at! + m.speed * dt;
        if (m.after > 0.55) _motes.remove(m);
      }
    }
    for (final t in List.of(tallies.values)) {
      t.quiet += dt;
      // A stiff spring, a little under-damped: it overshoots once.
      t._joltSpeed += (-380 * t.jolt - 22 * t._joltSpeed) * dt;
      t.jolt += t._joltSpeed * dt;
      if (t.quiet > linger + fade && !_motes.any((m) => m.pin == t.pin)) {
        tallies.remove(t.pin);
        onDone?.call(t.pin, t.count);
      }
    }
    notifyListeners();
  }

  void clear() {
    _motes.clear();
    tallies.clear();
    notifyListeners();
  }

  /// Where a mote [m] is on its way: slow out of the hand, quick into the
  /// pin, the side it swings to spent by the time it's there.
  static Offset _onItsWay(_Mote m, Offset end) {
    final e = m.t * m.t * (1.6 - 0.6 * m.t);
    final way = end - m.start;
    final len = way.distance;
    final across = len == 0 ? Offset.zero : Offset(-way.dy, way.dx) / len;
    return m.start + way * e + across * (m.bend * math.sin(math.pi * m.t)) + Offset(0, -46 * math.sin(math.pi * m.t));
  }
}

class BurstPainter extends CustomPainter {
  BurstPainter(this.fx, {required this.bubble, required this.ink, required this.scale, required this.style}) : super(repaint: fx);
  final BurstFx fx;
  final Color bubble, ink;
  final TextScaler scale;
  final TextStyle style;

  @override
  void paint(Canvas canvas, Size size) {
    for (final m in fx._motes) {
      final img = fx.sprites[m.key];
      if (img == null) continue;
      Offset p;
      double s, turn, alpha = 1;
      if (m.at case final at?) {
        p = at;
        alpha = (1 - m.after / 0.55).clamp(0.0, 1.0);
        s = 0.72;
        turn = m.spin * (1 + m.after * 2);
      } else {
        final end = m.to();
        if (end == null) continue;
        p = BurstFx._onItsWay(m, end);
        // Grows out of the finger, and shrinks as it goes away from us.
        s = m.t < 0.18 ? 0.4 + m.t / 0.18 * 0.8 : 1.2 - (m.t - 0.18) * 0.58;
        turn = m.spin * m.t;
      }
      final side = m.size * s;
      canvas.save();
      canvas.translate(p.dx, p.dy);
      canvas.rotate(turn);
      canvas.drawImageRect(img, Offset.zero & Size(img.width.toDouble(), img.height.toDouble()),
          Rect.fromCenter(center: Offset.zero, width: side, height: side * img.height / img.width),
          Paint()
            ..filterQuality = FilterQuality.low
            ..color = Color.fromRGBO(0, 0, 0, alpha));
      canvas.restore();
    }
    for (final t in fx.tallies.values) {
      final at = t.at();
      if (at == null) continue;
      final alpha = (1 - (t.quiet - BurstFx.linger) / BurstFx.fade).clamp(0.0, 1.0);
      if (t._textFor != t.count || t._textIn != ink) {
        t
          .._text?.dispose()
          .._text = (TextPainter(
              text: TextSpan(text: '×${t.count}', style: style.copyWith(color: ink, fontSize: 17, fontWeight: FontWeight.w900)),
              textDirection: TextDirection.ltr,
              textScaler: scale)
            ..layout())
          .._textFor = t.count
          .._textIn = ink;
      }
      final text = t._text!;
      final img = fx.sprites[t.art];
      final h = text.height + 8, w = text.width + 20 + (img == null ? 0 : h - 6);
      // Up to half as large again by the time it's a long run.
      final grow = 1 + 0.5 * (1 - math.exp(-t.count / 25));
      final s = grow * (fx.still ? 1 : 1 + 0.35 * t.jolt.clamp(-0.5, 1.5));
      final mid = Offset((at.dx + 34).clamp(w * s / 2 + 6, math.max(w * s / 2 + 6, size.width - w * s / 2 - 6)), math.max(at.dy - 40, h * s / 2 + 6));
      canvas.save();
      canvas.translate(mid.dx, mid.dy);
      canvas.scale(s);
      final box = RRect.fromRectAndRadius(Rect.fromCenter(center: Offset.zero, width: w, height: h), Radius.circular(h / 2));
      if (alpha < 1) canvas.saveLayer(box.outerRect.inflate(2), Paint()..color = Color.fromRGBO(0, 0, 0, alpha));
      canvas.drawRRect(box, Paint()..color = bubble);
      var x = -w / 2 + 10;
      if (img != null) {
        final side = h - 10;
        canvas.drawImageRect(img, Offset.zero & Size(img.width.toDouble(), img.height.toDouble()), Rect.fromLTWH(x - 2, -side / 2, side, side),
            Paint()..filterQuality = FilterQuality.low);
        x += side + 2;
      }
      text.paint(canvas, Offset(x, -text.height / 2));
      if (alpha < 1) canvas.restore();
      canvas.restore();
    }
  }

  @override
  bool shouldRepaint(BurstPainter old) => old.fx != fx || old.bubble != bubble || old.ink != ink || old.scale != scale || old.style != style;
}

/// [fx] over what's under it. It takes no touches, and its ticker runs only
/// while something is in the air or counted.
class BurstLayer extends StatefulWidget {
  const BurstLayer({super.key, required this.fx, required this.bubble, required this.ink});
  final BurstFx fx;
  final Color bubble, ink;
  @override
  State<BurstLayer> createState() => _BurstLayerState();
}

class _BurstLayerState extends State<BurstLayer> with SingleTickerProviderStateMixin {
  late final Ticker _ticker = createTicker(_tick);
  Duration _last = Duration.zero;

  @override
  void initState() {
    super.initState();
    widget.fx.addListener(_woken);
  }

  @override
  void didUpdateWidget(BurstLayer old) {
    super.didUpdateWidget(old);
    if (old.fx == widget.fx) return;
    old.fx.removeListener(_woken);
    widget.fx.addListener(_woken);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    widget.fx.still = MediaQuery.disableAnimationsOf(context);
  }

  void _woken() {
    if (!mounted || _ticker.isActive || !widget.fx.busy) return;
    _last = Duration.zero;
    _ticker.start();
  }

  void _tick(Duration now) {
    final dt = (now - _last).inMicroseconds / 1e6;
    _last = now;
    if (!widget.fx.busy) return _ticker.stop();
    widget.fx.step(dt);
  }

  @override
  void dispose() {
    widget.fx.removeListener(_woken);
    _ticker.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => IgnorePointer(
        child: RepaintBoundary(
          child: CustomPaint(
              painter: BurstPainter(widget.fx, bubble: widget.bubble, ink: widget.ink, scale: MediaQuery.textScalerOf(context), style: DefaultTextStyle.of(context).style.copyWith(decoration: TextDecoration.none)), size: Size.infinite),
        ),
      );
}
