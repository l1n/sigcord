// What was typed or picked in each chat and not sent, so it's there when
// the chat is opened again (docs/design/composing.md, Drafts). One box
// serves every chat, and took its words along to the next one. A thread's
// box is its own (threads.dart), kept here by the thread's id. Kept while
// the app runs, not on disk.

import 'attachments.dart' show PickedFile;
import 'mention_field.dart' show PickedMention;

typedef ChatDraft = ({String text, List<PickedMention> mentions, List<PickedFile> files, bool viewOnce, (String, List<PickedMention>)? caption});

class ChatDrafts {
  final _of = <String, ChatDraft>{};

  /// [chat] (or thread) is left with [draft] in its box; an empty one is none.
  void leave(String? chat, ChatDraft draft) {
    if (chat == null) return;
    if (draft.text.trim().isEmpty && draft.files.isEmpty) {
      _of.remove(chat);
    } else {
      _of[chat] = draft;
    }
  }

  /// What came for a chat from outside its box, and goes after what's in it.
  final _added = <String, String>{};

  /// [text] for [chat], whether it's open or not: its box takes it, after
  /// what's there (messages.dart).
  void add(String chat, String text) => _added.update(chat, (t) => '$t\n$text', ifAbsent: () => text);

  String? takeAdded(String? chat) => _added.remove(chat);

  /// [chat]'s, taken: its box has it now.
  ChatDraft? take(String? chat) => _of.remove(chat);

  /// A text that didn't go, its chat left meanwhile: kept there, unless
  /// something newer is.
  void giveBack(String? chat, String text, List<PickedMention> mentions, [List<PickedFile> files = const [], bool viewOnce = false]) {
    if (chat == null || _of.containsKey(chat)) return;
    leave(chat, (text: text, mentions: mentions, files: files, viewOnce: viewOnce, caption: null));
  }
}
