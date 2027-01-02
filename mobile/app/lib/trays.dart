// Discord's phone layout: the chat lies over two panels, the server and
// channel list on the left and the member list on the right. Swipe right
// anywhere in the chat and it slides aside to show the channels; swipe left
// for the members. It follows the finger and settles by how far and how
// fast it was thrown. Back, a tap on the chat's edge, or a new channel
// slides it home.
//
// Sideways drags share the screen with vertical scrolling, horizontal
// scrollers, text fields and swipe-to-reply, so they go through the gesture
// arena: [SideDragRecognizer] only claims a drag once it's clearly sideways
// (direction locking), and whatever is deeper in the tree (a scroller, a
// text field, a message's swipe) sees each move first and wins.

import 'dart:math' as math;

import 'package:flutter/gestures.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'skin.dart';
import 'theme.dart';

/// Pointers that drag panels: fingers and pens, not a mouse or trackpad
/// (those select text and scroll).
const _touchLike = {PointerDeviceKind.touch, PointerDeviceKind.stylus, PointerDeviceKind.invertedStylus, PointerDeviceKind.unknown};

/// A one-finger sideways drag that wins only once the finger has gone past
/// the touch slop and is clearly moving sideways: more than [lock] times as
/// far across as up or down. A drag that's mostly vertical is given up as
/// soon as it passes the slop, so the scroll view takes it.
class SideDragRecognizer extends OneSequenceGestureRecognizer {
  SideDragRecognizer({super.debugOwner}) : super(supportedDevices: _touchLike);

  /// Asked once, when the drag is clearly sideways: `dx` < 0 is leftward.
  /// False lets the drag go to whatever else wants it.
  bool Function(double dx)? canStart;

  /// A drag starting here isn't ours (Android's back gesture's edges).
  bool Function(Offset global)? ignoreAt;

  /// Where the drag's finger went down (global), once it has.
  Offset? get downAt => _downAt;
  Offset? _downAt;

  VoidCallback? onStart;

  /// How far it moved across since the last update.
  ValueChanged<double>? onUpdate;

  /// The finger left, with its sideways speed in pixels a second (+ is
  /// rightward; 0 when it was cancelled).
  ValueChanged<double>? onEnd;

  /// How many times more across than up or down a drag must be (1.2 is
  /// about 40° from flat).
  double lock = 1.2;

  int? _pointer;
  Offset _moved = Offset.zero;
  bool _wanted = false;

  /// The arena gave us the pointer, perhaps before we knew we wanted it
  /// (when nothing else was competing for it).
  bool _won = false;
  bool _active = false;
  double _velocity = 0;
  VelocityTracker? _tracker;

  @override
  bool isPointerAllowed(PointerDownEvent event) => _pointer == null && super.isPointerAllowed(event) && !(ignoreAt?.call(event.position) ?? false);

  // Another finger landing doesn't end the drag.
  @override
  void handleNonAllowedPointer(PointerDownEvent event) {}

  @override
  void addAllowedPointer(PointerDownEvent event) {
    super.addAllowedPointer(event);
    _pointer = event.pointer;
    _downAt = event.position;
    _moved = Offset.zero;
    _wanted = false;
    _won = false;
    _active = false;
    _velocity = 0;
    _tracker = VelocityTracker.withKind(event.kind)..addPosition(event.timeStamp, event.position);
  }

  @override
  void handleEvent(PointerEvent event) {
    if (event.pointer != _pointer) return;
    if (event is PointerMoveEvent) {
      _tracker?.addPosition(event.timeStamp, event.position);
      if (_active) {
        onUpdate?.call(event.delta.dx);
        return;
      }
      _moved += event.delta;
      if (_wanted) return;
      final slop = computeHitSlop(event.kind, gestureSettings);
      final across = _moved.dx.abs(), down = _moved.dy.abs();
      final sideways = across > slop && across >= down * lock;
      if (sideways && (canStart?.call(_moved.dx) ?? true)) {
        _wanted = true;
        _won ? _activate() : resolve(GestureDisposition.accepted);
      } else if (sideways || (down > slop && down * lock >= across)) {
        resolve(GestureDisposition.rejected);
        stopTrackingPointer(event.pointer);
      }
    } else if (event is PointerUpEvent || event is PointerCancelEvent) {
      if (_active && event is PointerUpEvent) {
        _velocity = _tracker?.getVelocity().pixelsPerSecond.dx ?? 0;
      }
      if (!_active) resolve(GestureDisposition.rejected);
      stopTrackingPointer(event.pointer);
    }
  }

  @override
  void acceptGesture(int pointer) {
    _won = true;
    // Won only because nothing else wanted the pointer: not a drag yet.
    if (_wanted) _activate();
  }

  void _activate() {
    if (_active) return;
    _active = true;
    onStart?.call();
    // Follow the finger from where it is, slop included.
    onUpdate?.call(_moved.dx);
  }

  @override
  void rejectGesture(int pointer) => stopTrackingPointer(pointer);

  @override
  void didStopTrackingLastPointer(int pointer) {
    final ended = _active;
    _pointer = null;
    _wanted = false;
    _won = false;
    _active = false;
    _tracker = null;
    if (ended) onEnd?.call(_velocity);
  }

  @override
  // Not translated: for us.
  String get debugDescription => 'side drag';
}

/// Runs [change] in the trays around [context] without their sliding back
/// for it ([TraysState.keepOpen]); just runs it outside any.
Future<void> keepTrayOpen(BuildContext context, Future<void> Function() change) =>
    context.findAncestorStateOfType<TraysState>()?.keepOpen(change) ?? change();

/// Android's back in the chat: a tray that's out closes; else, in a chat
/// reached by a jump (the inbox, the quick switcher, a notification),
/// [previous] goes back to the chat we came from (true if it did); else
/// the channel list opens instead of leaving the app, as in Discord.
/// iOS has no back of its own here: its swipe from the left edge does the
/// same through [Trays.canEdgeBack] and [Trays.onEdgeBack].
Future<void> chatBack(TraysState? trays, Future<bool> Function() previous) async {
  if (trays == null) return;
  if (trays.isDrawerOpen) {
    trays.closeDrawer();
  } else if (trays.isEndDrawerOpen) {
    trays.closeEndDrawer();
  } else if (!await previous()) {
    trays.openDrawer();
  }
}

/// The chat over its two panels. Its state has [ScaffoldState]'s drawer
/// calls (open, close, is open), so callers written for drawers still work.
class Trays extends StatefulWidget {
  const Trays({super.key, required this.left, this.leftFoot, this.right, required this.child, this.resetKey, this.canEdgeBack, this.onEdgeBack});

  /// The server rail and channel list.
  final Widget left;

  /// What goes on under [left] to the screen's edge, behind the phone's own
  /// bar: the colours at its foot. The panels' own without.
  final Widget? leftFoot;

  /// The member list; none outside servers.
  final Widget? right;

  /// The chat, its header and composer included.
  final Widget child;

  /// The open chat: when it changes, the chat slides back (but see
  /// [TraysState.keepOpen]).
  final Object? resetKey;

  /// iOS's back, a swipe from the screen's left edge, in a chat a jump came
  /// to: while this says there's a chat to go back to, such a swipe slides
  /// the chat aside without the channel list under it and, once let go far
  /// enough, calls [onEdgeBack] (as Android's back does, see [chatBack]).
  /// Otherwise the swipe opens the channel list, as one anywhere else does.
  /// iOS only: Android's own back has those edges.
  final bool Function()? canEdgeBack;
  final VoidCallback? onEdgeBack;

  /// How far in from the left edge iOS's back swipe starts (as
  /// CupertinoPageRoute's).
  static const backEdge = 20.0;

  /// The server rail's width.
  static const rail = 72.0;

  /// How much of the chat stays in view at the side, as in Discord.
  static const peek = 56.0;

  static double leftWidth(double screen) => math.max(0, math.min(screen - peek, 420));
  static double rightWidth(double screen) => math.max(0, math.min(screen - peek, 360));

  @override
  State<Trays> createState() => TraysState();
}

class TraysState extends State<Trays> with SingleTickerProviderStateMixin {
  /// -1: the member list is uncovered; 0: the chat is home; 1: the channels.
  late final AnimationController _at = AnimationController(vsync: this, lowerBound: -1, upperBound: 1, value: 0)..addListener(_moved);

  /// Which tray this drag is uncovering (0: not decided yet).
  int _side = 0;
  bool _dragging = false;
  LocalHistoryEntry? _history;

  /// Below this speed a drag settles by how far it got.
  static const _fling = 365.0;

  double get value => _at.value;
  bool get isDrawerOpen => _at.value > 0;
  bool get isEndDrawerOpen => _at.value < 0;
  void openDrawer() => _settle(1);
  void openEndDrawer() {
    if (widget.right != null) _settle(-1);
  }

  void closeDrawer() => _settle(0);
  void closeEndDrawer() => _settle(0);

  int _holding = 0;

  /// Runs [change] without sliding back for the chat it opens: a server
  /// picked on the rail opens its first channel, and in Discord the
  /// channel list stays out to pick from.
  Future<void> keepOpen(Future<void> Function() change) async {
    _holding++;
    try {
      await change();
    } finally {
      // The new chat reaches didUpdateWidget on the next frame.
      WidgetsBinding.instance.addPostFrameCallback((_) => _holding--);
      WidgetsBinding.instance.scheduleFrame();
    }
  }

  ModalRoute<Object?>? _route;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
  }

  @override
  void didUpdateWidget(Trays oldWidget) {
    super.didUpdateWidget(oldWidget);
    // A new chat, or no member list any more (Home): slide back.
    final gone = widget.right == null && _at.value < 0;
    final moved = widget.resetKey != oldWidget.resetKey && _at.value != 0 && !_dragging && _holding == 0;
    if (gone || moved) _settle(0);
  }

  @override
  void dispose() {
    _dropHistory();
    _at.dispose();
    super.dispose();
  }

  void _moved() {
    if (_at.value != 0) {
      _keepHistory();
    } else if (!_dragging) {
      _dropHistory();
      _edgeBack = false;
    }
    setState(() {});
  }

  /// While a tray is out, Navigator.pop closes it (as with a drawer).
  void _keepHistory() {
    final route = _route;
    if (_history != null || route == null || !mounted) return;
    _history = LocalHistoryEntry(onRemove: _historyRemoved, impliesAppBarDismissal: false);
    route.addLocalHistoryEntry(_history!);
  }

  void _dropHistory() {
    final h = _history;
    _history = null;
    h?.remove();
  }

  void _historyRemoved() {
    // Null: we removed it ourselves.
    if (_history == null) return;
    _history = null;
    _settle(0);
  }

  void _settle(double to) {
    if (!mounted) return;
    final far = (to - _at.value).abs();
    if (far == 0) return;
    _at.animateTo(to, duration: Duration(milliseconds: (240 * far).round().clamp(90, 240)), curve: Curves.easeOutCubic);
  }

  /// This drag (or the slide home after it) is iOS's back from the left
  /// edge ([Trays.canEdgeBack]): the channel list isn't shown under it.
  bool _edgeBack = false;

  /// Whether the drag being decided on started as one.
  bool _edgeBackNext = false;

  bool _canStart(double dx, Offset? from) {
    final v = _at.value;
    _edgeBackNext = false;
    if (v > 0) return dx < 0;
    if (v < 0) return dx > 0;
    _edgeBackNext = dx > 0 && from != null && _atBackEdge(from) && (widget.canEdgeBack?.call() ?? false);
    return dx > 0 || widget.right != null;
  }

  /// In iOS's back swipe's edge (iOS has no system back gesture there).
  bool _atBackEdge(Offset global) {
    if (Theme.of(context).platform != TargetPlatform.iOS) return false;
    final box = context.findRenderObject() as RenderBox?;
    if (box == null) return false;
    return box.globalToLocal(global).dx < math.max(Trays.backEdge, MediaQuery.paddingOf(context).left);
  }

  /// In Android's back gesture's edges a drag is the system's, not ours.
  bool _atEdge(Offset global) {
    final box = context.findRenderObject() as RenderBox?;
    if (box == null) return false;
    final edges = MediaQuery.maybeSystemGestureInsetsOf(context) ?? EdgeInsets.zero;
    final x = box.globalToLocal(global).dx;
    return x < edges.left || x > box.size.width - edges.right;
  }

  void _start() {
    _at.stop();
    _dragging = true;
    _side = _at.value > 0 ? 1 : (_at.value < 0 ? -1 : 0);
    _edgeBack = _edgeBackNext && _at.value == 0;
    _edgeBackNext = false;
  }

  void _update(double dx) {
    if (dx == 0) return;
    if (_side == 0) _side = dx > 0 ? 1 : -1;
    final width = context.size?.width ?? 0;
    final extent = _side > 0 ? Trays.leftWidth(width) : Trays.rightWidth(width);
    if (extent <= 0) return;
    final v = _at.value + dx / extent;
    _at.value = _side > 0 ? v.clamp(0.0, 1.0) : v.clamp(-1.0, 0.0);
  }

  void _end(double velocity) {
    _dragging = false;
    if (_edgeBack) {
      // Back, if let go a third of the way across or thrown that way; the
      // chat slides home either way (the one we go back to, if we do).
      final back = velocity > _fling || (velocity >= -_fling && _at.value > 1 / 3);
      _side = 0;
      if (back) widget.onEdgeBack?.call();
      if (_at.value == 0) {
        _edgeBack = false;
      } else {
        _settle(0);
      }
      return;
    }
    if (_side == 0) {
      _settle(0);
      return;
    }
    final double open = _side.toDouble();
    final double to;
    if (velocity.abs() > _fling) {
      // Thrown: towards the tray opens it, away closes it.
      to = (velocity > 0) == (_side > 0) ? open : 0;
    } else {
      to = _at.value.abs() > 0.5 ? open : 0;
    }
    _side = 0;
    if (to == _at.value) {
      _moved();
    } else {
      _settle(to);
    }
  }

  Color _panel(BuildContext context) => Theme.of(context).drawerTheme.backgroundColor ?? Palette.sidebar;

  static BoxDecoration _chatOver(double v, [Color? color]) =>
      BoxDecoration(color: color, boxShadow: v == 0 ? null : [BoxShadow(color: Palette.rail, blurRadius: 16)]);

  /// The same as below, behind Android's bar, where the app doesn't reach
  /// (system_bars.dart): what's uncovered goes on to the edge there, and the
  /// chat slides over it.
  late final Widget _foot = AnimatedBuilder(
    animation: _at,
    builder: (context, _) => LayoutBuilder(builder: (context, box) {
      final v = _at.value, width = box.maxWidth;
      if (v == 0 || !mounted) return const SizedBox.shrink();
      final out = v > 0 ? Trays.leftWidth(width) : Trays.rightWidth(width);
      final under = ColoredBox(color: _panel(context), child: v > 0 ? widget.leftFoot : null);
      return Stack(clipBehavior: Clip.hardEdge, children: [
        Positioned(left: v > 0 ? 0 : null, right: v > 0 ? null : 0, top: 0, bottom: 0, width: out, child: under),
        Positioned(left: v * out, top: 0, bottom: 0, width: width, child: DecoratedBox(decoration: _chatOver(v, Theme.of(context).scaffoldBackgroundColor))),
      ]);
    }),
  );

  /// Clipped while the chat is aside: its shadow would fall on its own strip
  /// behind the bar.
  @override
  Widget build(BuildContext context) => ChatBars(
        foot: _foot,
        child: ClipRect(clipBehavior: _at.value == 0 ? Clip.none : Clip.hardEdge, child: _trays(context)),
      );

  Widget _trays(BuildContext context) {
    final panel = _panel(context);
    // The lists go with the open chat's wallpaper, under the system's bars
    // too; the server rail and Nested's window behind it all don't.
    final lists = Palette.onPaper && !Palette.nested ? Palette.surfaces(Ground.beside).sidebar : null;
    // Each is a window of its own to a screen reader, as a drawer is: named
    // as it opens, and what's under it not read.
    Widget tray(String name, Widget child) =>
        Semantics(scopesRoute: true, namesRoute: true, explicitChildNodes: true, label: Pure.spoken(name), child: OnPaper(Ground.beside, child: child));
    return LayoutBuilder(builder: (context, box) {
      final width = box.maxWidth;
      final v = _at.value;
      final dx = v >= 0 ? v * Trays.leftWidth(width) : v * Trays.rightWidth(width);
      final right = widget.right;
      return RawGestureDetector(
        gestures: {
          SideDragRecognizer: GestureRecognizerFactoryWithHandlers<SideDragRecognizer>(
            () => SideDragRecognizer(debugOwner: this),
            (r) => r
              ..canStart = ((dx) => _canStart(dx, r.downAt))
              ..ignoreAt = _atEdge
              // The same slop as the scroll views it shares the screen with.
              ..gestureSettings = MediaQuery.maybeGestureSettingsOf(context)
              ..onStart = _start
              ..onUpdate = _update
              ..onEnd = _end,
          ),
        },
        child: ColoredBox(
          color: Palette.rail,
          child: Stack(children: [
            // Only the panel being uncovered is built, as a drawer's was.
            // Keyed: the chat's place in the stack moves as these come and go.
            if (v > 0 && !_edgeBack)
              Positioned(
                key: const ValueKey('tray-left-slot'),
                left: 0,
                top: 0,
                bottom: 0,
                width: Trays.leftWidth(width),
                child: tray(
                  'channels',
                  Material(
                    key: const ValueKey('tray-left'),
                    color: panel,
                    child: Stack(fit: StackFit.expand, children: [
                      if (lists != null) Positioned.fill(left: Trays.rail, child: ColoredBox(color: lists)),
                      // Under an iPhone's bar.
                      Positioned(left: MediaQuery.paddingOf(context).left, right: 0, bottom: 0, height: MediaQuery.paddingOf(context).bottom, child: widget.leftFoot ?? const SizedBox.shrink()),
                      SafeArea(right: false, child: widget.left),
                    ]),
                  ),
                ),
              ),
            if (v < 0 && right != null)
              Positioned(
                key: const ValueKey('tray-right-slot'),
                right: 0,
                top: 0,
                bottom: 0,
                width: Trays.rightWidth(width),
                child: tray('members', Material(key: const ValueKey('tray-right'), color: lists ?? panel, child: SafeArea(left: false, child: right))),
              ),
            Positioned.fill(
              key: const ValueKey('tray-chat'),
              child: Transform.translate(
                offset: Offset(dx, 0),
                child: DecoratedBox(
                  decoration: _chatOver(v),
                  child: Stack(fit: StackFit.expand, children: [
                    ExcludeSemantics(excluding: v != 0, child: widget.child),
                    // Out of the way: the chat's edge only slides it back.
                    if (v != 0)
                      Semantics(
                        button: true,
                        label: Pure.spoken('back_to_chat'),
                        child: GestureDetector(key: const ValueKey('tray-shut'), behavior: HitTestBehavior.opaque, onTap: () => _settle(0)),
                      ),
                  ]),
                ),
              ),
            ),
          ]),
        ),
      );
    });
  }
}
