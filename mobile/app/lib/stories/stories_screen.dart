// Stories, as Signal lists them (see DESIGN.md, Stories): a button on the
// rail under Home (a ring while someone's story is unviewed; gone while
// stories are off), then the list: ours on top with their views and "Add a
// story", everyone else's rows in core's order (unviewed first, then
// newest), each with a ring until viewed, and the people and groups we
// hid under "Hidden stories". A long press hides or shows a row; the menu
// turns stories off (Signal's setting), which deletes ours for everyone.
// guild-core works out the order, the ring, the times and the counts.

import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../mod_reason.dart' show confirmAsk;
import '../pictures.dart';
import '../pure.dart';
import '../row_sheet.dart';
import '../screen_reader.dart' show HeldMenu;
import '../steady.dart';
import '../store.dart';
import '../theme.dart';
import 'stories_model.dart';
import 'story_card.dart';
import 'story_composer.dart';
import 'story_viewer.dart';

/// Open the stories list.
Future<void> showStories(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => StoriesScreen(store: store)));

/// The rail's stories button, under the "@": a ring while there's an
/// unviewed story; hidden while stories are off.
class StoriesRailButton extends StatelessWidget {
  const StoriesRailButton({super.key, required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) {
    final m = StoriesModel.of(store);
    return ListenableBuilder(
      listenable: m,
      builder: (context, _) {
        if (!m.on) return const SizedBox.shrink();
        final n = m.unviewed;
        return Padding(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: Center(
            child: Stack(clipBehavior: Clip.none, children: [
              Tooltip(
                message: n > 0 ? 'Stories, $n new' : 'Stories',
                child: Semantics(button: true, child: InkWell(
                  key: const ValueKey('open-stories'),
                  customBorder: const CircleBorder(),
                  onTap: () => showStories(context, store),
                  child: Container(
                    width: 48,
                    height: 48,
                    padding: EdgeInsets.all(n > 0 ? 3.5 : 0),
                    decoration: n > 0 ? BoxDecoration(shape: BoxShape.circle, border: Border.all(color: Palette.accent, width: 2.5)) : null,
                    child: CircleAvatar(
                      backgroundColor: Palette.sidebar,
                      child: Icon(Icons.donut_large_rounded, size: n > 0 ? 20 : 24, color: Palette.header),
                    ),
                  ),
                )),
              ),
              if (n > 0)
                Positioned(
                  right: -1,
                  top: -1,
                  child: Container(
                    key: const ValueKey('stories-unviewed'),
                    width: 14,
                    height: 14,
                    decoration: BoxDecoration(color: Palette.accent, shape: BoxShape.circle, border: Border.all(color: Palette.rail, width: 3)),
                  ),
                ),
            ]),
          ),
        );
      },
    );
  }
}

/// Settings' "Stories": where they're turned on again (the rail's button
/// is gone while they're off).
class StoriesSettingsTile extends StatelessWidget {
  const StoriesSettingsTile({super.key, required this.store, required this.onTap});
  final GuildStore store;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final m = StoriesModel.of(store);
    return ListenableBuilder(
      listenable: m,
      builder: (context, _) => ListTile(
        key: const ValueKey('settings-stories'),
        leading: const Icon(Icons.donut_large_rounded),
        title: Text(Pure.settingsTitle('stories')),
        subtitle: Text(m.on ? Pure.settingsNote('stories') : Pure.settingsWords['off'] as String),
        onTap: onTap,
      ),
    );
  }
}

class StoriesScreen extends StatefulWidget {
  const StoriesScreen({super.key, required this.store});
  final GuildStore store;

  @override
  State<StoriesScreen> createState() => _StoriesScreenState();
}

class _StoriesScreenState extends State<StoriesScreen> {
  late final StoriesModel model = StoriesModel.of(widget.store);
  bool hiddenOpen = false;

  @override
  void initState() {
    super.initState();
    model.load();
  }

  Future<void> _turnOff() async {
    if (await confirmAsk(context, widget.store, Pure.storiesOffConfirm())) await _try(() => model.setOn(false));
  }

  Future<void> _try(Future<void> Function() f) async {
    try {
      await f();
    } catch (e) {
      if (mounted) ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text('$e'), backgroundColor: Palette.input));
    }
  }

  Future<void> _rowActions(Json row) async {
    final hidden = row['hidden'] == true;
    final name = row['name'] as String? ?? '';
    final pick = await showRows<String>(context, (ctx) => [
      ListTile(
        key: ValueKey(hidden ? 'story-show' : 'story-hide'),
        leading: Icon(hidden ? Icons.visibility_outlined : Icons.visibility_off_outlined),
        title: Text(hidden ? 'Show story' : 'Hide story'),
        onTap: () => Navigator.pop(ctx, hidden ? 'show' : 'hide'),
      ),
    ]);
    if (!mounted || pick == null) return;
    if (pick == 'show') return _try(() => model.hide(row, false));
    if (await confirmAsk(context, widget.store, Pure.hideStoryConfirm(name))) await _try(() => model.hide(row, true));
  }

  Future<void> _open(List<Json> rows, int i, {int? at}) async {
    await showStoryViewer(context, widget.store, rows: rows, row: i, at: at);
    await model.load();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: model,
        builder: (context, _) {
          final on = model.on;
          return Scaffold(
            appBar: AppBar(
              title: const Text('Stories'),
              actions: [
                if (on)
                  IconButton(
                    key: const ValueKey('stories-add'),
                    tooltip: 'Add a story',
                    icon: const Icon(Icons.add_circle_outline_rounded),
                    onPressed: () => addStory(context, widget.store),
                  ),
                if (on)
                  PopupMenuButton<String>(
                    key: const ValueKey('stories-menu'),
                    onSelected: (v) {
                      if (v == 'off') _turnOff();
                    },
                    itemBuilder: (_) => const [PopupMenuItem(key: ValueKey('stories-turn-off'), value: 'off', child: Text('Turn off stories'))],
                  ),
              ],
            ),
            body: !model.loaded
                ? const Center(child: CircularProgressIndicator())
                : !on
                    ? _Off(onTurnOn: () => _try(() => model.setOn(true)))
                    : _list(),
          );
        },
      );

  Widget _list() {
    final mine = model.mine, rows = model.rows, hidden = model.hidden;
    final store = widget.store;
    return ListView(children: [
      _Header('My Stories'),
      for (final (i, s) in mine.indexed)
        ListTile(
          key: ValueKey('my-story-$i'),
          leading: StoryThumb(store: store, story: s, width: 36),
          title: Text(((s['views'] as Map?)?['label'] as String?) ?? '', style: TextStyle(fontWeight: FontWeight.w600, color: Palette.header)),
          subtitle: Text([s['time'], if ((s['audience'] as String? ?? '').isNotEmpty) s['audience']].join(' · '), style: TextStyle(color: Palette.muted)),
          onTap: () => _open([myRow(mine)], 0, at: i),
        ),
      ListTile(
        key: const ValueKey('stories-add-tile'),
        leading: _MyFace(store: store),
        title: Text('Add a story', style: TextStyle(fontWeight: FontWeight.w600, color: Palette.header)),
        subtitle: Text('A photo, video or text, for 24 hours', style: TextStyle(color: Palette.muted)),
        onTap: () => addStory(context, store),
      ),
      Divider(height: 16, color: Palette.divider),
      if (rows.isEmpty)
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
          child: Text('No new stories. Stories from your Signal connections and groups show here.', style: TextStyle(color: Palette.muted)),
        ),
      for (final (i, r) in rows.indexed) _RowTile(store: store, row: r, onTap: () => _open(rows, i), onLongPress: () => _rowActions(r)),
      if (hidden.isNotEmpty) ...[
        ListTile(
          key: const ValueKey('stories-hidden-toggle'),
          title: Text('Hidden stories', style: TextStyle(fontWeight: FontWeight.w600, color: Palette.muted)),
          trailing: Icon(hiddenOpen ? Icons.expand_less_rounded : Icons.expand_more_rounded, color: Palette.muted),
          onTap: () => setState(() => hiddenOpen = !hiddenOpen),
        ),
        if (hiddenOpen)
          for (final (i, r) in hidden.indexed) _RowTile(store: store, row: r, onTap: () => _open(hidden, i), onLongPress: () => _rowActions(r)),
      ],
      const SizedBox(height: 24),
    ]);
  }
}

class _Header extends StatelessWidget {
  const _Header(this.text);
  final String text;
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 14, 16, 4),
        child: Text(text, style: TextStyle(fontSize: 13, fontWeight: FontWeight.w700, color: Palette.muted)),
      );
}

/// Stories off: what that means, and on again.
class _Off extends StatelessWidget {
  const _Off({required this.onTurnOn});
  final VoidCallback onTurnOn;

  @override
  Widget build(BuildContext context) => Center(
        child: Padding(
          padding: const EdgeInsets.all(32),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.donut_large_rounded, size: 48, color: Palette.faint),
            const SizedBox(height: 12),
            Text('Stories are off', key: const ValueKey('stories-off'), style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 6),
            Text('Turn them on to share photos, videos and text that disappear after 24 hours, and to see your connections’ stories.',
                textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
            const SizedBox(height: 16),
            FilledButton(key: const ValueKey('stories-turn-on'), onPressed: onTurnOn, child: const Text('Turn on stories')),
          ]),
        ),
      );
}

/// One person's or group's stories: their photo, ringed while one is
/// unviewed, their name and the newest one's age.
class _RowTile extends StatelessWidget {
  const _RowTile({required this.store, required this.row, required this.onTap, required this.onLongPress});
  final GuildStore store;
  final Json row;
  final VoidCallback onTap, onLongPress;

  @override
  Widget build(BuildContext context) {
    final ring = row['unviewed'] == true;
    final list = stories(row);
    return HeldMenu(open: onLongPress, child: ListTile(
      key: ValueKey('story-row-${row['chat']}'),
      leading: StoryFace(store: store, row: row, ring: ring),
      title: Text(row['name'] as String? ?? '',
          maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: ring ? FontWeight.w700 : FontWeight.w500, color: Palette.header)),
      subtitle: Text(row['time'] as String? ?? '', style: TextStyle(color: Palette.muted)),
      trailing: list.isEmpty ? null : StoryThumb(store: store, story: list.last, width: 30),
      onTap: onTap,
      onLongPress: onLongPress,
    ));
  }
}

/// A row's person or group, with the ring while a story is unviewed (a
/// faint one once they're all viewed).
class StoryFace extends StatelessWidget {
  const StoryFace({super.key, required this.store, required this.row, this.ring = false, this.radius = 20});
  final GuildStore store;
  final Json row;
  final bool ring;
  final double radius;

  @override
  Widget build(BuildContext context) {
    final aci = row['aci'] as String?;
    final name = row['name'] as String? ?? '';
    final seed = aci ?? row['chat'] as String? ?? name;
    Widget initial() => CircleAvatar(
          radius: radius,
          backgroundColor: avatarColor(seed),
          child: row['is_group'] == true
              ? Icon(Icons.group_rounded, size: radius, color: Colors.white)
              : Text(initialOf(name), semanticsLabel: '', style: TextStyle(color: Colors.white, fontWeight: FontWeight.w700, fontSize: radius * 0.9)),
        );
    final face = aci == null
        ? initial()
        : Loaded<Uint8List>(
            key: ValueKey(aci),
            future: store.avatarOf(aci),
            builder: (context, snap) => snap.data == null ? initial() : CircleAvatar(radius: radius, backgroundImage: filling(MemoryImage(snap.data!), radius * 2, context)),
          );
    return Container(
      key: ring ? const ValueKey('story-ring') : null,
      padding: const EdgeInsets.all(2),
      decoration: BoxDecoration(shape: BoxShape.circle, border: Border.all(color: ring ? Palette.accent : Palette.divider, width: ring ? 2.5 : 1.5)),
      child: face,
    );
  }
}

/// Our photo with a "+", for "Add a story".
class _MyFace extends StatelessWidget {
  const _MyFace({required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) => Stack(clipBehavior: Clip.none, children: [
        Padding(padding: const EdgeInsets.all(3.5), child: StoryFace(store: store, row: {'aci': store.me, 'name': store.myName.isEmpty ? 'You' : store.myName}, radius: 18)),
        Positioned(
          right: -2,
          bottom: -2,
          child: Container(
            decoration: BoxDecoration(color: Palette.accent, shape: BoxShape.circle, border: Border.all(color: Palette.chat, width: 2)),
            child: Icon(Icons.add_rounded, size: 16, color: Palette.onAccent),
          ),
        ),
      ]);
}
