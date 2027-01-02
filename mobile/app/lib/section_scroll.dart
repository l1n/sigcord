// One continuous scroll of titled sections of pictures, with a slim strip
// above that follows it and jumps (the expression panel's Emoji and
// Stickers: expressions.dart; DESIGN.md, The expression panel).
//
// Every row's height is known before anything loads (a title, or a row of
// square cells), so where each section starts is worked out, not measured:
// the strip follows exactly, a jump lands exactly, and a pack whose list
// arrives late above what's on screen moves nothing. Only the rows on
// screen are built.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'theme.dart';
import 'pure.dart';

class ScrollSection {
  const ScrollSection({required this.key, required this.title, this.icon, this.count = 0, this.cell, this.state = SectionState.ready, this.onRetry});

  /// What the strip and the scroll agree on.
  final String key;
  final String title;

  /// Its picture in the strip; without one it's not there.
  final Widget? icon;
  final int count;
  final Widget Function(BuildContext context, int i)? cell;

  /// Whether its cells are known yet.
  final SectionState state;
  final VoidCallback? onRetry;
}

enum SectionState { ready, loading, failed }

/// How many of [target] logical pixels fit across [width], at least [least].
int columnsFor(double width, double target, int least) => math.max(least, (width / target).floor());

/// A row of the scroll: a title, a row of cells, blanks, "try again", or
/// the footer.
class _Row {
  const _Row(this.section, this.first, this.extent);
  final int section;

  /// The row's first cell, or what else it is.
  final int first;
  final double extent;
  static const title = -1, blank = -2, failed = -3, footer = -4;
}

class _Layout {
  _Layout(List<ScrollSection> sections, this.width, this.columns, this.titleHeight, double footerHeight) : cell = width / columns {
    var at = 0.0;
    void add(_Row r) {
      rows.add(r);
      at += r.extent;
    }

    for (final (i, s) in sections.indexed) {
      starts.add(at);
      add(_Row(i, _Row.title, titleHeight));
      switch (s.state) {
        case SectionState.loading:
          add(_Row(i, _Row.blank, cell));
        case SectionState.failed:
          add(_Row(i, _Row.failed, 48));
        case SectionState.ready:
          for (var c = 0; c < s.count; c += columns) {
            add(_Row(i, c, cell));
          }
      }
    }
    if (footerHeight > 0) add(_Row(-1, _Row.footer, footerHeight));
    height = at;
  }
  final double width, titleHeight, cell;
  final int columns;
  final rows = <_Row>[];

  /// Where each section's title is.
  final starts = <double>[];
  late final double height;

  /// The section at [offset] from the top.
  int at(double offset) {
    var i = 0;
    while (i + 1 < starts.length && starts[i + 1] <= offset + 1) {
      i++;
    }
    return i;
  }
}

class SectionScroll extends StatefulWidget {
  const SectionScroll(
      {super.key, required this.sections, required this.target, required this.least, this.footer, this.footerHeight = 0, this.place, this.stripEnd, this.wrap, this.retryLabel});
  final List<ScrollSection> sections;

  /// About how wide a cell is, and the fewest across.
  final double target;
  final int least;

  /// After the last section.
  final Widget? footer;
  final double footerHeight;

  /// Under which name the place it was left at is kept, this run; null:
  /// it opens at the top.
  final String? place;

  /// The end of the strip (Manage).
  final Widget? stripEnd;

  /// On a section that couldn't be loaded.
  final String? retryLabel;

  /// Around the scroll, not the strip (a hold's preview).
  final Widget Function(Widget scroll)? wrap;

  static const stripHeight = 42.0;
  /// The section at the top, and how far into it: sections come and go
  /// above it (Recent, after a first sticker).
  static final _places = <String, (String, double)>{};

  /// Forget where things were left (tests).
  @visibleForTesting
  static void forgetPlaces() => _places.clear();

  @override
  State<SectionScroll> createState() => SectionScrollState();
}

class SectionScrollState extends State<SectionScroll> {
  /// Made at the first layout, which says where the place it opens at is.
  ScrollController? _scroll;
  ScrollController get scroll => _scroll!;
  final strip = ScrollController();
  static const _chip = 44.0;

  /// The section shown in the strip as the current one.
  final current = ValueNotifier<String?>(null);

  /// Jumped to by the strip: it stays the current one, even where the
  /// scroll ends before it reaches the top, until the next drag.
  String? _jumped;
  _Layout? _layout;

  /// The sections [_layout] is of, for what's on screen when they change.
  List<ScrollSection> _laid = const [];

  @override
  void dispose() {
    _scroll?.dispose();
    strip.dispose();
    current.dispose();
    super.dispose();
  }

  void _scrolled() {
    final l = _layout;
    if (widget.place case final p? when l != null && _laid.isNotEmpty) {
      // At the very top is the top, whatever comes there next.
      if (scroll.offset <= 0) {
        SectionScroll._places.remove(p);
      } else {
        final i = l.at(scroll.offset);
        SectionScroll._places[p] = (_laid[i].key, scroll.offset - l.starts[i]);
      }
    }
    _follow();
  }

  void _follow() {
    final l = _layout;
    if (l == null || _laid.isEmpty || _scroll == null) return;
    final key = _jumped ?? _laid[l.at(scroll.hasClients ? scroll.offset : 0)].key;
    if (current.value == key) return;
    current.value = key;
    _show(key);
  }

  /// Bring the strip's chip for [key] into view.
  void _show(String key) {
    if (!strip.hasClients) return;
    final chips = [for (final s in widget.sections) if (s.icon != null) s.key];
    final i = chips.indexOf(key);
    if (i < 0) return;
    final p = strip.position;
    final to = (i * _chip - (p.viewportDimension - _chip) / 2).clamp(0.0, p.maxScrollExtent);
    if (MediaQuery.disableAnimationsOf(context)) {
      strip.jumpTo(to);
    } else {
      strip.animateTo(to, duration: const Duration(milliseconds: 160), curve: Curves.easeOut);
    }
  }

  void jumpTo(String key) {
    final l = _layout;
    final i = _laid.indexWhere((s) => s.key == key);
    if (l == null || i < 0 || !scroll.hasClients) return;
    _jumped = key;
    // Not maxScrollExtent: until the end's been built that's a guess from
    // the rows on screen, and a jump could stop short.
    scroll.jumpTo(math.min(l.starts[i], math.max(0.0, l.height - scroll.position.viewportDimension)));
    _follow();
  }

  /// Lay out [widget.sections] at [width]; if they changed above what's
  /// shown, what's shown stays where it is.
  _Layout _lay(double width, double titleHeight) {
    final old = _layout;
    final next = _Layout(widget.sections, width, columnsFor(width, widget.target, widget.least), titleHeight, widget.footer == null ? 0 : widget.footerHeight);
    if (_scroll == null) {
      var from = 0.0;
      if (SectionScroll._places[widget.place] case (final key, final by)) {
        final i = widget.sections.indexWhere((s) => s.key == key);
        if (i >= 0) from = next.starts[i] + by;
      }
      _scroll = ScrollController(initialScrollOffset: from)..addListener(_scrolled);
    }
    if (old != null && scroll.hasClients && _laid.isNotEmpty && (!identical(_laid, widget.sections) || old.width != width)) {
      final was = old.at(scroll.offset);
      final now = widget.sections.indexWhere((s) => s.key == _laid[was].key);
      if (now >= 0) {
        final by = next.starts[now] - old.starts[was];
        if (by != 0 && scroll.offset > 0) scroll.position.correctBy(by);
      }
    }
    _layout = next;
    _laid = widget.sections;
    return next;
  }

  @override
  Widget build(BuildContext context) {
    final icons = [for (final s in widget.sections) if (s.icon != null) s];
    final titleHeight = MediaQuery.textScalerOf(context).scale(12) * 1.4 + 12;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (icons.length > 1 || widget.stripEnd != null)
        SizedBox(
          height: SectionScroll.stripHeight,
          child: Row(children: [
            Expanded(
              child: ValueListenableBuilder<String?>(
                valueListenable: current,
                builder: (context, on, _) => ListView.builder(
                  key: const ValueKey('section-strip'),
                  controller: strip,
                  scrollDirection: Axis.horizontal,
                  padding: const EdgeInsets.symmetric(horizontal: 4),
                  itemExtent: _chip,
                  itemCount: icons.length,
                  itemBuilder: (context, i) => _stripChip(icons[i], icons[i].key == (on ?? icons.first.key)),
                ),
              ),
            ),
            if (widget.stripEnd != null) widget.stripEnd!,
          ]),
        ),
      Expanded(child: widget.wrap?.call(_list(titleHeight)) ?? _list(titleHeight)),
    ]);
  }

  Widget _stripChip(ScrollSection s, bool on) => Tooltip(
        message: s.title,
        excludeFromSemantics: true,
        child: Semantics(
          button: true,
          selected: on,
          label: s.title,
          excludeSemantics: true,
          onTap: () => jumpTo(s.key),
          child: InkWell(
            key: ValueKey('strip ${s.key}'),
            borderRadius: BorderRadius.circular(8),
            onTap: () => jumpTo(s.key),
            child: Center(
              child: Container(
                width: 38,
                height: 36,
                alignment: Alignment.center,
                decoration: BoxDecoration(color: on ? Palette.hoverStrong : null, borderRadius: BorderRadius.circular(8)),
                child: s.icon,
              ),
            ),
          ),
        ),
      );

  Widget _list(double titleHeight) => LayoutBuilder(builder: (context, c) {
        final l = _lay(math.max(1, c.maxWidth - 12), titleHeight);
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) _follow();
        });
        return NotificationListener<ScrollStartNotification>(
          onNotification: (n) {
            if (n.dragDetails != null && _jumped != null) {
              _jumped = null;
              _follow();
            }
            return false;
          },
          child: ListView.builder(
            key: const ValueKey('section-scroll'),
            controller: scroll,
            // One row ahead, not the usual three: they load, and play, too.
            scrollCacheExtent: ScrollCacheExtent.pixels(l.cell),
            padding: const EdgeInsets.symmetric(horizontal: 6),
            itemCount: l.rows.length,
            itemExtentBuilder: (i, _) => i < l.rows.length ? l.rows[i].extent : null,
            itemBuilder: (context, i) => _row(context, l, l.rows[i]),
          ),
        );
      });

  Widget _row(BuildContext context, _Layout l, _Row r) {
    if (r.first == _Row.footer) return widget.footer!;
    final s = widget.sections[r.section];
    switch (r.first) {
      case _Row.title:
        return Padding(
          padding: const EdgeInsets.fromLTRB(8, 8, 8, 0),
          child: Semantics(
            header: true,
            child: Text(s.title, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
          ),
        );
      case _Row.blank:
        return Row(children: [
          for (var i = 0; i < l.columns; i++)
            SizedBox(
              width: l.cell,
              child: Padding(
                padding: const EdgeInsets.all(8),
                child: DecoratedBox(decoration: BoxDecoration(color: Palette.hoverStrong, borderRadius: BorderRadius.circular(10)), child: const SizedBox.expand()),
              ),
            ),
        ]);
      case _Row.failed:
        return Align(
          alignment: Alignment.centerLeft,
          child: TextButton.icon(onPressed: s.onRetry, icon: const Icon(Icons.refresh_rounded, size: 18), label: Text(widget.retryLabel ?? Pure.chat('gifs', 'try_again'), maxLines: 1, overflow: TextOverflow.ellipsis)),
        );
    }
    return Row(children: [
      for (var i = r.first; i < math.min(r.first + l.columns, s.count); i++) SizedBox(width: l.cell, height: l.cell, child: s.cell!(context, i)),
    ]);
  }
}
