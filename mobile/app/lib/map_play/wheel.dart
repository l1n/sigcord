// What's thrown from a friend's card: Buzz and the favourites, in a row at
// rest and as a wheel, Buzz in its middle, once opened. Tap one to throw
// it, tap fast or hold to throw a run; hold Buzz to keep buzzing. The wheel's
// last place changes the favourites.

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../map_host.dart' show MapSource;
import '../map_stickers.dart' show MapStickerFace;
import '../pure.dart';
import '../store.dart' show Json;
import '../theme.dart';
import 'pins.dart' show keyColor;
import 'play.dart';

class ThrowWheel extends StatefulWidget {
  const ThrowWheel({super.key, required this.play, required this.friend, required this.layer, this.tall = 92});
  final MapPlay play;

  /// How high the favourites stand over the button, opened.
  final double tall;

  /// A friend, or a share of ours: `aci`, `name` and `play` (what we may do).
  final Json friend;

  /// The burst layer's box, whose coordinates things fly in.
  final RenderBox? Function() layer;
  @override
  State<ThrowWheel> createState() => _ThrowWheelState();
}

/// One row at rest, Buzz beside the favourites; the wheel once it's opened
/// ([MapPlay.wheelOf]). Buzz is one widget in both, so a hold that opens the
/// wheel goes on as it grows.
class _ThrowWheelState extends State<ThrowWheel> {
  final _buzz = GlobalKey();
  MapPlay get play => widget.play;
  String get aci => widget.friend['aci'] as String;

  Widget _key(int i, Json art, double size) => ThrowKey(
        key: ValueKey('throw-$i'),
        play: play,
        aci: aci,
        art: art,
        layer: widget.layer,
        label: art['emoji'] as String? ?? '',
        child: Container(
          width: size,
          height: size,
          alignment: Alignment.center,
          decoration: BoxDecoration(color: keyColor, shape: BoxShape.circle),
          child: MapStickerFace(src: play.host.src, s: art, size: size * 0.6),
        ),
      );

  Widget _edit(double size) => IconButton(
        key: const ValueKey('throw-edit'),
        constraints: BoxConstraints.tightFor(width: size, height: size),
        tooltip: play.rules['quick_title'] as String? ?? '',
        icon: Icon(Icons.edit_rounded, size: 20, color: Palette.muted),
        onPressed: () => showFavourites(context, play),
      );

  Widget _buzzKey(bool open) {
    final still = MediaQuery.disableAnimationsOf(context);
    final word = Text(Pure.mapWord('buzz'), textScaler: TextScaler.noScaling, style: TextStyle(color: Palette.onAccent, fontSize: 14, fontWeight: FontWeight.w800));
    final icon = Icon(Icons.vibration_rounded, color: Palette.onAccent, size: open ? 28 : 20);
    return KeyedSubtree(
      key: _buzz,
      child: ThrowKey(
        key: const ValueKey('throw-buzz'),
        play: play,
        aci: aci,
        art: null,
        layer: widget.layer,
        label: Pure.mapWord('buzz'),
        onHold: () => play.wheelOf.value = aci,
        child: AnimatedContainer(
          duration: Duration(milliseconds: still ? 0 : 200),
          width: open ? _middle : 96,
          height: open ? _middle : _low,
          decoration: BoxDecoration(color: Palette.accent, borderRadius: BorderRadius.circular(_middle / 2)),
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: open
                ? Column(mainAxisSize: MainAxisSize.min, children: [icon, word])
                : Row(mainAxisSize: MainAxisSize.min, children: [icon, const SizedBox(width: 6), word]),
          ),
        ),
      ),
    );
  }

  static const _middle = 84.0, _low = 48.0, _item = 50.0;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
        valueListenable: play.wheelOf,
        builder: (context, open, _) {
          final may = rowOf(widget.friend['play']) ?? const {};
          final buzz = may['buzz'] == true, burst = may['burst'] == true;
          if (!buzz && !burst) return const SizedBox.shrink();
          final quick = burst ? play.quick : const <Json>[];
          // An editor only once core says how many there may be.
          final editable = burst && play.rules['quick_most'] != null;
          final still = MediaQuery.disableAnimationsOf(context);
          return AnimatedSize(
            duration: Duration(milliseconds: still ? 0 : 260),
            curve: Curves.easeOutCubic,
            alignment: Alignment.bottomCenter,
            child: open == aci && quick.isNotEmpty ? _wheel(quick, buzz, editable) : _row(quick, buzz),
          );
        },
      );

  Widget _row(List<Json> quick, bool buzz) => SizedBox(
        height: _low,
        child: Row(children: [
          if (buzz) Padding(padding: const EdgeInsets.only(right: 8), child: _buzzKey(false)),
          Expanded(
            child: ListView.separated(
              key: const ValueKey('throw-row'),
              scrollDirection: Axis.horizontal,
              itemCount: quick.length,
              separatorBuilder: (_, __) => const SizedBox(width: 6),
              itemBuilder: (_, i) => _key(i, quick[i], _low),
            ),
          ),
        ]),
      );

  Widget _wheel(List<Json> quick, bool buzz, bool editable) => LayoutBuilder(builder: (context, box) {
        final n = quick.length + (editable ? 1 : 0), hint = play.rules['hint'] as String?;
        final width = math.min(box.maxWidth, 380.0);
        // Half an ellipse over the button, as wide as there's room for.
        final rx = (width - _item) / 2, ry = widget.tall;
        final height = ry + _item / 2 + _middle / 2;
        final angles = _spread(n, rx, ry);
        Offset at(int i) => Offset(width / 2 + rx * math.cos(angles[i]), height - _middle / 2 - ry * math.sin(angles[i]));
        Widget put(int i, Widget child) => Positioned(left: at(i).dx - _item / 2, top: at(i).dy - _item / 2, child: child);
        return Center(
          heightFactor: 1,
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            SizedBox(
              width: width,
              height: height,
              child: Stack(clipBehavior: Clip.none, children: [
                for (final (i, art) in quick.indexed) put(i, _key(i, art, _item)),
                if (editable) put(n - 1, _edit(_item)),
                if (buzz) Positioned(left: (width - _middle) / 2, top: height - _middle, child: _buzzKey(true)),
              ]),
            ),
            if (hint != null) Padding(padding: const EdgeInsets.only(top: 6), child: Text(hint, style: TextStyle(color: Palette.muted, fontSize: 12))),
          ]),
        );
      });
}

/// [n] places as far from each other along half an ellipse, left to right.
List<double> _spread(int n, double rx, double ry) {
  if (n <= 1) return List.filled(n, math.pi / 2);
  const steps = 90;
  final far = <double>[0];
  Offset on(int k) => Offset(rx * math.cos(math.pi * k / steps), ry * math.sin(math.pi * k / steps));
  for (var k = 1; k <= steps; k++) {
    far.add(far.last + (on(k) - on(k - 1)).distance);
  }
  return [for (var i = n - 1; i >= 0; i--) math.pi * far.indexWhere((d) => d >= far.last * i / (n - 1) - 1e-6) / steps];
}

/// Something to tap fast or hold: one a tap, and a run while held. It gives
/// under the finger. A hold is taken from whatever scrolls or drags round
/// it, so a thumb that wanders doesn't move the sheet.
class ThrowKey extends StatefulWidget {
  const ThrowKey({super.key, required this.play, required this.aci, required this.art, required this.layer, required this.label, required this.child, this.onHold});

  /// Told as a hold begins.
  final VoidCallback? onHold;
  final MapPlay play;
  final String aci;
  final Json? art;
  final RenderBox? Function() layer;
  final String label;
  final Widget child;
  @override
  State<ThrowKey> createState() => _ThrowKeyState();
}

class _ThrowKeyState extends State<ThrowKey> with SingleTickerProviderStateMixin {
  late final AnimationController _down =
      AnimationController(vsync: this, duration: const Duration(milliseconds: 60), reverseDuration: const Duration(milliseconds: 260));
  bool _held = false;

  Offset _from() {
    final box = context.findRenderObject() as RenderBox, layer = widget.layer();
    final mid = box.size.center(Offset.zero);
    return layer == null || !layer.attached ? box.localToGlobal(mid) : layer.globalToLocal(box.localToGlobal(mid));
  }

  void _tap() {
    widget.play.tap(widget.aci, widget.art, _from());
    // Fast taps never see the button all the way down: say each one.
    _down.value = 1;
    _down.reverse();
  }

  void _hold() {
    _held = true;
    _down.forward();
    widget.play.hold(widget.aci, widget.art, _from());
    widget.onHold?.call();
  }

  void _end() {
    if (!_held) return;
    _held = false;
    _down.reverse();
    widget.play.letGo();
  }

  @override
  void dispose() {
    if (_held) widget.play.letGo();
    _down.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
        button: true,
        label: widget.label,
        excludeSemantics: true,
        onTap: _tap,
        child: RawGestureDetector(
          behavior: HitTestBehavior.opaque,
          gestures: {
            TapGestureRecognizer: GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(TapGestureRecognizer.new, (r) => r
              ..onTapDown = ((_) => _down.forward())
              ..onTapCancel = (() {
                if (!_held) _down.reverse();
              })
              ..onTap = _tap),
            LongPressGestureRecognizer: GestureRecognizerFactoryWithHandlers<LongPressGestureRecognizer>(
                () => LongPressGestureRecognizer(duration: widget.play.pressFor), (r) => r
                  ..onLongPressStart = ((_) => _hold())
                  ..onLongPressEnd = ((_) => _end())
                  ..onLongPressCancel = _end),
          },
          child: AnimatedBuilder(
            animation: _down,
            builder: (_, child) => Transform.scale(scale: 1 - 0.14 * Curves.easeOut.transform(_down.value), child: child),
            child: widget.child,
          ),
        ),
      );
}

/// The wheel's favourites: tap a place, then what to put there.
Future<void> showFavourites(BuildContext context, MapPlay play) =>
    showModalBottomSheet<void>(context: context, isScrollControlled: true, useSafeArea: true, builder: (_) => FavouritesSheet(play: play));

class FavouritesSheet extends StatefulWidget {
  const FavouritesSheet({super.key, required this.play});
  final MapPlay play;
  @override
  State<FavouritesSheet> createState() => _FavouritesSheetState();
}

class _FavouritesSheetState extends State<FavouritesSheet> {
  MapSource get src => widget.play.host.src;
  late final int most = widget.play.rules['quick_most'] as int? ?? 8;
  late final List<Json> slots = [...widget.play.quick];
  static String _key(Json a) => a['sticker'] == null ? '${a['emoji']}' : '${a['sticker']}';

  /// Into place [slot]; one that's in another swaps over with it, so all
  /// stay different. Each change is saved as it's made.
  Future<void> _pick(int slot) async {
    final art = await src.pickArt(context);
    if (!mounted || art == null) return;
    setState(() {
      final other = slots.indexWhere((s) => _key(s) == _key(art));
      if (slot >= slots.length) {
        if (other < 0) slots.add(art);
      } else {
        if (other >= 0) slots[other] = slots[slot];
        slots[slot] = art;
      }
    });
    await _save(slots);
  }

  Future<void> _save(List<Json> art) async {
    try {
      await src.call('map_burst_quick', {'art': [for (final a in art) MapPlay.artOf(a)]});
      await widget.play.host.reload();
    } catch (e) {
      widget.play.host.say('$e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final rules = widget.play.rules;
    final reset = rules['quick_reset'] as String?;
    return SingleChildScrollView(
      padding: EdgeInsets.fromLTRB(16, 16, 16, 16 + MediaQuery.viewInsetsOf(context).bottom),
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        OverflowBar(alignment: MainAxisAlignment.spaceBetween, overflowAlignment: OverflowBarAlignment.end, children: [
          Text(rules['quick_title'] as String? ?? '', style: TextStyle(color: Palette.header, fontSize: 18, fontWeight: FontWeight.w800)),
          if (reset != null)
            TextButton(
              key: const ValueKey('quick-reset'),
              onPressed: () async {
                await _save(const []);
                if (!mounted) return;
                setState(() {
                  slots
                    ..clear()
                    ..addAll(widget.play.quick);
                });
              },
              child: Text(reset),
            ),
        ]),
        const SizedBox(height: 8),
        Wrap(alignment: WrapAlignment.center, spacing: 8, runSpacing: 8, children: [
          for (var i = 0; i < math.min(most, slots.length + 1); i++)
            Semantics(button: true, label: i < slots.length ? null : Pure.spoken('picture'), child: GestureDetector(
              key: ValueKey('quick-slot-$i'),
              onTap: () => _pick(i),
              child: Container(
                width: 48,
                height: 48,
                alignment: Alignment.center,
                decoration: BoxDecoration(color: keyColor, shape: BoxShape.circle),
                child: i < slots.length ? MapStickerFace(src: src, s: slots[i], size: 28) : Icon(Icons.add_rounded, color: Palette.muted),
              ),
            )),
        ]),
      ]),
    );
  }
}
