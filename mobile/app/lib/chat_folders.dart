// Home's plain Signal chats (1:1 chats and groups outside servers), as the
// phone organises them in Signal: its chat folders as chips, pinned chats
// first, archived chats behind an "Archived chats" entry, muted ones dimmed.
// Core reads all of it from Signal's storage service and never writes back.
//
// And "Hide and mute plain Signal chats" (Settings): on this phone only.
// Core keeps hidden chats out of notifications and off the Home badge; here
// Home says they're hidden, with a button to show them.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'screen_reader.dart' show Said;
import 'store.dart' show Json;
import 'theme.dart';

/// Home's list as core's `home` gives it, and what's picked. The store loads
/// it with the channel tree while Home is open.
class HomeChats {
  HomeChats(this._call, this._changed, this._open);
  final Future<dynamic> Function(String method, [Map<String, dynamic> params]) _call;
  final VoidCallback _changed;
  final String? Function() _open;

  /// The folder chip picked ("" for All).
  String folder = '';

  /// Shown although the setting hides them (until the app restarts).
  bool reveal = false;

  /// Listing the archive instead of the folder.
  bool archive = false;

  Json view = const {};

  Future<void> load() async {
    final open = _open();
    view = await _call('home', {'folder': folder, 'reveal': reveal, if (open != null) 'open': open}) as Json;
    // A folder deleted on the phone: back to All.
    folder = view['folder'] as String? ?? '';
    if (((view['archived'] as List?) ?? const []).isEmpty) archive = false;
  }

  /// The chats to list: the folder's, or the archive's.
  List<Json> get chats => view['hidden'] == true ? const [] : ((view[archive ? 'archived' : 'chats'] as List?) ?? const []).cast<Json>();

  Future<void> pick(String id) async {
    folder = id;
    archive = false;
    await load();
    _changed();
  }

  void openArchive(bool on) {
    archive = on;
    _changed();
  }

  Future<void> setReveal(bool on) async {
    reveal = on;
    folder = '';
    await load();
    _changed();
  }

  Future<bool> hidePlain() async => await _call('hide_plain_chats') == true;

  /// Core says so with a tree change, which reloads Home.
  Future<void> setHidePlain(bool on) async {
    reveal = false;
    await _call('set_hide_plain_chats', {'on': on});
  }
}

/// Above Home's chats: Signal's folders as chips, the line saying plain
/// chats are hidden, or the archive's header.
class HomeFolderBar extends StatelessWidget {
  const HomeFolderBar(
      {super.key, required this.view, required this.archive, required this.onFolder, required this.onReveal, required this.onArchive});
  final Json view;
  final bool archive;
  final ValueChanged<String> onFolder;
  final ValueChanged<bool> onReveal;
  final ValueChanged<bool> onArchive;

  @override
  Widget build(BuildContext context) {
    if (view['hidden'] == true) {
      return Container(
        margin: const EdgeInsets.fromLTRB(12, 8, 12, 4),
        padding: const EdgeInsets.fromLTRB(12, 10, 4, 4),
        decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            Icon(Icons.visibility_off_outlined, size: 18, color: Palette.muted),
            const SizedBox(width: 8),
            Expanded(child: Text(view['hidden_line'] as String? ?? '', style: TextStyle(color: Palette.muted))),
          ]),
          Align(alignment: Alignment.centerRight, child: TextButton(onPressed: () => onReveal(true), child: const Text('Show them'))),
        ]),
      );
    }
    if (archive) {
      return Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
        child: Semantics(button: true, child: InkWell(
          borderRadius: BorderRadius.circular(6),
          onTap: () => onArchive(false),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
            child: Row(children: [
              Icon(Icons.arrow_back_rounded, size: 20, color: Palette.muted),
              const SizedBox(width: 8),
              Text('Archived chats', style: TextStyle(fontSize: 15.5, fontWeight: FontWeight.w700, color: Palette.header)),
            ]),
          ),
        )),
      );
    }
    final folders = ((view['folders'] as List?) ?? const []).cast<Json>();
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
      if (view['hide_plain'] == true)
        Padding(
          padding: const EdgeInsets.only(left: 16, right: 8),
          child: Row(children: [
            Expanded(child: Text('Plain chats stay muted.', style: TextStyle(fontSize: 12, color: Palette.muted))),
            TextButton(onPressed: () => onReveal(false), child: const Text('Hide')),
          ]),
        ),
      if (folders.isNotEmpty)
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
          child: Row(children: [
            for (final f in folders)
              Padding(
                padding: const EdgeInsets.only(right: 6),
                child: ChoiceChip(
                  label: Text(((f['unread'] as int?) ?? 0) > 0 ? '${f['name']}  ${f['unread']}' : f['name'] as String,
                      semanticsLabel: Pure.spokenUnread(f['name'] as String, (f['unread'] as int?) ?? 0)),
                  selected: f['id'] == view['folder'],
                  showCheckmark: false,
                  visualDensity: VisualDensity.compact,
                  onSelected: (_) => onFolder(f['id'] as String),
                ),
              ),
          ]),
        ),
    ]);
  }
}

/// Below Home's chats: the way into the archive.
class ArchivedEntry extends StatelessWidget {
  const ArchivedEntry({super.key, required this.view, required this.archive, required this.onOpen});
  final Json view;
  final bool archive;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final n = ((view['archived'] as List?) ?? const []).length;
    if (view['hidden'] == true || archive || n == 0) return const SizedBox.shrink();
    final unread = (view['archived_unread'] as int?) ?? 0;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
      child: Said(Pure.spokenUnread('Archived chats ($n)', unread), onTap: onOpen, child: InkWell(
        borderRadius: BorderRadius.circular(6),
        onTap: onOpen,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
          child: Row(children: [
            Icon(Icons.archive_outlined, size: 20, color: Palette.muted),
            const SizedBox(width: 8),
            Expanded(
                child: Text('Archived chats ($n)',
                    style: TextStyle(fontSize: 15.5, fontWeight: FontWeight.w600, color: Palette.muted))),
            if (unread > 0) Text('$unread', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.header)),
          ]),
        ),
      )),
    );
  }
}

/// Settings' switch for "Hide and mute plain Signal chats".
class HidePlainSwitch extends StatelessWidget {
  const HidePlainSwitch({super.key, required this.value, required this.onChanged});
  final bool? value;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) => SwitchListTile(
        secondary: const Icon(Icons.visibility_off_outlined),
        title: const Text('Hide and mute plain Signal chats'),
        subtitle: const Text('DMs and groups that aren’t servers: off Home, no notifications, no badge. Only on this phone.'),
        value: value ?? false,
        onChanged: value == null ? null : onChanged,
      );
}

/// [HidePlainSwitch] reading and setting core's value.
class HidePlainTile extends StatefulWidget {
  const HidePlainTile({super.key, required this.chats});
  final HomeChats chats;
  @override
  State<HidePlainTile> createState() => _HidePlainTileState();
}

class _HidePlainTileState extends State<HidePlainTile> {
  bool? _on;

  @override
  void initState() {
    super.initState();
    widget.chats.hidePlain().then((v) {
      if (mounted) setState(() => _on = v);
    });
  }

  @override
  Widget build(BuildContext context) => HidePlainSwitch(
        value: _on,
        onChanged: (v) {
          setState(() => _on = v);
          widget.chats.setHidePlain(v);
        },
      );
}
