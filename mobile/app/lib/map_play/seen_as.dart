// "How Ada sees you", and choosing it. The page is our own pin exactly as
// core sends it to that friend, on a map; the editor is one clear choice
// per friend, with the same map above it showing what each choice would
// give them before anything is saved or sent.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../fit_title.dart';
import '../map_gates.dart' show PersonRules;
import '../map_host.dart' show MapSource;
import '../pure.dart';
import '../store.dart' show Json;
import '../theme.dart';
import 'feel.dart';
import 'incoming.dart' show Face;
import 'pins.dart';
import 'play.dart' show rowOf, rowsOf;
import 'quiet_map.dart';

/// Our own pin as core says a friend gets it (`map_seen_as`).
class SeenMap extends StatelessWidget {
  const SeenMap({super.key, required this.src, required this.seen, required this.face, this.lift = 0});
  final MapSource src;
  final Json? seen;
  final Face face;
  final double lift;

  @override
  Widget build(BuildContext context) {
    final pin = rowOf(seen?['pin']);
    final still = MediaQuery.disableAnimationsOf(context);
    final lat = (pin?['lat'] as num?)?.toDouble(), lon = (pin?['lon'] as num?)?.toDouble();
    final Widget body;
    if (seen == null) {
      body = ColoredBox(key: const ValueKey('wait'), color: Palette.input, child: const SizedBox.expand());
    } else if (pin == null || lat == null || lon == null) {
      // Nothing, or on the map with no place.
      body = ColoredBox(
        key: ValueKey('nowhere-${pin == null}'),
        color: Palette.input,
        child: Center(
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            if (pin == null)
              Icon(Icons.visibility_off_rounded, size: 44, color: Palette.muted)
            else ...[
              Opacity(opacity: 0.55, child: face('', '', 56)),
              const SizedBox(height: 8),
              StatusLine(rowOf(pin['status']), lines: 3),
            ],
          ]),
        ),
      );
    } else {
      final rough = pin['mode'] == 'approximate', acc = (pin['acc'] as num? ?? 0).toDouble();
      body = QuietMap(
        key: const ValueKey('somewhere'),
        src: src,
        lat: lat,
        lon: lon,
        zoom: rough ? 12.2 : 15.6,
        lift: lift,
        circles: [if (rough || acc > 60) (lat, lon, rough ? acc.clamp(1500, 5000).toDouble() : acc, (rough ? Palette.warning : Palette.accent).withAlpha(0x33))],
        over: (at, _) {
          final p = at(lat, lon);
          return [
            Positioned(
              left: p.dx - 130,
              top: p.dy - 30,
              width: 260,
              child: Column(children: [
                Container(
                  padding: const EdgeInsets.all(3),
                  decoration: BoxDecoration(
                      color: rough
                          ? Palette.warning
                          : pin['mode'] == 'frozen'
                              ? Palette.link
                              : Palette.header,
                      shape: BoxShape.circle),
                  child: face('', '', 52),
                ),
                const SizedBox(height: 4),
                StatusPill(rowOf(pin['status']), width: 200, lines: 2),
              ]),
            ),
          ];
        },
      );
    }
    return AnimatedSwitcher(duration: Duration(milliseconds: still ? 0 : 260), child: body);
  }
}

/// The whole page. [change]: opens the editor; [play]: their view of our
/// story.
class SeenAsScreen extends StatefulWidget {
  const SeenAsScreen({super.key, required this.src, required this.aci, required this.face, required this.change, required this.play, this.word, this.factIcons = const {}});
  final MapSource src;
  final String aci;
  final Face face;
  final Future<void> Function(BuildContext context) change;
  final void Function(BuildContext context, Json story) play;
  final Map<String, IconData> factIcons;

  /// Core's words for the buttons (MapPlay.word); one without has no button.
  final String? Function(String key)? word;
  @override
  State<SeenAsScreen> createState() => _SeenAsScreenState();
}

class _SeenAsScreenState extends State<SeenAsScreen> {
  Json? seen;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final s = rowOf(await widget.src.call('map_seen_as', {'aci': widget.aci}));
      if (mounted) setState(() => seen = s);
    } catch (_) {}
  }

  @override
  Widget build(BuildContext context) {
    final s = seen, pin = rowOf(s?['pin']), story = rowOf(s?['story']);
    final items = rowsOf(story?['items']);
    return Scaffold(
      backgroundColor: Palette.chat,
      appBar: AppBar(title: FitTitle(s?['title'] as String? ?? '')),
      body: Column(children: [
        Expanded(child: SeenMap(src: widget.src, seen: s, face: widget.face)),
        Material(
          color: Palette.modal,
          child: SafeArea(
            top: false,
            child: ConstrainedBox(
              constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.5),
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(18),
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  Text(s?['line'] as String? ?? '', style: TextStyle(color: Palette.header, fontSize: 19, fontWeight: FontWeight.w800)),
                  if (pin != null) ...[
                    const SizedBox(height: 8),
                    StatusLine(rowOf(pin['status']), size: 15, aside: true, lines: 3),
                    const SizedBox(height: 4),
                    for (final f in rowsOf(pin['facts']))
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 2),
                        child: Row(children: [
                          Icon(widget.factIcons[f['icon']] ?? Icons.info_outline, size: 16, color: Palette.muted),
                          const SizedBox(width: 8),
                          Expanded(child: Text(f['text'] as String, style: TextStyle(color: Palette.text, fontSize: 14))),
                        ]),
                      ),
                  ],
                  const SizedBox(height: 14),
                  Wrap(spacing: 10, runSpacing: 8, children: [
                    if (widget.word?.call('change') case final change?)
                      FilledButton.icon(
                      key: const ValueKey('seen-change'),
                      onPressed: () async {
                        await widget.change(context);
                        await _load();
                      },
                      icon: const Icon(Icons.tune_rounded, size: 18),
                      label: Text(change),
                    ),
                    if (widget.word?.call('your_story') case final yours? when items.isNotEmpty)
                      OutlinedButton.icon(
                          key: const ValueKey('seen-story'),
                          onPressed: () => widget.play(context, story!),
                          icon: const Icon(Icons.play_arrow_rounded, size: 18),
                          label: Text(yours)),
                  ]),
                ]),
              ),
            ),
          ),
        ),
      ]),
    );
  }
}

const _modeIcons = {
  'off': Icons.visibility_off_rounded,
  'precise': Icons.my_location_rounded,
  'approximate': Icons.blur_circular,
  'frozen': Icons.ac_unit_rounded,
  'ghost': Icons.person_off_rounded,
};

/// Choosing what one friend sees. Each choice shows at once in the map
/// above it, and goes to them only with Save. Sharing less never waits:
/// stopping is a button of its own, done at once.
class ShareChooser extends StatefulWidget {
  const ShareChooser({super.key, required this.src, required this.person, required this.share, required this.me, required this.face, required this.save, this.saveWord, this.say});
  final MapSource src;

  /// {aci, name, detail?}.
  final Json person;

  /// The share in force (or {mode: off}).
  final Json share;

  /// Where we are, if that's known: [lat, lon]. Frozen needs it.
  final List<Object?>? me;
  final Face face;

  /// Saves; whether it did.
  final Future<bool> Function(Map<String, dynamic> share) save;

  /// Core's word for it; a tick without.
  final String? saveWord;

  /// Says, once we've gone, that a choice wasn't saved.
  final void Function(String text)? say;
  @override
  State<ShareChooser> createState() => _ShareChooserState();
}

class _ShareChooserState extends State<ShareChooser> {
  late Map<String, dynamic> pick = {
    'mode': widget.share['mode'] as String? ?? 'off',
    'until': widget.share['until'],
    'frozen': widget.share['frozen'],
    'place_names': widget.share['place_names'] ?? false,
    'weather': widget.share['weather'] ?? false,
    // Our rules for them, kept with the share (map_gates.dart).
    'close': widget.share['close'] ?? false,
    'city': widget.share['city'] ?? 'usual',
  };

  /// As core takes it: the rules only once they're touched here, so that a
  /// change made meanwhile on another device stands.
  Map<String, dynamic> get _choice => {
        for (final e in pick.entries)
          if (e.key != 'close' && e.key != 'city') e.key: e.value,
        if (pick['close'] != _was['close'] || pick['city'] != _was['city']) 'rules': {'close': pick['close'], 'city': pick['city']},
      };
  late final Map<String, dynamic> _was = {...pick};
  Json? seen;
  Json? _rules;
  int _asked = 0;
  bool _saving = false;

  /// A share with nobody yet: none of it's in force.
  bool get _changed => _was.entries.any((e) => e.key == 'frozen' ? pick['mode'] == 'frozen' && '${pick['frozen']}' != '${e.value}' : pick[e.key] != e.value);

  @override
  void initState() {
    super.initState();
    unawaited(_look());
  }

  /// What they'd get with this choice. It saves and sends nothing.
  Future<void> _look() async {
    final n = ++_asked;
    try {
      final s = rowOf(await widget.src.call('map_seen_as', {'aci': widget.person['aci'], 'share': _choice}));
      final r = rowOf(await widget.src.call('map_person_rules', {'aci': widget.person['aci'], 'share': _choice}));
      if (mounted && n == _asked) {
        setState(() {
          seen = s;
          _rules = r;
          // Someone we don't share with yet may have rules too.
          if (r != null && !_choice.containsKey('rules')) {
            for (final m in [pick, _was]) {
              m['close'] = rowOf(r['close'])?['on'] ?? false;
              m['city'] = rowsOf(rowOf(r['city'])?['choices']).where((c) => c['chosen'] == true).firstOrNull?['id'] ?? 'usual';
            }
          }
        });
      }
    } catch (_) {
      // Without a preview the choice's own words still say it.
    }
  }

  void _choose(Map<String, dynamic> change) {
    Feel.tap(0.25);
    setState(() => pick = {...pick, ...change});
    unawaited(_look());
  }

  Future<void> _save() async {
    if (_saving) return;
    setState(() => _saving = true);
    final ok = await widget.save({'aci': widget.person['aci'], ..._choice});
    if (!mounted) return;
    setState(() => _saving = false);
    if (ok) _done();
  }

  bool _saved = false;
  void _done() {
    _saved = true;
    Feel.tap(0.7);
    Navigator.of(context).pop();
  }

  bool get _sharing => _was['mode'] != 'off';

  Future<void> _stop() async {
    if (_saving) return;
    setState(() => _saving = true);
    final ok = await widget.save({'aci': widget.person['aci'], 'mode': 'off', 'until': null, 'frozen': null, 'place_names': _was['place_names'], 'weather': _was['weather']});
    if (!mounted) return;
    setState(() => _saving = false);
    if (ok) _done();
  }

  @override
  Widget build(BuildContext context) {
    final p = widget.person, name = p['name'] as String? ?? '';
    final e = Pure.mapShareEditor(pick['mode'] as String, pick['until'] as int?, located: widget.me != null, name: name);
    // Once we share, Off is the Stop button.
    final stop = _sharing ? e['stop'] as String? : null;
    final modes = rowsOf(e['modes']).where((m) => stop == null || m['mode'] != 'off'), howLong = rowsOf(e['how_long']);
    final places = e['place_names'] as Map, weather = e['weather'] as Map;
    final save = e['save'] as String? ?? widget.saveWord;
    return PopScope(
      // However it's left (Back, a tap outside, a swipe down): nothing was
      // kept, and that's said.
      onPopInvokedWithResult: (popped, _) {
        final unsaved = e['unsaved'] as String?;
        if (popped && !_saved && _changed && unsaved != null) widget.say?.call(unsaved);
      },
      child: SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Flexible(
            child: SingleChildScrollView(
              child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 14, 16, 4),
                  child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                    // Large text puts the button under the title.
                    OverflowBar(alignment: MainAxisAlignment.spaceBetween, overflowAlignment: OverflowBarAlignment.end, spacing: 8, children: [
                      Row(mainAxisSize: MainAxisSize.min, children: [
                        widget.face(p['aci'] as String, name, 40),
                        const SizedBox(width: 12),
                        Flexible(
                          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                            Text(e['title'] as String? ?? name, style: TextStyle(color: Palette.header, fontSize: 19, fontWeight: FontWeight.w900)),
                            // Their number tells two of a name apart, before
                            // the first share.
                            if (stop == null && p['detail'] != null) Text(p['detail'] as String, style: TextStyle(color: Palette.muted, fontSize: 12)),
                          ]),
                        ),
                      ]),
                      if (stop != null)
                        TextButton(
                            key: const ValueKey('share-stop'),
                            onPressed: _saving ? null : _stop,
                            child: Text(stop, style: TextStyle(color: Palette.danger, fontWeight: FontWeight.w700))),
                    ]),
                    const SizedBox(height: 12),
                    // What it shows them, changing with each choice.
                    if (seen?['title'] case final String title)
                      Padding(padding: const EdgeInsets.only(bottom: 6), child: Text(title, style: TextStyle(color: Palette.muted, fontSize: 13, fontWeight: FontWeight.w700))),
                    SizedBox(height: 190, child: ClipRRect(borderRadius: BorderRadius.circular(16), child: SeenMap(src: widget.src, seen: seen, face: widget.face))),
                    const SizedBox(height: 14),
                    for (final m in modes) _mode(m, e['explain'] as String),
                    if (howLong.isNotEmpty) ...[
                      const SizedBox(height: 10),
                      Wrap(spacing: 8, runSpacing: 4, children: [
                        for (final h in howLong)
                          ChoiceChip(label: Text(h['label'] as String), showCheckmark: false, selected: h['chosen'] == true, onSelected: (_) => _choose({'until': h['until']})),
                      ]),
                      for (final (key, t) in [('place_names', places), ('weather', weather)])
                        if (t['enabled'] == true)
                          SwitchListTile(
                            contentPadding: EdgeInsets.zero,
                            title: Text(t['label'] as String, style: TextStyle(color: Palette.text, fontSize: 14)),
                            value: pick[key] == true,
                            onChanged: (on) => _choose({key: on}),
                          ),
                    ],
                    if (_rules case final r?) PersonRules(rules: r, choose: _choose),
                  ]),
                ),
              ]),
            ),
          ),
          // Under what scrolls, so it's always in sight. While nothing is
          // shared, Off has nothing to save or stop.
          if (_sharing || pick['mode'] != 'off')
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
              child: FilledButton(
                key: const ValueKey('share-save'),
                style: FilledButton.styleFrom(minimumSize: const Size.fromHeight(50), shape: const StadiumBorder()),
                onPressed: _changed && !_saving ? _save : null,
                child: save == null ? const Icon(Icons.check_rounded) : Text(save, textAlign: TextAlign.center, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.w800)),
              ),
            ),
        ]),
      ),
    );
  }

  Widget _mode(Json m, String explain) {
    final chosen = m['chosen'] == true, able = m['enabled'] == true;
    final still = MediaQuery.disableAnimationsOf(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Semantics(
        inMutuallyExclusiveGroup: true,
        checked: chosen,
        enabled: able,
        child: Material(
          color: chosen ? Palette.accent.withAlpha(0x2E) : keyColor,
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16), side: BorderSide(width: 2, color: chosen ? Palette.accent : Colors.transparent)),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            key: ValueKey('share-${m['mode']}'),
            onTap: !able
                ? null
                : m['mode'] == 'off' && _sharing
                    ? _stop
                    : () => _choose({'mode': m['mode'], 'frozen': m['mode'] == 'frozen' ? widget.me : null}),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
              child: Row(children: [
                Icon(_modeIcons[m['mode']] ?? Icons.circle_outlined, color: able ? (chosen ? Palette.accent : Palette.text) : Palette.faint),
                const SizedBox(width: 12),
                Expanded(
                  child: AnimatedSize(
                    duration: Duration(milliseconds: still ? 0 : 180),
                    curve: Curves.easeOutCubic,
                    alignment: Alignment.topLeft,
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Text(m['label'] as String, style: TextStyle(color: able ? Palette.header : Palette.faint, fontSize: 15, fontWeight: FontWeight.w700)),
                      if (chosen) Text(explain, style: TextStyle(color: Palette.muted, fontSize: 12.5)),
                    ]),
                  ),
                ),
              ]),
            ),
          ),
        ),
      ),
    );
  }
}
