// Draws a step of the way in, whichever it is: what's on it, in what words,
// is core's (guild_core::entry). One column on a phone, the picture beside
// the words where there's more width than height, and all of it scrolls when
// the text is large or the phone small.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../pure.dart';
import '../slow_wait.dart';
import '../system_bars.dart' show BehindBars;
import 'look.dart';
import 'moving.dart';

/// A small thing in the corner of the first screen.
typedef EntryMenuItem = ({String label, VoidCallback onTap});

class EntryView extends StatelessWidget {
  const EntryView({
    super.key,
    required this.screen,
    required this.onGo,
    this.onBack,
    this.url,
    this.until,
    this.onOver,
    this.busy,
    this.again,
    this.error,
    this.menu = const [],
  });

  /// Core's `Screen`.
  final Json screen;
  final void Function(Json go) onGo;
  final VoidCallback? onBack;

  /// The code to draw, where the screen has one: a place for it until then,
  /// and after some seconds what it waits for.
  final String? url;

  /// When the code they're using ends, and what to do once it has.
  final int? until;
  final VoidCallback? onOver;

  /// Waiting for something: these words, and no main button.
  final String? busy;

  /// Starts what's waited for over (a code, or [busy]).
  final VoidCallback? again;

  /// What went wrong before this screen came back.
  final String? error;
  final List<EntryMenuItem> menu;

  @override
  Widget build(BuildContext context) {
    final look = EntryLook.of(context);
    final s = screen;
    return Theme(
      data: look.theme(Theme.of(context), MediaQuery.textScalerOf(context)),
      child: BehindBars(
        color: look.back,
        child: Scaffold(
          backgroundColor: look.back,
          body: SafeArea(
            child: Column(children: [
              SizedBox(height: 48, child: _Top(look: look, onBack: s['back'] == null ? null : onBack, menu: menu)),
              Expanded(
                child: LayoutBuilder(builder: (context, box) {
                  // The buttons' letters, as the page's.
                  final font = Theme.of(context).textTheme.labelLarge?.fontFamily;
                  final picture = _picture(look, box);
                  final wide = picture != null && box.maxWidth >= 560 && box.maxWidth > box.maxHeight * 1.1;
                  // A new step starts at its top, and is said as a new one.
                  return SingleChildScrollView(
                    key: ValueKey(s['at']),
                    padding: const EdgeInsets.fromLTRB(24, 0, 24, 18),
                    child: ConstrainedBox(
                      constraints: BoxConstraints(minHeight: math.max(0, box.maxHeight - 18)),
                      child: Center(
                        child: wide
                            ? ConstrainedBox(
                                constraints: const BoxConstraints(maxWidth: 900),
                                child: Row(children: [
                                  Expanded(child: Center(child: ConstrainedBox(constraints: const BoxConstraints(maxWidth: 380), child: picture))),
                                  const SizedBox(width: 32),
                                  Expanded(child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [..._words(look), const SizedBox(height: 20), ..._feet(look, font)])),
                                ]),
                              )
                            : ConstrainedBox(
                                constraints: BoxConstraints(maxWidth: 460, minHeight: math.max(0, box.maxHeight - 18)),
                                child: Column(
                                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                                  crossAxisAlignment: CrossAxisAlignment.stretch,
                                  children: [
                                    Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: _above(look, picture)),
                                    Padding(padding: const EdgeInsets.only(top: 18), child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: _feet(look, font))),
                                  ],
                                ),
                              ),
                      ),
                    ),
                  );
                }),
              ),
            ]),
          ),
        ),
      ),
    );
  }

  /// The picture first, but for the code, which goes under what it's for.
  List<Widget> _above(EntryLook look, Widget? picture) {
    if (screen['code'] != true) return [if (picture != null) ...[picture, const SizedBox(height: 14)], ..._words(look)];
    // Where to tap is read after it, with what leads up to that.
    final before = (screen['steps'] as List).isEmpty ? 1 : 0;
    return [_title(look), ..._says(look, first: before), const SizedBox(height: 16), picture!, ..._says(look, skip: before), ..._rest(look)];
  }

  Widget? _picture(EntryLook look, BoxConstraints box) {
    final moving = (screen['moving'] as Map?)?.cast<String, dynamic>();
    Widget? scene(double? width) => moving == null
        ? null
        : SizedBox(width: width, child: MovingPicture(scene: moving['scene'] as String, from: moving['from'] as int));
    if (screen['people'] case final String who) {
      // As tall as there's room for with the words and the button under it.
      final h = (box.maxHeight * .42).clamp(130.0, 292.0);
      return Center(child: ExcludeSemantics(child: Image.asset('assets/entry/${who == 'back' ? 'people-back' : 'people'}.png', height: h, filterQuality: FilterQuality.medium)));
    }
    if (screen['code'] == true) {
      final side = math.min(266.0, math.min(box.maxWidth - 48, box.maxHeight * .8));
      return Column(mainAxisSize: MainAxisSize.min, children: [
        EntryCode(url: url, side: side, look: look),
        if (url == null)
          Padding(
            padding: const EdgeInsets.only(top: 10),
            child: SlowWait(Pure.entryWords['asking'] as String, again: again, color: look.text, spins: false),
          )
        else if (screen['small'] case final String small)
          Padding(padding: const EdgeInsets.only(top: 9), child: _small(look, small)),
        // Beside where to tap, only where all of it still fits the screen.
        if (moving != null && ((screen['steps'] as List).isEmpty || box.maxHeight > 840)) ...[const SizedBox(height: 14), scene(190)!],
      ]);
    }
    if (moving != null) return Center(child: ConstrainedBox(constraints: BoxConstraints(maxWidth: math.max(200, box.maxHeight * .62)), child: scene(null)!));
    if (screen['icon'] case final String name) {
      return Align(
        alignment: AlignmentDirectional.centerStart,
        child: Padding(
          padding: const EdgeInsets.only(top: 14, bottom: 4),
          child: Container(
            width: 84,
            height: 84,
            alignment: Alignment.center,
            decoration: BoxDecoration(color: look.card, shape: BoxShape.circle),
            child: EntryPicture('icons', name, width: 52),
          ),
        ),
      );
    }
    if (screen['at'] == 'hello') return Padding(padding: const EdgeInsets.only(top: 30, bottom: 14), child: Center(child: _Linked(look: look)));
    return null;
  }

  Widget _label(Json button) => Builder(builder: (context) => Text(button['label'] as String, textAlign: TextAlign.center, textScaler: _large(context)));

  Widget _small(EntryLook look, String small) => Text(small, textAlign: TextAlign.center, style: TextStyle(fontSize: 12.5, height: 1.4, color: look.faint));

  /// Hello is said to the middle, under its tick.
  TextAlign? get _side => screen['at'] == 'hello' ? TextAlign.center : null;

  /// For words that are large already: with the largest text they grow less,
  /// as the systems' own titles do, or they'd break.
  static TextScaler _large(BuildContext context) => MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 2.2);

  Widget _title(EntryLook look) => Semantics(
        header: true,
        // Hello, and what's in the way, come by themselves.
        liveRegion: true,
        child: Builder(
          builder: (context) => Text(
            screen['title'] as String,
            textAlign: _side,
            textScaler: _large(context),
            style: TextStyle(fontSize: screen['people'] != null || _side != null ? 27 : 24, height: 1.16, fontWeight: FontWeight.w800, letterSpacing: -.4, color: look.head),
          ),
        ),
      );

  List<Widget> _says(EntryLook look, {int skip = 0, int first = 99}) => [
        for (final l in (screen['says'] as List).skip(skip).take(first))
          Padding(padding: const EdgeInsets.only(top: 9), child: _Line(l as List, align: _side, style: TextStyle(fontSize: 15, height: 1.42, color: look.text), strong: look.head)),
      ];

  List<Widget> _words(EntryLook look) => [_title(look), ..._says(look), ..._rest(look)];

  List<Widget> _rest(EntryLook look) {
    final steps = (screen['steps'] as List).cast<Map>();
    return [
      if ((screen['choices'] as List).isNotEmpty) const SizedBox(height: 18),
      for (final c in screen['choices'] as List)
        Padding(padding: const EdgeInsets.only(bottom: 10), child: _Choice((c as Map).cast<String, dynamic>(), look: look, onGo: onGo)),
      if (steps.isNotEmpty) const SizedBox(height: 14),
      if (steps.isNotEmpty) steps.first['tap'] != null ? _Taps(steps, look: look) : _Numbered(steps, look: look),
      if (screen['note'] case final List note)
        Padding(
          padding: const EdgeInsets.only(top: 16),
          child: DecoratedBox(
            decoration: BoxDecoration(color: look.card, borderRadius: BorderRadius.circular(14)),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
              child: _Line(note, style: TextStyle(fontSize: 13.5, height: 1.4, color: look.text), strong: look.head),
            ),
          ),
        ),
    ];
  }

  List<Widget> _feet(EntryLook look, String? font) {
    final main = (screen['main'] as Map?)?.cast<String, dynamic>();
    final other = (screen['other'] as Map?)?.cast<String, dynamic>();
    final link = (screen['link'] as Map?)?.cast<String, dynamic>();
    VoidCallback go(Json b) => () => onGo((b['go'] as Map).cast<String, dynamic>());
    final shape = RoundedRectangleBorder(borderRadius: BorderRadius.circular(16));
    return [
      if (screen['left'] == true && until != null)
        Padding(padding: const EdgeInsets.only(bottom: 12), child: Center(child: EntryLeft(until: until!, look: look, onOver: onOver))),
      if (screen['small'] case final String small when screen['code'] != true) Padding(padding: const EdgeInsets.only(bottom: 12), child: _small(look, small)),
      if (busy != null)
        Padding(
          padding: const EdgeInsets.only(bottom: 10),
          child: Center(child: SlowWait(busy!, key: ValueKey(busy), again: again, color: look.text, beside: true)),
        ),
      if (error != null)
        Padding(
          padding: const EdgeInsets.only(bottom: 12),
          child: Semantics(liveRegion: true, child: Text(error!, textAlign: TextAlign.center, style: TextStyle(color: look.head))),
        ),
      if (main != null && busy == null)
        FilledButton(
          onPressed: go(main),
          style: FilledButton.styleFrom(
            backgroundColor: look.accent,
            foregroundColor: look.onAccent,
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 15),
            shape: shape,
            textStyle: TextStyle(fontFamily: font, fontSize: 16.5, fontWeight: FontWeight.w700),
          ),
          child: _label(main),
        ),
      if (other != null)
        Padding(
          padding: const EdgeInsets.only(top: 10),
          child: OutlinedButton(
            onPressed: go(other),
            style: OutlinedButton.styleFrom(
              foregroundColor: look.head,
              side: BorderSide(color: look.rule, width: 1.5),
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 13),
              shape: shape,
              textStyle: TextStyle(fontFamily: font, fontSize: 15.5, fontWeight: FontWeight.w600),
            ),
            child: _label(other),
          ),
        ),
      if (link != null)
        Padding(
          padding: const EdgeInsets.only(top: 4),
          child: TextButton(
            onPressed: go(link),
            style: TextButton.styleFrom(
              foregroundColor: look.link,
              minimumSize: const Size(48, 48),
              textStyle: TextStyle(fontFamily: font, fontSize: 14.5, fontWeight: FontWeight.w600),
            ),
            child: _label(link),
          ),
        ),
      if (screen['fine'] case final String fine)
        Padding(
          padding: const EdgeInsets.only(top: 6),
          child: Text(fine, textAlign: TextAlign.center, style: TextStyle(fontSize: 11.5, height: 1.4, color: look.faint)),
        ),
    ];
  }
}

class _Top extends StatelessWidget {
  const _Top({required this.look, this.onBack, required this.menu});
  final EntryLook look;
  final VoidCallback? onBack;
  final List<EntryMenuItem> menu;

  @override
  Widget build(BuildContext context) => Row(children: [
        if (onBack != null) BackButton(color: look.head, onPressed: onBack),
        const Spacer(),
        if (menu.isNotEmpty)
          PopupMenuButton<VoidCallback>(
            icon: Icon(Icons.more_horiz_rounded, color: look.faint),
            color: look.card,
            onSelected: (f) => f(),
            itemBuilder: (_) => [
              for (final m in menu) PopupMenuItem(value: m.onTap, child: Text(m.label, style: TextStyle(color: look.head))),
            ],
          ),
      ]);
}

/// Core's `Line`: words, some of them bold.
class _Line extends StatelessWidget {
  const _Line(this.spans, {required this.style, required this.strong, this.align});
  final List spans;
  final TextAlign? align;
  final TextStyle style;
  final Color strong;

  @override
  Widget build(BuildContext context) => Text.rich(
        TextSpan(style: style, children: [
          for (final s in spans)
            TextSpan(text: (s as Map)['text'] as String, style: s['bold'] == true ? TextStyle(color: strong, fontWeight: FontWeight.w700) : null),
        ]),
        textAlign: align,
      );
}

class _Choice extends StatelessWidget {
  const _Choice(this.c, {required this.look, required this.onGo});
  final Json c;
  final EntryLook look;
  final void Function(Json go) onGo;

  @override
  Widget build(BuildContext context) => MergeSemantics(
        child: Semantics(
          button: true,
          child: Material(
            color: look.card,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(18),
              side: c['first'] == true ? BorderSide(color: look.accent, width: 1.5) : BorderSide.none,
            ),
            clipBehavior: Clip.antiAlias,
            // Spoken: its words, as one button (the Semantics above).
            child: InkWell(
              onTap: () => onGo((c['go'] as Map).cast<String, dynamic>()),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 13),
                child: LayoutBuilder(builder: (context, box) {
                  final icon = c['icon'] == null ? null : EntryPicture('icons', c['icon'] as String, width: 52);
                  final words = Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text(c['title'] as String, style: TextStyle(fontSize: 16, height: 1.25, fontWeight: FontWeight.w700, color: look.head)),
                    const SizedBox(height: 2),
                    Text(c['line'] as String, style: TextStyle(fontSize: 13.5, height: 1.35, color: look.text)),
                  ]);
                  if (icon == null) return SizedBox(width: double.infinity, child: words);
                  // Above them before the longest word breaks.
                  if (box.maxWidth - 66 < 78 * MediaQuery.textScalerOf(context).scale(16) / 16) {
                    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [icon, const SizedBox(height: 8), words]);
                  }
                  return Row(children: [icon, const SizedBox(width: 14), Expanded(child: words)]);
                }),
              ),
            ),
          ),
        ),
      );
}

/// Where to tap in Signal, each with its little picture. Two beside each
/// other only while their words have room; to a screen reader, one sentence
/// each, in order.
class _Taps extends StatelessWidget {
  const _Taps(this.steps, {required this.look});
  final List<Map> steps;
  final EntryLook look;

  static const _pic = 54.0, _gap = 9.0, _between = 10.0;

  @override
  Widget build(BuildContext context) {
    // The longest of their words.
    final words = 66 * MediaQuery.textScalerOf(context).scale(13) / 13;
    return LayoutBuilder(builder: (context, box) {
      final two = (box.maxWidth - _between) / 2 >= _pic + _gap + words;
      Widget step(int i) {
        final s = steps[i];
        return Semantics(
          container: true,
          label: s['aloud'] as String,
          child: ExcludeSemantics(
            child: Row(children: [
              EntryPicture('taps', s['tap'] as String, width: _pic),
              const SizedBox(width: _gap),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text('${i + 1}', style: TextStyle(fontSize: 12, height: 1.2, fontWeight: FontWeight.w800, color: look.text)),
                  _Line(s['line'] as List, style: TextStyle(fontSize: two ? 12.8 : 14.5, height: 1.32, color: look.text), strong: look.head),
                ]),
              ),
            ]),
          ),
        );
      }

      if (!two) {
        return Column(children: [
          for (var i = 0; i < steps.length; i++) Padding(padding: EdgeInsets.only(top: i == 0 ? 0 : 12), child: step(i)),
        ]);
      }
      return Column(children: [
        for (var i = 0; i < steps.length; i += 2)
          Padding(
            padding: EdgeInsets.only(top: i == 0 ? 0 : 12),
            child: Row(children: [
              Expanded(child: step(i)),
              const SizedBox(width: _between),
              Expanded(child: i + 1 < steps.length ? step(i + 1) : const SizedBox()),
            ]),
          ),
      ]);
    });
  }
}

class _Numbered extends StatelessWidget {
  const _Numbered(this.steps, {required this.look});
  final List<Map> steps;
  final EntryLook look;

  @override
  Widget build(BuildContext context) => Column(children: [
        for (final (i, s) in steps.indexed)
          Padding(
            padding: EdgeInsets.only(top: i == 0 ? 0 : 12),
            child: Semantics(
              container: true,
              label: s['aloud'] as String,
              child: ExcludeSemantics(
                child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Container(
                    constraints: const BoxConstraints(minWidth: 24, minHeight: 24),
                    padding: const EdgeInsets.symmetric(horizontal: 4),
                    alignment: Alignment.center,
                    decoration: BoxDecoration(color: i == 0 ? look.accent : look.card, borderRadius: BorderRadius.circular(12)),
                    child: Text('${i + 1}',
                        textScaler: TextScaler.noScaling,
                        style: TextStyle(fontSize: 13, fontWeight: FontWeight.w700, color: i == 0 ? look.onAccent : look.head)),
                  ),
                  const SizedBox(width: 12),
                  Expanded(child: _Line(s['line'] as List, style: TextStyle(fontSize: 14.5, height: 1.38, color: look.text), strong: look.head)),
                ]),
              ),
            ),
          ),
      ]);
}

/// The code, dark on white whatever the theme: cameras want it so.
class EntryCode extends StatelessWidget {
  const EntryCode({super.key, required this.url, required this.side, required this.look});
  final String? url;
  final double side;
  final EntryLook look;

  @override
  Widget build(BuildContext context) => Semantics(
        container: true,
        image: true,
        label: Pure.entryWords[url == null ? 'code_coming' : 'code'] as String,
        child: Container(
          width: side,
          height: side,
          padding: const EdgeInsets.all(15),
          decoration: BoxDecoration(color: Colors.white, borderRadius: BorderRadius.circular(20)),
          child: url == null
              ? Center(child: CircularProgressIndicator(color: look.accent))
              : ExcludeSemantics(child: QrImageView(data: url!, padding: EdgeInsets.zero)),
        ),
      );
}

/// How long the code still works. Drawn every second; said only when what
/// there is to say changes.
class EntryLeft extends StatefulWidget {
  const EntryLeft({super.key, required this.until, required this.look, this.onOver});
  final int until;
  final EntryLook look;
  final VoidCallback? onOver;

  @override
  State<EntryLeft> createState() => _EntryLeftState();
}

class _EntryLeftState extends State<EntryLeft> {
  late final Timer _timer;
  bool _told = false;

  @override
  void initState() {
    super.initState();
    _timer = Timer.periodic(const Duration(seconds: 1), (_) {
      if (!mounted) return;
      setState(() {});
      if (_left['over'] == true && !_told) {
        _told = true;
        widget.onOver?.call();
      }
    });
  }

  @override
  void didUpdateWidget(EntryLeft old) {
    super.didUpdateWidget(old);
    if (old.until != widget.until) _told = false;
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  Json get _left => Pure.entryLeft(widget.until, DateTime.now().millisecondsSinceEpoch);

  @override
  Widget build(BuildContext context) {
    final l = _left, look = widget.look;
    return Semantics(
      container: true,
      liveRegion: true,
      label: l['aloud'] as String,
      child: ExcludeSemantics(
        child: Container(
          padding: const EdgeInsets.fromLTRB(8, 6, 13, 6),
          decoration: BoxDecoration(color: look.card, borderRadius: BorderRadius.circular(20)),
          child: Row(mainAxisSize: MainAxisSize.min, children: [
            SizedBox(
              width: 20,
              height: 20,
              child: CircularProgressIndicator(value: (l['part'] as num).toDouble(), strokeWidth: 3.6, color: look.glow, backgroundColor: look.rule),
            ),
            const SizedBox(width: 8),
            Flexible(
              child: Text.rich(
                TextSpan(style: TextStyle(fontSize: 13.5, color: look.text), children: [
                  TextSpan(text: '${l['before']} '),
                  TextSpan(
                    text: l['time'] as String,
                    style: TextStyle(color: look.head, fontWeight: FontWeight.w700, fontFeatures: const [FontFeature.tabularFigures()]),
                  ),
                  TextSpan(text: ' ${l['after']}'),
                ]),
              ),
            ),
          ]),
        ),
      ),
    );
  }
}

/// The moment itself: a tick, with rays that open around it once.
class _Linked extends StatelessWidget {
  const _Linked({required this.look});
  final EntryLook look;

  @override
  Widget build(BuildContext context) {
    final still = MediaQuery.disableAnimationsOf(context) || View.of(context).platformDispatcher.accessibilityFeatures.reduceMotion;
    return ExcludeSemantics(
      child: TweenAnimationBuilder<double>(
        tween: Tween(begin: still ? 1 : 0, end: 1),
        duration: Duration(milliseconds: still ? 0 : 700),
        curve: Curves.easeOutBack,
        builder: (_, t, __) => CustomPaint(size: const Size(220, 170), painter: _Tick(look, t)),
      ),
    );
  }
}

class _Tick extends CustomPainter {
  _Tick(this.look, this.t);
  final EntryLook look;
  final double t;

  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final ray = Paint()
      ..strokeWidth = 5
      ..strokeCap = StrokeCap.round;
    for (var i = 0; i < 12; i++) {
      final a = math.pi * 2 * i / 12 + .2, d = Offset(math.cos(a), math.sin(a));
      canvas.drawLine(c + d * (58 + 8 * t), c + d * (58 + 8 * t + 14 * t.clamp(0, 1)), ray..color = i.isEven ? look.glow : look.accent);
    }
    canvas.drawCircle(c, 46 * t, Paint()..color = look.ink('good'));
    final tick = Path()
      ..moveTo(c.dx - 19 * t, c.dy + 2 * t)
      ..lineTo(c.dx - 5 * t, c.dy + 16 * t)
      ..lineTo(c.dx + 21 * t, c.dy - 14 * t);
    canvas.drawPath(
        tick,
        Paint()
          ..color = look.ink('white')
          ..style = PaintingStyle.stroke
          ..strokeWidth = 10 * t
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round);
  }

  @override
  bool shouldRepaint(_Tick old) => old.t != t || old.look != look;
}
