// A friend's burst while the app is open somewhere other than the map: their
// face comes down at the top of whatever is on screen, and what they throw
// flies out of it. It takes no touches but on its own chip, and goes once
// the burst is over. (With the app away there's one notification instead:
// friend_map.dart, FriendMapHub.)

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../map_host.dart' show MapSource;
import '../pictures.dart';
import '../store.dart' show Json;
import '../theme.dart';
import 'burst_fx.dart';
import 'incoming.dart';
import 'play.dart';

class AwayBursts {
  AwayBursts(this.src, this.overlay);
  final MapSource src;

  /// The app's own, over every screen.
  final OverlayState? Function() overlay;
  OverlayEntry? _entry;

  /// One came or grew.
  void came() {
    if (_entry != null) return;
    final o = overlay();
    if (o == null) return;
    late final OverlayEntry e;
    e = OverlayEntry(
        builder: (_) => AwayBurst(src: src, done: () {
              if (_entry != e) return;
              _entry = null;
              e.remove();
            }));
    _entry = e;
    o.insert(e);
  }

  void stop() {
    _entry?.remove();
    _entry = null;
  }
}

class AwayBurst extends StatefulWidget {
  const AwayBurst({super.key, required this.src, required this.done});
  final MapSource src;
  final VoidCallback done;
  @override
  State<AwayBurst> createState() => _AwayBurstState();
}

class _AwayBurstState extends State<AwayBurst> {
  late final MapPlay play = MapPlay(PlayHost(
    src: widget.src,
    // Theirs is the chip; ours the middle of the screen, a little down.
    pinAt: (aci) => aci == null ? Offset(play.area.width / 2, play.area.height * 0.55) : Offset(play.area.width / 2, MediaQuery.paddingOf(context).top + 40),
    say: (_) {},
    reload: _load,
  ));
  late final StreamSubscription<Json> _events;
  Timer? _poll;
  final _faces = <String, ImageProvider?>{};
  bool _done = false;

  @override
  void initState() {
    super.initState();
    _events = widget.src.events.where((e) => e['event'] == 'burst').listen((_) => _load());
    _poll = Timer.periodic(const Duration(milliseconds: 800), (_) => _load());
    unawaited(_load());
  }

  @override
  void dispose() {
    _events.cancel();
    _poll?.cancel();
    play.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final v = rowOf((await widget.src.call('map_view') as Map)['view']);
      if (!mounted || v == null) return;
      // Bursts only: an ask has its notification, with the answers on it.
      play.update({...v, 'asks': const <Json>[]});
      final theirs = rowsOf(v['bursts']).where((b) => b['mine'] != true);
      if (theirs.isEmpty && !play.fx.busy && !_done) {
        _done = true;
        widget.done();
      }
    } catch (_) {}
  }

  Widget _face(String aci, String name, double size) {
    if (!_faces.containsKey(aci)) {
      _faces[aci] = null;
      widget.src.avatar(aci).then((b) {
        if (b != null && mounted) setState(() => _faces[aci] = MemoryImage(b));
        // None yet: asked again next time it's drawn.
        if (b == null) _faces.remove(aci);
      }).catchError((_) {});
    }
    final p = _faces[aci];
    return CircleAvatar(
      radius: size / 2,
      backgroundColor: Palette.accent,
      backgroundImage: p == null ? null : filling(p, size, context),
      child: p == null
          ? Text(name.isEmpty ? '?' : name.characters.first.toUpperCase(), style: TextStyle(color: Palette.onAccent, fontSize: size * 0.42, fontWeight: FontWeight.bold))
          : null,
    );
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        play.area = box.biggest;
        return Material(
            type: MaterialType.transparency,
            child: Stack(children: [
          Positioned.fill(child: BurstLayer(fx: play.fx, bubble: Palette.modal, ink: Palette.header)),
          SafeArea(
            child: Align(
              alignment: Alignment.topCenter,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
                child: Incoming(play: play, face: _face, openShare: (_) {}),
              ),
            ),
          ),
        ]));
      });
}
