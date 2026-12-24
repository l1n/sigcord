// The mute and notification rows of the phone's sheets: a server's (its
// menu and its rail long-press), a category's, a channel's and a chat's.
// Which rows, their words and order, and what their pages offer come from
// core (guild_core::notify_menu, Pure.notifyMenu), as the computer's menus
// draw them: Mute … opens its lengths, Unmute … (with until when) unmutes
// at once, Notification Settings opens the levels. Each page is a sheet of
// its own here, where Discord's are submenus.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// One place's rows from core, with the setting they were made from (a
/// mute keeps its level, a level its mute).
class NotifyMenu {
  const NotifyMenu(this.target, this.setting, this.entries);

  /// A server's id, a category's key (Pure.categoryTarget) or a chat's group.
  final String target;
  final Json setting;
  final List<Map<String, dynamic>> entries;

  /// The rows for [target] at [place] ({kind, name?, note_to_self?,
  /// in_category?}), from its setting now.
  static Future<NotifyMenu> load(GuildStore store, String target, Map<String, dynamic> place) async {
    Json s;
    try {
      s = await store.notifySetting(target);
    } catch (_) {
      // Not read (no session yet): as if nothing were set.
      s = const {};
    }
    final entries = Pure.notifyMenu(place,
        level: s['level'] as String? ?? 'default', muted: s['muted'] == true, untilMs: s['forever'] == true ? null : s['muted_until'] as int?);
    return NotifyMenu(target, s, entries);
  }

  String get _level => setting['level'] as String? ?? 'default';
}

/// A server channel's or chat's place, for [NotifyMenu.load]: a 1:1 chat
/// named by who it's with, a channel with whether a category holds it.
Map<String, dynamic> channelPlace(GuildStore store, Json ch) {
  final kind = ch['kind'] as String? ?? 'text';
  final cats = ((store.tree?['categories'] as List?) ?? const []).cast<Map>();
  final held = cats.any((c) => c['id'] != null && ((c['channels'] as List?) ?? const []).any((x) => (x as Map)['group'] == ch['group']));
  return {
    'kind': kind,
    'name': ch['name'] as String? ?? '',
    'note_to_self': ch['note_to_self'] == true,
    'in_category': held,
  };
}

/// The rows in a sheet ([sheet] closes before each acts).
List<Widget> notifyTiles(BuildContext context, BuildContext sheet, GuildStore store, NotifyMenu menu) => [
      for (final e in menu.entries)
        switch (e['kind']) {
          'unmute' => ListTile(
              key: const ValueKey('notify-unmute'),
              leading: const Icon(Icons.notifications_active_outlined),
              title: Text(e['label'] as String),
              subtitle: e['note'] == null ? null : Text(e['note'] as String),
              onTap: () {
                Navigator.pop(sheet);
                store.setNotify(menu.target, level: menu._level);
              },
            ),
          final kind => ListTile(
              key: ValueKey('notify-$kind'),
              leading: Icon(kind == 'mute' ? Icons.notifications_off_outlined : Icons.notifications_none_rounded),
              title: Text(e['label'] as String),
              trailing: const Icon(Icons.chevron_right_rounded),
              onTap: () {
                Navigator.pop(sheet);
                if (kind == 'mute') {
                  showMuteLengths(context, store, menu, e);
                } else {
                  showNotifyLevels(context, store, menu, e);
                }
              },
            ),
        },
    ];

/// Mute …'s page: its lengths; one mutes for that long (none: until
/// turned back on), the level kept.
Future<void> showMuteLengths(BuildContext context, GuildStore store, NotifyMenu menu, Map<String, dynamic> entry) =>
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => SafeArea(
        child: SingleChildScrollView(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            _heading(entry['label'] as String),
            for (final c in (entry['lengths'] as List).cast<Map>())
              ListTile(
                dense: true,
                leading: const Icon(Icons.notifications_off_outlined),
                title: Text(c['label'] as String),
                onTap: () {
                  final secs = c['secs'] as int?;
                  Navigator.pop(ctx);
                  store.setNotify(menu.target,
                      level: menu._level,
                      mutedUntil: secs == null ? null : DateTime.now().add(Duration(seconds: secs)).millisecondsSinceEpoch,
                      forever: secs == null);
                },
              ),
          ]),
        ),
      ),
    );

/// Notification Settings' page: the levels, the one on picked; one sets
/// it, the mute kept.
Future<void> showNotifyLevels(BuildContext context, GuildStore store, NotifyMenu menu, Map<String, dynamic> entry) {
  final levels = (entry['levels'] as List).cast<Map>();
  final on = levels.firstWhere((l) => l['on'] == true, orElse: () => levels.first)['level'] as String;
  final muted = menu.setting['muted'] == true;
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(vertical: 8),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          _heading(entry['label'] as String),
          RadioGroup<String>(
            groupValue: on,
            onChanged: (v) {
              Navigator.pop(ctx);
              store.setNotify(menu.target,
                  level: v ?? 'default',
                  mutedUntil: muted ? menu.setting['muted_until'] as int? : null,
                  forever: muted && menu.setting['forever'] == true);
            },
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              for (final l in levels) RadioListTile<String>(dense: true, value: l['level'] as String, title: Text(l['label'] as String)),
            ]),
          ),
          if (entry['footnote'] is String)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
              child: Text(entry['footnote'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
            ),
        ]),
      ),
    ),
  );
}

/// [place]'s rows on their own, in a sheet (the demo's notify step).
Future<void> showNotifyMenu(BuildContext context, GuildStore store, {required String target, required Map<String, dynamic> place}) async {
  final menu = await NotifyMenu.load(store, target, place);
  if (!context.mounted) return;
  await showModalBottomSheet<void>(
    context: context,
    builder: (ctx) => SafeArea(
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: notifyTiles(context, ctx, store, menu)),
    ),
  );
}

Widget _heading(String t) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 10, 16, 4),
      child: Text(t, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w800, color: Palette.header)),
    );
