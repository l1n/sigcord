// What the map's pins, sheet and card show of someone's day: what they're
// doing and for how long, the ring that says there's a story, who's
// looking, and a pin that gives way when something hits it.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

import '../store.dart' show Json;
import '../theme.dart';
import 'play.dart';

/// Our pictures for core's names (friend_map::shape: StatusView, StoryItem).
const kindIcons = {
  'home': Icons.home_rounded,
  'work': Icons.work_rounded,
  'place': Icons.place_rounded,
  'friend_home': Icons.other_houses_rounded,
  'spot': Icons.weekend_rounded,
  'walking': Icons.directions_walk_rounded,
  'cycling': Icons.directions_bike_rounded,
  'driving': Icons.directions_car_rounded,
  'train': Icons.train_rounded,
  'plane': Icons.flight_rounded,
  'with': Icons.people_alt_rounded,
  'on_my_way': Icons.navigation_rounded,
  'arriving': Icons.flag_rounded,
  'offline': Icons.cloud_off_rounded,
  'approximate': Icons.blur_circular,
  'frozen': Icons.ac_unit_rounded,
  'ghost': Icons.visibility_off_rounded,
  'trip': Icons.navigation_rounded,
  'arrived': Icons.flag_rounded,
  'met': Icons.people_alt_rounded,
};

/// What stands on a sheet or card to be touched: a tint of the words'
/// colour, as the themes' own input colour is lost on their dark sheets.
Color get keyColor => Palette.header.withAlpha(0x14);

IconData kindIcon(Object? kind) => kindIcons[kind] ?? Icons.circle_outlined;

/// A space between two words, not one at an end; and one after a number.
final _inside = RegExp(r'(?<=\S) (?=\S)'), _counting = RegExp(r'(?<=\d) (?=\S)');

/// How long, whole on the next line rather than broken across the two. One
/// longer than our own ("· about 12 h 45 min to go") may not fit a line and
/// would break inside a word: there only a number keeps what it counts.
String _together(String said) => said.replaceAll(said.length > 26 ? _counting : _inside, '\u00a0');

/// Core's status: what they're doing, and for how long.
class StatusLine extends StatelessWidget {
  const StatusLine(this.status, {super.key, this.size = 13, this.aside = false, this.doing, this.color, this.lines = 1});

  /// How many it may take: a friend's card has room to say it all.
  final int lines;

  /// What to say where it isn't the status's `full` (map_stage::look's
  /// `doing`): a card whose next line says "just now" too.
  final List<Json>? doing;
  final Json? status;
  final double size;

  /// With the smaller line under it, where there's room.
  final bool aside;
  final Color? color;

  @override
  Widget build(BuildContext context) {
    final s = status;
    if (s == null) return const SizedBox.shrink();
    final more = s['aside'] as String?;
    final scaled = MediaQuery.textScalerOf(context).scale(size);
    return MergeSemantics(
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
        Row(mainAxisSize: MainAxisSize.min, children: [
          Icon(kindIcon(s['icon']), size: scaled * 1.15, color: color ?? Palette.muted),
          const SizedBox(width: 4),
          Flexible(
            child: Text.rich(
              TextSpan(children: [
                for (final part in doing ?? rowsOf(s['full']))
                  if (part['bold'] == true)
                    TextSpan(text: part['text'] as String, style: TextStyle(color: color ?? Palette.text, fontWeight: FontWeight.w600))
                  else
                    TextSpan(text: _together(part['text'] as String), style: TextStyle(color: color ?? Palette.muted)),
              ]),
              style: TextStyle(fontSize: size),
              maxLines: lines,
              overflow: TextOverflow.ellipsis,
            ),
          ),
        ]),
        if (aside && more != null)
          Padding(
            padding: const EdgeInsets.only(top: 1),
            child: Text(more, style: TextStyle(fontSize: size - 1, color: color ?? Palette.muted, fontStyle: FontStyle.italic)),
          ),
      ]),
    );
  }
}

/// The status on a pin: a small pill with only what they're doing.
class StatusPill extends StatelessWidget {
  const StatusPill(this.status, {super.key, this.width = 132, this.lines = 1});
  final Json? status;
  final double width;
  final int lines;

  @override
  Widget build(BuildContext context) {
    final s = status;
    if (s == null) return const SizedBox.shrink();
    return Container(
      // Wider with large text, so it still says something.
      constraints: BoxConstraints(maxWidth: math.min(260, MediaQuery.textScalerOf(context).scale(width))),
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
      decoration: BoxDecoration(
        color: Palette.menu,
        borderRadius: BorderRadius.circular(20),
        boxShadow: const [BoxShadow(color: Color(0x33000000), blurRadius: 4, offset: Offset(0, 1))],
      ),
      child: Row(mainAxisSize: MainAxisSize.min, children: [
        Icon(kindIcon(s['icon']), size: 12, color: Palette.muted),
        const SizedBox(width: 3),
        Flexible(
          child: Text(s['line'] as String? ?? '',
              maxLines: lines, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 11, color: Palette.header, fontWeight: FontWeight.w600)),
        ),
      ]),
    );
  }
}

/// The ring round someone's face while there's something from their last 24
/// hours: a piece for each moment, the ones we haven't opened in colour. It
/// draws itself in when it first shows, and again when there's more.
class StoryRing extends StatelessWidget {
  const StoryRing({super.key, required this.story, required this.size, required this.child, this.gap = 3, this.width = 3});

  /// {count, unseen}; null or none: the child alone, in the same room.
  final Json? story;

  /// The child's.
  final double size;
  final double gap, width;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final count = story?['count'] as int? ?? 0, unseen = story?['unseen'] as int? ?? 0;
    final all = size + (gap + width) * 2;
    final inside = Center(child: SizedBox.square(dimension: size, child: child));
    if (count == 0) return SizedBox.square(dimension: all, child: inside);
    final still = MediaQuery.disableAnimationsOf(context);
    return SizedBox.square(
      dimension: all,
      child: TweenAnimationBuilder<double>(
        key: ValueKey(count),
        tween: Tween(begin: still ? 1 : 0, end: 1),
        duration: still ? Duration.zero : const Duration(milliseconds: 700),
        curve: Curves.easeOutCubic,
        builder: (_, t, inner) => CustomPaint(
          painter: _RingPainter(count: count, unseen: unseen, drawn: t, width: width, fresh: Palette.accent, fresh2: Palette.warning, old: Palette.faint.withAlpha(0x99)),
          child: inner,
        ),
        child: inside,
      ),
    );
  }
}

class _RingPainter extends CustomPainter {
  _RingPainter({required this.count, required this.unseen, required this.drawn, required this.width, required this.fresh, required this.fresh2, required this.old});
  final int count, unseen;
  final double drawn, width;
  final Color fresh, fresh2, old;

  @override
  void paint(Canvas canvas, Size size) {
    // Past a dozen the pieces would be dots.
    final n = math.min(count, 12), lit = (unseen * n / count).ceil();
    final r = (Offset.zero & size).deflate(width / 2);
    final space = n == 1 ? 0.0 : (width + 3) / (size.width / 2);
    final each = 2 * math.pi / n;
    for (var i = 0; i < n; i++) {
      final from = -math.pi / 2 + i * each + space / 2, sweep = (each - space) * drawn;
      final paint = Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = width
        ..strokeCap = StrokeCap.round;
      // Oldest first, as they play: the unseen are the last.
      if (i >= n - lit) {
        paint.color = Color.lerp(fresh2, fresh, n == 1 ? 1 : i / (n - 1))!;
      } else {
        paint.color = old;
      }
      canvas.drawArc(r, from, math.max(0.01, sweep), false, paint);
    }
  }

  @override
  bool shouldRepaint(_RingPainter o) =>
      o.count != count || o.unseen != unseen || o.drawn != drawn || o.width != width || o.fresh != fresh || o.fresh2 != fresh2 || o.old != old;
}

/// "Ada is looking": who has our pin open now, their faces beside it.
class LookingLine extends StatelessWidget {
  const LookingLine({super.key, required this.line, this.who = const [], this.face});
  final String? line;
  final List<Json> who;
  final Widget Function(String aci, String name, double size)? face;

  @override
  Widget build(BuildContext context) {
    final still = MediaQuery.disableAnimationsOf(context);
    final l = line;
    return AnimatedSwitcher(
      duration: still ? Duration.zero : const Duration(milliseconds: 250),
      transitionBuilder: (c, a) => FadeTransition(opacity: a, child: SizeTransition(sizeFactor: a, child: c)),
      child: l == null
          ? const SizedBox.shrink()
          : Semantics(
              key: ValueKey(l),
              liveRegion: true,
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                if (face != null && who.isNotEmpty)
                  SizedBox(
                    width: 22 + (math.min(who.length, 3) - 1) * 14,
                    height: 22,
                    child: Stack(children: [
                      for (final (i, w) in who.take(3).indexed) Positioned(left: i * 14, child: face!(w['aci'] as String, w['name'] as String? ?? '', 22)),
                    ]),
                  )
                else
                  Icon(Icons.visibility_rounded, size: 16, color: Palette.green),
                const SizedBox(width: 6),
                Flexible(child: Text(l, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.green, fontSize: 13, fontWeight: FontWeight.w600))),
              ]),
            ),
    );
  }
}

/// A pin that gives way as things land on it, and shivers while it's
/// buzzed. [aci] null: ours.
class PinGive extends StatefulWidget {
  const PinGive({super.key, required this.play, this.aci, required this.child});
  final MapPlay play;
  final String? aci;
  final Widget child;
  @override
  State<PinGive> createState() => _PinGiveState();
}

class _PinGiveState extends State<PinGive> with SingleTickerProviderStateMixin {
  late final Ticker _ticker = createTicker(_tick);
  late final ValueNotifier<int> _hits = widget.play.hits(widget.aci);
  final _pose = ValueNotifier<(double, double)>((0, 0));
  double _speed = 0, _t = 0;
  Duration _last = Duration.zero;
  bool get _hum => widget.play.humming.value.contains(widget.aci ?? '');

  @override
  void initState() {
    super.initState();
    _hits.addListener(_hit);
    widget.play.humming.addListener(_wake);
  }

  void _hit() {
    _speed = math.min(_speed + 7, 14);
    _wake();
  }

  void _wake() {
    if (!mounted || _ticker.isActive || MediaQuery.disableAnimationsOf(context)) return;
    if (_speed == 0 && !_hum) return;
    _last = Duration.zero;
    _ticker.start();
  }

  void _tick(Duration now) {
    final dt = math.min((now - _last).inMicroseconds / 1e6, 0.04);
    _last = now;
    _t += dt;
    var (squash, _) = _pose.value;
    _speed += (-420 * squash - 20 * _speed) * dt;
    squash += _speed * dt;
    if (!_hum && _speed.abs() < 0.05 && squash.abs() < 0.004) {
      _speed = 0;
      _pose.value = (0, 0);
      return _ticker.stop();
    }
    _pose.value = (squash, _hum ? math.sin(_t * 2 * math.pi * 17) * 0.05 : 0);
  }

  @override
  void dispose() {
    _hits.removeListener(_hit);
    widget.play.humming.removeListener(_wake);
    _ticker.dispose();
    _pose.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
        valueListenable: _pose,
        // From its foot, as if it were stood in the ground.
        builder: (_, p, child) => Transform(
          alignment: Alignment.bottomCenter,
          transform: Matrix4.rotationZ(p.$2)..multiply(Matrix4.diagonal3Values(1 + p.$1 * 0.9, 1 - p.$1 * 0.8, 1)),
          child: child,
        ),
        child: RepaintBoundary(child: widget.child),
      );
}
