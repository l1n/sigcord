// Activities (Discord's apps that run inside a call). An app lists web
// pages of its own; starting one posts a line with a fresh session link in
// the call's chat (guild_core::activity), and everyone who opens that link
// is in the same session. Here: the card that line shows as, with Join,
// and the call's activity tray.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart' show NativeFiles;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

Color get _blurple => Palette.accent;

/// Open an activity's session in the browser.
void openActivity(String url) => NativeFiles.openUrl(url);

Widget _rocket(double box, double icon) => Container(
      width: box,
      height: box,
      decoration: BoxDecoration(color: _blurple, borderRadius: BorderRadius.circular(box / 5)),
      child: Icon(Icons.rocket_launch_rounded, color: Palette.onAccent, size: icon),
    );

/// An activity's start line, shown as a card: what, whose, where Join goes.
class ActivityCard extends StatelessWidget {
  const ActivityCard({super.key, required this.a, this.onJoin});
  final Json a;
  final void Function(String url)? onJoin;

  @override
  Widget build(BuildContext context) {
    final url = a['url'] as String? ?? '';
    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Container(
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(color: Palette.on(context).sidebar, borderRadius: BorderRadius.circular(8), border: Border.all(color: Palette.on(context).rail)),
        child: Row(children: [
          _rocket(40, 22),
          const SizedBox(width: 12),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(a['name'] as String? ?? '', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
              Text(Pure.chatLine('activity', {'app': a['app'] ?? '', 'site': a['host'] ?? ''}),
                  maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: Palette.muted)),
            ]),
          ),
          const SizedBox(width: 8),
          FilledButton(onPressed: url.isEmpty ? null : () => (onJoin ?? openActivity)(url), child: Text(Pure.chat('bots', 'join'))),
        ]),
      ),
    );
  }
}

/// How high a tray over the call's buttons gets before it scrolls: the call
/// keeps the most of the screen.
double trayHeight(BuildContext context) => math.min(340, MediaQuery.sizeOf(context).height * 0.4);

/// A call's activity tray: what's running in its chat, and what we may
/// start there.
class ActivityTray extends StatelessWidget {
  const ActivityTray({super.key, required this.offered, required this.running, required this.onStart, this.onJoin});
  final List<Json> offered;
  final List<Json> running;
  final void Function(Json activity) onStart;
  final void Function(String url)? onJoin;

  static TextStyle get _head => TextStyle(color: Palette.muted, fontSize: 11.5, fontWeight: FontWeight.w700, letterSpacing: 0.4);

  @override
  Widget build(BuildContext context) => Container(
        margin: const EdgeInsets.symmetric(horizontal: 16),
        padding: const EdgeInsets.fromLTRB(8, 8, 8, 8),
        constraints: BoxConstraints(maxHeight: trayHeight(context)),
        decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(16)),
        // The tiles' ink paints on this, above the card's colour.
        child: Material(
          type: MaterialType.transparency,
          child: ListView(shrinkWrap: true, padding: EdgeInsets.zero, children: [
            if (running.isNotEmpty) ...[
              Padding(padding: const EdgeInsets.fromLTRB(8, 2, 8, 4), child: Text(Pure.chat('calls', 'running'), style: _head)),
              for (final r in running.take(3))
                ListTile(
                  dense: true,
                  leading: Icon(Icons.rocket_launch_rounded, color: _blurple),
                  title: Text(r['name'] as String? ?? '', style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
                  subtitle: Text(Pure.chatLine('started_by', {'name': r['by_name'], 'site': r['host']}), maxLines: 1, overflow: TextOverflow.ellipsis),
                  trailing: FilledButton(onPressed: () => (onJoin ?? openActivity)(r['url'] as String), child: Text(Pure.chat('bots', 'join'))),
                ),
            ],
            Padding(padding: const EdgeInsets.fromLTRB(8, 4, 8, 4), child: Text(Pure.chat('calls', 'start'), style: _head)),
            if (offered.isEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(8, 0, 8, 6),
                child: Text(Pure.chat('calls', 'no_activities'),
                    style: TextStyle(color: Palette.muted)),
              ),
            for (final a in offered)
              ListTile(
                dense: true,
                leading: _rocket(32, 18),
                title: Text(a['name'] as String? ?? '', style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
                subtitle: Text(Pure.facts([a['app'] as String?, a['host'] as String?]), maxLines: 1, overflow: TextOverflow.ellipsis),
                onTap: () => onStart(a),
              ),
          ]),
        ),
      );
}
