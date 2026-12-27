// A chat's colour and wallpaper, as it's drawn (docs/design/chat-colours.md).
// What it looks like is core's (guild-ffi's chat_style.rs): here it's asked
// for with the open chat, its photo is decoded, and both are painted. The
// page where they're chosen is chat_style_page.dart.

import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show mapEquals;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'appearance.dart';
import 'store.dart';
import 'theme.dart';

/// The theme that's on, for core to work a look out from.
Map<String, dynamic> lookTheme() {
  final p = Palette.theme;
  int c(Color c) => c.toARGB32() & 0xFFFFFF;
  return {
    'dark': p.dark,
    'high': WidgetsBinding.instance.platformDispatcher.accessibilityFeatures.highContrast,
    'chat': c(p.chat),
    'hover': c(p.hover),
    'mention_bar': c(p.mentionBar),
    'accent': c(p.accent),
    'text': c(p.text),
    'text_strong': c(p.header),
    'muted': c(p.muted),
    'faint': c(p.faint),
    'link': c(p.link),
    'danger_text': c(p.dangerText),
    'green': c(p.green),
    'warning': c(p.warning),
    'border': c(p.divider),
    'spoiler': c(p.spoiler),
  };
}

/// The open chat's look (guild_core::chat_style::ink::Look) and its photo,
/// one for each session.
class ChatStyles extends ChangeNotifier {
  ChatStyles._(this._store);
  static final _of = Expando<ChatStyles>('chat styles');
  static ChatStyles of(GuildStore store) => _of[store] ??= ChatStyles._(store);

  final GuildStore _store;
  final photo = WallpaperPhoto();
  String? _group;
  Json? _look;

  /// How many places draw its wallpaper: one, or none.
  int _places = 0;

  /// What theme it was asked for in.
  Map<String, dynamic>? _theme;

  Json? get paper => _look?['paper'] as Json?;

  /// What's ours in [group] (guild_core::chat_style::ink::Mine): the open
  /// chat's, and its threads'.
  Json? mine(String? group) => group == null || group != _group ? null : _look?['mine'] as Json?;

  /// Our name over our message, unless a role has coloured it.
  Color? nameOf(Json msg) {
    if (msg['is_me'] != true || msg['webhook'] != null) return null;
    final c = mine(msg['group'] as String? ?? _group)?['name'];
    return c is int ? Color(0xFF000000 | c) : null;
  }

  /// [group]'s, before it's opened, so the two show at once.
  Future<Json?> read(String? group) async {
    if (group == null) return null;
    _theme = lookTheme();
    try {
      return await _store.guild.call('chat_look', {'group': group, 'theme': _theme}) as Json?;
    } catch (_) {
      // Plain, then.
      return null;
    }
  }

  void show(String? group, Json? look) {
    _group = group;
    _look = look;
    _wear(look);
    notifyListeners();
    // Unless nothing draws it: a forum's list has no wallpaper.
    placed(0);
  }

  void _wear(Json? look) {
    unawaited(photo.show(_store, look?['paper'] as Json?).then((changed) => changed ? notifyListeners() : null));
    if (Palette.wear(Palette.theme, look)) Appearance.rebuildAll();
  }

  /// A place that draws it came (1) or went (-1). The app is in its inks,
  /// and the photo in memory, only while there is one.
  void placed(int by) {
    _places += by;
    WidgetsBinding.instance.addPostFrameCallback((_) => _wear(_places > 0 ? _look : null));
  }

  /// `{"type":"chat_style"}`, or another theme.
  Future<void> again() async {
    final g = _group;
    if (g == null) return;
    final look = await read(g);
    if (g != _group) return;
    show(g, look);
    _store.restyled();
  }

  /// Asked for in another theme than the one that's on now: again.
  void check() {
    if (_group != null && !mapEquals(_theme, lookTheme())) unawaited(again());
  }
}

/// A wallpaper's photo, decoded for as long as it's shown.
class WallpaperPhoto {
  String? _key;
  ui.Image? image;

  /// The one in [paper]. True once it's another than before.
  Future<bool> show(GuildStore store, Json? paper) async {
    final key = paper?['kind'] == 'photo' ? '${paper!['id']} ${paper['blur']}' : null;
    if (key == _key) return false;
    _key = key;
    // Not while a frame may still draw it.
    final old = image;
    image = null;
    if (old != null) WidgetsBinding.instance.addPostFrameCallback((_) => old.dispose());
    if (key == null) return old != null;
    ui.Image? read;
    try {
      final b64 = await store.guild.call('wallpaper', {'id': paper!['id'], 'blur': paper['blur']}) as String?;
      if (b64 == null) return false;
      final codec = await ui.instantiateImageCodec(base64Decode(b64));
      read = (await codec.getNextFrame()).image;
      codec.dispose();
    } catch (_) {
      // Its colour stays behind the messages.
      return false;
    }
    if (key != _key) {
      read.dispose();
      return false;
    }
    image = read;
    return true;
  }

  void dispose() {
    _key = null;
    image?.dispose();
    image = null;
  }
}

/// A ramp from core, to draw: two colours and the way they go, in CSS's
/// degrees.
Gradient rampGradient(Json ramp) {
  final a = (ramp['degrees'] as num) * math.pi / 180;
  final (x, y) = (math.sin(a), -math.cos(a));
  final reach = x.abs() + y.abs();
  Color c(String k) => Color(0xFF000000 | (ramp[k] as int));
  return LinearGradient(begin: Alignment(-x * reach, -y * reach), end: Alignment(x * reach, y * reach), colors: [c('from'), c('to')]);
}

/// Behind the open chat's messages: its wallpaper, if it has one.
class ChatWallpaper extends StatefulWidget {
  const ChatWallpaper({super.key, required this.store, required this.child});
  final GuildStore store;
  final Widget child;

  @override
  State<ChatWallpaper> createState() => _ChatWallpaperState();
}

class _ChatWallpaperState extends State<ChatWallpaper> {
  late final styles = ChatStyles.of(widget.store);

  @override
  void initState() {
    super.initState();
    styles.placed(1);
  }

  @override
  void dispose() {
    styles.placed(-1);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    // Built again when the system's contrast changes, and with everything
    // when the theme does.
    MediaQuery.highContrastOf(context);
    WidgetsBinding.instance.addPostFrameCallback((_) => styles.check());
    return Stack(fit: StackFit.expand, children: [
      ListenableBuilder(
        listenable: styles,
        builder: (context, _) => Wallpaper(paper: styles.paper, photo: styles.photo.image, height: MediaQuery.sizeOf(context).height),
      ),
      widget.child,
    ]);
  }
}

/// A look's Paper, [height] high from the top however high its place is:
/// the keyboard and a growing composer cover it, instead of squeezing it.
class Wallpaper extends StatelessWidget {
  const Wallpaper({super.key, required this.paper, required this.photo, required this.height});
  final Json? paper;
  final ui.Image? photo;
  final double height;

  @override
  Widget build(BuildContext context) {
    final p = paper;
    if (p == null) return const SizedBox.shrink();
    return IgnorePointer(
      child: ClipRect(
        child: OverflowBox(
          alignment: Alignment.topCenter,
          minHeight: height,
          maxHeight: height,
          // Of its own, so that scrolling the messages doesn't paint it again.
          child: RepaintBoundary(
            child: p['kind'] == 'photo'
                ? ColoredBox(
                    color: Color(0xFF000000 | (p['behind'] as int)),
                    child: photo == null
                        ? null
                        : RawImage(
                            image: photo,
                            fit: BoxFit.cover,
                            filterQuality: FilterQuality.medium,
                            // The scrim, in the same draw.
                            color: Color(p['scrim'] as int),
                            colorBlendMode: BlendMode.srcATop,
                          ),
                  )
                : DecoratedBox(decoration: BoxDecoration(gradient: rampGradient(p['ramp'] as Json))),
          ),
        ),
      ),
    );
  }
}

/// Send, or an edit's tick, on a chat's colour.
class MineIcon extends StatelessWidget {
  const MineIcon(this.icon, {super.key, required this.mine});
  final IconData icon;
  final Json mine;

  @override
  Widget build(BuildContext context) => Container(
        // In a button of 48, as the plain icon is.
        width: 32,
        height: 32,
        decoration: BoxDecoration(shape: BoxShape.circle, gradient: rampGradient(mine['send'] as Json)),
        child: Icon(icon, size: 18, color: Colors.white),
      );
}
