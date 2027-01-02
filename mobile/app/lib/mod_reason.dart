// A moderator's optional reason (Discord's), for Kick, Ban and Time Out.
// guild-core hands over the field (its label, words and limit, on
// member_actions) and the audit log's line with it; the change carries what
// was typed, and core trims and cuts it. Here we only draw the box.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show EmojiText;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// The Reason box, as `field` (a ReasonField) describes it.
Widget reasonBox(TextEditingController c, Json field) => TextField(
      key: const ValueKey('reason'),
      controller: c,
      maxLength: field['max'] as int?,
      textCapitalization: TextCapitalization.sentences,
      decoration: InputDecoration(
        labelText: field['label'] as String?,
        hintText: field['placeholder'] as String?,
        helperText: field['hint'] as String?,
        helperMaxLines: 12,
      ),
    );

/// The question core gives (a Confirm: Kick's, Ban's, a report's Delete
/// or Time Out), with the Reason box when it asks for one, and its button
/// red where it says `danger`. Names in it draw as Twemoji. Null when
/// cancelled; otherwise what was typed ('' for none).
Future<String?> confirmModeration(BuildContext context, GuildStore store, Json ask) async {
  final field = ask['reason'] as Json?;
  final c = TextEditingController();
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: EmojiText(ask['title'] as String, store: store, ours: true),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          EmojiText(ask['body'] as String, store: store, ours: true, style: TextStyle(color: Palette.muted)),
          if (field != null) ...[const SizedBox(height: 12), reasonBox(c, field)],
        ]),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
        FilledButton(
          key: const ValueKey('confirm-action'),
          style: ask['danger'] == true ? FilledButton.styleFrom(backgroundColor: Palette.dangerFill, foregroundColor: Colors.white) : null,
          onPressed: () => Navigator.pop(ctx, true),
          child: Text(ask['action'] as String),
        ),
      ],
    ),
  );
  // Not disposed here: the dialog still draws it while it closes.
  return ok == true ? c.text : null;
}

/// A question from core with no Reason box (Block, Leave server, the
/// deletes, Report spam's aside): whether its button was pressed.
Future<bool> confirmAsk(BuildContext context, GuildStore store, Json ask) async => await confirmModeration(context, store, ask) != null;
