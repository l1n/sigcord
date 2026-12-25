// The playful half of the friend map, held in one place for as long as the
// map (or the app, for what arrives elsewhere) is open: what we throw, what
// friends throw at us, and which of it has been shown. Core counts, sends
// and words it all (docs/design/friend-map.md, What the screens read); this
// turns its answers into things in the air and in the hand.

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../map_host.dart' show MapSource, MapSourceStore;
import '../store.dart' show Json;
import 'burst_fx.dart';
import 'feel.dart';

/// What we need of the map we're on.
class PlayHost {
  const PlayHost({required this.src, required this.pinAt, required this.say, required this.reload});
  final MapSource src;

  /// Where a friend's pin (null: ours) is, in the burst layer's own
  /// coordinates; null when it isn't on the map.
  final Offset? Function(String? aci) pinAt;

  /// Says something in the map's banner.
  final void Function(String text) say;
  final Future<void> Function() reload;
}

List<Json> rowsOf(Object? list) => ((list as List?) ?? const []).cast<Json>();
Json? rowOf(Object? map) => (map as Map?)?.cast<String, dynamic>();

/// Our own pin's key here; no friend's is empty.
const _me = '';

class MapPlay extends ChangeNotifier {
  MapPlay(this.host, {BurstFx? fx}) : fx = fx ?? BurstFx(sprites: Sprites(sticker: stickerBytes(host.src))) {
    this.fx.onLand = _struck;
  }
  final PlayHost host;
  final BurstFx fx;

  /// A Signal sticker's picture, from the open account.
  static Future<Uint8List?> Function(Json)? stickerBytes(MapSource src) => switch (src.store) {
        final store? => (st) {
            final pack = st['pack'] as Map;
            return store.image(pack['pack_id'] as String, pack['pack_key'] as String, st['sticker_id'] as int);
          },
        _ => null,
      };

  Json view = const {};

  /// Rows of [Incoming] swiped off, for as long as the map's open.
  final putAway = <String>{};
  void putRowAway(Iterable<String> keys) {
    putAway.addAll(keys);
    notifyListeners();
  }

  /// Whose big wheel is open: a drag up on their card opens it, or a held
  /// Buzz; at rest it's one row.
  final wheelOf = ValueNotifier<String?>(null);

  /// Shows a meeting, while the map's listening for one (ShakeToBump).
  void Function(Json event)? meet;

  /// Marks the layer things fly in, whose coordinates they go by.
  final layer = GlobalKey();
  RenderBox? get box => layer.currentContext?.findRenderObject() as RenderBox?;

  /// The word on a button of ours (`play_words`); without it there's no button.
  String? word(String key) => rowOf(view['play_words'])?[key] as String?;
  Json get rules => rowOf(view['burst_rules']) ?? const {};
  Duration get holdEvery => Duration(milliseconds: rules['hold_ms'] as int? ?? 150);
  Duration get pressFor => Duration(milliseconds: rules['press_ms'] as int? ?? 350);
  List<Json> get quick => rowsOf(rules['quick']);

  // ------------------------------------------------------------ pins giving

  final _hits = <String, ValueNotifier<int>>{};

  /// How often a pin has been hit: it gives way as this grows (PinGive).
  ValueNotifier<int> hits(String? aci) => _hits.putIfAbsent(aci ?? _me, () => ValueNotifier(0));
  void _struck(String pin) => hits(pin == _me ? null : pin).value++;

  /// Friends whose buzz is on now, both ways: their pin (or ours) hums.
  final humming = ValueNotifier<Set<String>>(const {});
  void _hum(String pin, bool on) {
    if (humming.value.contains(pin) == on) return;
    humming.value = on ? {...humming.value, pin} : ({...humming.value}..remove(pin));
  }

  // ------------------------------------------------------------- throwing

  Timer? _holding;
  String? _heldFor;
  bool _heldBuzz = false;

  /// What each friend is owed: taps core hasn't been told of yet. One call
  /// at a time to each; what's tapped meanwhile goes with the next.
  final _owed = <(String, String), int>{};
  final _telling = <(String, String)>{};
  final _over = <String>{};

  static Object artOf(Json? art) => art == null
      ? 'buzz'
      : art['sticker'] != null
          ? {'sticker': art['sticker']}
          : {'emoji': art['emoji']};

  /// One tap at [aci] with [art] (null: a buzz), from the finger at [from].
  void tap(String aci, Json? art, Offset from) {
    _over.remove(aci);
    if (art == null) {
      Feel.tap(0.9);
      hits(aci).value++;
    } else {
      fx.toss(art, pin: aci, start: from, to: () => host.pinAt(aci));
    }
    unawaited(_tell(aci, art, 1));
  }

  /// Held: one more every `hold_ms`, until [letGo] or the burst is `full`.
  void hold(String aci, Json? art, Offset from) {
    letGo();
    _heldFor = aci;
    _heldBuzz = art == null;
    if (art == null) {
      Feel.hum(most: holdEvery * (rules['most'] as int? ?? 200));
      _hum(aci, true);
    }
    void more() {
      if (_over.contains(aci)) return letGo();
      if (art == null) {
        hits(aci).value++;
        unawaited(_tell(aci, null, 1));
      } else {
        tap(aci, art, from);
      }
    }

    _over.remove(aci);
    more();
    _holding = Timer.periodic(holdEvery, (_) => more());
  }

  void letGo() {
    _holding?.cancel();
    _holding = null;
    final aci = _heldFor;
    if (aci == null) return;
    _heldFor = null;
    if (_heldBuzz) {
      Feel.still();
      _hum(aci, false);
    }
    // After what's still being said, or it would come before it.
    _ending.add(aci);
    _endIfTold(aci);
  }

  final _ending = <String>{};
  void _endIfTold(String aci) {
    if (!_ending.contains(aci) || _telling.any((k) => k.$1 == aci)) return;
    _ending.remove(aci);
    host.src.call('map_burst_end', {'aci': aci}).catchError((_) => null);
  }

  Future<void> _tell(String aci, Json? art, int taps) async {
    final key = (aci, art == null ? '' : Sprites.keyOf(art));
    _owed.update(key, (n) => n + taps, ifAbsent: () => taps);
    if (!_telling.add(key)) return;
    try {
      while ((_owed[key] ?? 0) > 0) {
        final n = _owed.remove(key)!;
        final b = await host.src.call('map_burst', {'aci': aci, 'art': artOf(art), 'taps': n});
        if (b is Map && b['full'] == true) _over.add(aci);
      }
    } catch (e) {
      // Refused, in core's words: say it once, and stop a hold.
      _owed.remove(key);
      _over.add(aci);
      host.say('$e');
    } finally {
      _telling.remove(key);
      _endIfTold(aci);
    }
  }

  // ------------------------------------------------------------ receiving

  /// How much of each friend's burst has been shown, by (who, which).
  final _shown = <(String, int), int>{};
  final _rain = <Timer>{};

  /// The map's view, each time it's read.
  void update(Json v) {
    view = v;
    final theirs = rowsOf(v['bursts']).where((b) => b['mine'] != true).toList();
    final buzzing = <String>{};
    for (final b in theirs) {
      final aci = b['aci'] as String, key = (aci, b['id'] as int), count = b['count'] as int;
      final more = count - (_shown[key] ?? 0);
      final buzz = b['kind'] == 'buzz';
      if (buzz && b['going'] == true) buzzing.add(aci);
      if (more <= 0) continue;
      _shown[key] = count;
      buzz ? _buzzed(more) : _rainFrom(aci, rowOf(b['art']) ?? const {}, more);
    }
    _shown.removeWhere((k, _) => !theirs.any((b) => b['aci'] == k.$1 && b['id'] == k.$2));
    // A friend's hold is felt for as long as it goes on.
    if (buzzing.isNotEmpty && !_theirHum) {
      _theirHum = true;
      Feel.hum(most: const Duration(seconds: 30), from: true);
    } else if (buzzing.isEmpty && _theirHum) {
      _theirHum = false;
      if (_heldFor == null) Feel.still();
    }
    _hum(_me, buzzing.isNotEmpty);
    notifyListeners();
  }

  bool _theirHum = false;

  void _buzzed(int more) {
    hits(null).value++;
    if (!_theirHum) Feel.tap(0.9, from: true);
  }

  /// What came since we last looked, spread over about as long, so it
  /// arrives as it was thrown and not in a clump.
  void _rainFrom(String aci, Json art, int more) {
    const over = 1400;
    final gap = (over / more).clamp(16, 140).round();
    void one() => fx.toss(art, pin: _me, start: host.pinAt(aci) ?? _edge, to: () => host.pinAt(null) ?? _middle, from: true);
    one();
    for (var i = 1; i < more; i++) {
      late final Timer t;
      t = Timer(Duration(milliseconds: gap * i), () {
        _rain.remove(t);
        one();
      });
      _rain.add(t);
    }
  }

  /// The layer's size, as it was last laid out: for a pin that isn't shown.
  Size area = Size.zero;
  Offset get _edge => Offset(area.width / 2, 0);
  Offset get _middle => area.center(Offset.zero);

  @override
  void dispose() {
    letGo();
    if (_theirHum) Feel.still();
    for (final t in _rain) {
      t.cancel();
    }
    fx.dispose();
    fx.sprites.dispose();
    humming.dispose();
    wheelOf.dispose();
    for (final h in _hits.values) {
      h.dispose();
    }
    super.dispose();
  }
}
