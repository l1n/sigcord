// The way in's own look: colours, icons and step pictures, all core's
// (guild_core::entry::drawings), light or dark as the phone is. The theme
// someone picks in the app counts from the moment they're in.

import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../pure.dart';
import '../text_spacing.dart';

typedef Json = Map<String, dynamic>;

class EntryLook {
  EntryLook._(this.dark) {
    final of = (_all[dark ? 'dark' : 'light'] as Map).cast<String, dynamic>();
    _colours = (of['colours'] as Map).cast<String, int>();
    _inks = (of['inks'] as Map).cast<String, int>();
  }

  static final Json _all = Pure.entryLook;
  static EntryLook? _dark, _light;

  static EntryLook of(BuildContext context) =>
      MediaQuery.platformBrightnessOf(context) == Brightness.dark ? _dark ??= EntryLook._(true) : _light ??= EntryLook._(false);

  final bool dark;
  late final Map<String, int> _colours;
  late final Map<String, int> _inks;

  Color _c(String name) => Color(_colours[name]!);
  Color get back => _c('back');
  Color get card => _c('card');
  Color get stage => _c('stage');
  Color get rule => _c('rule');
  Color get head => _c('head');
  Color get text => _c('text');
  Color get faint => _c('faint');
  Color get accent => _c('accent');
  Color get onAccent => _c('on_accent');
  Color get link => _c('link');
  Color get glow => _c('glow');
  Color ink(String name) => Color(_inks[name]!);

  static final _drawings = <String, EntryDrawing>{};
  static EntryDrawing drawing(String kind, String name) =>
      _drawings['$kind/$name'] ??= EntryDrawing((((_all[kind] as Map)[name]) as Map).cast<String, dynamic>());

  /// [text]: the phone's text size.
  ThemeData theme(ThemeData base, TextScaler text) {
    final t = ThemeData(
      useMaterial3: true,
      platform: base.platform,
      brightness: dark ? Brightness.dark : Brightness.light,
      scaffoldBackgroundColor: back,
      // As drawn: Material sets its letters further apart.
      textTheme: const TextTheme(bodyMedium: TextStyle(letterSpacing: 0)),
      colorScheme: ColorScheme.fromSeed(
        seedColor: accent,
        brightness: dark ? Brightness.dark : Brightness.light,
        primary: accent,
        onPrimary: onAccent,
        surface: back,
        onSurface: head,
      ),
    );
    return base.platform == TargetPlatform.iOS ? t.copyWith(textTheme: appleTextTheme(t.textTheme, text)) : t;
  }
}

/// One of core's paths, ready to draw.
class EntryPath {
  EntryPath(Json p)
      : fill = p['fill'] as String?,
        stroke = (p['stroke'] as List?)?.first as String?,
        width = ((p['stroke'] as List?)?.last as num?)?.toDouble() ?? 0,
        path = _path(p['d'] as List);

  final String? fill;
  final String? stroke;
  final double width;
  final ui.Path path;

  static ui.Path _path(List d) {
    final out = ui.Path();
    for (final c in d) {
      if (c is! Map) {
        out.close();
        continue;
      }
      final e = c.entries.single;
      final n = [for (final v in e.value as List) (v as num).toDouble()];
      switch (e.key) {
        case 'm':
          out.moveTo(n[0], n[1]);
        case 'l':
          out.lineTo(n[0], n[1]);
        case 'c':
          out.cubicTo(n[0], n[1], n[2], n[3], n[4], n[5]);
      }
    }
    return out;
  }

  void paint(Canvas canvas, EntryLook look, double alpha) {
    Color faded(String ink) {
      final c = look.ink(ink);
      return alpha >= 1 ? c : c.withValues(alpha: c.a * alpha);
    }

    if (fill != null) canvas.drawPath(path, Paint()..color = faded(fill!));
    if (stroke != null) {
      canvas.drawPath(
          path,
          Paint()
            ..color = faded(stroke!)
            ..style = PaintingStyle.stroke
            ..strokeWidth = width
            ..strokeCap = StrokeCap.round
            ..strokeJoin = StrokeJoin.round);
    }
  }
}

class EntryDrawing {
  EntryDrawing(Json d)
      : size = Size(((d['size'] as List)[0] as num).toDouble(), ((d['size'] as List)[1] as num).toDouble()),
        paths = [for (final p in d['paths'] as List) EntryPath((p as Map).cast<String, dynamic>())];

  final Size size;
  final List<EntryPath> paths;
}

/// An icon (`icons`) or a step's picture (`taps`), as wide as [width].
/// What it shows is said in words beside it.
class EntryPicture extends StatelessWidget {
  const EntryPicture(this.kind, this.name, {super.key, required this.width});
  final String kind;
  final String name;
  final double width;

  @override
  Widget build(BuildContext context) {
    final d = EntryLook.drawing(kind, name);
    return ExcludeSemantics(
      child: CustomPaint(size: Size(width, width * d.size.height / d.size.width), painter: _Still(d, EntryLook.of(context))),
    );
  }
}

class _Still extends CustomPainter {
  _Still(this.drawing, this.look);
  final EntryDrawing drawing;
  final EntryLook look;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / drawing.size.width);
    for (final p in drawing.paths) {
      p.paint(canvas, look, 1);
    }
  }

  @override
  bool shouldRepaint(_Still old) => old.drawing != drawing || old.look != look;
}
