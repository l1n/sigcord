// What the friend map's parts are given: the screen they're on
// (friend_map.dart) and a friend. The parts others fill in, each in its
// own small file: map_slot_status.dart (a friend's line),
// map_slot_story_ring.dart (round their face), map_slot_actions.dart (the
// buttons on their card), map_slot_more.dart (their page),
// map_slot_bursts.dart (drawn over everything) and map_slot_settings.dart
// (the map's menu).

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'enter_key.dart';
import 'expressions.dart' show pickExpression;
import 'in_common.dart' show OpenPlace;
import 'map_native.dart';
import 'map_stage.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// What the map talks to: the native library in the app, a fake in tests.
abstract class MapSource {
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]);
  Future<Uint8List?> tile(int z, int x, int y);
  Stream<Json> get events;
  Future<Uint8List?> avatar(String aci);
  bool get demo;

  /// What Enter does in a message box.
  EnterKey get enterKey;

  /// Ask for an emoji or a sticker: {emoji, files, sticker?} as core's
  /// shelf has them, or null when it's put away.
  Future<Json?> pickArt(BuildContext context);
}

class StoreMapSource implements MapSource {
  StoreMapSource(this.store);
  final GuildStore store;
  static final _tiles = <int, Future<NativeTiles>>{};

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) => store.guild.call(method, params);
  @override
  Future<Uint8List?> tile(int z, int x, int y) async =>
      (await _tiles.putIfAbsent(store.guild.handle, () => NativeTiles.start(store.guild.handle))).tile(z, x, y);
  @override
  Stream<Json> get events => store.guild.changes.where((c) => c['type'] == 'map');
  @override
  Future<Uint8List?> avatar(String aci) => store.avatarOf(aci);
  @override
  bool get demo => store.demo;
  @override
  EnterKey get enterKey => store.enterKey;
  @override
  Future<Json?> pickArt(BuildContext context) async {
    // A server's own emoji mean nothing on a map outside it.
    final p = await pickExpression(context, store, customs: false);
    if (p?.sticker case final s?) {
      final emoji = s['fallback'] as String? ?? '';
      return {
        'emoji': emoji,
        'files': Pure.twemojiFiles(emoji),
        'sticker': {
          'pack': {'pack_id': s['pack_id'], 'pack_key': s['pack_key']},
          'sticker_id': s['sticker_id'],
          'emoji': emoji,
        },
      };
    }
    final emoji = p?.emoji?.text;
    return emoji == null ? null : {'emoji': emoji, 'files': Pure.twemojiFiles(emoji)};
  }
}

extension MapSourceStore on MapSource {
  /// The app's store (null in tests).
  GuildStore? get store => switch (this) { StoreMapSource s => s.store, _ => null };
}

/// The map's screen, for its parts.
abstract interface class MapHost {
  /// The screen's own, to open something once a sheet over it has closed.
  BuildContext get context;
  MapSource get src;

  /// core's `map_view` (guild-ffi's map.rs lists its fields).
  Json get view;

  /// Where everyone is on screen this moment; notifies on each frame.
  MapStage get stage;

  /// Everyone on the map, in the strip's order.
  List<MapFriend> get friends;

  /// Whose card is open.
  String? get selected;

  /// Something's open over the map: what friends send waits above it.
  bool get quiet;

  /// Fly to a friend and open their card (null: close it).
  void select(String? aci);

  /// Someone's photo, in a circle, with their story ring round it.
  Widget face(String aci, String name, double size, {Color? ring});

  /// A line over the map for a few seconds.
  void say(String text);

  /// Ask core for something, then for the view again; a failure is said.
  Future<bool> run(String method, [Map<String, dynamic> params]);

  /// Leave the map for a chat or a server.
  OpenPlace? get onOpen;

  Future<void> buzz(String aci);
  void trip(Map<String, dynamic> dest, String name, Set<String> to);
  void sticker(Json at, String? name);
  void sharing();
  void shareWith(Json person);
  void places();
  void footprint();
  void stickers();
}

/// A friend on the map: core's FriendView as JSON, with its words.
class MapFriend {
  MapFriend(this.json);
  final Json json;

  String get aci => json['aci'] as String;
  String get name => json['name'] as String? ?? '';

  /// guild_core::map_stage::look: {doing?: [{text, bold}], pin?, near, line, battery?, heading?}.
  Json get look => (json['look'] as Map?)?.cast<String, dynamic>() ?? const {};

  /// The one line about them where there's room for one.
  String get line => look['line'] as String? ?? '';
  bool get onMap => json['lat'] != null;
  double get lat => (json['lat'] as num).toDouble();
  double get lon => (json['lon'] as num).toDouble();
}

/// The colour round a friend's photo: grey when stale, green when live,
/// else by how they share (plain when precisely).
Color ringColor(Json f) {
  if (f['stale'] == true) return Palette.faint;
  if (f['live'] == true) return Palette.green;
  return switch (f['mode']) {
    'approximate' => Palette.warning,
    'frozen' => Palette.link,
    _ => Palette.header,
  };
}

/// Something round to press on the map: at least 48 across, for a thumb.
class MapButton extends StatelessWidget {
  const MapButton({super.key, required this.icon, required this.tip, required this.onTap, this.on = false, this.size = 48});
  final Widget icon;
  final String tip;
  final VoidCallback onTap;
  final bool on;
  final double size;

  @override
  Widget build(BuildContext context) => Tooltip(
        message: tip,
        child: Material(
          color: on ? Palette.accent : Palette.menu,
          elevation: 3,
          shape: CircleBorder(side: BorderSide(color: Palette.outline ?? Colors.transparent)),
          clipBehavior: Clip.antiAlias,
          child: Semantics(button: true, child: InkWell(
            onTap: onTap,
            child: SizedBox.square(dimension: size, child: IconTheme(data: IconThemeData(color: on ? Palette.onAccent : Palette.header, size: 22), child: icon)),
          )),
        ),
      );
}

/// Tells its size after each layout that changes it: the map keeps clear
/// of what lies over it.
class Measured extends StatefulWidget {
  const Measured({super.key, required this.onSize, required this.child});
  final ValueChanged<Size> onSize;
  final Widget child;
  @override
  State<Measured> createState() => _MeasuredState();
}

class _MeasuredState extends State<Measured> {
  Size? _last;
  void _look() => WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        final s = (context.findRenderObject() as RenderBox?)?.size;
        if (s == null || s == _last) return;
        _last = s;
        widget.onSize(s);
      });

  @override
  Widget build(BuildContext context) {
    _look();
    return NotificationListener<SizeChangedLayoutNotification>(
      onNotification: (_) {
        _look();
        return true;
      },
      child: SizeChangedLayoutNotifier(child: widget.child),
    );
  }
}
