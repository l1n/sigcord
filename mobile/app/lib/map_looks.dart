// The map's colours: guild_map's palettes, and the one chosen on this phone
// (docs/design/friend-map.md, Map colours).

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'map_draw.dart' show MapLook, land;
import 'map_host.dart' show MapSource;
import 'pure.dart';
import 'store.dart' show Json;
import 'theme.dart';

class MapLooks extends ChangeNotifier {
  MapLooks._(this._src) {
    unawaited(_ask());
  }

  static final _of = Expando<MapLooks>();
  static MapLooks of(MapSource src) => _of[src] ??= MapLooks._(src);

  final MapSource _src;
  List<Json> _all = const [];
  List<String> _auto = const [];
  String chosen = 'auto';
  final _made = <String, MapLook>{};

  /// What there is to choose, "auto" first: (id, its words).
  List<(String, String)> get choices => [('auto', Pure.mapWord('colours_auto')), for (final p in _all) (p['id'] as String, p['label'] as String)];

  Future<void> _ask([Map<String, dynamic> params = const {}]) async {
    try {
      final r = (await _src.call('map_look', params) as Map).cast<String, dynamic>();
      _all = (r['palettes'] as List? ?? const []).cast<Json>();
      _auto = (r['auto'] as List? ?? const []).cast<String>();
      chosen = r['chosen'] as String? ?? 'auto';
      notifyListeners();
    } catch (_) {}
  }

  Future<void> choose(String id) => _ask({'choose': id});

  /// A choice as it shows on the app's theme now.
  MapLook look(String choice) {
    final dark = Palette.current.dark;
    final id = choice == 'auto' && _auto.length == 2 ? _auto[dark ? 1 : 0] : choice;
    return _made[id] ??= _make(id) ?? const MapLook.day();
  }

  MapLook? _make(String id) {
    final p = _all.where((p) => p['id'] == id).firstOrNull;
    if (p == null) return null;
    final colors = {for (final c in (p['colors'] as List).cast<List>()) c[0] as int: c[1] as int};
    return colors.isEmpty ? const MapLook.day() : MapLook(colors, dark: p['dark'] == true);
  }

  MapLook get now => _all.isEmpty ? const MapLook.day() : look(chosen);
}

/// The palettes, each a little street corner in its own colours.
class MapColours extends StatelessWidget {
  const MapColours({super.key, required this.src});
  final MapSource src;

  @override
  Widget build(BuildContext context) {
    final looks = MapLooks.of(src);
    return ListenableBuilder(
      listenable: looks,
      builder: (context, _) => SizedBox(
        // The swatch, its edges and a word of any size.
        height: 74 + MediaQuery.textScalerOf(context).scale(12) * 1.6,
        child: ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 12), children: [
          for (final (id, words) in looks.choices)
            Semantics(
              button: true,
              selected: id == looks.chosen,
              label: words,
              excludeSemantics: true,
              onTap: () => unawaited(looks.choose(id)),
              child: InkWell(
                key: ValueKey('map-colours-$id'),
                borderRadius: BorderRadius.circular(16),
                onTap: () {
                  unawaited(HapticFeedback.selectionClick());
                  unawaited(looks.choose(id));
                },
                child: Padding(
                  padding: const EdgeInsets.all(4),
                  child: Column(children: [
                    Container(
                      width: 64,
                      height: 60,
                      padding: const EdgeInsets.all(3),
                      decoration: BoxDecoration(
                          borderRadius: BorderRadius.circular(16), border: Border.all(width: 2.5, color: id == looks.chosen ? Palette.accent : Colors.transparent)),
                      child: ClipRRect(borderRadius: BorderRadius.circular(11), child: CustomPaint(painter: _Swatch(looks.look(id)))),
                    ),
                    const SizedBox(height: 4),
                    Text(words, style: TextStyle(color: id == looks.chosen ? Palette.header : Palette.muted, fontSize: 12, fontWeight: FontWeight.w600)),
                  ]),
                ),
              ),
            ),
        ]),
      ),
    );
  }
}

class _Swatch extends CustomPainter {
  _Swatch(this.look);
  final MapLook look;

  @override
  void paint(Canvas canvas, Size s) {
    Color c(int rgb) => look.of(Color(0xFF000000 | rgb));
    final all = Offset.zero & s;
    canvas.drawRect(all, Paint()..color = look.of(land));
    // A bay, a park, and the streets between (guild_map::style's colours).
    canvas.drawOval(Rect.fromLTWH(-s.width * 0.35, -s.height * 0.45, s.width * 0.95, s.height * 0.85), Paint()..color = c(0x9DD0EE));
    canvas.drawRRect(RRect.fromRectAndRadius(Rect.fromLTWH(s.width * 0.58, s.height * 0.62, s.width, s.height), const Radius.circular(6)), Paint()..color = c(0xC3E6A6));
    void road(Offset a, Offset b, int edge, int fill, double w) {
      canvas.drawLine(a, b, Paint()..color = c(edge)..strokeWidth = w + 1.6);
      canvas.drawLine(a, b, Paint()..color = c(fill)..strokeWidth = w);
    }

    road(Offset(s.width * 0.3, s.height), Offset(s.width * 0.72, 0), 0xE0D5C3, 0xFFFFFE, 5);
    road(Offset(0, s.height * 0.56), Offset(s.width, s.height * 0.44), 0xE6C987, 0xFFE7A3, 5.5);
  }

  @override
  bool shouldRepaint(_Swatch old) => !identical(old.look, look);
}
