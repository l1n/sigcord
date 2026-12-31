// The emoji, GIF and sticker button of a message box, the chat's and a
// thread's, and the panel it opens under it (expressions.dart, held by
// panel_dock.dart; see DESIGN.md, The expression panel). What the panel
// offers now is core's (Pure.pickerChoices), the computer's buttons too.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show PickedEmoji;
import 'expressions.dart';
import 'gifs.dart' show SendGif;
import 'panel_dock.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// One button for all three, always the same one: it opens on what was used
/// last, and is the keyboard's while the panel's [open].
class ExpressionsButton extends StatelessWidget {
  const ExpressionsButton({super.key, required this.open, required this.onPressed});
  final bool open;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => IconButton(
        key: const ValueKey('expressions'),
        tooltip: Pure.pickerWords[open ? 'keyboard' : 'open'] as String,
        onPressed: onPressed,
        icon: Icon(open ? Icons.keyboard_outlined : Icons.emoji_emotions_outlined, color: Palette.muted),
      );
}

/// The panel in [dock], writing in [text]. What goes at once waits while a
/// message may not go [now] (slowmode), and an edit takes only emoji.
ExpressionPanel composerPanel({
  required GuildStore store,
  required GlobalKey<PanelDockState> dock,
  required TextEditingController text,
  required bool editing,
  required bool now,
  required void Function(Json sticker) onSticker,
  required SendGif sendGif,
  VoidCallback? onTyped,
}) =>
    ExpressionPanel(
      store: store,
      docked: true,
      choices: [for (final c in Pure.pickerChoices(editing: editing, now: now)) Expression.named(c)],
      initial: dock.currentState?.choice,
      onChoice: (c) => dock.currentState?.chose(c),
      onSearching: (on) => dock.currentState?.searching(on),
      onEmoji: (e) {
        insertEmoji(text, e);
        onTyped?.call();
      },
      onBackspace: () => backspaceEmoji(store, text),
      onSticker: onSticker,
      sendGif: sendGif,
    );

/// A standard emoji goes in as the character itself, so several can follow
/// each other; a custom one as :name:.
void insertEmoji(TextEditingController text, PickedEmoji e) {
  final picked = e.custom != null ? '${e.insertText} ' : e.insertText;
  final sel = text.selection;
  final at = sel.isValid ? sel.start : text.text.length;
  final t = text.text.replaceRange(at, sel.isValid ? sel.end : at, picked);
  text.value = TextEditingValue(text: t, selection: TextSelection.collapsed(offset: at + picked.length));
}

/// The panel's ⌫: the selection, a custom emoji whole, or one character.
void backspaceEmoji(GuildStore store, TextEditingController text) {
  final sel = text.selection;
  final end = sel.isValid ? sel.end : text.text.length;
  var from = sel.isValid ? sel.start : end;
  if (from == end) {
    if (end == 0) return;
    final before = text.text.substring(0, end);
    final custom = RegExp(r':(\w+): ?$').firstMatch(before);
    from = custom != null && store.emoji.any((e) => e['name'] == custom[1]) ? custom.start : before.characters.skipLast(1).toString().length;
  }
  text.value = TextEditingValue(text: text.text.replaceRange(from, end, ''), selection: TextSelection.collapsed(offset: from));
}
