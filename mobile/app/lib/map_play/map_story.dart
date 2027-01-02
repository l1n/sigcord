// Someone's last 24 hours, full screen over the map: a moment at a time,
// the map going to each. A tap on the left goes back, elsewhere on; holding
// pauses; a swipe down closes. A reply to a friend's goes to our ordinary
// chat with them. Ours shows what a friend we share everything with sees.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../map_host.dart' show MapSource;
import '../pure.dart';
import '../store.dart' show Json;
import '../theme.dart';
import 'incoming.dart' show Face;
import 'pins.dart' show keyColor, kindIcon;
import 'play.dart' show rowOf, rowsOf;
import 'quiet_map.dart';

/// Plays the stories of [who] (null: ours), one person after another.
/// [reply]: sends to our chat with them; answers why not, or null once sent.
Future<void> showMapStory(BuildContext context,
        {required MapSource src, required List<String?> who, required Face face, required Future<String?> Function(String aci, String text) reply, Json? given}) =>
    Navigator.of(context).push(PageRouteBuilder(
      opaque: true,
      transitionDuration: const Duration(milliseconds: 260),
      reverseTransitionDuration: const Duration(milliseconds: 200),
      pageBuilder: (_, __, ___) => MapStoryScreen(src: src, who: who, face: face, reply: reply, given: given),
      transitionsBuilder: (ctx, a, __, child) => FadeTransition(
        opacity: a,
        child: MediaQuery.disableAnimationsOf(ctx)
            ? child
            : ScaleTransition(scale: Tween(begin: 0.92, end: 1.0).animate(CurvedAnimation(parent: a, curve: Curves.easeOutCubic)), child: child),
      ),
    ));

class MapStoryScreen extends StatefulWidget {
  const MapStoryScreen({super.key, required this.src, required this.who, required this.face, required this.reply, this.given});
  final MapSource src;
  final List<String?> who;
  final Face face;
  final Future<String?> Function(String aci, String text) reply;

  /// The first one's story, already in hand (ours, as a friend gets it).
  final Json? given;
  @override
  State<MapStoryScreen> createState() => _MapStoryScreenState();
}

class _MapStoryScreenState extends State<MapStoryScreen> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  // A moment's time on screen is a timer, not a motion: it runs with
  // animations off too (as stories/story_viewer.dart's).
  late final AnimationController _time = AnimationController(vsync: this, duration: _each, animationBehavior: AnimationBehavior.preserve)
    ..addStatusListener((s) {
      // With a screen reader on it stays until it's been heard.
      if (s == AnimationStatus.completed && !MediaQuery.accessibleNavigationOf(context)) _next();
    });
  static const _each = Duration(seconds: 6);

  int person = 0, at = 0;
  Json? story;
  final _pauses = <String>{};
  final _reply = TextEditingController();
  final _focus = FocusNode();
  bool _sending = false, _closing = false;
  String? _said;
  Timer? _saidTimer;
  double _drag = 0;

  List<Json> get items => rowsOf(story?['items']);
  String? get aci => widget.who[person];

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _focus
      ..onKeyEvent = widget.src.enterKey.keys(_reply, _send)
      ..addListener(() => _focus.hasFocus ? _pause('typing') : _resume('typing'));
    unawaited(_open(person));
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _time.dispose();
    _reply.dispose();
    _focus.dispose();
    _saidTimer?.cancel();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) => state == AppLifecycleState.resumed ? _resume('app') : _pause('app');

  Future<void> _open(int i, {bool last = false}) async {
    person = i;
    final a = aci;
    var s = i == 0 ? widget.given : null;
    try {
      s ??= rowOf(await widget.src.call('map_story', {if (a != null) 'aci': a}));
    } catch (_) {}
    if (!mounted || person != i) return;
    if (s == null) return _close();
    final list = rowsOf(s['items']);
    // From the first we haven't opened, else from the start.
    final fresh = list.indexWhere((x) => x['seen'] != true);
    setState(() {
      story = s;
      at = last ? math.max(0, list.length - 1) : (fresh < 0 ? 0 : fresh);
    });
    _show();
  }

  void _show() {
    _time.stop();
    _time.value = 0;
    if (items.isEmpty) return;
    final a = aci;
    if (a != null) widget.src.call('map_story_seen', {'aci': a, 'item': items[at]['id']}).catchError((_) => null);
    _run();
  }

  void _run() => _pauses.isEmpty && items.isNotEmpty ? _time.forward() : _time.stop();
  void _pause(String why) {
    if (!_pauses.add(why) || !mounted) return;
    _run();
    setState(() {});
  }

  void _resume(String why) {
    if (!_pauses.remove(why) || !mounted) return;
    _run();
    setState(() {});
  }

  void _next() {
    if (_closing) return;
    if (at + 1 < items.length) {
      setState(() => at++);
      _show();
    } else if (person + 1 < widget.who.length) {
      unawaited(_open(person + 1));
    } else {
      _close();
    }
  }

  void _back() {
    if (at > 0) {
      setState(() => at--);
      _show();
    } else if (person > 0) {
      unawaited(_open(person - 1, last: true));
    } else {
      _show();
    }
  }

  void _close() {
    if (_closing || !mounted) return;
    _closing = true;
    _time.stop();
    unawaited(Navigator.of(context).maybePop());
  }

  void _tap(TapUpDetails d, double width) {
    // With the keyboard up a tap only puts it away.
    if (_focus.hasFocus) return _focus.unfocus();
    HapticFeedback.selectionClick();
    d.localPosition.dx < width * 0.3 ? _back() : _next();
  }

  Future<void> _send() async {
    final text = _reply.text.trim(), a = aci;
    if (text.isEmpty || a == null || _sending) return;
    setState(() => _sending = true);
    final why = await widget.reply(a, text);
    if (!mounted) return;
    setState(() => _sending = false);
    if (why == null) {
      _reply.clear();
      _focus.unfocus();
      unawaited(HapticFeedback.lightImpact());
    }
    _say(why ?? Pure.mapMessageWords(story?['name'] as String? ?? '')['sent'] as String);
  }

  void _say(String text) {
    _saidTimer?.cancel();
    setState(() => _said = text);
    _saidTimer = Timer(const Duration(seconds: 2), () {
      if (mounted) setState(() => _said = null);
    });
  }

  double _n(Json m, String k) => (m[k] as num).toDouble();

  @override
  Widget build(BuildContext context) {
    final s = story;
    if (s == null) return Scaffold(backgroundColor: Palette.rail, body: const Center(child: CircularProgressIndicator()));
    final list = items;
    final it = list.isEmpty ? null : list[at.clamp(0, list.length - 1)];
    final size = MediaQuery.sizeOf(context);
    final ink = Palette.header, ground = Palette.modal;
    // A story of ours is about us: "You" has no picture of its own here.
    final name = s['name'] as String? ?? '', who = aci ?? '';
    return PopScope(
      child: Scaffold(
        backgroundColor: Palette.rail,
        resizeToAvoidBottomInset: true,
        body: Transform.translate(
          offset: Offset(0, _drag),
          child: Stack(children: [
            if (it != null) Positioned.fill(child: _map(it, who, name)),
            // Legible words, whatever the map has under them.
            Positioned(top: 0, left: 0, right: 0, height: 150, child: _scrim(ground, Alignment.topCenter, Alignment.bottomCenter)),
            Positioned(bottom: 0, left: 0, right: 0, height: size.height * 0.4, child: _scrim(ground, Alignment.bottomCenter, Alignment.topCenter)),
            Positioned.fill(
              child: Semantics(
                label: it == null ? s['title'] as String? : Pure.said([it['line'] as String?, it['when'] as String?]),
                onTap: _next,
                onIncrease: list.isEmpty ? null : _next,
                onDecrease: list.isEmpty ? null : _back,
                value: list.isEmpty ? null : '${at + 1}/${list.length}',
                increasedValue: list.isEmpty ? null : '${math.min(at + 2, list.length)}/${list.length}',
                decreasedValue: list.isEmpty ? null : '${math.max(at, 1)}/${list.length}',
                child: GestureDetector(
                  key: const ValueKey('map-story-touch'),
                  behavior: HitTestBehavior.opaque,
                  onTapUp: (d) => _tap(d, size.width),
                  onLongPressStart: (_) => _pause('hold'),
                  onLongPressEnd: (_) => _resume('hold'),
                  onLongPressCancel: () => _resume('hold'),
                  onVerticalDragStart: (_) => _pause('drag'),
                  onVerticalDragUpdate: (d) => setState(() => _drag = math.max(0, _drag + d.delta.dy)),
                  onVerticalDragEnd: (d) {
                    if (_drag > 120 || (d.primaryVelocity ?? 0) > 700) return _close();
                    setState(() => _drag = 0);
                    _resume('drag');
                  },
                ),
              ),
            ),
            SafeArea(
              child: AnimatedOpacity(
                // Held: only the map.
                opacity: _pauses.contains('hold') ? 0 : 1,
                duration: const Duration(milliseconds: 160),
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(14, 8, 14, 10),
                  child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                    if (list.isNotEmpty) IgnorePointer(child: _bars(list.length)),
                    const SizedBox(height: 10),
                    Row(children: [
                      widget.face(who, name, 38),
                      const SizedBox(width: 10),
                      Expanded(
                        child: IgnorePointer(
                          child: Text(s['title'] as String? ?? '', maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: ink, fontWeight: FontWeight.w800, fontSize: 15)),
                        ),
                      ),
                      IconButton(key: const ValueKey('map-story-close'), tooltip: MaterialLocalizations.of(context).closeButtonTooltip, icon: Icon(Icons.close_rounded, color: ink), onPressed: _close),
                    ]),
                    if (it == null)
                      Expanded(
                        child: Center(child: Text(s['empty'] as String? ?? '', textAlign: TextAlign.center, style: TextStyle(color: Palette.text, fontSize: 17))),
                      )
                    else
                      Expanded(
                        // Large letters on a small phone: as large as there's room for.
                        child: IgnorePointer(
                          child: FittedBox(
                              fit: BoxFit.scaleDown, alignment: AlignmentDirectional.bottomStart, child: SizedBox(width: size.width - 28, child: _words(it))),
                        ),
                      ),
                    const SizedBox(height: 14),
                    if (_said case final said?)
                      Padding(padding: const EdgeInsets.only(bottom: 8), child: Text(said, textAlign: TextAlign.center, style: TextStyle(color: ink, fontWeight: FontWeight.w700))),
                    if (aci != null && it != null) _replyField(name),
                    if ((s['note'] as String? ?? '').isNotEmpty && !_focus.hasFocus)
                      Padding(
                        padding: const EdgeInsets.only(top: 8),
                        child: IgnorePointer(child: Text(s['note'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, fontSize: 11))),
                      ),
                  ]),
                ),
              ),
            ),
          ]),
        ),
      ),
    );
  }

  Widget _scrim(Color c, Alignment from, Alignment to) => IgnorePointer(
        child: DecoratedBox(
          decoration: BoxDecoration(gradient: LinearGradient(begin: from, end: to, colors: [c.withAlpha(0xEB), c.withAlpha(0x8C), c.withAlpha(0)], stops: const [0, 0.55, 1])),
        ),
      );

  Widget _bars(int n) => AnimatedBuilder(
        animation: _time,
        builder: (_, __) => Row(children: [
          for (var i = 0; i < n; i++)
            Expanded(
              child: Padding(
                padding: EdgeInsets.only(right: i == n - 1 ? 0 : math.min(4, 60 / n)),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(3),
                  child: LinearProgressIndicator(
                    minHeight: 4,
                    value: i < at ? 1 : (i == at ? _time.value : 0),
                    color: Palette.accent,
                    backgroundColor: Palette.header.withAlpha(0x33),
                  ),
                ),
              ),
            ),
        ]),
      );

  Widget _map(Json it, String who, String name) {
    final path = [for (final p in ((it['path'] as List?) ?? const []).cast<List>()) ((p[0] as num).toDouble(), (p[1] as num).toDouble())];
    final still = MediaQuery.disableAnimationsOf(context);
    return QuietMap(
      src: widget.src,
      lat: _n(it, 'lat'),
      lon: _n(it, 'lon'),
      zoom: path.length > 1 ? 14.8 : 16,
      lift: MediaQuery.sizeOf(context).height * 0.09,
      path: path,
      over: (at, along) {
        // On a journey they go along it as it's drawn.
        final p = along ?? at(_n(it, 'lat'), _n(it, 'lon'));
        // Us, if it's us they met.
        final others = it['with_us'] == true ? [const {'aci': ''}] : rowsOf(it['with']);
        return [
          Positioned(
            left: p.dx - 80,
            top: p.dy - 34,
            width: 160,
            height: 68,
            child: Center(
              child: TweenAnimationBuilder<double>(
                key: ValueKey(it['id']),
                tween: Tween(begin: still ? 1 : 0.4, end: 1),
                duration: Duration(milliseconds: still ? 0 : 520),
                curve: Curves.elasticOut,
                builder: (_, t, c) => Transform.scale(scale: t, child: c),
                child: Row(mainAxisSize: MainAxisSize.min, children: [
                  _ringed(widget.face(who, name, 52)),
                  // Whoever was there, tucked in beside them.
                  for (final o in others.take(2)) Transform.translate(offset: const Offset(-14, 0), child: _ringed(widget.face(o['aci'] as String, o['name'] as String? ?? '', 44))),
                ]),
              ),
            ),
          ),
        ];
      },
    );
  }

  Widget _ringed(Widget face) => Container(
        padding: const EdgeInsets.all(3),
        decoration: BoxDecoration(color: Palette.modal, shape: BoxShape.circle, boxShadow: const [BoxShadow(color: Color(0x55000000), blurRadius: 10, offset: Offset(0, 4))]),
        child: face,
      );

  Widget _words(Json it) {
    final detail = it['detail'] as String?;
    // Still going on: its length says when it began.
    final when = it['until'] == null && detail != null ? '' : it['when'] as String? ?? '';
    return AnimatedSwitcher(
      duration: Duration(milliseconds: MediaQuery.disableAnimationsOf(context) ? 0 : 260),
      layoutBuilder: (now, before) => Stack(alignment: Alignment.bottomLeft, children: [if (now != null) now]),
      child: Column(key: ValueKey(it['id']), crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(mainAxisSize: MainAxisSize.min, children: [
          Icon(kindIcon(it['kind']), color: Palette.accent, size: 20),
          const SizedBox(width: 6),
          Text(when, style: TextStyle(color: Palette.muted, fontSize: 14, fontWeight: FontWeight.w700)),
        ]),
        const SizedBox(height: 4),
        Text(it['line'] as String? ?? '', style: TextStyle(color: Palette.header, fontSize: 30, height: 1.1, fontWeight: FontWeight.w900, letterSpacing: -0.5)),
        if (detail != null) Padding(padding: const EdgeInsets.only(top: 4), child: Text(detail, style: TextStyle(color: Palette.text, fontSize: 16))),
      ]),
    );
  }

  Widget _replyField(String name) => Row(children: [
        Expanded(
          child: TextField(
            key: const ValueKey('map-story-reply'),
            controller: _reply,
            focusNode: _focus,
            minLines: 1,
            maxLines: 4,
            keyboardType: TextInputType.multiline,
            textCapitalization: TextCapitalization.sentences,
            textInputAction: widget.src.enterKey.action,
            onSubmitted: (_) => _send(),
            style: TextStyle(color: Palette.text),
            decoration: InputDecoration(
              hintText: Pure.mapMessageWords(name)['hint'] as String,
              isDense: true,
              filled: true,
              fillColor: keyColor,
              contentPadding: const EdgeInsets.symmetric(horizontal: 18, vertical: 13),
              border: OutlineInputBorder(borderRadius: BorderRadius.circular(26), borderSide: BorderSide.none),
            ),
          ),
        ),
        IconButton(tooltip: Pure.mapWord('message'), onPressed: _sending ? null : _send, icon: Icon(Icons.send_rounded, color: Palette.accent)),
      ]);
}
