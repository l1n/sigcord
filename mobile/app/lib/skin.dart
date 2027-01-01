// What the surfaces round some words are made of (docs/design/
// chat-colours.md, The whole screen): the theme's greys, or where a chat
// has a wallpaper core's tints of its colour (guild_core::chat_style::skin).
// A widget asks for them where it is, as the same message is drawn on the
// wallpaper, beside it in a thread, and in a sheet that's the theme's.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'system_bars.dart' show BehindBars;
import 'theme.dart';

/// 0xAARRGGBB from core, see-through where the wallpaper is under it.
Color _argb(Object? c) => Color(c as int);

class Surfaces {
  /// The theme's own.
  Surfaces.of(SigPalette p)
      : chat = p.chat,
        sidebar = p.sidebar,
        rail = p.rail,
        panel = p.panel,
        input = p.input,
        hoverStrong = p.hoverStrong,
        selected = p.selected,
        divider = p.divider,
        chip = p.chip,
        accent = p.accent,
        bar = null,
        card = null,
        _wash = null;

  /// Core's: a Skin's `over` or `beside`.
  Surfaces.from(Map<String, dynamic> s, SigPalette p, {this.bar, this.card})
      : chat = _argb(s['chat']),
        sidebar = _argb(s['sidebar']),
        rail = _argb(s['rail']),
        panel = _argb(s['panel']),
        input = _argb(s['input']),
        hoverStrong = _argb(s['hover_strong']),
        selected = _argb(s['selected']),
        divider = _argb(s['border']),
        chip = _argb(s['chip']),
        accent = p.accent,
        _wash = switch (s['wash'] as Map) {
          {'alpha': final int a, 'base': final int c} when a > 0 => (Color(0xFF000000 | c), a),
          _ => null,
        };

  /// What [look] (guild_core::chat_style::ink::Look) has for [g], in the
  /// theme [p]: the theme's own, without a wallpaper.
  factory Surfaces.worn(Map<String, dynamic>? look, Ground g, SigPalette p) {
    final skin = look?['skin'] as Map?;
    if (skin == null) return Surfaces.of(p);
    final card = skin['card'] as int?;
    return Surfaces.from((skin[g.name] as Map).cast(), p,
        bar: g == Ground.over ? _argb(skin['bar']) : null, card: g == Ground.over && card != null ? Color(card) : null);
  }

  /// By the names the themes have for them (theme.dart).
  final Color chat, sidebar, rail, panel, input, hoverStrong, selected, divider, chip, accent;

  /// Over the wallpaper, behind the header and the composer. Null where
  /// there's none under them.
  final Color? bar;

  /// Behind a run of messages and any words between them, where the
  /// wallpaper is as it is (cards.dart).
  final Color? card;

  /// What a wash is laid over, and how much of that shows.
  final (Color, int)? _wash;

  /// [c] behind words, faintly.
  Color wash(Color c, int alpha) => switch (_wash) {
        (final base, final a) => Color.alphaBlend(c.withAlpha(alpha), base).withAlpha(a),
        null => c.withAlpha(alpha),
      };

  /// A mention pill's background, and a reaction's of ours.
  Color get mention => wash(accent, 0x33);

  /// [c] for something that lies on the wallpaper by itself, with no card
  /// of messages under it.
  Color alone(Color c) => card == null ? c : Color.alphaBlend(c, card!);
}

/// The phone's lower bar, over the open chat and its thread: a wallpaper
/// and its tints go on under it, as under the status bar. Without one
/// there's [foot] behind it.
class ChatBars extends StatelessWidget {
  const ChatBars({super.key, this.foot, required this.child});
  final Widget? foot;
  final Widget child;

  @override
  Widget build(BuildContext context) => Palette.onPaper
      // The colour's for a bar at the side, on a phone that's turned.
      ? BehindBars(color: Palette.surfaces(Ground.beside).chat, under: true, child: child)
      : BehindBars(foot: foot, child: child);
}

/// Where something is, for what's in it.
enum Ground { over, beside }

/// What's in it lies on the open chat's wallpaper ([Ground.over]), or
/// beside it: the lists, a thread, a forum. The theme's, with none.
class OnPaper extends StatelessWidget {
  const OnPaper(this.ground, {super.key, required this.child});
  final Ground ground;
  final Widget child;

  @override
  Widget build(BuildContext context) => _Skin(
        surfaces: Palette.surfaces(ground),
        // Always there, so that putting a wallpaper on keeps what's in it.
        child: Theme(data: Palette.dressed(ground, MediaQuery.textScalerOf(context)) ?? Theme.of(context), child: child),
      );
}

class _Skin extends InheritedWidget {
  const _Skin({required this.surfaces, required super.child});
  final Surfaces surfaces;

  @override
  bool updateShouldNotify(_Skin old) => !identical(old.surfaces, surfaces);
}

/// What [context] has round it.
Surfaces surfacesOf(BuildContext context) => context.dependOnInheritedWidgetOfExactType<_Skin>()?.surfaces ?? Palette.themes;
