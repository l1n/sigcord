// 1:1 chats under Signal: starting one, message requests, blocking,
// disappearing-message timers, safety numbers and the chat's menus.

import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'chat_style_page.dart' show chatStyleTile;
import 'copy_ids.dart';
import 'emoji.dart';
import 'in_common.dart';
import 'chat_media.dart' show chatMediaTile;
import 'mark_unread.dart';
import 'mod_reason.dart' show confirmAsk;
import 'notify_menu.dart';
import 'person_menu.dart' show personActions, personTiles;
import 'pictures.dart';
import 'plain_group.dart' show PlainGroupTiles;
import 'pure.dart';
import 'reports.dart';
import 'row_sheet.dart';
import 'scheduled.dart' show Scheduling;
import 'steady.dart';
import 'store.dart';
import 'theme.dart';

// A channel's menu has it too (admin.dart).
export 'mark_unread.dart' show markUnreadChatTile;

/// An initial in a coloured circle, for people.
/// Someone's profile photo, or their initial on a colour; with a presence
/// dot when they share it.
class PersonAvatar extends StatelessWidget {
  const PersonAvatar({
    super.key,
    required this.store,
    required this.name,
    required this.seed,
    this.radius = 16,
    this.color,
    this.presence,
    this.ring,
  });
  final GuildStore store;
  final String name;

  /// Their ACI (for the photo and the colour).
  final String seed;
  final double radius;
  final Color? color;

  /// "online", "idle", "dnd", "offline", or ""/null for no dot.
  final String? presence;

  /// The background around the dot (the message pane's when null).
  final Color? ring;

  /// A picture of a name that's read beside it: its initial isn't.
  @override
  Widget build(BuildContext context) => ExcludeSemantics(child: _face(context));

  Widget _face(BuildContext context) {
    final initial = CircleAvatar(
      radius: radius,
      backgroundColor: color ?? avatarColor(seed.isEmpty ? name : seed),
      child: EmojiText(name.isEmpty ? '?' : name.characters.first.toUpperCase(),
          store: store, style: TextStyle(color: Colors.white, fontWeight: FontWeight.w700, fontSize: radius * 0.95)),
    );
    final face = seed.length < 32
        ? initial
        : Loaded<Uint8List>(
            // Whose it is: without it, a row reused for someone else shows
            // the last person's photo until theirs has loaded. The same for
            // every picture in a list.
            key: ValueKey(seed),
            future: store.avatarOf(seed),
            builder: (context, snap) => snap.data == null
                ? initial
                : CircleAvatar(radius: radius, backgroundColor: Palette.rail, backgroundImage: filling(MemoryImage(snap.data!), radius * 2, context)),
          );
    final dot = switch (presence) {
      'online' => Palette.green,
      'idle' => const Color(0xFFF0B232),
      'dnd' => Palette.dangerFill,
      'offline' => const Color(0xFF80848E),
      _ => null,
    };
    if (dot == null) return face;
    final d = (radius * 0.62).clamp(9.0, 16.0);
    return Stack(clipBehavior: Clip.none, children: [
      face,
      Positioned(
        right: -1,
        bottom: -1,
        child: Container(
          width: d,
          height: d,
          decoration: BoxDecoration(color: dot, shape: BoxShape.circle, border: Border.all(color: ring ?? Palette.chat, width: d * 0.2)),
        ),
      ),
    ]);
  }
}

/// Note to Self's avatar: a note on Signal's blue, as Signal draws it. The
/// chat's `note_to_self` (New Message's `me`), from core, says where.
class NoteToSelfAvatar extends StatelessWidget {
  const NoteToSelfAvatar({super.key, this.radius = 16});
  final double radius;

  @override
  Widget build(BuildContext context) => CircleAvatar(
        radius: radius,
        backgroundColor: const Color(0xFF3A76F0),
        child: Icon(Icons.note_alt_outlined, size: radius, color: Colors.white),
      );
}

/// Pick someone and open the 1:1 chat with them. Whom it lists (Note to
/// Self, then contacts A to Z, each named), whom a search finds, what a
/// username search says and the sheet's words are asked of core
/// (new_message_people, Pure.newMessageMatching, find_person,
/// Pure.newMessageWords), the computer's dialog's too.
Future<void> showNewMessage(BuildContext context, GuildStore store, {String? findUsername}) async {
  final people = ((await store.guild.call('new_message_people')) as List).cast<Json>();
  if (!context.mounted) return;
  final words = Pure.newMessageWords;
  final q = TextEditingController();
  // A username (name.42) or a signal.me link: guild-core tells them apart.
  final username = TextEditingController(text: findUsername);
  String? lookup; // what the last username lookup found (or didn't)
  var looking = false;
  Future<void> find(BuildContext ctx, void Function(void Function()) set) async {
    final u = username.text.trim();
    if (u.isEmpty || looking) return;
    set(() {
      looking = true;
      lookup = null;
    });
    try {
      final found = (await store.guild.call('find_person', {'query': u}) as Map).cast<String, dynamic>();
      if (!ctx.mounted) return;
      if (found['aci'] is String) {
        Navigator.pop(ctx, found['aci'] as String);
        return;
      }
      set(() => lookup = found['notice'] as String?);
    } catch (e) {
      set(() => lookup = '$e');
    } finally {
      if (ctx.mounted) set(() => looking = false);
    }
  }

  final picked = await showModalBottomSheet<String>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
      final shown = Pure.newMessageMatching(people, q.text);
      return Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SizedBox(
            height: MediaQuery.sizeOf(ctx).height * 0.7,
            child: LayoutBuilder(
              builder: (ctx, box) => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                // Large text can need more than the sheet has: this part then
                // scrolls by itself, and people keep their share below.
                ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: box.maxHeight * 0.6),
                  child: SingleChildScrollView(
                    primary: false,
                    child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
                      Padding(
                        padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
                        child: Text(words['title'] as String, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
                      ),
                      Padding(
                        padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
                        child: Text(words['intro'] as String, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
                      ),
                      Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 16),
                        child: TextField(
                          controller: q,
                          decoration: InputDecoration(hintText: words['search'] as String, hintMaxLines: 2, prefixIcon: const Icon(Icons.search), isDense: true),
                          onChanged: (_) => set(() {}),
                        ),
                      ),
                      Padding(
                        padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
                        child: Text(words['not_in_contacts'] as String,
                            style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                      ),
                      Padding(
                        padding: const EdgeInsets.fromLTRB(16, 6, 16, 0),
                        child: TextField(
                          controller: username,
                          autocorrect: false,
                          enableSuggestions: false,
                          keyboardType: TextInputType.emailAddress,
                          textInputAction: TextInputAction.search,
                          decoration: InputDecoration(
                            hintText: words['username'] as String,
                            hintMaxLines: 2,
                            prefixIcon: const Icon(Icons.alternate_email_rounded),
                            isDense: true,
                            suffixIcon: looking
                                ? const Padding(
                                    padding: EdgeInsets.all(12),
                                    child: SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2)),
                                  )
                                : IconButton(
                                    tooltip: words['find'] as String, icon: const Icon(Icons.arrow_forward_rounded), onPressed: () => find(ctx, set)),
                          ),
                          onChanged: (_) {
                            if (lookup != null) set(() => lookup = null);
                          },
                          onSubmitted: (_) => find(ctx, set),
                        ),
                      ),
                      // What the search said, else what to type: core's words.
                      Padding(
                        padding: const EdgeInsets.fromLTRB(20, 6, 16, 0),
                        child: Text(lookup ?? words['hint'] as String,
                            key: const ValueKey('new-message-lookup'),
                            style: TextStyle(fontSize: 12.5, color: lookup != null ? Palette.danger : Palette.muted)),
                      ),
                    ]),
                  ),
                ),
                const SizedBox(height: 8),
                Expanded(
                  child: shown.isEmpty
                      ? Center(child: Text(words['empty'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)))
                      : ListView(children: [
                          for (final c in shown)
                            ListTile(
                              key: ValueKey('new-message-${c['aci']}'),
                              leading: c['me'] == true
                                  ? const NoteToSelfAvatar(radius: 18)
                                  : PersonAvatar(store: store, name: c['name'] as String, seed: c['aci'] as String, radius: 18),
                              title: EmojiText(c['name'] as String, store: store),
                              subtitle: c['number'] != null ? Text(c['number'] as String) : null,
                              onTap: () => Navigator.pop(ctx, c['aci'] as String),
                            ),
                        ]),
                ),
              ]),
            ),
          ),
        ),
      );
    }),
  );
  if (picked != null) await store.openDm(picked);
}

/// Above the composer of a chat that's a message request.
class RequestBar extends StatelessWidget {
  const RequestBar({super.key, required this.store, required this.ch});
  final GuildStore store;
  final Json ch;

  /// Three in a row leave no room beside their words; longer than English's,
  /// they take two lines.
  static const _pad = EdgeInsets.symmetric(vertical: 4);

  @override
  Widget build(BuildContext context) {
    final name = ch['name'] as String? ?? '';
    // Its words from core, the computer's too.
    final gate = Pure.chatGate(name, blocked: false);
    String label(String id) => ((gate['buttons'] as List).cast<Map>().firstWhere((b) => b['id'] == id)['label'] as String);
    // Block, Delete and Block & Delete ask first, the question from core
    // (request_confirm, the computer asks the same), red where it says;
    // Accept goes straight ahead.
    Widget btn(String answer) {
      final ask = Pure.requestConfirm(answer, name);
      Future<void> go() async {
        if (ask != null && !await confirmAsk(context, store, ask)) return;
        await store.answerRequest(answer);
      }

      return Expanded(
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 3),
          child: ask == null
              ? FilledButton(
                  key: ValueKey('request-$answer'),
                  style: FilledButton.styleFrom(visualDensity: VisualDensity.compact, padding: _pad),
                  onPressed: go,
                  child: Text(label(answer), textAlign: TextAlign.center))
              : OutlinedButton(
                  key: ValueKey('request-$answer'),
                  style: OutlinedButton.styleFrom(
                    visualDensity: VisualDensity.compact,
                    padding: _pad,
                    foregroundColor: ask['danger'] == true ? Palette.danger : Palette.text,
                    side: BorderSide(color: Palette.on(context).divider),
                  ),
                  onPressed: go,
                  child: Text(label(answer), textAlign: TextAlign.center),
                ),
        ),
      );
    }

    return SafeArea(
      top: false,
      child: Container(
        color: Palette.on(context).sidebar,
        padding: const EdgeInsets.fromLTRB(13, 12, 13, 10),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          EmojiText(gate['title'] as String,
              store: store, textAlign: TextAlign.center, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
          const SizedBox(height: 4),
          EmojiText(
            gate['body'] as String,
            store: store, ours: true,
            textAlign: TextAlign.center,
            style: TextStyle(fontSize: 12.5, color: Palette.muted),
          ),
          const SizedBox(height: 10),
          Row(children: [
            btn('block'),
            btn('delete'),
            btn('block_and_delete'),
          ]),
          const SizedBox(height: 6),
          Row(children: [
            // Where core's can_report_spam says (a request is always one).
            if (ch['can_report_spam'] == true)
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 3),
                  child: OutlinedButton(
                    key: const ValueKey('request-spam'),
                    style: OutlinedButton.styleFrom(
                      visualDensity: VisualDensity.compact,
                      padding: _pad,
                      foregroundColor: Palette.danger,
                      side: BorderSide(color: Palette.on(context).divider),
                    ),
                    onPressed: () => showReportSpam(context, store, ch['group'] as String),
                    child: Text(label('report_spam'), textAlign: TextAlign.center),
                  ),
                ),
              ),
            btn('accept'),
          ]),
        ]),
      ),
    );
  }
}

/// In place of the composer in a chat with someone we blocked.
class BlockedBar extends StatelessWidget {
  const BlockedBar({super.key, required this.store, required this.ch});
  final GuildStore store;
  final Json ch;
  @override
  Widget build(BuildContext context) {
    // Its words from core, the computer's too.
    final gate = Pure.chatGate(ch['name'] as String? ?? '', blocked: true);
    final unblock = (gate['buttons'] as List).cast<Map>().firstWhere((b) => b['id'] == 'unblock')['label'] as String;
    return SafeArea(
      top: false,
      child: Container(
        color: Palette.on(context).sidebar,
        padding: const EdgeInsets.fromLTRB(16, 10, 8, 10),
        child: Row(children: [
          Icon(Icons.block_rounded, color: Palette.muted, size: 20),
          const SizedBox(width: 10),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              EmojiText(gate['title'] as String, store: store, style: TextStyle(color: Palette.text, fontWeight: FontWeight.w600)),
              Text(gate['body'] as String, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
            ]),
          ),
          TextButton(
            onPressed: ch['peer'] == null ? null : () => store.setBlocked(ch['peer'] as String, false),
            child: Text(unblock),
          ),
        ]),
      ),
    );
  }
}

/// A 1:1 chat whose safety number changed: they may have a new phone, or
/// someone may be in the middle.
class SafetyBanner extends StatelessWidget {
  const SafetyBanner({super.key, required this.store, required this.ch});
  final GuildStore store;
  final Json ch;
  @override
  Widget build(BuildContext context) {
    final peer = ch['peer'] as String?;
    return Container(
      color: Palette.on(context).wash(Palette.warning, 0x33),
      padding: const EdgeInsets.fromLTRB(14, 8, 6, 8),
      child: Row(children: [
        Icon(Icons.shield_outlined, color: Palette.warning, size: 20),
        const SizedBox(width: 10),
        Expanded(
          child: EmojiText(Pure.safetyChanged(ch['name'] as String? ?? ''),
              store: store, ours: true, style: TextStyle(fontSize: 13.5, color: Palette.header)),
        ),
        if (peer != null) ...[
          TextButton(onPressed: () => showSafetyNumber(context, store, peer, ch['name'] as String? ?? ''), child: Text(Pure.chat('home', 'safety_view'))),
          TextButton(
            style: TextButton.styleFrom(foregroundColor: Palette.muted),
            onPressed: () => store.run(() async {
              await store.guild.call('ack_safety', {'member': peer});
              await store.reload();
            }),
            child: Text(Pure.chat('home', 'safety_dismiss')),
          ),
        ],
      ]),
    );
  }
}

/// The safety number with [aci]: 60 digits as 12 groups of 5, to compare
/// with what their phone shows.
Future<void> showSafetyNumber(BuildContext context, GuildStore store, String aci, String name) async {
  String? digits;
  String? error;
  try {
    digits = await store.guild.call('safety_number', {'member': aci}) as String;
  } catch (e) {
    error = '$e';
  }
  if (!context.mounted) return;
  final groups = digits == null ? <String>[] : [for (var i = 0; i + 5 <= digits.length; i += 5) digits.substring(i, i + 5)];
  await Navigator.of(context).push(MaterialPageRoute(
    builder: (ctx) => Scaffold(
      appBar: AppBar(title: Text(Pure.dmWords['safety_number'] as String)),
      body: ListView(padding: const EdgeInsets.all(24), children: [
        Center(child: PersonAvatar(store: store, name: name, seed: aci, radius: 36)),
        const SizedBox(height: 12),
        EmojiText(name,
            store: store,
            textAlign: TextAlign.center,
            style: TextStyle(fontSize: 20, fontWeight: FontWeight.w800, color: Palette.header)),
        const SizedBox(height: 24),
        if (groups.isNotEmpty)
          Container(
            padding: const EdgeInsets.symmetric(vertical: 18, horizontal: 12),
            decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(10)),
            child: Column(children: [
              for (var row = 0; row < 3; row++)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 6),
                  child: Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
                    for (var col = 0; col < 4; col++)
                      if (row * 4 + col < groups.length)
                        Text(groups[row * 4 + col],
                            style: TextStyle(
                                fontSize: 20,
                                letterSpacing: 1.5,
                                color: Palette.header,
                                fontFamily: 'monospace',
                                fontFamilyFallback: const ['Menlo', 'Courier'],
                                fontFeatures: const [FontFeature.tabularFigures()])),
                  ]),
                ),
            ]),
          )
        else
          Container(
            padding: const EdgeInsets.all(16),
            decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(10)),
            child: Text(error ?? Pure.chat('home', 'no_safety'), textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
          ),
        const SizedBox(height: 20),
        EmojiText(
          Pure.safetyCompare(name),
          store: store, ours: true,
          textAlign: TextAlign.center,
          style: TextStyle(color: Palette.muted),
        ),
      ]),
    ),
  ));
}

Future<void> showDisappearing(BuildContext context, GuildStore store) async {
  final current = store.channel?['disappearing'] as int?;
  await showModalBottomSheet<void>(
    context: context,
    builder: (ctx) => SafeArea(
      child: SingleChildScrollView(
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
            child: Text(Pure.chat('home', 'disappearing'), style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
            child: Text(Pure.chat('home', 'disappearing_note'),
                style: TextStyle(color: Palette.muted)),
          ),
          RadioGroup<int?>(
            groupValue: current,
            onChanged: (secs) {
              Navigator.pop(ctx);
              store.setDmTimer(secs);
            },
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              // Signal's timers from core (Pure.disappearingChoices), the
              // desktop's too, with one set on another device kept.
              for (final c in Pure.disappearingChoices(current))
                RadioListTile<int?>(
                  dense: true,
                  value: c['secs'] as int?,
                  title: Text(c['label'] as String),
                ),
            ]),
          ),
        ]),
      ),
    ),
  );
}

/// The menu of a chat under Signal (header "⋮", or long-press in the list).
Future<void> showChatMenu(BuildContext context, GuildStore store, Json ch) async {
  final peer = ch['peer'] as String?;
  final dm = ch['kind'] == 'dm';
  final name = ch['name'] as String? ?? '';
  final blocked = ch['blocked'] == true;
  final open = store.group == ch['group'];
  // The mute and notification rows, from core (notify_menu.dart): Mute
  // @name for a 1:1 chat, as Discord's.
  final notify = await NotifyMenu.load(store, ch['group'] as String, channelPlace(store, ch));
  // Once a message request is answered.
  final Json can = !dm || peer == null || ch['request'] == true ? const {} : await personActions(store, peer, server: 'home');
  if (!context.mounted) return;
  await showRows<void>(context, (ctx) => [
    Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
      child: Row(children: [
        if (ch['note_to_self'] == true)
          const NoteToSelfAvatar(radius: 18)
        else if (dm)
          PersonAvatar(store: store, name: name, seed: peer ?? name, radius: 18)
        else
          const Icon(Icons.group_rounded),
        const SizedBox(width: 12),
        Expanded(
          child: EmojiText(name,
              store: store, maxLines: 1, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
        ),
      ]),
    ),
    // Only with something to read (can_mark_read, from core).
    if (ch['can_mark_read'] == true) markReadTile(context, ctx, store, ch),
    // Or Mark unread, with nothing to read (mark_unread.dart).
    if (ch['can_mark_unread'] == true) markUnreadChatTile(ctx, store, ch),
    chatMediaTile(context, ctx, store, ch),
    // A plain group's Invite people, Copy group link and Group settings (plain_group.dart).
    if (!dm) PlainGroupTiles(store: store, group: ch['group'] as String, sheet: ctx),
    // Signal's "groups in common", with our servers first.
    if (dm && peer != null && peer != store.me)
      inCommonFor(store, peer, sheet: ctx, look: InCommonLook.list, request: ch['request'] == true),
    // Core's person rows that aren't below already.
    if (peer != null) ...personTiles(context, ctx, store, can, {'aci': peer, 'name': name}, only: const {'introduce', 'invite', 'buzz', 'share_location'}),
    // From core (can_set_timer): a 1:1 chat, not someone blocked or a
    // request. The sheet sets the open chat's.
    if (ch['can_set_timer'] == true && open)
      ListTile(
        leading: const Icon(Icons.timer_outlined),
        title: Text(Pure.chat('home', 'disappearing')),
        // The timer's name among core's choices (one set elsewhere
        // is among them too).
        subtitle: Text(Pure.disappearingChoices(ch['disappearing'] as int?)
            .firstWhere((c) => c['secs'] == ((ch['disappearing'] as int? ?? 0) > 0 ? ch['disappearing'] : null))['label'] as String),
        onTap: () {
          Navigator.pop(ctx);
          showDisappearing(context, store);
        },
      ),
    // A timer we can't change here: what would let us, from core.
    if (ch['timer_note'] is String) timerNoteTile(ch),
    ...notifyTiles(context, ctx, store, notify),
    chatStyleTile(context, ctx, store, 'chat:${ch['group']}'),
    // From core: a safety number and Block only with someone else,
    // never in Note to Self.
    if (ch['has_safety_number'] == true && peer != null)
      ListTile(
        leading: const Icon(Icons.verified_user_outlined),
        title: Text(Pure.dmWords['view_safety_number'] as String),
        onTap: () {
          Navigator.pop(ctx);
          showSafetyNumber(context, store, peer, name);
        },
      ),
    if (ch['can_block'] == true && peer != null) blockTile(context, ctx, store, peer, name, blocked),
    // Core's can_report_spam: a 1:1 chat or plain group, not Note to Self.
    if (ch['can_report_spam'] == true) reportSpamTile(context, ctx, store, ch),
    // Core's can_delete_chat: any 1:1 chat, Note to Self too.
    if (ch['can_delete_chat'] == true)
      ListTile(
        key: const ValueKey('chat-delete'),
        leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
        title: Text(Pure.dmWords['delete_chat'] as String, style: TextStyle(color: Palette.danger)),
        subtitle: Text(Pure.chat('home', 'delete_note')),
        onTap: () async {
          Navigator.pop(ctx);
          // The question from core, the computer's too: what's scheduled
          // there goes along.
          final group = ch['group'] as String;
          final ask = await store.askDeletingChat(group, name);
          if (context.mounted && await confirmAsk(context, store, ask)) await store.deleteChat(group);
        },
      ),
    // Developer Mode's ids: the person's for a 1:1 chat (copy_ids.dart).
    CopyTiles(store: store, target: {'kind': 'channel', 'group': ch['group']}),
  ]);
}

/// Block or Unblock [name] ([peer]), in a chat's menu or a member's
/// sheet ([sheet] closes first). Block asks first, the question asked of
/// core (block_confirm), and is red where that question is; Unblock asks
/// on neither app.
Widget blockTile(BuildContext context, BuildContext sheet, GuildStore store, String peer, String name, bool blocked) {
  final ask = blocked ? null : Pure.blockConfirm(name);
  final red = ask?['danger'] == true ? Palette.danger : null;
  return ListTile(
    key: const ValueKey('block'),
    leading: Icon(Icons.block_rounded, color: red),
    // Core's words, no name (the menu is theirs), as the computer's menus.
    title: Text(Pure.dmWords[blocked ? 'unblock' : 'block'] as String, style: TextStyle(color: red)),
    subtitle: blocked ? null : Text(Pure.chat('home', 'block_note')),
    onTap: () async {
      Navigator.pop(sheet);
      if (ask != null && !await confirmAsk(context, store, ask)) return;
      await store.setBlocked(peer, !blocked);
    },
  );
}

/// Mark as read, in a chat's or channel's menu: shown where the chat's
/// `can_mark_read` says.
Widget markReadTile(BuildContext context, BuildContext sheet, GuildStore store, Json ch) => ListTile(
      key: const ValueKey('chat-mark-read'),
      leading: const Icon(Icons.mark_chat_read_outlined),
      // Core's words, Discord's casing (the computer's too).
      title: Text(Pure.appWords['mark_read'] as String),
      onTap: () {
        Navigator.pop(sheet);
        store.run(() => store.markReadIn(ch['group'] as String));
      },
    );

/// A disappearing timer we can't change here, with the chat's
/// `timer_note` (how long, and what would let us).
Widget timerNoteTile(Json ch) => ListTile(
      key: const ValueKey('chat-timer-note'),
      leading: const Icon(Icons.timer_outlined),
      title: Text(Pure.chat('home', 'disappearing')),
      subtitle: Text(ch['timer_note'] as String),
    );

/// Everyone we've blocked, with Unblock.
Future<void> showBlocked(BuildContext context, GuildStore store) async {
  await Navigator.of(context).push(MaterialPageRoute(builder: (_) => _BlockedScreen(store: store)));
}

class _BlockedScreen extends StatefulWidget {
  const _BlockedScreen({required this.store});
  final GuildStore store;
  @override
  State<_BlockedScreen> createState() => _BlockedScreenState();
}

class _BlockedScreenState extends State<_BlockedScreen> {
  late Future<List<Json>> list = widget.store.blockedList();
  @override
  Widget build(BuildContext context) => Scaffold(
        appBar: AppBar(title: Text(Pure.chat('home', 'blocked_title'))),
        body: FutureBuilder<List<Json>>(
          future: list,
          builder: (context, snap) {
            final l = snap.data;
            if (l == null) return const Center(child: CircularProgressIndicator());
            if (l.isEmpty) {
              return Center(
                child: Padding(
                  padding: const EdgeInsets.all(24),
                  child: Text(Pure.chat('home', 'no_blocked'),
                      textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                ),
              );
            }
            return ListView(children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 16, 16, 6),
                child: Text(Pure.chat('home', 'blocked_note'), style: TextStyle(color: Palette.muted)),
              ),
              for (final b in l)
                ListTile(
                  leading: PersonAvatar(store: widget.store, name: b['name'] as String? ?? '', seed: b['aci'] as String, radius: 18),
                  title: EmojiText(b['name'] as String? ?? '', store: widget.store),
                  trailing: OutlinedButton(
                    onPressed: () async {
                      await widget.store.setBlocked(b['aci'] as String, false);
                      setState(() => list = widget.store.blockedList());
                    },
                    child: Text(Pure.dmWords['unblock'] as String),
                  ),
                ),
            ]);
          },
        ),
      );
}
