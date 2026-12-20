// What the chat draws of a message that isn't drawing: what we may do to
// it, read from its view (DESIGN.md, The message view). Core decides, for
// the desktop too, and holds to it, so a menu never offers what would be
// refused.

import 'store.dart';

/// The message's `actions`, as flags; none when it has no `actions`.
typedef MessageActions = ({bool canEdit, bool canDelete, bool canPin, bool canThread, bool canReport, bool canReact});

MessageActions messageActions(Json msg) {
  final a = msg['actions'] is Map ? msg['actions'] as Map : const {};
  return (
    canEdit: a['can_edit'] == true,
    canDelete: a['can_delete'] == true,
    canPin: a['can_pin'] == true,
    canThread: a['can_thread'] == true,
    canReport: a['can_report'] == true,
    canReact: a['can_react'] == true,
  );
}
