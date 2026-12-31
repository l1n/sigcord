// The pictures that move (guild_core::entry::moving): core says where each
// part is in each frame, and this draws it. It stops when nobody can see it,
// and with Reduce Motion it stands still: one picture for each step, and a
// tap for the next.

import 'dart:async';

import 'package:flutter/foundation.dart' show ValueListenable;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../pure.dart';
import 'look.dart';

/// (x, y, scale, turn in degrees, alpha).
typedef _Pose = (double, double, double, double, double);

class EntryScene {
  EntryScene._(Json s)
      : size = Size(((s['size'] as List)[0] as num).toDouble(), ((s['size'] as List)[1] as num).toDouble()),
        fps = s['fps'] as int,
        frames = s['frames'] as int,
        fade = [for (final f in s['fade'] as List) (f as num).toDouble()],
        phases = [
          for (final p in s['phases'] as List) (to: (p as Map)['to'] as int, still: p['still'] as int, says: p['says'] as String),
        ],
        describes = s['describes'] as String,
        parts = [
          for (final p in s['parts'] as List)
            (
              paths: [for (final q in (p as Map)['paths'] as List) EntryPath((q as Map).cast<String, dynamic>())],
              poses: [for (final q in p['poses'] as List) _pose((q as Map).cast<String, num>())],
            ),
        ];

  static _Pose _pose(Map<String, num> p) =>
      (p['x']!.toDouble(), p['y']!.toDouble(), p['scale']!.toDouble(), p['turn']!.toDouble() * 3.14159265 / 180, p['alpha']!.toDouble());

  static final _kept = <(String, int), EntryScene>{};

  /// The scene from its phase [from] on.
  static EntryScene of(String name, int from) => _kept[(name, from)] ??= EntryScene._(Pure.entryScene(name, from));

  final Size size;
  final int fps;
  final int frames;
  final List<double> fade;
  final List<({int to, int still, String says})> phases;
  final String describes;
  final List<({List<EntryPath> paths, List<_Pose> poses})> parts;

  int phaseAt(int frame) {
    final i = phases.indexWhere((p) => frame < p.to);
    return i < 0 ? phases.length - 1 : i;
  }
}

class MovingPicture extends StatefulWidget {
  const MovingPicture({super.key, required this.scene, this.from = 0});
  final String scene;
  final int from;

  @override
  State<MovingPicture> createState() => MovingPictureState();
}

@visibleForTesting
class MovingPictureState extends State<MovingPicture> with WidgetsBindingObserver {
  late EntryScene scene = EntryScene.of(widget.scene, widget.from);
  final frame = ValueNotifier(0);
  final phase = ValueNotifier(0);
  final _clock = Stopwatch();
  Timer? _timer;
  bool _front = true;
  bool still = false;

  bool get playing => _timer != null;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _motion();
  }

  // Android's "remove animations" and iOS's Reduce Motion are two flags.
  void _motion() {
    still = MediaQuery.disableAnimationsOf(context) || View.of(context).platformDispatcher.accessibilityFeatures.reduceMotion;
    _run();
  }

  @override
  void didChangeAccessibilityFeatures() {
    if (mounted) setState(_motion);
  }

  @override
  void didUpdateWidget(MovingPicture oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.scene == widget.scene && oldWidget.from == widget.from) return;
    scene = EntryScene.of(widget.scene, widget.from);
    _clock.reset();
    phase.value = 0;
    frame.value = 0;
    _run();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _front = state == AppLifecycleState.resumed;
    _run();
  }

  /// A timer at the scene's own 30 a second, not a ticker: that would draw
  /// 60 or 120 of the same.
  void _run() {
    final on = !still && _front && TickerMode.valuesOf(context).enabled;
    if (!on) {
      _timer?.cancel();
      _timer = null;
      _clock.stop();
      return;
    }
    if (_timer != null) return;
    _clock.start();
    _timer = Timer.periodic(Duration(microseconds: 1000000 ~/ scene.fps), (_) => _tick());
  }

  void _tick() {
    if (!mounted || !_seen()) return;
    final f = _clock.elapsedMilliseconds * scene.fps ~/ 1000 % scene.frames;
    frame.value = f;
    phase.value = scene.phaseAt(f);
  }

  /// Not scrolled away.
  bool _seen() {
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.hasSize) return false;
    final at = box.localToGlobal(Offset.zero) & box.size;
    return at.overlaps(Offset.zero & MediaQuery.sizeOf(context));
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _timer?.cancel();
    frame.dispose();
    phase.dispose();
    super.dispose();
  }

  void _next() => phase.value = (phase.value + 1) % scene.phases.length;

  @override
  Widget build(BuildContext context) {
    final look = EntryLook.of(context);
    final picture = ClipRRect(
      borderRadius: BorderRadius.circular(22),
      child: ColoredBox(
        color: look.stage,
        child: AspectRatio(
          aspectRatio: scene.size.aspectRatio,
          child: RepaintBoundary(
            child: still
                ? ValueListenableBuilder(
                    valueListenable: phase,
                    builder: (_, i, __) => CustomPaint(painter: _Frame(scene, look, AlwaysStoppedAnimation(scene.phases[i].still), still: true)),
                  )
                : CustomPaint(painter: _Frame(scene, look, frame), willChange: true),
          ),
        ),
      ),
    );
    // One description, said once: the words under it follow the picture
    // round and round, and the steps are said on their own.
    return Semantics(
      container: true,
      image: true,
      label: scene.describes,
      child: ExcludeSemantics(
        child: GestureDetector(
          onTap: still ? _next : null,
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            picture,
            const SizedBox(height: 10),
            ValueListenableBuilder(
              valueListenable: phase,
              builder: (_, on, __) => Column(children: [
                Row(mainAxisSize: MainAxisSize.min, spacing: 6, children: [
                  for (var i = 0; i < scene.phases.length; i++)
                    Container(
                      width: i == on ? 20 : 6,
                      height: 6,
                      decoration: BoxDecoration(color: i == on ? look.accent : look.rule, borderRadius: BorderRadius.circular(4)),
                    ),
                ]),
                const SizedBox(height: 5),
                // As high as the longest of them: nothing under it moves.
                IndexedStack(index: on, alignment: Alignment.topCenter, children: [
                  for (final p in scene.phases) Text(p.says, textAlign: TextAlign.center, style: TextStyle(color: look.text, fontSize: 13, height: 1.3)),
                ]),
              ]),
            ),
          ]),
        ),
      ),
    );
  }
}

class _Frame extends CustomPainter {
  _Frame(this.scene, this.look, this.frame, {this.still = false}) : super(repaint: frame);
  final EntryScene scene;
  final EntryLook look;
  final ValueListenable<int> frame;
  final bool still;

  @override
  void paint(Canvas canvas, Size size) {
    final f = frame.value;
    final fade = still ? 1.0 : scene.fade[f];
    canvas.scale(size.width / scene.size.width);
    for (final part in scene.parts) {
      final (x, y, scale, turn, alpha) = part.poses[f < part.poses.length ? f : part.poses.length - 1];
      if (alpha <= 0 || scale <= 0) continue;
      canvas
        ..save()
        ..translate(x, y)
        ..rotate(turn)
        ..scale(scale);
      for (final p in part.paths) {
        p.paint(canvas, look, alpha * fade);
      }
      canvas.restore();
    }
  }

  @override
  bool shouldRepaint(_Frame old) => old.scene != scene || old.look != look || old.still != still || old.frame.value != frame.value;
}
