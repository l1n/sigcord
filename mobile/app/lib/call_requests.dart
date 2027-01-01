// A call on a link we made (docs/design/calls.md, Call links): people ask to
// join and we let them in or refuse them, and anyone in it can be removed.
// Who's asking and whether we may are core's (the call state's `requests`),
// its words too; only the link's admin sees any of it.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'dms.dart' show PersonAvatar;
import 'emoji.dart' show EmojiText;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// "Ada would like to join", or null when nobody's asking.
String? askingLine(GuildStore store) {
  final who = store.calls.requests;
  return who.isEmpty ? null : Pure.joinRequestsLine([for (final a in who) store.nameOf(a)]);
}

/// Everyone asking to join, on the call screen.
class JoinRequests extends StatelessWidget {
  const JoinRequests({super.key, required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) {
    final who = store.calls.requests;
    if (who.isEmpty) return const SizedBox.shrink();
    final w = Pure.callLinkWords;
    final line = askingLine(store)!;
    final one = who.length == 1;
    Widget answers(List<String> them, String no, String yes) => Row(mainAxisSize: MainAxisSize.min, children: [
          TextButton(onPressed: () => store.calls.answerRequests(them, letIn: false), child: Text(w[no] as String)),
          FilledButton(
            style: FilledButton.styleFrom(backgroundColor: Palette.green, visualDensity: VisualDensity.compact),
            onPressed: () => store.calls.answerRequests(them, letIn: true),
            child: Text(w[yes] as String),
          ),
        ]);
    final style = TextStyle(color: darkPalette.header, fontWeight: FontWeight.w600, fontSize: 15);
    return Container(
      margin: const EdgeInsets.fromLTRB(12, 6, 12, 0),
      padding: const EdgeInsets.fromLTRB(12, 6, 10, 6),
      decoration: BoxDecoration(color: const Color(0xFF2B2D31), borderRadius: BorderRadius.circular(14)),
      child: Column(mainAxisSize: MainAxisSize.min, children: [
        if (!one) Row(children: [Expanded(child: Text(line, style: style)), answers(who, 'refuse_all', 'let_all_in')]),
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 168),
          child: ListView(shrinkWrap: true, padding: EdgeInsets.zero, children: [
            for (final a in who)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 2),
                child: Row(children: [
                  PersonAvatar(store: store, name: store.nameOf(a), seed: a, radius: 16),
                  const SizedBox(width: 10),
                  Expanded(
                    child: EmojiText(one ? line : store.nameOf(a), store: store, ours: one, maxLines: 2, overflow: TextOverflow.ellipsis, style: style),
                  ),
                  answers([a], 'refuse', 'let_in'),
                ]),
              ),
          ]),
        ),
      ]),
    );
  }
}

/// Take [aci] out of the call on our link: core's question, with its two
/// ways.
Future<void> askRemoveFromCall(BuildContext context, GuildStore store, String aci) async {
  final ask = Pure.removeFromCallAsk(store.nameOf(aci));
  final block = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      scrollable: true,
      title: Text(ask['title'] as String),
      content: Text(ask['body'] as String, style: TextStyle(color: Palette.muted)),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
        TextButton(
          style: TextButton.styleFrom(foregroundColor: Palette.danger),
          onPressed: () => Navigator.pop(ctx, true),
          child: Text(ask['block'] as String),
        ),
        FilledButton(onPressed: () => Navigator.pop(ctx, false), child: Text(ask['remove'] as String)),
      ],
    ),
  );
  if (block != null) await store.calls.removeFromCall(aci, block: block);
}
