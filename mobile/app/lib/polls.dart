// Signal polls: a card for a poll message (tap an option to vote; the
// author can end it), and the form to start one from the composer.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'mod_reason.dart' show confirmAsk;
import 'people_sheet.dart' show showVoters;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';
import 'webhook_avatar.dart' show replyName;

class PollCard extends StatelessWidget {
  const PollCard({super.key, required this.store, required this.msg});
  final GuildStore store;
  final Json msg;

  @override
  Widget build(BuildContext context) {
    final poll = msg['poll'] as Json;
    final options = ((poll['options'] as List?) ?? []).cast<Json>();
    final ended = poll['ended'] == true;
    final multiple = poll['allow_multiple'] == true;
    final voters = (poll['voters'] as int?) ?? 0;
    // Core's words for the card (PollView.words), the desktop's too.
    final words = (poll['words'] as Map?)?.cast<String, dynamic>() ?? const {};
    final closed = words['closed'] as String?;

    // Core's answer for what a tap makes our vote (each option's `vote`).
    void tap(int i) {
      if (ended) return;
      store.vote(msg, ((options[i]['vote'] as List?) ?? const []).cast<int>());
    }

    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Container(
        constraints: const BoxConstraints(maxWidth: 380),
        padding: const EdgeInsets.fromLTRB(14, 12, 14, 10),
        decoration: BoxDecoration(color: Palette.on(context).sidebar, borderRadius: BorderRadius.circular(8), border: Border.all(color: Palette.on(context).rail)),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          Row(children: [
            Icon(Icons.poll_rounded, size: 18, color: Palette.muted),
            const SizedBox(width: 6),
            Expanded(
              child: EmojiText(poll['question'] as String? ?? '',
                  store: store, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
            ),
          ]),
          const SizedBox(height: 2),
          Text(words['hint'] as String? ?? '', style: TextStyle(fontSize: 12, color: Palette.muted)),
          const SizedBox(height: 8),
          for (var i = 0; i < options.length; i++) _option(context, options[i], voters, () => tap(i), ended, multiple),
          const SizedBox(height: 4),
          Row(children: [
            Expanded(
              child: Align(
                alignment: Alignment.centerLeft,
                child: Semantics(button: voters > 0, child: InkWell(
                  key: const ValueKey('poll-votes'),
                  borderRadius: BorderRadius.circular(6),
                  // Who voted for what, as Signal's View Votes.
                  onTap: voters == 0 ? null : () => showVoters(context, store, msg),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(vertical: 8),
                    child: Text(Pure.facts([words['tally'] as String?, closed]),
                        style: TextStyle(fontSize: 12.5, color: voters == 0 ? Palette.muted : Palette.link)),
                  ),
                )),
              ),
            ),
            if (msg['is_me'] == true && !ended)
              TextButton(
                style: TextButton.styleFrom(visualDensity: VisualDensity.compact, foregroundColor: Palette.text),
                onPressed: () async {
                  if (await confirmAsk(context, store, Pure.endPollConfirm())) store.endPoll(msg);
                },
                // Its question's button, as the desktop's: "End Poll".
                child: Text(Pure.endPollConfirm()['action'] as String),
              ),
          ]),
        ]),
      ),
    );
  }

  Widget _option(BuildContext context, Json o, int voters, VoidCallback onTap, bool ended, bool multiple) {
    final votes = (o['votes'] as int?) ?? 0;
    final me = o['me'] == true;
    // Core's share of the people who voted (more than 100 in all with
    // several choices), as the desktop shows it.
    final percent = (o['percent'] as int?) ?? 0;
    final frac = percent / 100;
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Tooltip(
        // Core's: who voted for it, or "No votes yet".
        message: o['tip'] as String? ?? '',
        child: Material(
          color: Palette.on(context).input,
          borderRadius: BorderRadius.circular(6),
          clipBehavior: Clip.antiAlias,
          child: Semantics(inMutuallyExclusiveGroup: multiple ? null : true, checked: me, enabled: !ended, child: InkWell(
            onTap: ended ? null : onTap,
            child: Stack(children: [
              Positioned.fill(
                child: FractionallySizedBox(
                  alignment: Alignment.centerLeft,
                  widthFactor: frac,
                  child: Container(color: me ? Palette.accent.withAlpha(0x66) : Palette.muted.withAlpha(0x33)),
                ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
                child: Row(children: [
                  Icon(
                    me
                        ? (multiple ? Icons.check_box_rounded : Icons.radio_button_checked_rounded)
                        : (multiple ? Icons.check_box_outline_blank_rounded : Icons.radio_button_unchecked_rounded),
                    size: 18,
                    color: me ? Palette.blurple : Palette.muted,
                  ),
                  const SizedBox(width: 8),
                  Expanded(child: EmojiText(o['text'] as String? ?? '', store: store, style: const TextStyle(fontSize: 14.5))),
                  // One of several rows from the right would touch the number.
                  if (directionOf(o['text'] as String? ?? '') != null) const SizedBox(width: 8),
                  Text('$votes', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.text)),
                  if (voters > 0) Text('  $percent%', style: TextStyle(fontSize: 12, color: Palette.muted)),
                ]),
              ),
            ]),
          )),
        ),
      ),
    );
  }
}

/// The new-poll form: a question, 2 to 10 options, one answer or several.
Future<void> showCreatePoll(BuildContext context, GuildStore store) async {
  final question = TextEditingController();
  final options = [TextEditingController(), TextEditingController()];
  var multiple = false;
  final sent = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
      // Core's words and Signal's lengths (poll_words), the desktop's too.
      final w = Pure.pollForm(options.length, ch: store.channel);
      final filled = options.where((o) => o.text.trim().isNotEmpty).length;
      final ready = question.text.trim().isNotEmpty && filled >= (w['min_options'] as int);
      return Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              Text(w['title'] as String, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 4),
              Text(w['note'] as String, style: TextStyle(color: Palette.muted)),
              if (store.replyTo case final Json r) ...[
                const SizedBox(height: 8),
                EmojiText(Pure.noReply('poll', replyName(r)), key: const ValueKey('no-reply'), store: store, style: TextStyle(color: Palette.text)),
              ],
              const SizedBox(height: 14),
              TextField(
                controller: question,
                autofocus: true,
                maxLength: w['question_max'] as int,
                decoration: InputDecoration(hintText: w['question_hint'] as String, hintMaxLines: 2, counterText: ''),
                onChanged: (_) => set(() {}),
              ),
              const SizedBox(height: 12),
              for (var i = 0; i < options.length; i++)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: TextField(
                    controller: options[i],
                    maxLength: w['option_max'] as int,
                    decoration: InputDecoration(
                      hintText: w['answer_hint'] as String,
                      counterText: '',
                      suffixIcon: options.length > (w['min_options'] as int)
                          ? IconButton(
                              tooltip: Pure.chat('posts', 'remove_answer'),
                              icon: const Icon(Icons.close),
                              onPressed: () => set(() => options.removeAt(i).dispose()),
                            )
                          : null,
                    ),
                    onChanged: (_) => set(() {}),
                  ),
                ),
              if (w['add'] != null)
                Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton.icon(
                    onPressed: () => set(() => options.add(TextEditingController())),
                    icon: const Icon(Icons.add),
                    label: Text(w['add'] as String),
                  ),
                ),
              Text(w['count'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(w['multiple'] as String),
                value: multiple,
                onChanged: (v) => set(() => multiple = v),
              ),
              const SizedBox(height: 8),
              FilledButton(onPressed: ready ? () => Navigator.pop(ctx, true) : null, child: Text(w['send'] as String)),
            ]),
          ),
        ),
      );
    }),
  );
  if (sent == true) {
    await store.sendPoll(
        question.text.trim(),
        [
          for (final o in options)
            if (o.text.trim().isNotEmpty) o.text.trim()
        ],
        multiple);
  }
}
