// Who reacted, who voted for each answer, who has played one of ours: one
// sheet, with a strip along the top to switch where there's more than one
// list (a message's reactions: All, then each emoji, as Discord's and
// Signal's). Core makes the lists (people_list: guild_core::views::people;
// DESIGN.md, Who reacted), each row a person with an id, so it has their
// photo and opens their card. The sheet follows the message while it's open.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'admin.dart' show showMemberSheet;
import 'dms.dart' show PersonAvatar;
import 'emoji.dart';
import 'message_view.dart' show messageActions;
import 'messages.dart' show PackImage, superGlow;
import 'profiles.dart' show showProfile;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// Someone's card: a member's in a server, else their profile.
void openPerson(BuildContext context, GuildStore store, String aci) {
  final m = store.isHome ? null : store.memberList.where((x) => x['aci'] == aci).firstOrNull;
  if (m != null) {
    showMemberSheet(context, store, m);
  } else {
    showProfile(context, store, aci);
  }
}

/// A reaction's picture: a server's emoji, or a standard one.
class ReactionGlyph extends StatelessWidget {
  const ReactionGlyph({super.key, required this.store, required this.r, required this.size});
  final GuildStore store;
  final Json r;
  final double size;

  @override
  Widget build(BuildContext context) {
    final custom = (r['custom'] as Map?)?.cast<String, dynamic>();
    if (custom != null) return PackImage.segment(store, custom, size);
    final files = r['twemoji'] as List?;
    if (files?.isNotEmpty == true) return TwemojiImage(files: files, size: size, text: r['label'] as String?);
    return EmojiGlyph(r['label'] as String? ?? '', store: store, size: size);
  }
}

/// Who reacted to [msg], open on [r]'s people.
Future<void> showReactors(BuildContext context, GuildStore store, Json msg, Json r) =>
    showPeople(context, store, msg, (m) => {'reactions': m['reactions'] ?? const []}, open: r['label'] as String?);

/// Who voted for what in [msg]'s poll.
Future<void> showVoters(BuildContext context, GuildStore store, Json msg) => showPeople(context, store, msg, (m) => {'poll': m['poll']});

/// Everyone who has opened or played [msg], one of ours.
Future<void> showViewers(BuildContext context, GuildStore store, Json msg) => showPeople(context, store, msg, (m) => {'viewed': m['viewed']});

/// [of] is what core lists, from the message as it is now.
Future<void> showPeople(BuildContext context, GuildStore store, Json msg, Json Function(Json msg) of, {String? open}) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) => PeopleSheet(store: store, msg: msg, of: of, open: open),
    );

class PeopleSheet extends StatefulWidget {
  const PeopleSheet({super.key, required this.store, required this.msg, required this.of, this.open});
  final GuildStore store;
  final Json msg;
  final Json Function(Json msg) of;

  /// The key of the tab to open on: a reaction's label.
  final String? open;

  @override
  State<PeopleSheet> createState() => _PeopleSheetState();
}

class _PeopleSheetState extends State<PeopleSheet> {
  GuildStore get store => widget.store;
  late String? tab = widget.open;
  late Json msg = widget.msg;

  bool _same(Json m) => m['sent_at'] == widget.msg['sent_at'] && m['author'] == widget.msg['author'] && m['group'] == widget.msg['group'];

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: store,
        builder: (context, _) {
          // Scrolled out of what's held, or the chat left: as it last was.
          msg = store.messages.where(_same).firstOrNull ?? msg;
          return _sheet(context, Pure.peopleList(widget.of(msg)));
        },
      );

  Widget _sheet(BuildContext context, Json list) {
    final tabs = (list['tabs'] as List).cast<Json>();
    final at = math.max(0, tabs.indexWhere((t) => t['key'] == tab));
    final rows = tabs.isEmpty ? const <Json>[] : (tabs[at]['rows'] as List).cast<Json>();
    final most = tabs.fold<int>(0, (n, t) => math.max(n, (t['rows'] as List).length));
    final rowHeight = math.max(52.0, MediaQuery.textScalerOf(context).scale(15) * 1.4 + 20);
    // As tall as its longest list needs, so switching doesn't resize it.
    final height = math.min(MediaQuery.sizeOf(context).height * 0.6, 84 + math.max(1, most) * rowHeight + 12);
    return SafeArea(
      child: SizedBox(
        height: height,
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          if (tabs.length > 1)
            SizedBox(
              height: 72,
              child: ListView(
                key: const ValueKey('people-tabs'),
                scrollDirection: Axis.horizontal,
                padding: const EdgeInsets.fromLTRB(10, 14, 10, 10),
                children: [for (final (i, t) in tabs.indexed) _tab(t, i == at)],
              ),
            )
          else
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 18, 16, 10),
              child: Row(children: [
                if (tabs.firstOrNull?['reaction'] case final int i) ...[ReactionGlyph(store: store, r: _reaction(i), size: 26), const SizedBox(width: 10)],
                Expanded(
                  child: Text(Pure.facts([list['title'] as String?, if (rows.isNotEmpty) '${rows.length}']),
                      style: TextStyle(fontSize: 17, fontWeight: FontWeight.w800, color: Palette.header)),
                ),
              ]),
            ),
          Divider(height: 1, color: Palette.divider),
          Expanded(
            child: ListView.builder(
              key: ValueKey('people-$at'),
              padding: const EdgeInsets.symmetric(vertical: 4),
              itemCount: rows.length,
              itemBuilder: (context, i) => _row(context, rows[i], all: tabs[at]['reaction'] == null),
            ),
          ),
        ]),
      ),
    );
  }

  Json _reaction(int i) => ((msg['reactions'] as List)[i] as Map).cast<String, dynamic>();

  Widget _tab(Json t, bool on) {
    final reaction = t['reaction'] as int?;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 3),
      child: Semantics(
        button: true,
        selected: on,
        label: t['spoken'] as String,
        excludeSemantics: true,
        onTap: () => setState(() => tab = t['key'] as String),
        child: Material(
          color: on ? Palette.on(context).mention : Palette.input,
          shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(24), side: BorderSide(color: on ? Palette.blurple : Colors.transparent)),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            key: ValueKey('people-tab-${t['key']}'),
            onTap: () => setState(() => tab = t['key'] as String),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14),
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                if (reaction != null)
                  ReactionGlyph(store: store, r: _reaction(reaction), size: 22)
                else
                  ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 160),
                    child: EmojiText(t['label'] as String,
                        store: store,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontWeight: FontWeight.w700, color: on ? Palette.header : Palette.text)),
                  ),
                const SizedBox(width: 7),
                Text('${t['count']}', style: TextStyle(fontWeight: FontWeight.w700, color: on ? Palette.header : Palette.muted)),
              ]),
            ),
          ),
        ),
      ),
    );
  }

  /// [all]: rows of several emoji, each with its own at the end.
  Widget _row(BuildContext context, Json row, {required bool all}) {
    final p = (row['person'] as Map).cast<String, dynamic>();
    final aci = p['aci'] as String, name = p['name'] as String;
    final gave = (row['gave'] as List).cast<Json>();
    // Ours to take back, where it's clear which (each has its own tab).
    final one = gave.length == 1 ? gave.single : null;
    return ListTile(
      key: ValueKey('person-$aci'),
      leading: PersonAvatar(store: store, name: name, seed: aci, radius: 18),
      title: EmojiText(name, store: store, maxLines: 1, overflow: TextOverflow.ellipsis),
      onTap: () => openPerson(context, store, aci),
      trailing: gave.isEmpty
          ? null
          : ConstrainedBox(
              constraints: BoxConstraints(maxWidth: MediaQuery.sizeOf(context).width * 0.5),
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: Row(mainAxisSize: MainAxisSize.min, children: [
                  if (one != null && p['me'] == true && messageActions(msg).canReact)
                    TextButton(
                      key: ValueKey('remove-reaction-${one['reaction']}'),
                      onPressed: () => store.react(msg, (_reaction(one['reaction'] as int)['emoji'] as Map).cast<String, dynamic>(), false, burst: one['burst'] == true),
                      child: Text(Pure.chatWords['remove_reaction'] as String),
                    ),
                  for (final g in gave) ...[
                    if (g['burst'] == true) Tooltip(message: Pure.chat('message', 'super_reaction'), child: const Icon(Icons.auto_awesome_rounded, size: 16, color: superGlow)),
                    if (all) ...[const SizedBox(width: 8), ReactionGlyph(store: store, r: _reaction(g['reaction'] as int), size: 24)],
                  ],
                ]),
              ),
            ),
    );
  }
}
