import 'package:flutter/foundation.dart' show mapEquals;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'skin.dart';
import 'text_spacing.dart';

/// One theme's colour tokens. The desktop has the same tokens with the
/// same values (apps/desktop/src/theme.rs), and its tests check that the
/// two agree, so keep each palette in this shape: `name: Color(0xFF…)`.
///
/// Discord's four come from its 2024 refresh (Light, Ash, Dark, Onyx;
/// read from discord.com's own CSS). Nested is ours, from the logo: ink
/// panes framed inside each other, coral where Discord has blurple, and
/// yellow for what wants your eye.
class SigPalette {
  const SigPalette({
    required this.id,
    required this.dark,
    required this.rail,
    required this.sidebar,
    required this.chat,
    required this.input,
    required this.panel,
    required this.modal,
    required this.menu,
    required this.hover,
    required this.hoverStrong,
    required this.selected,
    required this.divider,
    required this.chip,
    required this.text,
    required this.header,
    required this.muted,
    required this.faint,
    required this.accent,
    required this.accentHover,
    required this.onAccent,
    required this.link,
    required this.mentionText,
    required this.unread,
    required this.mentionBar,
    required this.danger,
    required this.dangerHover,
    required this.dangerText,
    required this.green,
    required this.warning,
    required this.spoiler,
    required this.outline,
    required this.ring,
  });

  /// How it's saved (the same words the desktop saves).
  final String id;
  final bool dark;

  /// The server rail, and the window behind everything.
  final Color rail;

  /// Channel and member lists.
  final Color sidebar;

  /// The message pane.
  final Color chat;

  /// The composer and text boxes.
  final Color input;

  /// Your name and settings under the channel list.
  final Color panel;

  /// Dialogs and sheets.
  final Color modal;
  final Color menu;

  /// A message under a finger or pointer.
  final Color hover;
  final Color hoverStrong;

  /// The open channel's row.
  final Color selected;
  final Color divider;

  /// A reaction that isn't ours.
  final Color chip;
  final Color text;

  /// Names, headings, and text on its own.
  final Color header;
  final Color muted;

  /// Timestamps, hints and empty-state icons.
  final Color faint;

  /// Discord's blurple; coral in Nested.
  final Color accent;
  final Color accentHover;

  /// Text and icons on the accent.
  final Color onAccent;
  final Color link;
  final Color mentionText;

  /// The rail's pill and an unread channel's dot.
  final Color unread;

  /// The bar and tint of a message that mentions us.
  final Color mentionBar;

  /// Fills under white text: badges, destructive buttons.
  final Color danger;
  final Color dangerHover;

  /// Red text and icons.
  final Color dangerText;
  final Color green;
  final Color warning;
  final Color spoiler;

  /// Nested only: the frame round panes, sheets and the composer.
  final Color? outline;

  /// Nested only: the open channel's inset outline.
  final Color? ring;

  /// With the colours core gives for words on a chat's wallpaper ([inks],
  /// from `chat_look`). Its green and yellow stay: here
  /// they're under white words more than they're words.
  SigPalette onPaper(Map<String, dynamic> inks) {
    Color ink(String k) => Color(0xFF000000 | (inks[k] as int));
    return SigPalette(
        id: id,
        dark: dark,
        rail: rail,
        sidebar: sidebar,
        chat: chat,
        input: input,
        panel: panel,
        modal: modal,
        menu: menu,
        hover: hover,
        hoverStrong: hoverStrong,
        selected: selected,
        divider: divider,
        chip: chip,
        text: ink('text'),
        header: ink('text_strong'),
        muted: ink('muted'),
        faint: ink('faint'),
        accent: accent,
        accentHover: accentHover,
        onAccent: onAccent,
        link: ink('link'),
        mentionText: ink('mention_text'),
        unread: ink('unread'),
        mentionBar: mentionBar,
        danger: danger,
        dangerHover: dangerHover,
        dangerText: ink('danger_text'),
        green: green,
        warning: warning,
        spoiler: ink('spoiler'),
        outline: outline,
        ring: ring,
    );
  }
}

// Discord's values are its CSS custom properties: rail is
// --app-frame-background, sidebar --background-base-lowest, chat
// --background-base-lower, panel --background-base-low, modal
// --background-surface-high, menu --background-surface-higher, input
// --chat-background-default. Where we changed one, theme.rs says why.

const lightPalette = SigPalette(
  id: 'light',
  dark: false,
  rail: Color(0xFFE8E8EA),
  sidebar: Color(0xFFF3F3F4),
  chat: Color(0xFFFBFBFB),
  input: Color(0xFFEBEDEF),
  panel: Color(0xFFFBFBFB),
  modal: Color(0xFFFFFFFF),
  menu: Color(0xFFFFFFFF),
  hover: Color(0xFFEFEFF0),
  hoverStrong: Color(0xFFE4E4E6),
  selected: Color(0xFFDDDDE0),
  divider: Color(0xFFDFDFE1),
  chip: Color(0xFFEFEFF0),
  text: Color(0xFF2E2E34),
  header: Color(0xFF28282D),
  muted: Color(0xFF5C5D66),
  faint: Color(0xFF6C6D76),
  accent: Color(0xFF5865F2),
  accentHover: Color(0xFF4752C4),
  onAccent: Color(0xFFFFFFFF),
  link: Color(0xFF006DD4),
  mentionText: Color(0xFF2E3C88),
  unread: Color(0xFF28282D),
  mentionBar: Color(0xFFAF7615),
  danger: Color(0xFFD22D39),
  dangerHover: Color(0xFFA9232E),
  dangerText: Color(0xFFB92733),
  green: Color(0xFF24934E),
  warning: Color(0xFFAF7615),
  spoiler: Color(0xFF8F9097),
  outline: null,
  ring: null,
);

const ashPalette = SigPalette(
  id: 'ash',
  dark: true,
  rail: Color(0xFF25262A),
  sidebar: Color(0xFF2C2D32),
  chat: Color(0xFF323339),
  input: Color(0xFF393A41),
  panel: Color(0xFF36373E),
  modal: Color(0xFF393A41),
  menu: Color(0xFF3C3D45),
  hover: Color(0xFF3E3F45),
  hoverStrong: Color(0xFF3D3E43),
  selected: Color(0xFF414248),
  divider: Color(0xFF3E3F45),
  chip: Color(0xFF3E3F45),
  text: Color(0xFFF3F3F4),
  header: Color(0xFFFFFFFF),
  muted: Color(0xFFABACB2),
  faint: Color(0xFF9B9CA3),
  accent: Color(0xFF5865F2),
  accentHover: Color(0xFF4752C4),
  onAccent: Color(0xFFFFFFFF),
  link: Color(0xFF76AFF6),
  mentionText: Color(0xFFCDD7FF),
  unread: Color(0xFFFFFFFF),
  mentionBar: Color(0xFFF0B232),
  danger: Color(0xFFD22D39),
  dangerHover: Color(0xFFA9232E),
  dangerText: Color(0xFFFFA09B),
  green: Color(0xFF23A55A),
  warning: Color(0xFFF0B232),
  spoiler: Color(0xFF7D7E87),
  outline: null,
  ring: null,
);

const darkPalette = SigPalette(
  id: 'dark',
  dark: true,
  rail: Color(0xFF070709),
  sidebar: Color(0xFF121214),
  chat: Color(0xFF1A1A1E),
  input: Color(0xFF222327),
  panel: Color(0xFF202024),
  modal: Color(0xFF242429),
  menu: Color(0xFF28282D),
  hover: Color(0xFF29292D),
  hoverStrong: Color(0xFF27272A),
  selected: Color(0xFF2D2D30),
  divider: Color(0xFF29292D),
  chip: Color(0xFF29292D),
  text: Color(0xFFEFEFF1),
  header: Color(0xFFFBFBFB),
  muted: Color(0xFF96979E),
  faint: Color(0xFF81828A),
  accent: Color(0xFF5865F2),
  accentHover: Color(0xFF4752C4),
  onAccent: Color(0xFFFFFFFF),
  link: Color(0xFF4D96EE),
  mentionText: Color(0xFFA9BBFF),
  unread: Color(0xFFFBFBFB),
  mentionBar: Color(0xFFF0B232),
  danger: Color(0xFFD22D39),
  dangerHover: Color(0xFFA9232E),
  dangerText: Color(0xFFF87E7A),
  green: Color(0xFF23A55A),
  warning: Color(0xFFF0B232),
  spoiler: Color(0xFF666770),
  outline: null,
  ring: null,
);

const onyxPalette = SigPalette(
  id: 'onyx',
  dark: true,
  rail: Color(0xFF000000),
  sidebar: Color(0xFF0A0A0C),
  chat: Color(0xFF000000),
  input: Color(0xFF101013),
  panel: Color(0xFF101013),
  modal: Color(0xFF0A0A0C),
  menu: Color(0xFF121214),
  hover: Color(0xFF121213),
  hoverStrong: Color(0xFF262629),
  selected: Color(0xFF2C2C2F),
  divider: Color(0xFF1E1E20),
  chip: Color(0xFF121213),
  text: Color(0xFFD4D5D8),
  header: Color(0xFFDCDCDF),
  muted: Color(0xFF81828A),
  faint: Color(0xFF7A7B83),
  accent: Color(0xFF5865F2),
  accentHover: Color(0xFF4752C4),
  onAccent: Color(0xFFFFFFFF),
  link: Color(0xFF2781E7),
  mentionText: Color(0xFF8CA0FD),
  unread: Color(0xFFDCDCDF),
  mentionBar: Color(0xFFF0B232),
  danger: Color(0xFFD22D39),
  dangerHover: Color(0xFFA9232E),
  dangerText: Color(0xFFEB5F5E),
  green: Color(0xFF23A55A),
  warning: Color(0xFFF0B232),
  spoiler: Color(0xFF595A63),
  outline: null,
  ring: null,
);

const nestedPalette = SigPalette(
  id: 'nested',
  dark: true,
  rail: Color(0xFF0E0F12),
  sidebar: Color(0xFF17181C),
  chat: Color(0xFF1B1C21),
  input: Color(0xFF25272D),
  panel: Color(0xFF202127),
  modal: Color(0xFF1F2026),
  menu: Color(0xFF25272D),
  hover: Color(0xFF242529),
  hoverStrong: Color(0xFF26272B),
  selected: Color(0xFF2E291F),
  divider: Color(0xFF2B2D34),
  chip: Color(0xFF28292D),
  text: Color(0xFFE4E5E1),
  header: Color(0xFFF3F4F1),
  muted: Color(0xFFA6A8AE),
  faint: Color(0xFF8D9098),
  accent: Color(0xFFE8503A),
  accentHover: Color(0xFFF06A55),
  onAccent: Color(0xFF17181C),
  link: Color(0xFFFF8F78),
  mentionText: Color(0xFFFFB8A8),
  unread: Color(0xFFFFC53D),
  mentionBar: Color(0xFFFFC53D),
  danger: Color(0xFFC92A4F),
  dangerHover: Color(0xFFA8223F),
  dangerText: Color(0xFFFF7A90),
  green: Color(0xFF3DBA6E),
  warning: Color(0xFFFFC53D),
  spoiler: Color(0xFF3A3C45),
  outline: Color(0xFF454750),
  ring: Color(0xFFFFC53D),
);

const nestedLightPalette = SigPalette(
  id: 'nested-light',
  dark: false,
  rail: Color(0xFFE6E4DD),
  sidebar: Color(0xFFF3F4F1),
  chat: Color(0xFFFCFCFA),
  input: Color(0xFFE9E9E4),
  panel: Color(0xFFEBEBE6),
  modal: Color(0xFFFFFFFF),
  menu: Color(0xFFFFFFFF),
  hover: Color(0xFFF3F3F1),
  hoverStrong: Color(0xFFE6E7E4),
  selected: Color(0xFFF7E4B2),
  divider: Color(0xFFD9D9D2),
  chip: Color(0xFFF1F1EF),
  text: Color(0xFF2A2B31),
  header: Color(0xFF17181C),
  muted: Color(0xFF5B5E67),
  faint: Color(0xFF6A6D76),
  accent: Color(0xFFE8503A),
  accentHover: Color(0xFFF06A55),
  onAccent: Color(0xFF17181C),
  link: Color(0xFFB3361F),
  mentionText: Color(0xFFA3301B),
  unread: Color(0xFF17181C),
  mentionBar: Color(0xFFA86F00),
  danger: Color(0xFFC42347),
  dangerHover: Color(0xFFA01D3A),
  dangerText: Color(0xFFB8203F),
  green: Color(0xFF1E8A4C),
  warning: Color(0xFFA86F00),
  spoiler: Color(0xFFC9C9C2),
  outline: Color(0xFF17181C),
  ring: Color(0xFF17181C),
);

// Nested's two variants follow the logo kit: on ink, paper outlines and a
// yellow centre; on paper, ink outlines and a coral centre (yellow doesn't
// show on white).

const palettes = [lightPalette, ashPalette, darkPalette, onyxPalette, nestedPalette, nestedLightPalette];

/// The app's look before themes, which is Discord's Ash.
const defaultPalette = ashPalette;

SigPalette? paletteById(String id) {
  for (final p in palettes) {
    if (p.id == id) return p;
  }
  return null;
}

/// The current theme's tokens. Widgets read them as they build;
/// appearance.dart switches the palette and rebuilds everything.
class Palette {
  /// The theme that's on.
  static SigPalette get theme => _theme;
  static SigPalette _theme = defaultPalette;

  /// Its tokens. While the open chat has a wallpaper they're the ones that
  /// can be read on it, all over the app: a shade stronger, and no widget
  /// in a message has to know (chat_style.dart).
  static SigPalette get current => _current;
  static set current(SigPalette p) => wear(p);
  static SigPalette _current = defaultPalette;
  static Map<String, dynamic>? _look;

  /// Puts [theme] on, with the open chat's [look] (guild_core::chat_style::
  /// ink::Look; null, or one without a wallpaper: none). Whether anything's
  /// colour changed: then everything is to be built again (appearance.dart).
  static bool wear(SigPalette theme, [Map<String, dynamic>? look]) {
    final on = look?['inks'] == null ? null : look;
    if (identical(theme, _theme) && mapEquals(_flat(on), _flat(_look))) return false;
    _theme = theme;
    _look = on;
    _roles.clear();
    _current = on == null ? theme : theme.onPaper((on['inks'] as Map).cast<String, dynamic>());
    themes = Surfaces.of(theme);
    _surfaces = {if (on != null) for (final g in Ground.values) g: Surfaces.worn(on, g, theme)};
    _dressed.clear();
    return true;
  }

  static Map<String, dynamic>? _flat(Map<String, dynamic>? look) => look == null
      ? null
      : {
          ...look['inks'] as Map,
          ...look['ground'] as Map,
          for (final MapEntry(key: k, value: v) in (look['skin'] as Map).entries)
            if (v is Map)
              for (final MapEntry(:key, :value) in v.entries) '$k.$key': value is Map ? '$value' : value
            else
              '$k': v,
        };

  /// The theme's surfaces, and those the open chat's wallpaper gives what's
  /// on it and beside it (skin.dart).
  static Surfaces themes = Surfaces.of(defaultPalette);
  static Map<Ground, Surfaces> _surfaces = {};
  static Surfaces surfaces(Ground g) => _surfaces[g] ?? themes;

  /// The theme for the widgets that take their colours from Flutter's, in
  /// the same place, at the phone's text size; null: the app's.
  static ThemeData? dressed(Ground g, TextScaler text) => !onPaper ? null : _dressed[(g, text)] ??= _dress(surfaces(g), text);
  static final _dressed = <(Ground, TextScaler), ThemeData>{};

  static ThemeData _dress(Surfaces s, TextScaler text) {
    final t = buildTheme(current, text);
    return t.copyWith(
      scaffoldBackgroundColor: s.bar == null ? s.chat : Colors.transparent,
      appBarTheme: t.appBarTheme.copyWith(backgroundColor: s.bar ?? s.chat),
    );
  }

  /// Those where [context] is.
  static Surfaces on(BuildContext context) => surfacesOf(context);

  /// What's being drawn may lie on a wallpaper: what's usually faded isn't.
  static bool get onPaper => _look != null;

  /// A line across the messages themselves.
  static Color get line => onPaper ? Color(0xFF000000 | ((_look!['inks'] as Map)['line'] as int)) : divider;

  /// What's hardest to read on there (Pure.readableInk's), if it does.
  static Map<String, dynamic>? get ground => (_look?['ground'] as Map?)?.cast();

  static final _roles = <int, Color>{};

  static Color _role(int c) => _roles[c] ??= Color(0xFF000000 | (onPaper ? Pure.readableInk(c, ground!) : c));

  static Color get rail => current.rail;
  static Color get sidebar => current.sidebar;
  static Color get chat => current.chat;
  static Color get input => current.input;
  static Color get panel => current.panel;
  static Color get modal => current.modal;
  static Color get menu => current.menu;
  static Color get hover => current.hover;
  static Color get hoverStrong => current.hoverStrong;
  static Color get selected => current.selected;
  static Color get divider => current.divider;
  static Color get chip => current.chip;
  static Color get text => current.text;
  static Color get header => current.header;
  static Color get muted => current.muted;
  static Color get faint => current.faint;
  static Color get accent => current.accent;

  /// The accent (the name is from before themes: it's coral in Nested).
  static Color get blurple => current.accent;
  static Color get onAccent => current.onAccent;
  static Color get link => current.link;
  static Color get mentionText => current.mentionText;
  static Color get unread => current.unread;
  static Color get mentionBar => current.mentionBar;
  static Color get green => current.green;
  static Color get warning => current.warning;
  static Color get spoiler => current.spoiler;

  /// Red text, icons and tints: most of the app's red.
  static Color get danger => current.dangerText;

  /// Red under white text: badges and destructive buttons.
  static Color get dangerFill => current.danger;

  static Color? get outline => current.outline;
  static Color? get ring => current.ring;

  /// Nested: panes, sheets and the composer are framed.
  static bool get nested => current.outline != null;
}

/// [text]: the phone's text size, which iOS spaces its letters by.
ThemeData buildTheme([SigPalette? palette, TextScaler text = TextScaler.noScaling]) {
  final p = palette ?? Palette.theme;
  final base = p.dark ? ThemeData.dark(useMaterial3: true) : ThemeData.light(useMaterial3: true);
  // Nested frames its sheets and dialogs, and its panes sit on the window
  // (the rail's colour) inside frames of their own (NestFrame).
  final frame = p.outline == null ? BorderSide.none : BorderSide(color: p.outline!, width: 2);
  final behind = p.outline == null ? p.chat : p.rail;
  final words = base.textTheme.apply(bodyColor: p.text, displayColor: p.header);
  return base.copyWith(
    scaffoldBackgroundColor: behind,
    // onPrimary: text on accent buttons (white on blurple; ink on coral,
    // which is easier to read than white).
    colorScheme: base.colorScheme.copyWith(
        primary: p.accent,
        onPrimary: p.onAccent,
        secondary: p.accent,
        onSecondary: p.onAccent,
        surface: p.sidebar,
        onSurface: p.text,
        error: p.dangerText,
        outline: p.divider),
    appBarTheme: AppBarTheme(
      backgroundColor: behind,
      foregroundColor: p.header,
      elevation: 0,
      scrolledUnderElevation: 0,
      // Titles start on the left on both phones, as the desktop's headers
      // and Discord's chat headers do. Flutter's default centres them on
      // iOS when a bar has one action or none, so the same screen differed.
      centerTitle: false,
    ),
    drawerTheme: DrawerThemeData(backgroundColor: p.outline == null ? p.sidebar : p.rail),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: p.modal,
      shape: p.outline == null ? null : RoundedRectangleBorder(side: frame, borderRadius: const BorderRadius.vertical(top: Radius.circular(18))),
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: p.modal,
      shape: p.outline == null ? null : RoundedRectangleBorder(side: frame, borderRadius: BorderRadius.circular(18)),
    ),
    popupMenuTheme: PopupMenuThemeData(color: p.menu),
    // Material's own purple otherwise, in every theme.
    floatingActionButtonTheme: FloatingActionButtonThemeData(backgroundColor: p.accent, foregroundColor: p.onAccent),
    snackBarTheme: SnackBarThemeData(backgroundColor: p.menu, contentTextStyle: TextStyle(color: p.text)),
    // Off, Material draws a switch's outline and knob in the scheme's
    // `outline`, which is the dividers' here: too near the page to be seen.
    switchTheme: SwitchThemeData(thumbColor: _whereOff(p.muted), trackOutlineColor: _whereOff(p.muted)),
    dividerColor: p.divider,
    textTheme: base.platform == TargetPlatform.iOS ? appleTextTheme(words, text) : words,
    iconTheme: base.iconTheme.copyWith(color: p.muted),
    listTileTheme: ListTileThemeData(iconColor: p.muted, textColor: p.text),
    textSelectionTheme: TextSelectionThemeData(
      cursorColor: p.header,
      selectionColor: (p.outline != null ? const Color(0xFFFFC53D) : p.accent).withAlpha(0x66),
      selectionHandleColor: p.accent,
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: p.rail,
      border: fieldBorder(8, p),
      // Only where there's a line: these win over a field's own `border`.
      enabledBorder: _lined(p) ? fieldBorder(8, p) : null,
      focusedBorder: _lined(p) ? fieldBorder(8, p) : null,
    ),
    // Android's page transition as the app was made with (Flutter 3.22's
    // zoom); newer Flutter fades pages forwards instead.
    pageTransitionsTheme: PageTransitionsTheme(builders: {
      ...base.pageTransitionsTheme.builders,
      TargetPlatform.android: const ZoomPageTransitionsBuilder(),
    }),
  );
}

/// [c] for what's off and can be pressed; the rest as Material has it. A map
/// equals another like it, which a function never does: the theme would be a
/// new one each time it's built, and every chat drawn again for it.
WidgetStateProperty<Color?> _whereOff(Color c) =>
    WidgetStateProperty<Color?>.fromMap({~WidgetState.selected & ~WidgetState.disabled: c});

bool _lined(SigPalette p) => p.outline != null || p.id == 'onyx';

/// A text box's outline: none, except in Onyx (black on black, it needs a
/// line to show where it is) and Nested (framed, as everything is).
OutlineInputBorder fieldBorder(double radius, [SigPalette? palette]) {
  final p = palette ?? Palette.current;
  return OutlineInputBorder(
    borderRadius: BorderRadius.circular(radius),
    borderSide: !_lined(p) ? BorderSide.none : BorderSide(color: p.outline ?? p.divider, width: p.outline == null ? 1 : 2),
  );
}

/// Nested: a pane as a rounded frame inset from what's around it, as the
/// logo's bubbles sit inside each other. Other themes: the child as is.
class NestFrame extends StatelessWidget {
  const NestFrame({super.key, required this.child, this.color, this.radius = 14, this.margin = const EdgeInsets.all(6)});
  final Widget child;
  final Color? color;
  final double radius;
  final EdgeInsets margin;

  @override
  Widget build(BuildContext context) {
    final o = Palette.outline;
    if (o == null) return child;
    return Container(
      margin: margin,
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(color: color, borderRadius: BorderRadius.circular(radius), border: Border.all(color: o, width: 2)),
      child: child,
    );
  }
}

/// Avatar colours for people with no picture or role colour, in every
/// theme: Discord's default avatars. The desktop's theme.rs AVATAR_COLORS
/// are the same (its tests check).
const avatarColors = [Color(0xFF5865F2), Color(0xFF3BA55D), Color(0xFFFAA61A), Color(0xFFED4245), Color(0xFFEB459E), Color(0xFF9B59B6)];

/// Someone's avatar colour, from a seed that stays theirs (their ACI):
/// core picks which, the same on every device.
Color avatarColor(String seed) => avatarColors[Pure.avatarIndex(seed)];

/// Role colours arrive as 24-bit ints in view JSON; anything else means no colour.
Color? roleColor(dynamic v) => v is int ? Palette._role(v & 0xFFFFFF) : null;

/// The letters on an avatar with no picture ("AL", "🦉", or "?" for no
/// name): asked of core, the same on every device.
String initialOf(String? name) => Pure.initials(name ?? '');
