// Our rules by place and by closeness (core's friend_map/gates.rs): their
// page in the map's settings, their part of someone's share editor, and what
// to choose before a trip they'd hide part of. Core has the words and says
// what holds.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'map_extras.dart' show MapFace, MapHeading;
import 'map_host.dart';
import 'map_play/play.dart' show rowOf, rowsOf;
import 'people_picker.dart';
import 'store.dart' show Json;
import 'theme.dart';

Text _note(String? text, {Color? color}) => Text(text ?? '', style: TextStyle(color: color ?? Palette.muted, fontSize: 12.5));

/// Core's choices ({id, label, chosen}) in a row.
class MapChoices extends StatelessWidget {
  const MapChoices({super.key, required this.name, required this.choices, required this.pick});
  final String name;
  final List<Json> choices;
  final void Function(String id) pick;

  @override
  Widget build(BuildContext context) => Wrap(spacing: 8, runSpacing: 4, children: [
        for (final c in choices)
          ChoiceChip(
              key: ValueKey('$name-${c['id']}'),
              label: Text(c['label'] as String),
              showCheckmark: false,
              selected: c['chosen'] == true,
              onSelected: (_) => pick(c['id'] as String)),
      ]);
}

/// Someone's rules in their share editor, from `map_person_rules`.
class PersonRules extends StatelessWidget {
  const PersonRules({super.key, required this.rules, required this.choose});
  final Json rules;

  /// {close} or {city}, as chosen.
  final void Function(Map<String, dynamic> change) choose;

  @override
  Widget build(BuildContext context) {
    final close = rowOf(rules['close']), city = rowOf(rules['city']);
    if (rules['shown'] != true || close == null || city == null) return const SizedBox.shrink();
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      SwitchListTile(
        key: const ValueKey('share-close'),
        contentPadding: EdgeInsets.zero,
        title: Text(close['label'] as String, style: TextStyle(color: Palette.text, fontSize: 14)),
        subtitle: _note(close['note'] as String?),
        value: close['on'] == true,
        onChanged: (on) => choose({'close': on}),
      ),
      if (rules['city_shown'] == true) ...[
        const SizedBox(height: 4),
        Text(city['label'] as String, style: TextStyle(color: Palette.text, fontSize: 14)),
        const SizedBox(height: 4),
        MapChoices(name: 'share-city', choices: rowsOf(city['choices']), pick: (id) => choose({'city': id})),
        const SizedBox(height: 4),
        _note(city['note'] as String?),
      ],
      if (rules['now'] case final String now)
        Padding(key: const ValueKey('share-rule-now'), padding: const EdgeInsets.only(top: 8), child: _note(now, color: Palette.header)),
    ]);
  }
}

/// Before setting out: whether to show those our rules hold it from the
/// whole way. False when there's nothing to ask; null: don't set out.
Future<bool?> askTripRules(BuildContext context, MapSource src, Map<String, dynamic> dest, Set<String> to) async {
  final ask = rowOf(await src.call('map_trip_ask', {'dest': dest, 'to': to.toList()}));
  if (ask == null) return false;
  if (!context.mounted) return null;
  return showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      scrollable: true,
      title: Text(ask['title'] as String),
      content: Text(ask['text'] as String),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx), child: Text(ask['cancel'] as String)),
        TextButton(key: const ValueKey('map-trip-open'), onPressed: () => Navigator.pop(ctx, true), child: Text(ask['open'] as String)),
        FilledButton(key: const ValueKey('map-trip-keep'), onPressed: () => Navigator.pop(ctx, false), child: Text(ask['keep'] as String)),
      ],
    ),
  );
}

class GatesScreen extends StatefulWidget {
  const GatesScreen({super.key, required this.source});
  final MapSource source;
  @override
  State<GatesScreen> createState() => _GatesScreenState();
}

class _GatesScreenState extends State<GatesScreen> {
  Json? gates;
  Json words = const {};
  Timer? _tick;

  @override
  void initState() {
    super.initState();
    unawaited(_reload());
    // Another of our devices may change them.
    _tick = Timer.periodic(const Duration(seconds: 3), (_) => _reload());
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

  Future<void> _reload() async {
    try {
      final v = rowOf(rowOf(await widget.source.call('map_view'))?['view']);
      if (v != null && mounted) {
        setState(() {
          gates = rowOf(v['gates']);
          words = rowOf(v['pick_words']) ?? const {};
        });
      }
    } catch (_) {}
  }

  Future<void> _set(String method, Map<String, dynamic> params) async {
    try {
      await widget.source.call(method, params);
    } catch (e) {
      if (mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('$e')));
    }
    await _reload();
  }

  void _choose() {
    final to = {for (final p in rowsOf(gates?['close'])) p['aci'] as String};
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, set) => SafeArea(
          child: SingleChildScrollView(
            // Above the keyboard.
            padding: EdgeInsets.only(top: 16, bottom: 16 + MediaQuery.viewInsetsOf(ctx).bottom),
            child: PeoplePicker(
              hint: words['search'] as String? ?? '',
              empty: words['empty'] as String? ?? '',
              find: (q) async => rowsOf(await widget.source.call('map_tick', {'for': 'close', 'query': q, 'ticked': to.toList()})),
              face: (p) => MapFace(source: widget.source, aci: p['aci'] as String, name: p['name'] as String? ?? ''),
              picked: to,
              maxHeight: 360,
              onTap: (p) {
                final aci = p['aci'] as String, on = !to.remove(aci);
                if (on) to.add(aci);
                set(() {});
                _set('map_close', {'aci': aci, 'on': on});
              },
            ),
          ),
        ),
      ),
    );
  }

  static IconData _icon(Object? kind) => switch (kind) { 'home' => Icons.home_outlined, 'work' => Icons.work_outline, _ => Icons.place_outlined };

  @override
  Widget build(BuildContext context) {
    final g = gates, close = rowsOf(g?['close']), areas = rowsOf(g?['areas']), city = rowOf(g?['city']);
    Widget pad(Widget w, {double top = 0}) => Padding(padding: EdgeInsets.fromLTRB(16, top, 16, 4), child: w);
    return Scaffold(
      backgroundColor: Palette.chat,
      appBar: AppBar(
          title: FittedBox(fit: BoxFit.scaleDown, alignment: Alignment.centerLeft, child: Text(g?['title'] as String? ?? ''))),
      body: g == null
          ? const SizedBox.shrink()
          : ListView(padding: const EdgeInsets.only(top: 8, bottom: 24), children: [
              pad(_note(g['intro'] as String?)),
              if (g['note'] case final String n) pad(_note(n, color: Palette.header), top: 8),
              MapHeading(g['close_title'] as String? ?? ''),
              pad(_note(g['close_note'] as String?)),
              if (close.isEmpty) pad(_note(g['close_nobody'] as String?)),
              for (final p in close)
                ListTile(
                  key: ValueKey('map-close-${p['aci']}'),
                  leading: MapFace(source: widget.source, aci: p['aci'] as String, name: p['name'] as String? ?? ''),
                  title: Text(p['name'] as String? ?? '', style: TextStyle(color: Palette.text)),
                ),
              pad(Align(
                  alignment: Alignment.centerLeft,
                  child: OutlinedButton(key: const ValueKey('map-close-add'), onPressed: _choose, child: Text(g['close_add'] as String? ?? '')))),
              MapHeading(g['areas_title'] as String? ?? ''),
              pad(_note(g['areas_note'] as String?)),
              if (areas.isEmpty) pad(_note(g['areas_empty'] as String?)),
              for (final (i, a) in areas.indexed) pad(_area(i, a, g['size_label'] as String? ?? ''), top: 8),
              if (city != null) ...[
                MapHeading(city['label'] as String? ?? ''),
                pad(_note(g['city_for'] as String?)),
                pad(MapChoices(name: 'map-city', choices: rowsOf(city['choices']), pick: (id) => _set('map_city', {'show': id}))),
                pad(_note(city['note'] as String?)),
              ],
            ]),
    );
  }

  Widget _area(int i, Json a, String sizeLabel) {
    final spot = a['id'] != null ? {'area': a['id']} : {'place': a['place']};
    final sizes = rowsOf(a['sizes']);
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Row(children: [
        Icon(_icon(a['kind']), size: 20, color: Palette.muted),
        const SizedBox(width: 10),
        Expanded(child: Text(a['name'] as String? ?? '', style: TextStyle(color: Palette.header))),
      ]),
      const SizedBox(height: 4),
      MapChoices(name: 'map-area-$i', choices: rowsOf(a['choices']), pick: (id) => _set('map_area', {'spot': spot, 'show': id})),
      if (sizes.isNotEmpty)
        Wrap(spacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
          _note(sizeLabel),
          for (final s in sizes)
            ChoiceChip(
                key: ValueKey('map-area-$i-size-${s['radius_m']}'),
                label: Text(s['label'] as String),
                showCheckmark: false,
                selected: s['chosen'] == true,
                onSelected: (_) => _set('map_area', {'spot': spot, 'show': a['show'], 'radius_m': s['radius_m']})),
        ]),
    ]);
  }
}
