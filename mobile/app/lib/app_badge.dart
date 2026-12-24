// The number on the app's icon (see DESIGN.md, The app badge): core's
// count (FFI app_badge), the same as the desktop's Dock, with the same
// rules: every unread message under Signal, muted and hidden chats left
// out, and mentions in servers. The phone had none.
//
// iOS shows it on the icon ("setBadge" on the notify channel: Notify.swift).
// Android has no such call: its launchers count what the notifications
// say, as Signal's app relies on, so each chat's notification carries
// that chat's share (FFI app_badge's `chat`; Notify.kt's setNumber), and
// the shares add up to the count.

import 'native.dart' show Guild;
import 'notify.dart' show NativeNotify;

class AppBadge {
  AppBadge(this.guild);
  final Guild guild;

  /// What the icon says now, as last set (null: not yet).
  int? shown;
  bool _asking = false;
  bool _again = false;

  /// Ask core for the count, and set the icon if it changed. Asks made
  /// while one is on its way are one more after it.
  Future<void> update() async {
    if (_asking) {
      _again = true;
      return;
    }
    _asking = true;
    try {
      do {
        _again = false;
        final n = ((await guild.call('app_badge') as Map?)?['count'] as num?)?.toInt() ?? 0;
        if (n != shown) {
          shown = n;
          await NativeNotify.setBadge(n);
        }
      } while (_again);
    } catch (_) {
      // No account open now (signed out mid-ask): the next ask sets it.
    } finally {
      _asking = false;
    }
  }

  /// For [group]'s notification: the count, and that chat's share of it.
  Future<({int count, int chat})?> forChat(String group) async {
    try {
      final b = await guild.call('app_badge', {'group': group}) as Map?;
      if (b == null) return null;
      return (count: (b['count'] as num?)?.toInt() ?? 0, chat: (b['chat'] as num?)?.toInt() ?? 0);
    } catch (_) {
      return null;
    }
  }

  /// Signed out: no number on the icon.
  Future<void> clear() async {
    shown = 0;
    await NativeNotify.setBadge(0);
  }
}
