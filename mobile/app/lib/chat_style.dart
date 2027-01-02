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
import 'pictures.dart' show PictureMemory;
import 'skin.dart';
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
    'mention_text': c(p.mentionText),
    'danger_text': c(p.dangerText),
    'green': c(p.green),
    'warning': c(p.warning),
    'unread': c(p.unread),
    'border': c(p.divider),
    'spoiler': c(p.spoiler),
  };
}

/// The open chat's look (guild_core::chat_style::ink::Look) and its photo,
/// one for each session.
class ChatStyles extends ChangeNotifier {
  ChatStyles._(this._store);
  // Not translated: for us.
  static final _of = Expando<ChatStyles>('chat styles');
  static ChatStyles of(GuildStore store) => _of[store] ??= ChatStyles._(store);

  final GuildStore _store;
  final photo = WallpaperPhoto();
  String? _group;
  Json? _look;

  /// How many places there are that show it, and its wallpaper: one, or
  /// none.
  int _places = 0, _papers = 0;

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

  /// [look]'s photo is there to show with it, unless that takes a while.
  Future<void> ready(Json? look) => photo.ready(_store, look?['paper'] as Json?);

  void show(String? group, Json? look) {
    _group = group;
    _look = look;
    _wear(look);
    _picture(paper);
    notifyListeners();
    // Unless nothing draws it: a forum's list has no wallpaper.
    placed(Shows.nothing, 0);
  }

  void _wear(Json? look) {
    if (Palette.wear(Palette.theme, look)) Appearance.rebuildAll();
  }

  void _picture(Json? paper) => unawaited(photo.show(_store, paper).then((changed) => changed ? notifyListeners() : null));

  /// A place that [shows] it came (1) or went (-1). The app is in its inks,
  /// and the photos in memory, only while there is one.
  void placed(Shows shows, int by) {
    if (shows != Shows.nothing) _places += by;
    if (shows == Shows.wallpaper) _papers += by;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _wear(_places > 0 ? _look : null);
      _places > 0 ? _picture(_papers > 0 ? paper : null) : photo.letGo();
    });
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

/// A wallpaper's photo, decoded, with the last ones shown: back and forth
/// between two chats shows no flash of their plain colours.
class WallpaperPhoto {
  WallpaperPhoto() {
    PictureMemory.also.add(_letGoOfTheRest);
  }
  static const kept = 3;

  /// How long opening a chat waits for its photo. It comes in after that.
  @visibleForTesting
  static Duration wait = const Duration(milliseconds: 250);

  String? _key;
  final _images = <String, ui.Image>{};
  final _reading = <String, Future<void>>{};

  ui.Image? get image => _images[_key];

  static String? _keyOf(Json? paper) =>
      paper?['kind'] == 'photo' ? [paper!['id'], paper['blur'], paper['depth']].join(' ') : null;

  /// The one in [paper]. True once it's another than before.
  Future<bool> show(GuildStore store, Json? paper) async {
    final was = image;
    final key = _key = _keyOf(paper);
    if (key != null) await _read(store, key, paper!);
    return key == _key && !identical(was, image);
  }

  /// Read, or as good as.
  Future<void> ready(GuildStore store, Json? paper) async {
    final key = _keyOf(paper);
    if (key == null || _images.containsKey(key)) return;
    final done = Completer<void>();
    final late = Timer(wait, () => done.isCompleted ? null : done.complete());
    unawaited(_read(store, key, paper!).then((_) => done.isCompleted ? null : done.complete()));
    await done.future;
    late.cancel();
  }

  Future<void> _read(GuildStore store, String key, Json paper) async {
    if (_images.remove(key) case final here?) {
      _images[key] = here; // The latest.
      return;
    }
    await (_reading[key] ??= _decode(store, key, paper).whenComplete(() {
      // Not what it returns: that's the very thing being waited for.
      _reading.remove(key);
    }));
  }

  bool _gone = false;

  Future<void> _decode(GuildStore store, String key, Json paper) async {
    try {
      final b64 = await store.guild.call('wallpaper', {'id': paper['id'], 'blur': paper['blur'], 'depth': paper['depth']}) as String?;
      if (b64 == null) return;
      final codec = await ui.instantiateImageCodec(base64Decode(b64));
      final read = (await codec.getNextFrame()).image;
      codec.dispose();
      if (_gone) return read.dispose();
      _images[key] = read;
      while (_images.length > kept) {
        final oldest = _images.keys.firstWhere((k) => k != _key);
        _later(_images.remove(oldest)!);
      }
    } catch (_) {
      // Its colour stays behind the messages.
    }
  }

  /// Not while a frame may still draw it.
  static void _later(ui.Image image) => WidgetsBinding.instance.addPostFrameCallback((_) => image.dispose());

  /// All but the one it shows: memory is short (pictures.dart).
  void _letGoOfTheRest() {
    for (final k in _images.keys.where((k) => k != _key).toList()) {
      _later(_images.remove(k)!);
    }
  }

  /// All of them.
  void letGo() {
    _key = null;
    _images.values.forEach(_later);
    _images.clear();
  }

  void dispose() {
    PictureMemory.also.remove(_letGoOfTheRest);
    _gone = true;
    letGo();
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

/// What of the open chat's look there is to show: only its tints in a
/// forum's list, whose posts are beside a wallpaper.
enum Shows { nothing, tints, wallpaper }

/// Behind all of the open chat, from the header to the composer: its
/// wallpaper, if it has one.
class ChatWallpaper extends StatefulWidget {
  const ChatWallpaper({super.key, required this.store, this.shows = Shows.wallpaper, required this.child});
  final GuildStore store;
  final Shows shows;
  final Widget child;

  @override
  State<ChatWallpaper> createState() => _ChatWallpaperState();
}

class _ChatWallpaperState extends State<ChatWallpaper> {
  late final styles = ChatStyles.of(widget.store);

  @override
  void initState() {
    super.initState();
    styles.placed(widget.shows, 1);
  }

  @override
  void didUpdateWidget(ChatWallpaper old) {
    super.didUpdateWidget(old);
    if (old.shows == widget.shows) return;
    styles.placed(old.shows, -1);
    styles.placed(widget.shows, 1);
  }

  @override
  void dispose() {
    styles.placed(widget.shows, -1);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    // Built again when the system's contrast changes, and with everything
    // when the theme does.
    MediaQuery.highContrastOf(context);
    WidgetsBinding.instance.addPostFrameCallback((_) => styles.check());
    final papered = widget.shows == Shows.wallpaper;
    return Stack(fit: StackFit.expand, children: [
      ListenableBuilder(
        listenable: styles,
        builder: (context, _) => papered ? Wallpaper(paper: styles.paper, photo: styles.photo.image) : const SizedBox.shrink(),
      ),
      OnPaper(papered ? Ground.over : Ground.beside, child: widget.child),
    ]);
  }
}

/// A look's Paper, over all of its place.
class Wallpaper extends StatelessWidget {
  const Wallpaper({super.key, required this.paper, required this.photo});
  final Json? paper;
  final ui.Image? photo;

  @override
  Widget build(BuildContext context) {
    final p = paper;
    if (p == null) return const SizedBox.shrink();
    final scrim = Color(p['scrim'] as int? ?? 0);
    return IgnorePointer(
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
                        color: scrim.a == 0 ? null : scrim,
                        colorBlendMode: BlendMode.srcATop,
                      ),
              )
            : DecoratedBox(decoration: BoxDecoration(gradient: rampGradient(p['ramp'] as Json))),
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
