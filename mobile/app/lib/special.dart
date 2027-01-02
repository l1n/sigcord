// What only official Signal sends (guild-core's special.rs), drawn as
// Signal Desktop draws it: a shared contact's card with Message and Copy
// number; a payment or gift badge as a notice that it needs the phone; a
// story reply's "Replied to your story" line above its text; a story
// reaction and a newer Signal's message as a quiet line. A story reply or
// reaction links to its story while it's still here. guild-core works
// out every line, so the desktop says the same (see DESIGN.md, What
// official Signal sends).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'copied.dart';
import 'dms.dart' show PersonAvatar;
import 'emoji.dart';
import 'pictures.dart';
import 'stories/story_viewer.dart' show StoryQuote;
import 'steady.dart';
import 'store.dart';
import 'theme.dart';
import 'pure.dart';

/// The message's special view, if it has one.
Json? specialOf(Json msg) => msg['deleted'] == true ? null : (msg['special'] as Map?)?.cast<String, dynamic>();

/// One line for lists (search results, the inbox) and the reply bar.
String? specialSummary(Json msg) => specialOf(msg)?['summary'] as String?;

IconData _icon(String kind) => switch (kind) {
      'contact' => Icons.contact_page_outlined,
      'payment' => Icons.credit_card_rounded,
      'gift_badge' => Icons.card_giftcard_rounded,
      'story_reply' || 'story_reaction' => Icons.donut_large_rounded,
      _ => Icons.info_outline_rounded,
    };

/// What goes in a message tile, before its text.
class SpecialPart extends StatelessWidget {
  const SpecialPart({super.key, required this.store, required this.special});
  final GuildStore store;
  final Json special;

  @override
  Widget build(BuildContext context) {
    final kind = special['kind'] as String? ?? '';
    final text = special['text'] as String? ?? '';
    // The story it answers, while it's still here (see DESIGN.md, Stories).
    final story = (special['story'] as Map?)?.cast<String, dynamic>();
    final quote = story == null ? null : StoryQuote(store: store, link: story);
    switch (kind) {
      case 'contact':
        return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          for (final c in ((special['contacts'] as List?) ?? const []).cast<Map>()) ContactCard(store: store, c: c.cast<String, dynamic>()),
        ]);
      case 'story_reply':
        return Padding(
          key: const ValueKey('story-reply'),
          padding: const EdgeInsets.only(bottom: 2),
          // The story goes under the words where a longer language's leave it
          // no room beside them.
          child: Wrap(spacing: 6, runSpacing: 2, crossAxisAlignment: WrapCrossAlignment.center, children: [
            Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(_icon(kind), size: 14, color: Palette.muted),
              const SizedBox(width: 6),
              Flexible(child: EmojiText(text, store: store, ours: true, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 13, color: Palette.muted))),
            ]),
            if (quote != null) quote,
          ]),
        );
      case 'story_reaction':
        return Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
          _QuietLine(store: store, kind: kind, text: text, detail: special['detail'] as String? ?? ''),
          if (quote != null) quote,
        ]);
      case 'unsupported':
        return _QuietLine(store: store, kind: kind, text: text, detail: special['detail'] as String? ?? '');
      default:
        return _Notice(store: store, special: special);
    }
  }
}

/// A story reaction, or a message we can't read: as Signal's own notices.
class _QuietLine extends StatelessWidget {
  const _QuietLine({required this.store, required this.kind, required this.text, required this.detail});
  final GuildStore store;
  final String kind, text, detail;

  @override
  Widget build(BuildContext context) => Padding(
        key: ValueKey('special-$kind'),
        padding: const EdgeInsets.only(top: 2),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            Icon(_icon(kind), size: 16, color: Palette.muted),
            const SizedBox(width: 6),
            Flexible(child: EmojiText(text, store: store, ours: true, style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic))),
          ]),
          if (detail.isNotEmpty) Text(detail, style: TextStyle(fontSize: 12, color: Palette.muted)),
        ]),
      );
}

/// A payment or gift badge: what happened, and that the phone has it.
class _Notice extends StatelessWidget {
  const _Notice({required this.store, required this.special});
  final GuildStore store;
  final Json special;

  @override
  Widget build(BuildContext context) {
    final kind = special['kind'] as String? ?? '';
    final note = special['note'] as String? ?? '';
    final detail = special['detail'] as String? ?? '';
    return Container(
      key: ValueKey('special-$kind'),
      constraints: const BoxConstraints(maxWidth: 360),
      margin: const EdgeInsets.only(top: 4),
      padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
      decoration: BoxDecoration(color: Palette.on(context).sidebar, borderRadius: BorderRadius.circular(10), border: Border.all(color: Palette.on(context).rail)),
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        CircleAvatar(radius: 18, backgroundColor: Palette.on(context).rail, child: Icon(_icon(kind), size: 20, color: Palette.muted)),
        const SizedBox(width: 10),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(special['title'] as String? ?? '', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
            EmojiText(special['text'] as String? ?? '', store: store, ours: true, style: TextStyle(color: Palette.text)),
            if (note.isNotEmpty) EmojiText('“$note”', store: store, style: TextStyle(color: Palette.text, fontStyle: FontStyle.italic)),
            if (detail.isNotEmpty)
              Padding(padding: const EdgeInsets.only(top: 2), child: Text(detail, style: TextStyle(fontSize: 12.5, color: Palette.muted))),
          ]),
        ),
      ]),
    );
  }
}

/// A shared contact: photo, name, numbers, emails and addresses; Message
/// when a number is a Signal account we know, and Copy number.
class ContactCard extends StatelessWidget {
  const ContactCard({super.key, required this.store, required this.c, this.photoOf});
  final GuildStore store;
  final Json c;

  /// Whose profile photo it goes with, on a card being made
  /// (share_contact.dart).
  final String? photoOf;

  @override
  Widget build(BuildContext context) {
    final name = c['name'] as String? ?? '';
    final org = c['organization'] as String? ?? '';
    final aci = c['aci'] as String?;
    final numbers = ((c['numbers'] as List?) ?? const []).cast<Map>();
    final emails = ((c['emails'] as List?) ?? const []).cast<Map>();
    final addresses = ((c['addresses'] as List?) ?? const []).cast<Map>();
    final avatar = (c['avatar'] as Map?)?.cast<String, dynamic>();
    final initial = name.characters.firstWhere((ch) => ch.trim().isNotEmpty, orElse: () => '?').toUpperCase();
    Widget face(Uint8List? b) => CircleAvatar(
          radius: 24,
          backgroundColor: Palette.blurple,
          backgroundImage: b == null ? null : filling(MemoryImage(b), 48, context),
          child: b == null ? Text(initial, style: const TextStyle(color: Colors.white, fontWeight: FontWeight.w700, fontSize: 18)) : null,
        );
    Widget field(IconData icon, Map f) => Padding(
          padding: const EdgeInsets.only(top: 6),
          child: Row(children: [
            Icon(icon, size: 16, color: Palette.muted),
            const SizedBox(width: 8),
            Flexible(child: SelectableText('${f['value']}', style: TextStyle(color: Palette.text))),
            if ((f['label'] as String? ?? '').isNotEmpty) ...[
              const SizedBox(width: 6),
              Text('${f['label']}', style: TextStyle(fontSize: 12, color: Palette.muted)),
            ],
          ]),
        );
    return Container(
      key: const ValueKey('contact-card'),
      constraints: const BoxConstraints(maxWidth: 360),
      margin: const EdgeInsets.only(top: 4),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(color: Palette.on(context).sidebar, borderRadius: BorderRadius.circular(10), border: Border.all(color: Palette.on(context).rail)),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(children: [
          if (photoOf case final who?) PersonAvatar(store: store, name: name, seed: who, radius: 24) else avatar == null ? face(null) : Loaded<Uint8List>(key: ValueKey(avatar['id']), future: store.attachmentBytes(avatar), builder: (context, snap) => face(snap.data)),
          const SizedBox(width: 12),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              EmojiText(name, store: store, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: FontWeight.w700, fontSize: 16, color: Palette.header)),
              if (org.isNotEmpty) Text(org, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
            ]),
          ),
        ]),
        for (final f in numbers) field(Icons.phone_rounded, f),
        for (final f in emails) field(Icons.mail_outline_rounded, f),
        for (final f in addresses) field(Icons.place_outlined, f),
        if (aci != null || numbers.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: 10),
            child: Wrap(spacing: 8, runSpacing: 8, children: [
              if (aci != null)
                FilledButton.icon(
                  onPressed: () => store.openDm(aci),
                  icon: const Icon(Icons.chat_bubble_rounded, size: 16),
                  label: Text(Pure.chat('message', 'message_them')),
                ),
              if (numbers.isNotEmpty)
                OutlinedButton.icon(
                  onPressed: () {
                    final messenger = ScaffoldMessenger.maybeOf(context);
                    copyText('${numbers.first['value']}', Pure.chat('message', 'number_copied'),
                        (words) => messenger?.showSnackBar(SnackBar(content: Text(words), backgroundColor: Palette.input)),
                        what: Copying.text);
                  },
                  icon: const Icon(Icons.copy_rounded, size: 16),
                  label: Text(Pure.chat('message', 'copy_number')),
                ),
            ]),
          ),
      ]),
    );
  }
}
