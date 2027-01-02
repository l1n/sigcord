// What friends send while the map is open: a burst or a buzz of theirs,
// with a way to send one back, and what they ask, with its answers. Each
// comes down from the top of the map and goes by itself once it's over.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../map_stickers.dart' show MapStickerFace;
import '../pure.dart';
import '../store.dart' show Json;
import '../theme.dart';
import 'feel.dart';
import 'play.dart';

typedef Face = Widget Function(String aci, String name, double size);

/// The newest of them, one row for each friend whatever they've sent, with
/// how many more wait under it: that opens the rest, and folds them again.
/// Asks to answer come before bursts. [openShare]: yes to "share your
/// location with me?" opens the share editor, and nothing is shared until
/// it's chosen there.
class Incoming extends StatefulWidget {
  const Incoming({super.key, required this.play, required this.face, required this.openShare});
  final MapPlay play;
  final Face face;
  final void Function(Json person) openShare;
  @override
  State<Incoming> createState() => _IncomingState();
}

class _IncomingState extends State<Incoming> {
  /// Whose rows, the newest first. A burst that only grows keeps its
  /// place: two friends throwing at once would swap every second or two.
  var _who = <String>[];
  final _seen = <String>{};
  final _ask = <String, Json>{}, _burst = <String, Json>{};
  bool _open = false;

  @override
  void initState() {
    super.initState();
    widget.play.addListener(_changed);
    _read();
  }

  @override
  void didUpdateWidget(Incoming old) {
    super.didUpdateWidget(old);
    if (old.play == widget.play) return;
    old.play.removeListener(_changed);
    widget.play.addListener(_changed);
    _read();
  }

  @override
  void dispose() {
    widget.play.removeListener(_changed);
    super.dispose();
  }

  void _changed() => setState(_read);

  void _read() {
    final play = widget.play;
    _ask.clear();
    _burst.clear();
    // Both come newest first.
    for (final a in rowsOf(play.view['asks'])) {
      if (a['mine'] != true && rowsOf(a['answers']).isNotEmpty && !play.putAway.contains(askKey(a))) _ask.putIfAbsent(a['aci'] as String, () => a);
    }
    for (final b in rowsOf(play.view['bursts'])) {
      if (b['mine'] != true && !play.putAway.contains(burstKey(b))) _burst.putIfAbsent(b['aci'] as String, () => b);
    }
    final now = {..._ask.keys, ..._burst.keys};
    // `add` on every key, so each is only new once.
    final fresh = [
      for (final aci in now)
        if ([
          if (_ask[aci] case final a?) _seen.add(askKey(a)),
          if (_burst[aci] case final b?) _seen.add(burstKey(b)),
        ].contains(true))
          aci
    ];
    final order = {...fresh, ..._who.where(now.contains), ...now};
    _who = [...order.where(_ask.containsKey), ...order.where((a) => !_ask.containsKey(a))];
    if (_who.length < 2) _open = false;
  }

  @override
  Widget build(BuildContext context) {
    if (_who.isEmpty) return const SizedBox.shrink();
    final words = _who.length > 1 ? Pure.mapWaiting(_who.length) : null;
    Widget row(String aci, {String? waiting}) => _Drop(
          key: ValueKey('from-$aci'),
          child: FromFriend(ask: _ask[aci], burst: _burst[aci], play: widget.play, face: widget.face, openShare: widget.openShare, waiting: waiting),
        );
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 480),
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (_open)
          ConstrainedBox(
            constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.45),
            child: SingleChildScrollView(child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [for (final aci in _who) row(aci)])),
          )
        else
          row(_who.first, waiting: words?['say'] as String?),
        if (_who.length > 1)
          Center(
            child: _More(
              open: _open,
              label: _open ? Pure.mapWord('close') : words?['more'] as String? ?? '+${_who.length - 1}',
              say: _open ? null : words?['say'] as String?,
              onTap: () {
                Feel.tap(0.3);
                setState(() => _open = !_open);
              },
            ),
          ),
      ]),
    );
  }
}

/// "2 more": opens the rest, and folds them again.
class _More extends StatelessWidget {
  const _More({required this.open, required this.label, required this.say, required this.onTap});
  final bool open;
  final String label;
  final String? say;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Semantics(
        container: true,
        button: true,
        expanded: open,
        label: say ?? label,
        onTap: onTap,
        excludeSemantics: true,
        child: GestureDetector(
          key: const ValueKey('incoming-more'),
          behavior: HitTestBehavior.opaque,
          onTap: onTap,
          // Small to see, a thumb's size to press.
          child: ConstrainedBox(
            constraints: const BoxConstraints(minWidth: 88, minHeight: 44),
            child: Align(
              alignment: Alignment.topCenter,
              widthFactor: 1,
              heightFactor: 1,
              child: Container(
                decoration: _float(16),
                padding: const EdgeInsets.fromLTRB(12, 5, 8, 5),
                child: Row(mainAxisSize: MainAxisSize.min, children: [
                  Text(label, style: TextStyle(color: Palette.header, fontSize: 13, fontWeight: FontWeight.w700)),
                  Icon(open ? Icons.expand_less_rounded : Icons.expand_more_rounded, size: 18, color: Palette.muted),
                ]),
              ),
            ),
          ),
        ),
      );
}

// Not translated: a key.
String askKey(Json a) => 'ask ${a['aci']} ${a['kind']} ${a['at']}';
// Not translated: a key.
String burstKey(Json b) => 'burst ${b['aci']} ${b['id']}';

/// In from above, with a little weight; still, it only fades. Until it's
/// there it takes no touch: it may come down under a thumb meant for the
/// row before it.
class _Drop extends StatelessWidget {
  const _Drop({super.key, required this.child});
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final still = MediaQuery.disableAnimationsOf(context);
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: 0, end: 1),
      duration: Duration(milliseconds: still ? 150 : 420),
      builder: (_, t, c) => IgnorePointer(
        ignoring: t < 1,
        child: Opacity(
          opacity: (t * 2).clamp(0.0, 1.0),
          child: still ? c : Transform.translate(offset: Offset(0, -60 * (1 - Curves.easeOutBack.transform(t))), child: c),
        ),
      ),
      child: Padding(padding: const EdgeInsets.only(bottom: 8), child: child),
    );
  }
}

BoxDecoration _float(double r) =>
    BoxDecoration(color: Palette.modal, borderRadius: BorderRadius.circular(r), boxShadow: const [BoxShadow(color: Color(0x40000000), blurRadius: 14, offset: Offset(0, 4))]);

/// What one friend sends, in a row: what they ask with its answers, else
/// their burst with a way to send one back. Swiped off, it's gone until the
/// map is next opened; an ask still waits for its answer.
class FromFriend extends StatefulWidget {
  const FromFriend({super.key, required this.ask, required this.burst, required this.play, required this.face, required this.openShare, this.waiting});

  /// How many wait, this one with them, for a screen reader.
  final String? waiting;
  final Json? ask, burst;
  final MapPlay play;
  final Face face;
  final void Function(Json person) openShare;
  @override
  State<FromFriend> createState() => _FromFriendState();
}

class _FromFriendState extends State<FromFriend> {
  bool _sending = false;

  Future<void> _answer(Object? id) async {
    final a = widget.ask;
    if (_sending || a == null) return;
    setState(() => _sending = true);
    Feel.tap(id == 'yes' ? 0.8 : 0.4);
    final host = widget.play.host;
    try {
      final r = rowOf(await host.src.call('map_answer', {'aci': a['aci'], 'kind': a['kind'], 'answer': id}));
      if (r?['said'] case final String said) host.say(said);
      await host.reload();
      if (r?['open_share'] == true) widget.openShare({'aci': a['aci'], 'name': a['name']});
    } catch (e) {
      host.say('$e');
    }
    if (mounted) setState(() => _sending = false);
  }

  void _back(BuildContext button, Json burst) {
    final box = button.findRenderObject() as RenderBox, at = box.localToGlobal(box.size.center(Offset.zero));
    widget.play.tap(burst['aci'] as String, burst['kind'] == 'buzz' ? null : rowOf(burst['art']), widget.play.box?.globalToLocal(at) ?? at);
  }

  /// What they threw, and how many.
  Widget _thrown(Json b, double size) => Row(mainAxisSize: MainAxisSize.min, children: [
        if (b['kind'] == 'buzz')
          Icon(Icons.vibration_rounded, size: size, color: Palette.accent)
        else if (rowOf(b['art']) case final art?)
          MapStickerFace(src: widget.play.host.src, s: art, size: size),
        const SizedBox(width: 3),
        Text(b['counter'] as String? ?? '', style: TextStyle(color: Palette.header, fontSize: 14, fontWeight: FontWeight.w800)),
      ]);

  @override
  Widget build(BuildContext context) {
    final a = widget.ask, b = widget.burst, it = a ?? b!;
    final aci = it['aci'] as String, answers = rowsOf(a?['answers']);
    final small = FilledButton.styleFrom(
        visualDensity: VisualDensity.compact, padding: const EdgeInsets.symmetric(horizontal: 14), shape: const StadiumBorder(), minimumSize: const Size(44, 40));
    // All of it, large text too; only a very long name is ever cut.
    final title = Text((a?['title'] ?? b?['line']) as String? ?? '',
        maxLines: 6, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header, fontSize: 14, height: 1.2, fontWeight: FontWeight.w700));
    // Two answers have buttons; a third is in the menu beside them.
    Widget answer(int i) {
      final x = answers[i], word = Text((x['short'] ?? x['label']) as String);
      final key = ValueKey('answer-${x['id']}');
      final go = _sending ? null : () => _answer(x['id']);
      return i == 0
          ? FilledButton(key: key, style: small, onPressed: go, child: word)
          : TextButton(
              key: key,
              style: TextButton.styleFrom(visualDensity: VisualDensity.compact, padding: const EdgeInsets.symmetric(horizontal: 12), minimumSize: const Size(44, 40)),
              onPressed: go,
              child: word);
    }

    return Dismissible(
      key: ValueKey('row-$aci'),
      // The next takes its place, so there's no gap to close.
      resizeDuration: null,
      onDismissed: (_) => widget.play.putRowAway([if (a != null) askKey(a), if (b != null) burstKey(b)]),
      child: Container(
        decoration: _float(26),
        padding: const EdgeInsets.fromLTRB(8, 6, 8, 6),
        child: Row(children: [
          widget.face(aci, it['name'] as String? ?? '', 38),
          const SizedBox(width: 10),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              Row(children: [
                Expanded(child: Semantics(container: true, liveRegion: a != null || b?['going'] != true, value: widget.waiting, child: title)),
                if (b != null) ...[const SizedBox(width: 8), _thrown(b, a == null ? 28 : 18)],
              ]),
              // Under the words, which keep the whole width.
              if (a != null)
                Wrap(crossAxisAlignment: WrapCrossAlignment.center, spacing: 4, children: [
                  for (var i = 0; i < answers.length && i < 2; i++) answer(i),
                  if (answers.length > 2)
                    PopupMenuButton<Object?>(
                      key: const ValueKey('answer-more'),
                      tooltip: Pure.mapWord('more'),
                      enabled: !_sending,
                      icon: Icon(Icons.more_vert, size: 20, color: Palette.muted),
                      onSelected: _answer,
                      itemBuilder: (_) => [for (final x in answers.skip(2)) PopupMenuItem(value: x['id'], child: Text(x['label'] as String))],
                    ),
                ]),
            ]),
          ),
          if (a == null && b != null) ...[
            const SizedBox(width: 8),
            // The same back: a buzz for a buzz, their emoji for an emoji.
            Builder(
              builder: (button) => FilledButton(
                key: const ValueKey('burst-back'),
                style: small,
                onPressed: () => _back(button, b),
                child: b['kind'] == 'buzz' ? Text(widget.play.rules['buzz_back'] as String? ?? '') : const Icon(Icons.reply_rounded, size: 20),
              ),
            ),
          ],
        ]),
      ),
    );
  }
}
