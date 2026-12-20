// Discord's long-press on a server in the rail: a sheet of what you'd do to
// that server without opening it. Mark as read, mute or unmute, its
// settings and invite link when our roles allow, and leave (asked first).
// Each is an action the server menu (admin.dart) or the notification
// settings (notify.dart) already has, pointed at this server.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'admin.dart' show showServerSettings;
import 'emoji.dart' show EmojiText;
import 'mod_reason.dart' show confirmAsk;
import 'notify.dart' show showNotifyOptions;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// What the sheet offers for one server: from its rail entry, and its
/// channel tree for our permissions and the invite link.
class ServerSheetInfo {
  const ServerSheetInfo(
      {required this.name, this.markRead = false, this.muted = false, this.settings = false, this.invite, this.leave = false});

  /// [server] as the rail lists it; [tree] as `channels` gives it (null if
  /// it couldn't be read: nothing that needs a permission is offered).
  factory ServerSheetInfo.of(Json server, Json? tree) {
    final owner = tree?['is_owner'] == true;
    // Core's answers: what we may do there, and its settings pages.
    bool can(String what) => (tree?['can'] as Map?)?[what] == true;
    return ServerSheetInfo(
      name: server['name'] as String? ?? '',
      // Something to read, by the rule mark_server_read reads by (muted
      // channels too, which the rail doesn't count).
      markRead: tree?['can_mark_read'] == true,
      muted: server['muted'] == true,
      settings: (tree?['caps'] as Map?)?['overview'] == true,
      invite: can('invite') ? (tree?['invite_link'] as String?) : null,
      // The owner hands the server on first (the server menu's Transfer ownership).
      leave: tree != null && !owner,
    );
  }

  final String name;

  /// Mark as read does something: the tree's `can_mark_read`, from core.
  final bool markRead;
  final bool muted;

  /// We may change its settings.
  final bool settings;

  /// Its invite link, when it's on and we may invite.
  final String? invite;

  /// We may leave (not the owner).
  final bool leave;
}

/// The long-pressed server's sheet, with the store's actions behind it.
Future<void> showServerActions(BuildContext context, GuildStore store, Json server) async {
  final id = server['id'] as String?;
  if (id == null || id == 'home') return;
  Json? tree;
  try {
    tree = id == store.serverId ? store.tree : await store.serverTree(id);
  } catch (_) {}
  if (!context.mounted) return;
  final info = ServerSheetInfo.of(server, tree);
  await showServerSheet(
    context,
    info,
    title: EmojiText(info.name, store: store, maxLines: 1, style: _titleStyle),
    onMarkRead: () => store.markServerRead(id),
    onMute: () => showNotifyOptions(context, store, target: id, noun: 'server'),
    onUnmute: () async {
      try {
        final s = await store.notifySetting(id);
        await store.setNotify(id, level: s['level'] as String? ?? 'default');
      } catch (e) {
        store.showNotice('$e');
      }
    },
    onSettings: () async {
      // Its settings work on the open server.
      if (store.serverId != id) await store.selectServer(id, openFirst: true);
      if (context.mounted) await showServerSettings(context, store);
    },
    onCopyInvite: () {
      Clipboard.setData(ClipboardData(text: info.invite!));
      store.showNotice('Invite link copied.');
    },
    // Asked first, with the server menu's question from core.
    onLeave: () async {
      if (await confirmAsk(context, store, Pure.leaveServerConfirm(info.name))) await store.leaveServer(id);
    },
  );
}

TextStyle get _titleStyle => TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header);

/// The sheet itself: each goes to its action once the sheet is down
/// (`onLeave` asks first).
Future<void> showServerSheet(
  BuildContext context,
  ServerSheetInfo info, {
  Widget? title,
  required Future<void> Function() onMarkRead,
  required Future<void> Function() onMute,
  required Future<void> Function() onUnmute,
  required Future<void> Function() onSettings,
  required void Function() onCopyInvite,
  required Future<void> Function() onLeave,
}) async {
  void go(BuildContext ctx, void Function() f) {
    Navigator.pop(ctx);
    f();
  }

  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
          child: title ?? Text(info.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: _titleStyle),
        ),
        ListTile(
          key: const ValueKey('server-mark-read'),
          leading: const Icon(Icons.mark_chat_read_outlined),
          title: const Text('Mark as read'),
          enabled: info.markRead,
          onTap: () => go(ctx, onMarkRead),
        ),
        ListTile(
          key: const ValueKey('server-mute'),
          leading: Icon(info.muted ? Icons.notifications_active_outlined : Icons.notifications_off_outlined),
          title: Text(info.muted ? 'Unmute server' : 'Mute server'),
          onTap: () => go(ctx, info.muted ? onUnmute : onMute),
        ),
        if (info.settings)
          ListTile(
            key: const ValueKey('server-settings'),
            leading: const Icon(Icons.settings_rounded),
            title: const Text('Server settings'),
            onTap: () => go(ctx, onSettings),
          ),
        if (info.invite != null)
          ListTile(
            key: const ValueKey('server-copy-invite'),
            leading: const Icon(Icons.link_rounded),
            title: const Text('Copy invite link'),
            onTap: () => go(ctx, onCopyInvite),
          ),
        if (info.leave)
          ListTile(
            key: const ValueKey('server-leave'),
            leading: Icon(Icons.logout_rounded, color: Palette.danger),
            title: Text('Leave server', style: TextStyle(color: Palette.danger)),
            onTap: () => go(ctx, onLeave),
          ),
      ]),
    ),
  );
}
