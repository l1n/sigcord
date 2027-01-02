// Discord's quick switcher on the phone: the "Find or start a conversation"
// box at the top of the channel list. Type a name to jump to a server,
// channel, voice channel, thread or person; start with # for channels, @
// for people, * for servers or ! for voice channels. Nothing typed lists
// what was open lately, then what's unread. guild-core ranks (its
// `quick_switch`) and keeps what was opened lately (`note_visit`), so the
// desktop's ⌘K agrees.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'core_icons.dart';
import 'dms.dart' show NoteToSelfAvatar, PersonAvatar;
import 'emoji.dart' show EmojiText;
import 'pure.dart';
import 'screen_reader.dart' show Said;
import 'store.dart';
import 'theme.dart';
import 'threads.dart' show ThreadScreen;

typedef SwitchCall = Future<dynamic> Function(String method, [Map<String, dynamic> params]);

final _noting = Expando<bool>();

/// Tell core each chat [store] opens, from the first ask on (threads tell
/// it themselves: ThreadScreen). Core keeps them for the switcher.
void noteVisits(GuildStore store) {
  if (_noting[store] == true) return;
  _noting[store] = true;
  var last = store.group;
  void note(String? key) {
    if (key != null && key.isNotEmpty) store.guild.call('note_visit', {'key': key}).catchError((_) => null);
  }

  note(last);
  store.addListener(() {
    if (store.group != last) {
      last = store.group;
      note(last);
    }
  });
}

/// Open the switcher; [onJumped] runs once it has gone somewhere.
Future<void> showQuickSwitcher(BuildContext context, GuildStore store, {VoidCallback? onJumped}) {
  // What's open now isn't where we'd go back to.
  final open = [if (store.group case final g?) g];
  // Held now: [context] may be a tray's, gone once the chat slides back.
  final nav = Navigator.of(context);
  return nav.push(MaterialPageRoute(
    builder: (ctx) => QuickSwitcher(
      call: store.guild.call,
      open: open,
      store: store,
      onPick: (item) async {
        Navigator.of(ctx).pop();
        await jumpTo(nav, store, item);
        onJumped?.call();
      },
    ),
  ));
}

/// Go where a switcher result points.
Future<void> jumpTo(NavigatorState nav, GuildStore store, Json item) async {
  final id = item['id'] as String;
  final group = item['group'] as String?;
  switch (item['kind']) {
    case 'server':
      if (store.serverId != id) await store.selectServer(id, openFirst: true);
    case 'person' when group == null:
      await store.openDm(id, jump: true);
    default:
      if (group == null) return;
      // Back from there comes back here.
      await store.jumpToChat(group, server: item['server'] as String?);
      if (item['kind'] != 'thread' || !nav.mounted) return;
      final t = (await store.threads(group: group)).where((t) => t['id'] == id).firstOrNull;
      // Not awaited: the trays close now, not when the thread does.
      if (t != null && nav.mounted) nav.push(MaterialPageRoute(builder: (_) => ThreadScreen(store: store, thread: t)));
  }
}

class QuickSwitcher extends StatefulWidget {
  const QuickSwitcher({super.key, required this.call, this.open = const [], required this.onPick, this.store});

  /// guild-core's `quick_switch` (the store's guild.call).
  final SwitchCall call;

  /// What's on screen now (a chat's group), left out of the recents.
  final List<String> open;
  final void Function(Json item) onPick;

  /// For emoji and photos; plain names and letters without one.
  final GuildStore? store;

  @override
  State<QuickSwitcher> createState() => _QuickSwitcherState();
}

class _QuickSwitcherState extends State<QuickSwitcher> {
  final q = TextEditingController();
  List<Json> results = [];
  bool loaded = false;
  int _seq = 0;

  /// Discord's prefixes, a tap away: they're fiddly to type on a phone.
  static List<(String, String)> get prefixes => [
        for (final (key, word) in const [('#', 'channels'), ('@', 'people'), ('*', 'servers'), ('!', 'voice')]) (key, Pure.chat('find', word)),
      ];

  @override
  void initState() {
    super.initState();
    _run();
  }

  @override
  void dispose() {
    q.dispose();
    super.dispose();
  }

  Future<void> _run() async {
    final seq = ++_seq;
    List<Json> found;
    try {
      found = ((await widget.call('quick_switch', {'query': q.text, 'open': widget.open})) as List).cast<Json>();
    } catch (_) {
      found = [];
    }
    // Only the newest query's answer counts.
    if (!mounted || seq != _seq) return;
    setState(() {
      results = found;
      loaded = true;
    });
  }

  void _prefix(String p) {
    var t = q.text.trimLeft();
    if (t.isNotEmpty && prefixes.any((x) => x.$1 == t[0])) t = t.substring(1);
    q.value = TextEditingValue(text: '$p$t', selection: TextSelection.collapsed(offset: p.length + t.length));
    _run();
  }

  @override
  Widget build(BuildContext context) {
    final t = q.text.trim();
    final idle = t.isEmpty;
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: TextField(
          key: const ValueKey('switcher-box'),
          controller: q,
          autofocus: true,
          textInputAction: TextInputAction.go,
          decoration: InputDecoration(hintText: Pure.chat('find', 'where_to'), border: InputBorder.none, filled: false),
          onChanged: (_) => _run(),
          onSubmitted: (_) {
            if (results.isNotEmpty) widget.onPick(results.first);
          },
        ),
      ),
      body: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        SizedBox(
          height: 48,
          child: ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6), children: [
            for (final (p, label) in prefixes)
              Padding(
                padding: const EdgeInsets.only(right: 8),
                child: ActionChip(
                  label: Text('$p $label'),
                  backgroundColor: t.startsWith(p) ? Palette.selected : Palette.input,
                  side: BorderSide(color: Palette.divider),
                  onPressed: () => _prefix(p),
                ),
              ),
          ]),
        ),
        if (idle && results.isNotEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 4),
            child: Text(Pure.chat('find', 'recent'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
          ),
        Expanded(
          child: results.isEmpty
              ? (loaded
                  ? Padding(
                      padding: const EdgeInsets.all(24),
                      child: Text(Pure.switchEmpty(q.text), textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                    )
                  : const SizedBox())
              : ListView.builder(
                  keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
                  itemCount: results.length,
                  itemBuilder: (context, i) => _row(results[i]),
                ),
        ),
      ]),
    );
  }

  Widget _row(Json it) {
    final store = widget.store;
    final name = it['name'] as String? ?? '';
    final where = it['context'] as String? ?? '';
    final mentions = it['mentions'] as int? ?? 0;
    final unread = (it['unread'] as int? ?? 0) > 0 && it['muted'] != true;
    final style = TextStyle(fontSize: 16, color: Palette.header, fontWeight: mentions > 0 || unread ? FontWeight.w700 : FontWeight.w500);
    Widget text(String s, TextStyle st, {bool ours = false}) => store == null
        ? Text(s, maxLines: 1, overflow: TextOverflow.ellipsis, style: st)
        : EmojiText(s, store: store, ours: ours, maxLines: 1, overflow: TextOverflow.ellipsis, style: st);
    return Said(it['spoken'] as String? ?? name, onTap: () => widget.onPick(it), child: ListTile(
      key: ValueKey('switch:${it['kind']}:${it['id']}'),
      leading: SizedBox(width: 36, child: Center(child: _icon(it))),
      title: text(name, style),
      subtitle: where.isEmpty ? null : text(where, TextStyle(fontSize: 12.5, color: Palette.muted), ours: true),
      trailing: mentions > 0
          ? Container(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
              decoration: BoxDecoration(color: Palette.dangerFill, borderRadius: BorderRadius.circular(10)),
              child: Text('$mentions', style: TextStyle(color: Palette.onAccent, fontSize: 12, fontWeight: FontWeight.w700)),
            )
          : unread
              ? Container(width: 8, height: 8, decoration: BoxDecoration(color: Palette.unread, shape: BoxShape.circle))
              : null,
      onTap: () => widget.onPick(it),
    ));
  }

  Widget _icon(Json it) {
    final store = widget.store;
    final name = it['name'] as String? ?? '';
    final kind = it['kind'] as String?;
    if (kind == 'person') {
      if (it['note_to_self'] == true) return const NoteToSelfAvatar(radius: 16);
      return store != null
          ? PersonAvatar(store: store, name: name, seed: it['id'] as String, radius: 16)
          : CircleAvatar(radius: 16, backgroundColor: avatarColor(it['id'] as String? ?? name), child: Text(initialOf(name)));
    }
    if (kind == 'server') {
      final icon = it['icon'] as String?;
      return Container(
        width: 32,
        height: 32,
        alignment: Alignment.center,
        decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(10)),
        // Twemoji, as the rail draws it: the system's font drew 🦉 as a
        // missing glyph on the iOS simulator.
        child: icon != null && store != null
            ? EmojiText(icon, store: store, maxLines: 1, emojiSize: 22)
            : Text(icon ?? initialOf(name), style: TextStyle(fontSize: icon == null ? 14 : 18, color: Palette.header, fontWeight: FontWeight.w700)),
      );
    }
    // Core's icon for its kind, as the channel list's (core_icons.dart).
    final glyph = chatIcon(switch (kind) {
      'thread' || 'group' => kind,
      _ => it['channel_kind'] as String?,
    });
    return Icon(glyph, color: Palette.muted, size: 22);
  }
}
