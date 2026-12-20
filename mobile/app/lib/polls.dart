// Signal polls: a card for a poll message (tap an option to vote; the
// author can end it), and the form to start one from the composer.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'mod_reason.dart' show confirmAsk;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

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
    final mine = [
      for (var i = 0; i < options.length; i++)
        if (options[i]['me'] == true) i
    ];

    void tap(int i) {
      if (ended) return;
      final next = multiple ? (mine.contains(i) ? (List.of(mine)..remove(i)) : [...mine, i]) : (mine.contains(i) ? <int>[] : [i]);
      store.vote(msg, next..sort());
    }

    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Container(
        constraints: const BoxConstraints(maxWidth: 380),
        padding: const EdgeInsets.fromLTRB(14, 12, 14, 10),
        decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(8), border: Border.all(color: Palette.rail)),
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
          Text(ended ? 'Poll ended' : (multiple ? 'Select one or more' : 'Select one'),
              style: TextStyle(fontSize: 12, color: Palette.muted)),
          const SizedBox(height: 8),
          for (var i = 0; i < options.length; i++) _option(context, options[i], voters, () => tap(i), ended, multiple),
          const SizedBox(height: 4),
          Row(children: [
            Expanded(
              child: Text('$voters ${voters == 1 ? 'vote' : 'votes'}${ended ? ' · Final results' : ''}',
                  style: TextStyle(fontSize: 12.5, color: Palette.muted)),
            ),
            if (msg['is_me'] == true && !ended)
              TextButton(
                style: TextButton.styleFrom(visualDensity: VisualDensity.compact, foregroundColor: Palette.text),
                onPressed: () async {
                  if (await confirmAsk(context, store, Pure.endPollConfirm())) store.endPoll(msg);
                },
                child: const Text('End poll'),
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
    final names = ((o['voters'] as List?) ?? []).cast<String>();
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Tooltip(
        message: names.isEmpty ? 'No votes yet' : names.join(', '),
        child: Material(
          color: Palette.input,
          borderRadius: BorderRadius.circular(6),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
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
                  Text('$votes', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.text)),
                  if (voters > 0) Text('  $percent%', style: TextStyle(fontSize: 12, color: Palette.muted)),
                ]),
              ),
            ]),
          ),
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
    builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
      final filled = options.where((o) => o.text.trim().isNotEmpty).length;
      final ready = question.text.trim().isNotEmpty && filled >= 2;
      return Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              Text('Create a poll', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 4),
              Text('A Signal poll: everyone in the channel can vote, in any Signal app.', style: TextStyle(color: Palette.muted)),
              const SizedBox(height: 14),
              TextField(
                controller: question,
                autofocus: true,
                maxLength: 200,
                decoration: const InputDecoration(labelText: 'Question', counterText: ''),
                onChanged: (_) => set(() {}),
              ),
              const SizedBox(height: 12),
              for (var i = 0; i < options.length; i++)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: TextField(
                    controller: options[i],
                    maxLength: 100,
                    decoration: InputDecoration(
                      labelText: 'Option ${i + 1}',
                      counterText: '',
                      suffixIcon: options.length > 2
                          ? IconButton(
                              tooltip: 'Remove option',
                              icon: const Icon(Icons.close),
                              onPressed: () => set(() => options.removeAt(i).dispose()),
                            )
                          : null,
                    ),
                    onChanged: (_) => set(() {}),
                  ),
                ),
              if (options.length < 10)
                Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton.icon(
                    onPressed: () => set(() => options.add(TextEditingController())),
                    icon: const Icon(Icons.add),
                    label: const Text('Add option'),
                  ),
                ),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('Allow multiple answers'),
                value: multiple,
                onChanged: (v) => set(() => multiple = v),
              ),
              const SizedBox(height: 8),
              FilledButton(onPressed: ready ? () => Navigator.pop(ctx, true) : null, child: const Text('Send poll')),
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
