// A list that starts its layout from the rows on screen when its rows move
// to other places (see DESIGN.md, Navigation, Keeping your place).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

/// What a [HeldRows] asks as it's laid out.
abstract interface class RowsHolder {
  /// The rows on screen stay where they are, whatever comes in before them.
  bool get holds;

  /// The list is at its beginning or on its way there because it was sent
  /// there, not dragged.
  bool get sent;
}

/// A [ListView.builder] of keyed rows for a chat, whose beginning (index 0,
/// the newest message) grows. Flutter's own takes a layout's start from the
/// offsets of the rows at the same indexes before, so with more new rows
/// than fit on the screen it throws away the very ones on it (their
/// pictures, what was opened in them), and lays out whatever is at their
/// old offset. This one starts from the first of them still there.
class HeldRows extends ListView {
  HeldRows.builder({
    super.key,
    super.controller,
    super.reverse,
    super.padding,
    required super.itemBuilder,
    required super.findChildIndexCallback,
    super.itemCount,
    required this.holder,
  }) : super.builder();

  final RowsHolder holder;

  @override
  Widget buildChildLayout(BuildContext context) => _Rows(delegate: childrenDelegate, holder: holder);
}

/// The far edge of a [HeldRows]' row ([slot]: what the list lays out), as a
/// scroll offset. The list noted it, so it can be asked during layout, when
/// a row can't be measured.
double? farEdgeOf(RenderObject? slot) => switch (slot?.parent) {
      final _RenderRows rows => rows.farEdge(slot),
      _ => null,
    };

class _Rows extends SliverList {
  const _Rows({required super.delegate, required this.holder});
  final RowsHolder holder;

  @override
  RenderSliverList createRenderObject(BuildContext context) =>
      _RenderRows(childManager: context as SliverMultiBoxAdaptorElement, holder: holder);

  @override
  void updateRenderObject(BuildContext context, _RenderRows renderObject) => renderObject.holder = holder;
}

class _RenderRows extends RenderSliverList {
  _RenderRows({required super.childManager, required this.holder});
  RowsHolder holder;

  /// The rows as they were last laid out.
  final _were = <RenderBox, ({int index, double offset, double tall})>{};

  static SliverMultiBoxAdaptorParentData _at(RenderBox row) => row.parentData! as SliverMultiBoxAdaptorParentData;

  /// The far edge (the top, in a list that grows up) of [row] as last laid
  /// out, from the list's beginning. Null when it wasn't.
  double? farEdge(RenderObject? row) => switch (_were[row]) {
        final w? => constraints.precedingScrollExtent + w.offset + w.tall,
        null => null,
      };

  @override
  void performLayout() {
    if (holder.holds && _startFromHeld()) return;
    super.performLayout();
    if (geometry!.scrollOffsetCorrection case final by?) {
      if (by < 0 || !holder.sent) return;
      // Sent to the beginning, and there are more rows than there was room
      // made for: Flutter's would go on by a row at a time, ten at most.
      collectGarbage(childCount, 0);
      super.performLayout();
      if (geometry!.scrollOffsetCorrection != null) return;
    }
    _were.clear();
    for (var row = firstChild; row != null; row = childAfter(row)) {
      _were[row] = (index: _at(row).index!, offset: _at(row).layoutOffset!, tall: paintExtentOf(row));
    }
  }

  /// If the first of the rows laid out last that's still there has moved to
  /// another index, make room for what came in before it: the list starts
  /// from it, at an offset further on, and the view goes along (true: it's
  /// asked to). What the new rows really take, the list finds as they're
  /// scrolled to; Flutter's corrects its offsets then.
  bool _startFromHeld() {
    var before = 0;
    for (var row = firstChild; row != null; row = childAfter(row)) {
      final was = _were[row];
      if (was == null) {
        before++;
        continue;
      }
      final index = _at(row).index!;
      if (index == was.index) return false;
      var to = 0.0;
      if (index > 0) {
        // Room for the new ones, each as tall as those laid out are on
        // average; and for those of these that went, which the view goes
        // back by.
        final all = _were.values, tall = all.fold(0.0, (a, r) => a + r.tall) / all.length;
        final here = {for (RenderBox? r = row; r != null; r = childAfter(r)) r};
        final went = _were.entries.where((r) => r.value.index > was.index && !here.contains(r.key));
        to = index < was.index ? was.offset * index / was.index : was.offset + (index - was.index) * tall;
        to += went.fold(0.0, (a, r) => a + r.value.tall);
      }
      collectGarbage(before, 0);
      _at(row).layoutOffset = to;
      _were
        ..clear()
        ..[row] = (index: index, offset: to, tall: was.tall);
      // Not before the beginning, if all before it went.
      final by = to - was.offset < -constraints.scrollOffset ? -constraints.scrollOffset : to - was.offset;
      if (by.abs() < 0.01) return false;
      geometry = SliverGeometry(scrollOffsetCorrection: by);
      return true;
    }
    return false;
  }
}
