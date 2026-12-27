// A friend's card on the map: who, what they're doing, how far, and the
// things to do about it under a thumb. It stays while the map follows
// them; a swipe goes to the next friend, up opens the rest of it (the
// wheel, the other buttons, their page), down closes it.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show CustomSemanticsAction;
import 'package:flutter/services.dart';

import 'enter_key.dart';
import 'map_host.dart';
import 'map_pins.dart' show MapBattery;
import 'map_play/on_map.dart' show playOf;
import 'map_play/pins.dart' show keyColor;
import 'map_slot_actions.dart';
import 'map_slot_more.dart';
import 'map_slot_status.dart';
import 'pure.dart';
import 'theme.dart';

/// What the sheet and the cards lie on: the whole width, up from the
/// bottom, clear of the phone's bar and the keyboard.
class MapPanel extends StatelessWidget {
  const MapPanel({super.key, required this.child, this.grab = true});
  final Widget child;
  final bool grab;

  @override
  Widget build(BuildContext context) {
    final keys = MediaQuery.viewInsetsOf(context).bottom, bar = MediaQuery.paddingOf(context).bottom;
    return Material(
      color: Palette.modal,
      elevation: 12,
      shape: RoundedRectangleBorder(
          borderRadius: const BorderRadius.vertical(top: Radius.circular(24)), side: BorderSide(color: Palette.outline ?? Colors.transparent)),
      clipBehavior: Clip.antiAlias,
      child: Padding(
        padding: EdgeInsets.only(bottom: keys > 0 ? keys : bar),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [if (grab) const MapGrabber(), child]),
      ),
    );
  }
}

class MapGrabber extends StatelessWidget {
  const MapGrabber({super.key});
  @override
  Widget build(BuildContext context) => SizedBox(
        height: 18,
        child: Center(
          child: Container(width: 36, height: 4, decoration: BoxDecoration(color: Palette.faint, borderRadius: BorderRadius.circular(2))),
        ),
      );
}

class MapCard extends StatefulWidget {
  const MapCard({super.key, required this.host, required this.friend, required this.onStep});
  final MapHost host;
  final MapFriend friend;

  /// The next friend (1) or the one before (-1).
  final void Function(int by) onStep;

  @override
  State<MapCard> createState() => _MapCardState();
}

class _MapCardState extends State<MapCard> {
  double _dx = 0, _dy = 0;
  bool _dragging = false;

  /// Which side the next one comes in from.
  int _from = 1;

  @override
  Widget build(BuildContext context) {
    final host = widget.host, f = widget.friend;
    final several = host.friends.length > 1, still = MediaQuery.disableAnimationsOf(context);
    void step(int by) {
      _from = by;
      unawaited(HapticFeedback.selectionClick());
      widget.onStep(by);
    }

    return GestureDetector(
      onHorizontalDragUpdate: !several ? null : (d) => setState(() {
                _dragging = true;
                _dx += d.delta.dx;
              }),
      onHorizontalDragEnd: !several
          ? null
          : (d) {
              final v = d.primaryVelocity ?? 0;
              final by = v < -300 || (v <= 300 && _dx < -90)
                  ? 1
                  : v > 300 || _dx > 90
                      ? -1
                      : 0;
              setState(() {
                _dragging = false;
                _dx = 0;
              });
              if (by != 0) step(by);
            },
      onVerticalDragStart: (_) => _dy = 0,
      onVerticalDragUpdate: (d) => _dy += d.delta.dy,
      onVerticalDragEnd: (d) {
        // A flick, or as far as means it, however slowly.
        final v = (d.primaryVelocity ?? 0).abs() > 250 ? d.primaryVelocity! : _dy;
        final wheel = playOf(host).wheelOf, up = wheel.value == f.aci;
        if (v.abs() < 48) return;
        unawaited(HapticFeedback.selectionClick());
        if (v < 0) {
          up ? showMapMore(context, host, f.aci) : wheel.value = f.aci;
        } else {
          up ? wheel.value = null : host.select(null);
        }
      },
      child: MapPanel(
        child: AnimatedContainer(
          duration: _dragging || still ? Duration.zero : const Duration(milliseconds: 200),
          curve: Curves.easeOut,
          transform: Matrix4.translationValues(_dx, 0, 0),
          child: AnimatedSwitcher(
            duration: still ? Duration.zero : const Duration(milliseconds: 220),
            switchInCurve: Curves.easeOut,
            layoutBuilder: (now, before) => now ?? const SizedBox.shrink(),
            transitionBuilder: (child, a) => SlideTransition(
                position: Tween(begin: Offset(_from * 0.35, 0), end: Offset.zero).animate(a), child: FadeTransition(opacity: a, child: child)),
            child: ValueListenableBuilder(
              key: ValueKey('map-card-${f.aci}'),
              valueListenable: playOf(host).wheelOf,
              builder: (context, wheel, _) {
                final face = _Face(host: host, friend: f, onStep: several ? step : null, up: wheel == f.aci);
                return still
                    ? face
                    : AnimatedSize(duration: const Duration(milliseconds: 240), curve: Curves.easeOutCubic, alignment: Alignment.topCenter, child: face);
              },
            ),
          ),
        ),
      ),
    );
  }
}

class _Face extends StatelessWidget {
  const _Face({required this.host, required this.friend, required this.onStep, required this.up});
  final MapHost host;
  final MapFriend friend;
  final void Function(int by)? onStep;

  /// Pulled up: all of it.
  final bool up;

  @override
  Widget build(BuildContext context) {
    final f = friend, battery = f.look['battery'] as Map?;
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
      child: Column(mainAxisSize: MainAxisSize.min, children: [
        Semantics(
          container: true,
          customSemanticsActions: {
            if (onStep case final step?) ...{
              CustomSemanticsAction(label: Pure.mapWord('next')): () => step(1),
              CustomSemanticsAction(label: Pure.mapWord('previous')): () => step(-1),
            },
          },
          child: InkWell(
            key: const ValueKey('map-card-more'),
            borderRadius: BorderRadius.circular(16),
            onTap: () => playOf(host).wheelOf.value = up ? null : f.aci,
            child: Row(children: [
              host.face(f.aci, f.name, 56, ring: ringColor(f.json)),
              const SizedBox(width: 12),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                  Row(children: [
                    Flexible(
                        child: Text(f.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header, fontSize: 19, fontWeight: FontWeight.w800))),
                    if (battery != null) Padding(padding: const EdgeInsets.only(left: 8), child: MapBattery(battery)),
                  ]),
                  MapStatus(friend: f, at: MapStatusAt.card),
                ]),
              ),
              Icon(up ? Icons.expand_more : Icons.expand_less, color: Palette.muted, semanticLabel: Pure.mapWord('more')),
              IconButton(tooltip: Pure.mapWord('close'), icon: const Icon(Icons.close), color: Palette.muted, onPressed: () => host.select(null)),
            ]),
          ),
        ),
        const SizedBox(height: 10),
        _Message(host: host, friend: f),
        const SizedBox(height: 10),
        MapThrow(host: host, friend: f),
        if (up) ...[
          const SizedBox(height: 10),
          MapActions(host: host, friend: f),
          ListTile(
            key: const ValueKey('map-card-page'),
            contentPadding: const EdgeInsets.symmetric(horizontal: 4),
            title: Text(Pure.mapWord('more'), style: TextStyle(color: Palette.header, fontSize: 15, fontWeight: FontWeight.w600)),
            trailing: Icon(Icons.chevron_right, color: Palette.muted),
            onTap: () => showMapMore(context, host, f.aci),
          ),
        ],
      ]),
    );
  }
}

/// Write to them without leaving the map; it goes to their 1:1 chat.
class _Message extends StatefulWidget {
  const _Message({required this.host, required this.friend});
  final MapHost host;
  final MapFriend friend;
  @override
  State<_Message> createState() => _MessageState();
}

class _MessageState extends State<_Message> {
  final _text = TextEditingController();
  final _focus = FocusNode();
  late final Map<String, dynamic> _words = Pure.mapMessageWords(widget.friend.name);
  bool _sending = false;

  EnterKey get _enter => widget.host.src.enterKey;

  @override
  void initState() {
    super.initState();
    _focus.onKeyEvent = _enter.keys(_text, _send);
  }

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final text = _text.text.trim();
    if (text.isEmpty || _sending) return;
    setState(() => _sending = true);
    final src = widget.host.src;
    try {
      final chat = await src.call('open_dm', {'member': widget.friend.aci});
      await src.call('start_text', {'group': chat, 'text': text});
      unawaited(HapticFeedback.lightImpact());
      widget.host.say(_words['sent'] as String);
      if (mounted) {
        _text.clear();
        _focus.unfocus();
      }
    } catch (e) {
      // What was typed stays.
      widget.host.say('$e');
    }
    if (mounted) setState(() => _sending = false);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: Listenable.merge([_text, _focus]),
        // Until it's written in, a swipe across it is the card's.
        builder: (context, _) => GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: _focus.requestFocus,
          excludeFromSemantics: true,
          // (A screen reader presses the box itself.)
          child: AbsorbPointer(absorbing: !_focus.hasFocus && _text.text.isEmpty && !MediaQuery.accessibleNavigationOf(context), child: _field()),
        ),
      );

  Widget _field() => TextField(
          key: const ValueKey('map-message'),
          controller: _text,
          focusNode: _focus,
          minLines: 1,
          maxLines: 3,
          textCapitalization: TextCapitalization.sentences,
          keyboardType: TextInputType.multiline,
          textInputAction: _enter.action,
          onSubmitted: (_) => _send(),
          style: TextStyle(color: Palette.text, fontSize: 15),
          decoration: InputDecoration(
            hintText: _words['hint'] as String,
            hintStyle: TextStyle(color: Palette.muted),
            filled: true,
            fillColor: keyColor,
            isDense: true,
            contentPadding: const EdgeInsets.fromLTRB(18, 13, 8, 13),
            border: OutlineInputBorder(borderRadius: BorderRadius.circular(24), borderSide: BorderSide.none),
            suffixIcon: _text.text.trim().isEmpty
                ? null
                : IconButton(tooltip: Pure.mapWord('message'), icon: const Icon(Icons.send_rounded), color: Palette.accent, onPressed: _sending ? null : _send),
          ),
      );
}
