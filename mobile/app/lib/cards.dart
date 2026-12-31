// Messages on cards, where a chat's wallpaper is as it is
// (docs/design/chat-colours.md, Cards): one card behind each run of
// messages by one person, as wide as the widest of them. The list builds
// its rows one by one, so each draws its own part of the card, and the
// parts agree on how wide it is.

import 'dart:math' as math;

import 'package:flutter/rendering.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'jump.dart' show messageKey;
import 'store.dart' show Json;
import 'theme.dart';

const _round = Radius.circular(16);

/// The runs of an open chat's messages, for as long as it's open.
class Cards {
  final _runs = <String, RunWidth>{};

  /// The part of message [at] in [messages] (oldest first), whose rows
  /// [grouped] says go on from the one before.
  CardRow row(List<Json> messages, int at, bool Function(int) grouped) {
    var first = at;
    while (first > 0 && grouped(first)) {
      first--;
    }
    return CardRow(
      run: _runs[messageKey(messages[first])] ??= RunWidth(),
      first: first == at,
      last: at + 1 >= messages.length || !grouped(at + 1),
    );
  }
}

/// How wide a run's card is: it only gets wider, or what's scrolled away
/// would pull in the card of what isn't.
class RunWidth extends ChangeNotifier {
  double _room = 0;
  double width = 0;

  void _add(double wide, double room) {
    final was = width;
    // Turned on its side: from the start.
    width = room == _room ? math.max(width, wide) : wide;
    _room = room;
    if (width != was) notifyListeners();
  }
}

/// A message's part of its run's card.
class CardRow {
  const CardRow({required this.run, required this.first, required this.last});
  final RunWidth run;
  final bool first, last;

  BorderRadius get corners => BorderRadius.vertical(top: first ? _round : Radius.zero, bottom: last ? _round : Radius.zero);
}

/// Draws [row]'s part of the card behind [child], which is as wide as it
/// needs: [tint] over it (it mentions us, or was jumped to), and [bar] down
/// its side.
class CardPart extends SingleChildRenderObjectWidget {
  const CardPart({super.key, required this.row, required this.color, this.tint, this.bar, super.child});
  final CardRow row;
  final Color color;
  final Color? tint, bar;

  /// Between the card and the edge of the screen, and one card and the next.
  static const side = 8.0, gap = 8.0;

  @override
  RenderCardPart createRenderObject(BuildContext context) => RenderCardPart(this);

  @override
  void updateRenderObject(BuildContext context, RenderCardPart renderObject) => renderObject.part = this;
}

class RenderCardPart extends RenderShiftedBox {
  RenderCardPart(this._part) : super(null);

  CardPart _part;
  set part(CardPart to) {
    final was = _part;
    _part = to;
    if (was.row.run != to.row.run && attached) {
      was.row.run.removeListener(markNeedsPaint);
      to.row.run.addListener(markNeedsPaint);
    }
    if (was.row.run != to.row.run || was.row.first != to.row.first || was.row.last != to.row.last) {
      markNeedsLayout();
    } else if (was.color != to.color || was.tint != to.tint || was.bar != to.bar) {
      markNeedsPaint();
    }
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _part.row.run.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _part.row.run.removeListener(markNeedsPaint);
    super.detach();
  }

  double get _top => _part.row.first ? CardPart.gap : 0;

  /// The card itself, here.
  Rect get card => Rect.fromLTRB(CardPart.side, _top, CardPart.side + _part.row.run.width, size.height);

  @override
  Size computeDryLayout(BoxConstraints constraints) {
    final room = constraints.maxWidth - 2 * CardPart.side;
    return Size(constraints.maxWidth, child!.getDryLayout(BoxConstraints(maxWidth: room)).height + _top);
  }

  @override
  void performLayout() {
    final room = constraints.maxWidth - 2 * CardPart.side;
    final child = this.child!..layout(BoxConstraints(maxWidth: room), parentUsesSize: true);
    (child.parentData! as BoxParentData).offset = Offset(CardPart.side, _top);
    _part.row.run._add(child.size.width, room);
    size = Size(constraints.maxWidth, child.size.height + _top);
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final r = card.shift(offset);
    final (row, canvas) = (_part.row, context.canvas);
    // Two see-through edges on one pixel would show as a line. Where the
    // card goes on, each part is drawn past its end and cut there hard.
    final all = row.corners.toRRect(Rect.fromLTRB(r.left, r.top - (row.first ? 0 : 1), r.right, r.bottom + (row.last ? 0 : 1)));
    canvas.save();
    canvas.clipRect(Rect.fromLTRB(r.left - 1, r.top - (row.first ? 1 : 0), r.right + 1, r.bottom + (row.last ? 1 : 0)), doAntiAlias: false);
    canvas.drawRRect(all, Paint()..color = _part.color);
    if (_part.tint case final tint?) canvas.drawRRect(all, Paint()..color = tint);
    canvas.restore();
    if (_part.bar case final bar?) {
      double inset(bool on) => on ? _round.y / 2 : 0;
      final at = Rect.fromLTRB(r.left + 3, r.top + inset(row.first), r.left + 6, r.bottom - inset(row.last));
      canvas.drawRRect(RRect.fromRectAndRadius(at, const Radius.circular(1.5)), Paint()..color = bar);
    }
    super.paint(context, offset);
  }
}

/// A message's touch, over all of its part of the card.
class CardInk extends InkWell {
  CardInk({super.key, required this.row, super.onLongPress, super.child})
      : super(excludeFromSemantics: true, canRequestFocus: false, borderRadius: row.corners);
  final CardRow row;

  @override
  RectCallback getRectCallback(RenderBox referenceBox) => () => Offset.zero & Size(row.run.width, referenceBox.size.height);
}

/// Words between the messages, on a card of their own where the messages
/// are on them: a chat's welcome, or in one line ([pill]) NEW, or what's
/// from before we joined.
class OwnCard extends StatelessWidget {
  const OwnCard({super.key, this.pill = false, required this.child});
  final bool pill;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final color = Palette.on(context).card;
    if (color == null) return child;
    final card = Container(
      margin: EdgeInsets.fromLTRB(CardPart.side, pill ? 6 : CardPart.gap, CardPart.side, 0),
      decoration: BoxDecoration(color: color, borderRadius: pill ? BorderRadius.circular(40) : const BorderRadius.all(_round)),
      child: child,
    );
    return pill ? card : Align(alignment: Alignment.centerLeft, child: card);
  }
}
