// What stands after a name, as core says (guild_core::name_tag): APP for a
// webhook's post, and for one a bridge brought, where its author is; and,
// quiet, on a channel that's bridged. See DESIGN.md, Bridges.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'chat_style.dart' show lookTheme;
import 'messages.dart' show AppTag;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// What follows a name in its row: [tag]'s mark, or nothing. [quiet]: in
/// grey, not the service's colour (a channel's). [app]: APP is said too.
/// [spoken]: a screen reader has its words from here, in a row that isn't
/// one piece with words of its own.
List<Widget> afterName(Object? tag, {bool quiet = false, bool app = true, bool spoken = false}) => [
      if (tag is Map && (app || tag['mark'] != 'app'))
        Padding(
          padding: EdgeInsets.only(left: quiet ? 4 : 6),
          child: Semantics(label: spoken ? tag['said'] as String? : null, child: NameTag(tag.cast<String, dynamic>(), quiet: quiet)),
        ),
    ];

class NameTag extends StatelessWidget {
  const NameTag(this.tag, {super.key, this.quiet = false});

  /// {mark: app | discord | link, said, tip?, ink?}.
  final Json tag;
  final bool quiet;

  @override
  Widget build(BuildContext context) {
    final mark = tag['mark'];
    if (mark == 'app') return const AppTag();
    final ink = tag['ink'] as int?;
    final color = quiet || ink == null ? Palette.muted : _standsOut(ink);
    // As tall as the APP tag.
    final size = MediaQuery.textScalerOf(context).scale(14);
    return Tooltip(
      message: tag['tip'] as String? ?? '',
      // Said by the row, or by afterName.
      excludeFromSemantics: true,
      child: mark == 'discord'
          ? CustomPaint(key: const ValueKey('mark-discord'), size: Size.square(size), painter: _Discord(color))
          : Icon(Icons.link_rounded, key: const ValueKey('mark-link'), size: size, color: color),
    );
  }
}

/// [ink], or the nearest to it that stands out here.
Color _standsOut(int ink) => _inks[(ink, Palette.theme, Palette.ground?['worst'], _high)] ??=
    Color(0xFF000000 | Pure.markInk(ink, ground: Palette.ground, theme: lookTheme()));
final _inks = <(int, SigPalette, Object?, bool), Color>{};
bool get _high => WidgetsBinding.instance.platformDispatcher.accessibilityFeatures.highContrast;

class _Discord extends CustomPainter {
  const _Discord(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 24, size.height / 24);
    canvas.drawPath(discordLogo, Paint()..color = color);
  }

  @override
  bool shouldRepaint(_Discord old) => old.color != color;
}

/// assets/icons/discord.svg's path, 24 by 24 (the test sees they're the
/// same).
const discordPath = 'M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z';

final discordLogo = svgPath(discordPath);

/// An SVG's path, of the commands that one has: m, c and a.
Path svgPath(String d) {
  final path = Path();
  for (final m in RegExp('([mca])([^mcaz]*)|z', caseSensitive: false).allMatches(d)) {
    final c = m[1] ?? 'z', shape = _args[c.toLowerCase()];
    if (shape == null) path.close();
    for (final a in shape?.allMatches(m[2]!) ?? const <RegExpMatch>[]) {
      final n = [for (var i = 1; i <= a.groupCount; i++) double.parse(a[i]!)];
      switch (c) {
        case 'M':
          path.moveTo(n[0], n[1]);
        case 'm':
          path.relativeMoveTo(n[0], n[1]);
        case 'C':
          path.cubicTo(n[0], n[1], n[2], n[3], n[4], n[5]);
        case 'c':
          path.relativeCubicTo(n[0], n[1], n[2], n[3], n[4], n[5]);
        case 'a':
          path.relativeArcToPoint(Offset(n[5], n[6]), radius: Radius.elliptical(n[0], n[1]), rotation: n[2], largeArc: n[3] == 1, clockwise: n[4] == 1);
        default:
          throw UnimplementedError(c);
      }
    }
  }
  return path;
}

/// What each takes, over and over. An arc's two flags are a digit each,
/// with nothing between them and what's next.
final _args = {
  for (final (c, parts) in const [
    ('m', [_n, _n]),
    ('c', [_n, _n, _n, _n, _n, _n]),
    ('a', [_n, _n, _n, '([01])', '([01])', _n, _n]),
  ])
    c: RegExp(parts.join(r'[\s,]*')),
};
const _n = r'([-+]?(?:\d*\.\d+|\d+))';
