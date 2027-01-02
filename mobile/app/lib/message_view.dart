// What the chat draws of a message that isn't drawing: what we may do to
// it, read from its view (DESIGN.md, The message view). Core decides, for
// the desktop too, and holds to it, so a menu never offers what would be
// refused.

import 'store.dart';

// The sheet's Mark unread, where `canMarkUnread` says.
export 'mark_unread.dart' show markUnreadMessageTile;
// And its Forward, where `canForward` says.
export 'forward.dart' show forwardMessageTile;
// Reply Privately, where `canReplyPrivately` says.
export 'reply_privately.dart' show openQuotedIn, quotedFrom, replyPrivately, replyPrivatelyTile;

/// The message's `actions`, as flags; none when it has no `actions`.
typedef MessageActions = ({
  bool canReply,
  bool canReplyPrivately,
  bool canEdit,
  bool canDelete,
  bool canPin,
  bool canThread,
  bool canReport,
  bool canReact,
  bool canMarkUnread,
  bool canForward,
  // The attachments (by place) that may be saved to the favourite GIFs.
  List<int> saveGifs,
});

MessageActions messageActions(Json msg) {
  final a = msg['actions'] is Map ? msg['actions'] as Map : const {};
  return (
    canReply: a['can_reply'] == true,
    canReplyPrivately: a['can_reply_privately'] == true,
    canEdit: a['can_edit'] == true,
    canDelete: a['can_delete'] == true,
    canPin: a['can_pin'] == true,
    canThread: a['can_thread'] == true,
    canReport: a['can_report'] == true,
    canReact: a['can_react'] == true,
    canMarkUnread: a['can_mark_unread'] == true,
    canForward: a['can_forward'] == true,
    saveGifs: [for (final i in (a['save_gifs'] as List?) ?? const []) (i as num).toInt()],
  );
}
