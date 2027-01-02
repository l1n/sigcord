// The friends sheet: a strip of faces along the bottom of the map, each
// with the one line about them. Pulled up it's the whole list and a
// search of friends and saved places (guild_core::map_stage::search).

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'map_card.dart' show MapGrabber;
import 'map_host.dart';
import 'map_play/on_map.dart';
import 'map_play/pins.dart' show StoryRing, keyColor;
import 'map_play/play.dart' show rowOf, rowsOf;
import 'map_slot_status.dart';
import 'pure.dart';
import 'store.dart' show Json;
import 'theme.dart';

class MapSheet extends StatefulWidget {
  const MapSheet({super.key, required this.host, required this.onPlace, required this.onRaised});
  final MapHost host;
  final void Function(double lat, double lon) onPlace;

  /// Pulled up, or down again.
  final ValueChanged<bool> onRaised;

  /// How tall it is at rest, over the phone's own bar.
  static double rest(BuildContext context) => 22 + _stripTall(context);

  /// A face with its ring, then a name and what they're doing, however
  /// large the phone's text is.
  static double _stripTall(BuildContext context) {
    final size = MediaQuery.textScalerOf(context);
    return (54 + 1.2 * (size.scale(12) + size.scale(11))).ceilToDouble();
  }

  @override
  State<MapSheet> createState() => MapSheetState();
}

class MapSheetState extends State<MapSheet> {
  final _pull = DraggableScrollableController();
  final _text = TextEditingController();
  final _focus = FocusNode();
  List<Json> _found = const [];
  String _query = '';

  MapHost get host => widget.host;
  double _low = 0.12;
  static const _high = 0.88;

  bool get raised => _pull.isAttached && _pull.size > _low + 0.02;

  bool _was = false;

  @override
  void initState() {
    super.initState();
    _pull.addListener(() {
      if (raised == _was) return;
      _was = raised;
      widget.onRaised(_was);
    });
  }

  @override
  void dispose() {
    _pull.dispose();
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _go(double to) async {
    if (!_pull.isAttached) return;
    if (MediaQuery.disableAnimationsOf(context)) return _pull.jumpTo(to);
    await _pull.animateTo(to, duration: const Duration(milliseconds: 260), curve: Curves.easeOutCubic);
  }

  void lower() {
    _focus.unfocus();
    if (_text.text.isNotEmpty) _ask('');
    _text.clear();
    unawaited(_go(_low));
  }

  void openSearch() {
    unawaited(HapticFeedback.selectionClick());
    unawaited(_go(_high).then((_) {
      if (mounted) _focus.requestFocus();
    }));
  }

  Future<void> _ask(String q) async {
    setState(() => _query = q);
    if (q.trim().isEmpty) return;
    try {
      final r = (await host.src.call('map_search', {'query': q}) as List?)?.cast<Json>() ?? const [];
      if (mounted && q == _query) setState(() => _found = r);
    } catch (_) {}
  }

  void _pick(VoidCallback then) {
    unawaited(HapticFeedback.selectionClick());
    lower();
    then();
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final bar = MediaQuery.paddingOf(context).bottom, keys = MediaQuery.viewInsetsOf(context).bottom;
        _low = ((MapSheet.rest(context) + bar) / box.maxHeight).clamp(0.05, 0.5);
        return DraggableScrollableSheet(
          controller: _pull,
          initialChildSize: _low,
          minChildSize: _low,
          maxChildSize: _high,
          snap: true,
          snapSizes: const [0.5],
          builder: (context, scroll) => Material(
            color: Palette.modal,
            elevation: 12,
            shape: RoundedRectangleBorder(
                borderRadius: const BorderRadius.vertical(top: Radius.circular(24)), side: BorderSide(color: Palette.outline ?? Colors.transparent)),
            clipBehavior: Clip.antiAlias,
            child: ListenableBuilder(
              listenable: _pull,
              builder: (context, _) {
                final up = _pull.isAttached ? ((_pull.size - _low) / 0.16).clamp(0.0, 1.0) : 0.0;
                return CustomScrollView(controller: scroll, slivers: [
                  const SliverToBoxAdapter(child: MapGrabber()),
                  // The strip gives way to the search as it's pulled up.
                  SliverToBoxAdapter(
                    child: SizedBox(
                      height: MapSheet._stripTall(context),
                      child: Stack(fit: StackFit.expand, children: [
                        if (up < 1) Opacity(opacity: 1 - up, child: IgnorePointer(ignoring: up > 0.5, child: _strip())),
                        if (up > 0) Opacity(opacity: up, child: IgnorePointer(ignoring: up <= 0.5, child: _box())),
                      ]),
                    ),
                  ),
                  const SliverToBoxAdapter(child: SizedBox(height: 4)),
                  if (up > 0) ..._rows(),
                  SliverToBoxAdapter(child: SizedBox(height: 16 + (keys > 0 ? keys : bar))),
                ]);
              },
            ),
          ),
        );
      });

  Widget _strip() => ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 12), children: [
        Center(
          child: Semantics(
            button: true,
            label: Pure.mapWord('search'),
            excludeSemantics: true,
            onTap: openSearch,
            child: InkWell(
              key: const ValueKey('map-search-open'),
              customBorder: const CircleBorder(),
              onTap: openSearch,
              child: Container(
                width: 48,
                height: 48,
                decoration: BoxDecoration(color: keyColor, shape: BoxShape.circle),
                child: Icon(Icons.search, color: Palette.header),
              ),
            ),
          ),
        ),
        const SizedBox(width: 8),
        if (host.friends.isEmpty)
          Center(
            child: TextButton(onPressed: host.sharing, child: Text(Pure.mapWord('nobody'), style: TextStyle(color: Palette.muted))),
          ),
        if (_mine() case final mine?) mine,
        for (final f in host.friends) _head(f),
      ]);

  /// A face with a name under it, as many to a thumb's width as fit.
  /// [doing] too, if it's short enough to be read there.
  Widget _under(Widget face, String name, {String? doing}) => SizedBox(
        width: _column,
        child: Column(mainAxisAlignment: MainAxisAlignment.center, children: [
          face,
          const SizedBox(height: 3),
          Text(name, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.text, fontSize: 12, height: 1.15, fontWeight: FontWeight.w600)),
          // Empty too, so the faces stand in a line.
          Text(_cut(doing ?? ''), maxLines: 1, softWrap: false, style: _small),
        ]),
      );

  /// A face's column, and the gap between two people's words.
  static const _column = 72.0, _gap = 4.0;

  /// Set close, so "Around here" and "Out of reach" fit whole.
  TextStyle get _small => TextStyle(color: Palette.muted, fontSize: 11, height: 1.15, letterSpacing: 0);

  /// As many whole words as there's room for; where not one fits, or the
  /// language puts no spaces between them, as many letters.
  String _cut(String text) {
    final size = MediaQuery.textScalerOf(context), style = DefaultTextStyle.of(context).style.merge(_small);
    bool fits(String t) {
      final p = TextPainter(text: TextSpan(text: t, style: style), textScaler: size, textDirection: TextDirection.ltr, maxLines: 1)..layout();
      final fits = p.width <= _column - _gap;
      p.dispose();
      return fits;
    }

    if (fits(text)) return text;
    final words = text.split(' ');
    for (var n = words.length - 1; n > 0; n--) {
      final less = '${words.take(n).join(' ')}…';
      if (fits(less)) return less;
    }
    final letters = text.characters;
    for (var n = letters.length - 1; n > 0; n--) {
      final less = '${letters.take(n).toString().trimRight()}…';
      if (fits(less)) return less;
    }
    return '';
  }

  /// A friend, with a mark for what they're doing.
  Widget _head(MapFriend f) {
    return Semantics(
      button: true,
      label: Pure.said([f.name, f.line]),
      excludeSemantics: true,
      onTap: () => host.select(f.aci),
      child: InkWell(
        key: ValueKey('map-strip-${f.aci}'),
        borderRadius: BorderRadius.circular(16),
        onTap: () => host.select(f.aci),
        child: _under(
            Stack(clipBehavior: Clip.none, children: [
              IgnorePointer(child: host.face(f.aci, f.name, 44, ring: ringColor(f.json))),
              Positioned(right: -5, bottom: -2, child: MapDoing(f)),
            ]),
            f.name,
            doing: switch (rowOf(f.json['status'])) { final s? => briefly(s), _ => null }),
      ),
    );
  }

  /// Our own last 24 hours, before the friends.
  Widget? _mine() {
    final s = rowsOf(host.view['stories']).where((s) => s['aci'] == null).firstOrNull;
    if (s == null || (s['count'] as int? ?? 0) == 0) return null;
    return Semantics(
      button: true,
      label: playOf(host).word('your_story') ?? s['name'] as String,
      excludeSemantics: true,
      onTap: () => openStory(context, host, null),
      child: InkWell(
        key: const ValueKey('map-story-mine'),
        borderRadius: BorderRadius.circular(16),
        onTap: () => openStory(context, host, null),
        child: _under(StoryRing(story: s, size: 44, gap: 0.5, width: 2, child: faceOn(host)('', s['name'] as String, 44)), Pure.mapWord('you')),
      ),
    );
  }

  Widget _box() => Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 5),
        child: TextField(
          key: const ValueKey('map-search'),
          controller: _text,
          focusNode: _focus,
          onChanged: _ask,
          onTap: () => _go(_high),
          textInputAction: TextInputAction.search,
          style: TextStyle(color: Palette.text, fontSize: 15),
          decoration: InputDecoration(
            hintText: Pure.mapWord('search'),
            hintStyle: TextStyle(color: Palette.muted),
            prefixIcon: Icon(Icons.search, color: Palette.muted),
            filled: true,
            fillColor: keyColor,
            isDense: true,
            contentPadding: const EdgeInsets.symmetric(vertical: 13),
            border: OutlineInputBorder(borderRadius: BorderRadius.circular(24), borderSide: BorderSide.none),
          ),
        ),
      );

  Widget _heading(String word) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
        child: Text(Pure.mapWord(word), style: TextStyle(color: Palette.muted, fontSize: 13, fontWeight: FontWeight.w700)),
      );

  Widget _friend(MapFriend f) => ListTile(
        key: ValueKey('map-row-${f.aci}'),
        leading: host.face(f.aci, f.name, 44, ring: ringColor(f.json)),
        title: Text(f.name, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700)),
        subtitle: MapStatus(friend: f, at: MapStatusAt.row),
        onTap: () => _pick(() => host.select(f.aci)),
      );

  Widget _place(String name, String? kind, String line, double lat, double lon) => ListTile(
        leading: CircleAvatar(
          radius: 22,
          backgroundColor: keyColor,
          child: Icon(switch (kind) { 'home' => Icons.home_outlined, 'work' => Icons.work_outline, _ => Icons.place_outlined }, color: Palette.header),
        ),
        title: Text(name, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
        subtitle: line.isEmpty ? null : Text(line, style: TextStyle(color: Palette.muted, fontSize: 12.5)),
        onTap: () => _pick(() => widget.onPlace(lat, lon)),
      );

  List<Widget> _rows() {
    double n(Json j, String k) => (j[k] as num).toDouble();
    final rows = <Widget>[];
    if (_query.trim().isEmpty) {
      if (host.friends.isEmpty) {
        rows.add(ListTile(
          title: Text(Pure.mapWord('nobody'), style: TextStyle(color: Palette.header)),
          subtitle: Text(Pure.mapWord('invite'), style: TextStyle(color: Palette.muted)),
          onTap: () => _pick(host.sharing),
        ));
      }
      rows.addAll(host.friends.map(_friend));
      final places = ((host.view['places'] as List?) ?? const []).cast<Json>();
      if (places.isNotEmpty) rows.add(_heading('your_places'));
      rows.addAll([for (final p in places) _place(p['said'] as String, p['kind'] as String?, '', n(p, 'lat'), n(p, 'lon'))]);
    } else if (_found.isEmpty) {
      rows.add(Padding(padding: const EdgeInsets.all(16), child: Text(Pure.mapWord('none'), style: TextStyle(color: Palette.muted))));
    } else {
      final friends = {for (final f in host.friends) f.aci: f};
      for (final r in _found) {
        if (r['kind'] == 'friend') {
          if (friends[r['id']] case final f?) rows.add(_friend(f));
        } else {
          rows.add(_place(r['name'] as String, r['place'] as String?, r['line'] as String? ?? '', n(r, 'lat'), n(r, 'lon')));
        }
      }
    }
    return [SliverList.list(children: rows)];
  }
}
