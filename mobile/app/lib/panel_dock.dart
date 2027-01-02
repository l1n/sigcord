// Where the expression panel sits in a chat: in the keyboard's place under
// the message box, so the chat and the draft stay where they are (see
// DESIGN.md, The expression panel).
//
// Going between the two, the space under the box is always the panel's
// height less what the keyboard covers of it, so as one leaves the other
// fills in and the box doesn't move. The keyboard's height is remembered
// (guild_core::picker's prefs) for the first open before it's been seen.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'expressions.dart' show Expression;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

class PanelDock extends StatefulWidget {
  const PanelDock({super.key, required this.store, required this.focus, required this.enabled, required this.messages, required this.composer, required this.panel, required this.onChanged});
  final GuildStore store;

  /// The message box's: taking it brings the keyboard back.
  final FocusNode focus;

  /// There's a message box to open under. Without one (blocked, a request
  /// to answer) the panel closes.
  final bool enabled;
  final Widget messages, composer;
  final Widget Function(BuildContext) panel;

  /// It opened, closed or changed choice.
  final VoidCallback onChanged;

  static final _open = <PanelDockState>{};
  static final _all = <PanelDockState>{};

  /// Open it on [choice], for the demo's pictures (`sg_open`).
  static void showOn(Expression choice) => _all.lastOrNull?.showOn(choice);

  /// Android's back closes the panel, its search too (the keyboard has
  /// gone by itself before that).
  /// Whether there was one.
  static bool back() {
    final d = _open.lastOrNull;
    if (d == null) return false;
    d.close();
    return true;
  }

  @override
  State<PanelDock> createState() => PanelDockState();
}

/// Round the chat's messages: whether the panel under them is at the
/// stickers.
class StickersOpen extends InheritedWidget {
  const StickersOpen({super.key, required this.open, required super.child});
  final bool open;

  static bool of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<StickersOpen>()?.open ?? false;

  @override
  bool updateShouldNotify(StickersOpen old) => old.open != open;
}

class PanelDockState extends State<PanelDock> with WidgetsBindingObserver, SingleTickerProviderStateMixin {
  /// The panel's height from the bottom of the screen, whatever the
  /// keyboard covers of it.
  late final _height = AnimationController.unbounded(vsync: this)..addListener(() => setState(() {}));
  final _slot = GlobalKey();

  bool open = false;
  bool _tall = false, _searching = false;

  /// Handing over to the keyboard, which is on its way up.
  bool _leaving = false;
  Timer? _handover, _settled;

  Json _prefs = {'choice': 'emoji', 'keyboard': 0.0, 'keyboard_wide': 0.0};
  Expression get choice => Expression.named(_prefs['choice']);

  /// The room for the whole chat, and what it keeps of its messages.
  double _room = 0;

  @override
  void initState() {
    super.initState();
    PanelDock._all.add(this);
    WidgetsBinding.instance.addObserver(this);
    widget.focus.addListener(_focused);
    _readPrefs();
  }

  @override
  void didUpdateWidget(PanelDock oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.focus != widget.focus) {
      oldWidget.focus.removeListener(_focused);
      widget.focus.addListener(_focused);
    }
    if (!widget.enabled && open) WidgetsBinding.instance.addPostFrameCallback((_) => mounted ? close(now: true) : null);
  }

  @override
  void dispose() {
    PanelDock._open.remove(this);
    PanelDock._all.remove(this);
    WidgetsBinding.instance.removeObserver(this);
    widget.focus.removeListener(_focused);
    _handover?.cancel();
    _settled?.cancel();
    _height.dispose();
    super.dispose();
  }

  Future<void> _readPrefs() async {
    try {
      final p = await widget.store.guild.call('panel_prefs');
      if (mounted && p is Map) {
        setState(() => _prefs = {..._prefs, ...p.cast<String, dynamic>()});
        widget.onChanged();
      }
    } catch (_) {}
  }

  void _save(Json change) {
    _prefs = {..._prefs, ...change};
    widget.store.guild.call('set_panel_prefs', {'prefs': _prefs}).catchError((_) => null);
  }

  // ------------------------------------------------------------- keyboard

  double get _keyboard {
    final v = View.of(context);
    return v.viewInsets.bottom / v.devicePixelRatio;
  }

  /// What's under the chat already: the keyboard, or the system's bar where
  /// something around the chat keeps clear of it (a bar the chat keeps
  /// clear of itself is still in its padding).
  double get _under {
    final v = View.of(context);
    return math.max(_keyboard, v.viewPadding.bottom / v.devicePixelRatio - MediaQuery.paddingOf(context).bottom);
  }

  Size get _screen => MediaQuery.sizeOf(context);
  String get _way => _screen.width > _screen.height ? 'keyboard_wide' : 'keyboard';

  @override
  void didChangeMetrics() {
    if (!mounted) return;
    setState(() {});
    if (_leaving && _keyboard >= _height.value - 1) _gone();
    // A height it has come to rest at is the one to remember; the frames
    // on the way there aren't, nor a bar with no keys.
    _settled?.cancel();
    _settled = Timer(const Duration(milliseconds: 250), () {
      if (!mounted) return;
      final k = _keyboard;
      if (k > 120 && (k - ((_prefs[_way] as num?) ?? 0)).abs() > 1) _save({_way: k});
    });
  }

  /// The keyboard's height, or about one until it's been seen.
  double get _base {
    final known = ((_prefs[_way] as num?) ?? 0).toDouble();
    final h = known > 120 ? known : (_screen.height * 0.4).clamp(220.0, 360.0);
    return math.min(h, _screen.height * 0.6);
  }

  // ----------------------------------------------------- opening, closing

  void _go(double to, {VoidCallback? then}) {
    if (MediaQuery.disableAnimationsOf(context)) {
      _height.value = to;
      then?.call();
      return;
    }
    _height.animateTo(to, duration: const Duration(milliseconds: 200), curve: Curves.easeOutCubic).then((_) {
      if (mounted) then?.call();
    });
  }

  void showOn(Expression e) {
    _save({'choice': e.name});
    show();
  }

  void toggle() => open && !_leaving ? toKeyboard() : show();

  void show() {
    _handover?.cancel();
    final k = _keyboard;
    setState(() {
      open = true;
      _leaving = _tall = _searching = false;
    });
    PanelDock._open.add(this);
    widget.focus.unfocus();
    // Behind the keyboard it's there already: the keyboard leaving shows
    // it.
    if (k > 120) {
      _height.value = math.max(_base, k);
    } else {
      _go(_base);
    }
    widget.onChanged();
  }

  /// Back to typing: the keyboard comes up over the panel.
  void toKeyboard() => widget.focus.requestFocus();

  void _focused() {
    if (!widget.focus.hasFocus || !open || _leaving) return;
    _leaving = true;
    // If no keyboard comes (a hardware one), or a lower one, it goes by
    // itself.
    _handover = Timer(const Duration(milliseconds: 600), () => mounted ? _go(_keyboard, then: _gone) : null);
    // Up already, for the panel's search: nothing to wait for.
    if (_keyboard > 120) _go(_keyboard, then: _gone);
    widget.onChanged();
  }

  void close({bool now = false}) {
    if (!open) return;
    FocusManager.instance.primaryFocus?.unfocus();
    now ? _gone() : _go(0, then: _gone);
  }

  void _gone() {
    _handover?.cancel();
    PanelDock._open.remove(this);
    if (!open) return;
    setState(() => open = _leaving = _tall = _searching = false);
    _height.value = 0;
    widget.onChanged();
  }

  // ------------------------------------------------- what the panel tells

  void chose(Expression e) {
    _save({'choice': e.name});
    widget.onChanged();
  }

  /// Its search box has the keyboard, or gave it back.
  void searching(bool on) {
    if (!open || _leaving || on == _searching) return;
    _searching = on;
    _go(on || _tall ? _full : _base);
  }

  /// As tall as it goes.
  double get _full => _room + _under;

  void _setTall(bool tall) {
    setState(() => _tall = tall);
    _go(tall ? _full : _base);
  }

  void _drag(DragUpdateDetails d) {
    _height.value = (_height.value - d.delta.dy).clamp(0.0, _full);
  }

  void _dragStart(DragStartDetails _) {
    // From where it shows, if it asked for more than there was room for.
    final box = _slot.currentContext?.findRenderObject() as RenderBox?;
    if (box != null) _height.value = box.size.height + _under;
  }

  void _dragEnd(DragEndDetails d) {
    final v = d.primaryVelocity ?? 0;
    final h = _height.value;
    if (v > 700 ? h <= _base : h < _base * 0.65) return close();
    _setTall(v < -500 || (v <= 500 && h > (_base + _full) / 2));
  }

  @override
  Widget build(BuildContext context) {
    final rest = widget.enabled ? MediaQuery.paddingOf(context).bottom : 0.0;
    final w = Pure.pickerWords;
    return LayoutBuilder(builder: (context, c) {
      _room = c.maxHeight;
      final bar = Palette.on(context).bar;
      return CustomMultiChildLayout(
        delegate: _DockLayout(open ? math.max(rest, _height.value - _under) : rest),
        children: [
          // Over the chat's wallpaper, down to the bottom of the screen.
          if (bar != null) LayoutId(id: _Part.bar, child: ColoredBox(color: bar)),
          LayoutId(id: _Part.messages, child: StickersOpen(open: open && !_leaving && choice == Expression.stickers, child: widget.messages)),
          LayoutId(
            id: _Part.composer,
            // The strip under the box keeps clear of the system's bar, or
            // the panel does.
            child: MediaQuery.removePadding(context: context, removeBottom: widget.enabled, child: widget.composer),
          ),
          LayoutId(
            id: _Part.panel,
            child: SizedBox.expand(
              key: _slot,
              child: !open
                  ? null
                  : ClipRect(
                      child: ColoredBox(
                        color: Palette.sidebar,
                        // Short of room on the way up, it's cut off, not
                        // squeezed.
                        child: LayoutBuilder(
                          builder: (context, slot) => OverflowBox(
                          alignment: Alignment.topCenter,
                          minHeight: math.max(180, slot.maxHeight),
                          maxHeight: math.max(180, slot.maxHeight),
                          child: Padding(
                            padding: EdgeInsets.only(bottom: rest),
                            child: GestureDetector(
                              // Spoken: the grip, inside.
                              onVerticalDragStart: _dragStart,
                              onVerticalDragUpdate: _drag,
                              onVerticalDragEnd: _dragEnd,
                              child: Column(children: [
                                Semantics(
                                  button: true,
                                  label: (_tall ? w['shorter'] : w['taller']) as String,
                                  child: InkWell(
                                    key: const ValueKey('panel-grip'),
                                    onTap: () => _setTall(!_tall),
                                    child: SizedBox(
                                      height: 18,
                                      width: double.infinity,
                                      child: Center(
                                        child: Container(
                                            width: 36, height: 4, decoration: BoxDecoration(color: Palette.faint, borderRadius: BorderRadius.circular(2))),
                                      ),
                                    ),
                                  ),
                                ),
                                Expanded(child: widget.panel(context)),
                              ]),
                            ),
                          ),
                        )),
                      ),
                    ),
            ),
          ),
        ],
      );
    });
  }
}

enum _Part { bar, messages, composer, panel }

/// The box takes what it needs, the panel what it asks for of the rest,
/// and the messages what's left: some of them always, where there's room.
class _DockLayout extends MultiChildLayoutDelegate {
  _DockLayout(this.asked);
  final double asked;

  @override
  void performLayout(Size size) {
    final wide = BoxConstraints.tightFor(width: size.width);
    final box = layoutChild(_Part.composer, wide.copyWith(minHeight: 0, maxHeight: size.height)).height;
    final keep = size.height > 420 ? 96.0 : 0.0;
    final panel = math.min(asked, math.max(0.0, size.height - box - keep));
    layoutChild(_Part.panel, BoxConstraints.tight(Size(size.width, panel)));
    final messages = math.max(0.0, size.height - box - panel);
    layoutChild(_Part.messages, BoxConstraints.tight(Size(size.width, messages)));
    if (hasChild(_Part.bar)) {
      layoutChild(_Part.bar, BoxConstraints.tight(Size(size.width, box + panel)));
      positionChild(_Part.bar, Offset(0, messages));
    }
    positionChild(_Part.messages, Offset.zero);
    positionChild(_Part.composer, Offset(0, messages));
    positionChild(_Part.panel, Offset(0, messages + box));
  }

  @override
  bool shouldRelayout(_DockLayout old) => old.asked != asked;
}
