// Shake to bump, while the map is open: a shake is said to core
// (`map_shake`), which knows who's near and whether they shook too. When
// two phones meet, both show it: the two faces come in from the sides,
// knock together, and the count of times goes up. The shake itself is the
// one that opens the debug log elsewhere (lib/shake.dart): the same sensor,
// and no permission.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../shake.dart' show ShakeToOpen;
import '../store.dart' show Json;
import '../theme.dart';
import 'feel.dart';
import 'incoming.dart' show Face;
import 'play.dart';

/// Listens for shakes and meetings for as long as it's there, over [child].
class ShakeToBump extends StatefulWidget {
  const ShakeToBump({super.key, required this.play, required this.face, required this.child, this.shakes});
  final MapPlay play;
  final Face face;
  final Widget child;

  /// The app's own, or a test's.
  final ShakeToOpen? shakes;
  @override
  State<ShakeToBump> createState() => _ShakeToBumpState();
}

class _ShakeToBumpState extends State<ShakeToBump> {
  late final ShakeToOpen _shakes = widget.shakes ?? ShakeToOpen.instance;
  late final StreamSubscription<Json> _events;
  late final Future<void> Function() _mine = _shaken;

  /// Core's line while we wait for the other phone.
  String? _waiting;
  Timer? _waitingTimer;
  DateTime _last = DateTime.fromMillisecondsSinceEpoch(0);

  /// The meeting shown now.
  Json? _met;

  @override
  void initState() {
    super.initState();
    _shakes.claim(_mine);
    widget.play.meet = _meet;
    _events = widget.play.host.src.events.where((e) => e['event'] == 'bump' && e['shaken'] == true).listen(_meet);
  }

  @override
  void dispose() {
    _shakes.release(_mine);
    widget.play.meet = null;
    _events.cancel();
    _waitingTimer?.cancel();
    super.dispose();
  }

  Future<void> _shaken() async {
    final every = rowOf(widget.play.view['shake'])?['every_ms'] as int? ?? 3000;
    final now = DateTime.now();
    if (now.difference(_last).inMilliseconds < every) return;
    _last = now;
    Feel.tap(0.6);
    try {
      final r = rowOf(await widget.play.host.src.call('map_shake')) ?? const {};
      // A meeting comes as an event too, on both phones and each time they
      // shake: that shows it, so it's shown once.
      if (!mounted || rowsOf(r['bumped']).isNotEmpty) return;
      _say(r['line'] as String?);
    } catch (e) {
      if (mounted) _say('$e');
    }
  }

  void _say(String? line) {
    _waitingTimer?.cancel();
    setState(() => _waiting = line);
    _waitingTimer = Timer(const Duration(seconds: 4), () {
      if (mounted) setState(() => _waiting = null);
    });
  }

  void _meet(Json e) {
    if (!mounted) return;
    _waitingTimer?.cancel();
    setState(() {
      _waiting = null;
      _met = e;
    });
  }

  @override
  Widget build(BuildContext context) {
    final still = MediaQuery.disableAnimationsOf(context);
    return Stack(children: [
      Positioned.fill(child: widget.child),
      Positioned.fill(
        child: IgnorePointer(
          child: AnimatedSwitcher(
            duration: Duration(milliseconds: still ? 0 : 220),
            child: _waiting == null
                ? const SizedBox.shrink()
                : Center(
                    key: ValueKey(_waiting),
                    child: _Shaking(line: _waiting!),
                  ),
          ),
        ),
      ),
      if (_met case final m?)
        Positioned.fill(
          child: Meeting(
              key: ValueKey(m), event: m, face: widget.face, done: () {
                if (mounted && identical(_met, m)) setState(() => _met = null);
              }),
        ),
    ]);
  }
}

class _Shaking extends StatelessWidget {
  const _Shaking({required this.line});
  final String line;
  @override
  Widget build(BuildContext context) => Semantics(
        liveRegion: true,
        child: Container(
          margin: const EdgeInsets.all(40),
          padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 18),
          decoration: BoxDecoration(color: Palette.modal, borderRadius: BorderRadius.circular(24), boxShadow: const [BoxShadow(color: Color(0x40000000), blurRadius: 18, offset: Offset(0, 6))]),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            TweenAnimationBuilder<double>(
              tween: Tween(begin: 0, end: MediaQuery.disableAnimationsOf(context) ? 0 : 1),
              duration: const Duration(milliseconds: 900),
              builder: (_, t, c) => Transform.rotate(angle: math.sin(t * math.pi * 7) * 0.4 * (1 - t), child: c),
              child: Icon(Icons.vibration_rounded, size: 36, color: Palette.accent),
            ),
            const SizedBox(height: 8),
            Text(line, textAlign: TextAlign.center, style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.w700)),
          ]),
        ),
      );
}

/// The moment itself; a tap, or a few seconds, and it's gone.
class Meeting extends StatefulWidget {
  const Meeting({super.key, required this.event, required this.face, required this.done});

  /// Core's `bump`: {from, name, title, body}.
  final Json event;
  final Face face;
  final VoidCallback done;
  @override
  State<Meeting> createState() => _MeetingState();
}

class _MeetingState extends State<Meeting> with SingleTickerProviderStateMixin {
  // Its time is a timer's: it stays as long with reduced motion.
  late final AnimationController _c = AnimationController(vsync: this, duration: const Duration(milliseconds: 4200), animationBehavior: AnimationBehavior.preserve)
    ..addStatusListener((s) {
      if (s == AnimationStatus.completed) widget.done();
    })
    ..forward();

  /// When they touch, of the whole.
  static const _touch = 0.1;

  @override
  void initState() {
    super.initState();
    Feel.meet();
  }

  @override
  void dispose() {
    _c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final still = MediaQuery.disableAnimationsOf(context);
    final e = widget.event, size = MediaQuery.sizeOf(context);
    final aci = (e['from'] ?? e['aci'] ?? e['with'] ?? '') as String, name = e['name'] as String? ?? '';
    final faces = [widget.face('', '', 116), widget.face(aci, name, 116)];
    return Semantics(
      liveRegion: true,
      label: '${e['title'] ?? ''} ${e['body'] ?? ''}',
      excludeSemantics: true,
      onTap: widget.done,
      child: GestureDetector(
        key: const ValueKey('meeting'),
        behavior: HitTestBehavior.opaque,
        onTap: widget.done,
        child: AnimatedBuilder(
          animation: _c,
          builder: (context, _) {
            final t = _c.value;
            // Out at the end.
            final alpha = still ? 1.0 : ((1 - t) / 0.07).clamp(0.0, 1.0) * (t / 0.03).clamp(0.0, 1.0);
            final near = still ? 1.0 : (t / _touch).clamp(0.0, 1.0);
            // Faster and faster together, then knocked a little apart, and back.
            final after = math.max(0.0, t - _touch) * 4.2;
            final knock = still ? 0.0 : 34 * math.exp(-5 * after) * math.sin(after * 11).abs();
            final gap = 52 + (1 - near * near) * (size.width / 2 + 80) + knock;
            return Opacity(
              opacity: alpha,
              child: Stack(children: [
                Positioned.fill(child: ColoredBox(color: Palette.accent)),
                if (!still && t > _touch) Positioned.fill(child: CustomPaint(painter: _Rings(after, Palette.onAccent))),
                Align(
                  alignment: const Alignment(0, -0.18),
                  child: SizedBox(
                    height: 140,
                    width: size.width,
                    child: Stack(clipBehavior: Clip.none, children: [
                      for (final (i, f) in faces.indexed)
                        Positioned(
                          left: size.width / 2 - 62 + (i == 0 ? -gap : gap),
                          top: 8,
                          child: Transform.rotate(
                            angle: (i == 0 ? 1 : -1) * 0.12 * (knock / 34 + (1 - near)),
                            child: Container(padding: const EdgeInsets.all(4), decoration: BoxDecoration(color: Palette.onAccent, shape: BoxShape.circle), child: f),
                          ),
                        ),
                    ]),
                  ),
                ),
                Align(
                  alignment: const Alignment(0, 0.35),
                  child: Transform.scale(
                    scale: still ? 1 : Curves.elasticOut.transform((after / 1.1).clamp(0.0, 1.0)),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 28),
                      child: Column(mainAxisSize: MainAxisSize.min, children: [
                        Text(e['title'] as String? ?? name,
                            textAlign: TextAlign.center, style: TextStyle(color: Palette.onAccent, fontSize: 32, height: 1.1, fontWeight: FontWeight.w900, letterSpacing: -0.5)),
                        if ((e['body'] as String? ?? '').isNotEmpty)
                          Padding(
                            padding: const EdgeInsets.only(top: 8),
                            child: Text(e['body'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.onAccent, fontSize: 18, fontWeight: FontWeight.w600)),
                          ),
                      ]),
                    ),
                  ),
                ),
              ]),
            );
          },
        ),
      ),
    );
  }
}

/// Rings going out from where they touched.
class _Rings extends CustomPainter {
  _Rings(this.t, this.ink);
  final double t;
  final Color ink;
  @override
  void paint(Canvas canvas, Size size) {
    final at = Offset(size.width / 2, size.height * 0.41);
    for (var i = 0; i < 4; i++) {
      final u = t - i * 0.16;
      if (u <= 0 || u > 1.4) continue;
      final k = Curves.easeOutCubic.transform(u / 1.4);
      canvas.drawCircle(at, 40 + k * size.longestSide * 0.62, Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 14 * (1 - k)
        ..color = ink.withValues(alpha: 0.28 * (1 - k)));
    }
  }

  @override
  bool shouldRepaint(_Rings o) => o.t != t;
}

/// How it's done, step by step: for the map's menu.
Future<void> showShakeHow(BuildContext context, Json shake) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) => SafeArea(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(20),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Icon(Icons.vibration_rounded, size: 48, color: Palette.accent),
            const SizedBox(height: 10),
            Text(shake['title'] as String? ?? '', textAlign: TextAlign.center, style: TextStyle(color: Palette.header, fontSize: 22, fontWeight: FontWeight.w900)),
            const SizedBox(height: 14),
            for (final (i, s) in ((shake['steps'] as List?) ?? const []).indexed)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 6),
                child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  CircleAvatar(radius: 13, backgroundColor: Palette.accent, child: Text('${i + 1}', style: TextStyle(color: Palette.onAccent, fontSize: 13, fontWeight: FontWeight.w800))),
                  const SizedBox(width: 12),
                  Expanded(child: Text('$s', style: TextStyle(color: Palette.text, fontSize: 15))),
                ]),
              ),
          ]),
        ),
      ),
    );
