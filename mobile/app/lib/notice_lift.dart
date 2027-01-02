// Notices (SnackBars) rest above the composer, and keep above Jump to
// present's bar while it shows, never over what we type or the bar's words
// and button: core's rule (guild_core::present::notice_bottom), the
// desktop's toasts' too. Flutter puts a SnackBar at the very bottom, over
// the composer; the desktop's toasts rest above it, and had covered "Jump
// To Present". Where neither shows (a forum's list of posts), a SnackBar
// sits at the bottom as Flutter puts it.
//
// [NoticeLift] goes around a Scaffold, whose SnackBars it places, and
// [NoticeClear] around what they keep clear of: the bar, and a line where
// the messages end and the composer begins. Each says after each frame
// where it reaches: the composer growing, the keyboard or a banner move
// them without building them again. [NoticeLift.over] is for a Scaffold
// that moves about (home's chat, which the trays push aside): notices lay
// in it, so with the channels out only an edge of one was on the screen.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';

/// What a notice keeps clear of, under it.
enum NoticeUnder {
  /// The composer and what sits over it (a reply's bar, waiting files,
  /// the typing line): where it rests.
  composer,

  /// Jump to present's bar, while it shows.
  bar,
}

/// Around a Scaffold: its SnackBars float above its composer, and above
/// Jump to present's bar while the bar shows ([NoticeClear]s in its body
/// say where).
class NoticeLift extends StatefulWidget {
  const NoticeLift({super.key, required this.child}) : over = false;

  /// Around all that a Scaffold moves about in, and as large as the screen:
  /// notices go over all of it and stay put, at the height they'd have in
  /// the Scaffold.
  const NoticeLift.over({super.key, required this.child}) : over = true;

  /// The Scaffold, or what it's in.
  final Widget child;
  final bool over;

  @override
  State<NoticeLift> createState() => _NoticeLiftState();
}

class _NoticeLiftState extends State<NoticeLift> {
  /// How far up from where the Scaffold puts a SnackBar each reaches,
  /// while it shows, by what it is; and which one said so.
  final _tops = ValueNotifier<Map<NoticeUnder, double>>(const {});
  final _by = <NoticeUnder, Object>{};

  /// The one of our own ([NoticeLift.over]): a ScaffoldMessenger shows its
  /// notices in the outermost.
  final _own = GlobalKey<ScaffoldState>();

  void _report(NoticeUnder under, Object by, double? top) {
    // One gone after another came: the new one's word stands.
    if (top == null && _by[under] != by) return;
    if (top == null) {
      _by.remove(under);
    } else {
      _by[under] = by;
    }
    if (_tops.value[under] == top) return;
    final tops = {..._tops.value}..remove(under);
    if (top != null) tops[under] = top;
    _tops.value = tops;
  }

  @override
  void dispose() {
    _tops.dispose();
    super.dispose();
  }

  /// [child] has the insets and the theme it would have without: room for
  /// the keyboard is the inner Scaffold's to make (one that makes none tells
  /// its body of another inset while it's up), and each step of the
  /// keyboard's moves the notices, not all that has a theme.
  Widget _over(BuildContext context, ThemeData theme) => Scaffold(
        key: _own,
        primary: false,
        backgroundColor: Colors.transparent,
        resizeToAvoidBottomInset: false,
        body: MediaQuery(data: MediaQuery.of(context), child: Theme(data: theme, child: widget.child)),
      );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    // Ours makes no room for the keyboard, and there may be no composer over it.
    final keys = widget.over ? MediaQuery.viewInsetsOf(context).bottom - MediaQuery.viewPaddingOf(context).bottom : 0.0;
    return _Scope(
      lift: this,
      child: ValueListenableBuilder<Map<NoticeUnder, double>>(
        valueListenable: _tops,
        child: widget.over ? _over(context, theme) : widget.child,
        builder: (context, tops, scaffold) {
          // The same Theme either way, so the Scaffold under it stays.
          if (tops.isEmpty && keys <= 0) return Theme(data: theme, child: scaffold!);
          // Floating: a fixed SnackBar can only sit at the very bottom.
          final up = tops.isEmpty ? 0.0 : Pure.noticeBottom(0, tops[NoticeUnder.composer], tops[NoticeUnder.bar]);
          final snackBars = theme.snackBarTheme.copyWith(
            behavior: SnackBarBehavior.floating,
            insetPadding: EdgeInsets.fromLTRB(12, 0, 12, math.max(up, keys)),
          );
          return Theme(data: theme.copyWith(snackBarTheme: snackBars), child: scaffold!);
        },
      ),
    );
  }
}

class _Scope extends InheritedWidget {
  const _Scope({required this.lift, required super.child});
  final _NoticeLiftState lift;

  @override
  bool updateShouldNotify(_Scope old) => lift != old.lift;
}

/// Around Jump to present's bar, or a line where the messages end and the
/// composer begins ([under]): after each frame, tells the [NoticeLift]
/// around its Scaffold how far up it reaches.
class NoticeClear extends StatefulWidget {
  const NoticeClear({super.key, this.under = NoticeUnder.bar, required this.child});

  /// Where the messages end, at the top of what's under them: a line
  /// across, of no height, so notices rest above the composer.
  const NoticeClear.composerTop({super.key})
      : under = NoticeUnder.composer,
        child = const SizedBox(width: double.infinity, height: 0);

  final NoticeUnder under;
  final Widget child;

  @override
  State<NoticeClear> createState() => _NoticeClearState();
}

class _NoticeClearState extends State<NoticeClear> {
  _NoticeLiftState? _lift;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback(_measure);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _lift = context.getInheritedWidgetOfExactType<_Scope>()?.lift;
  }

  /// How far its top is above where the Scaffold puts a floating
  /// SnackBar's bottom edge before its margin. Asked again after every
  /// frame while it shows; frames come for other reasons, never for this.
  void _measure(Duration _) {
    final lift = _lift;
    if (!mounted || lift == null || !lift.mounted) return;
    final scaffold = lift.widget.over ? lift._own.currentState : Scaffold.maybeOf(context);
    final bar = context.findRenderObject();
    final box = scaffold?.context.findRenderObject();
    if (bar is RenderBox && bar.attached && bar.hasSize && box is RenderBox && box.attached && box.hasSize) {
      // As the Scaffold's layout places it (snackBarYOffsetBase, with no
      // FAB or bottom bar): above the keyboard, and above the system's
      // bottom inset when the keyboard is down (the gesture bar on
      // Android, the home indicator on iOS).
      final media = scaffold!.context.getInheritedWidgetOfExactType<MediaQuery>()?.data ?? const MediaQueryData();
      final resize = scaffold.widget.resizeToAvoidBottomInset ?? true;
      final keyboard = resize ? media.viewInsets.bottom : 0.0;
      final system = resize && media.viewInsets.bottom != 0 ? 0.0 : media.viewPadding.bottom;
      final base = box.localToGlobal(Offset(0, box.size.height - math.max(keyboard, system))).dy;
      lift._report(widget.under, this, base - bar.localToGlobal(Offset.zero).dy);
    }
    WidgetsBinding.instance.addPostFrameCallback(_measure);
  }

  @override
  void dispose() {
    final (lift, under) = (_lift, widget.under);
    // After the frame: the tree is locked while it's taken down.
    if (lift != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (lift.mounted) lift._report(under, this, null);
      });
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
