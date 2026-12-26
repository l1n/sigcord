// What the composer's "@", ":" and "/" lists are drawn in: a header, and
// rows with the one a keyboard's Enter picks highlighted (composer_lists.dart).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'theme.dart';

class SuggestionBox extends StatefulWidget {
  const SuggestionBox({super.key, required this.header, required this.maxHeight, required this.rows, this.selected});
  final String header;
  final double maxHeight;
  final List<Widget> rows;

  /// The highlighted row, once there's a keyboard to move it.
  final int? selected;

  @override
  State<SuggestionBox> createState() => _SuggestionBoxState();
}

class _SuggestionBoxState extends State<SuggestionBox> {
  @override
  void initState() {
    super.initState();
    // In a form that scrolls (New Post), it can open past the edge.
    _reveal(this);
  }

  @override
  Widget build(BuildContext context) => Container(
        constraints: BoxConstraints(maxHeight: widget.maxHeight),
        decoration: BoxDecoration(color: Palette.sidebar, border: Border(top: BorderSide(color: Palette.rail))),
        // Every row is built (there are 25 at most), so the arrows can go
        // round to the last.
        child: SingleChildScrollView(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 6, 16, 2),
              child: Text(widget.header, style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w700, color: Palette.muted)),
            ),
            for (final (i, r) in widget.rows.indexed) _Row(selected: i == widget.selected, child: r),
          ]),
        ),
      );
}

class _Row extends StatefulWidget {
  const _Row({required this.selected, required this.child});
  final bool selected;
  final Widget child;
  @override
  State<_Row> createState() => _RowState();
}

class _RowState extends State<_Row> {
  @override
  void didUpdateWidget(_Row old) {
    super.didUpdateWidget(old);
    if (widget.selected && !old.selected) _reveal(this);
  }

  // The tile's ink paints on this, above the box's colour.
  @override
  Widget build(BuildContext context) => Semantics(
        selected: widget.selected,
        child: Material(type: MaterialType.transparency, child: Ink(color: widget.selected ? Palette.hover : null, child: widget.child)),
      );
}

/// Scroll only as far as it takes to show all of it.
void _reveal(State s) => WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!s.mounted) return;
      Scrollable.ensureVisible(s.context, alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd);
      Scrollable.ensureVisible(s.context, alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtStart);
    });
