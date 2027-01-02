// Discord's long-press on a server in the rail: a sheet of what you'd do to
// that server without opening it. Mark as read, its mute and notification
// rows from core (notify_menu.dart), its settings and invite link when our
// roles allow, and leave (asked first). Each is an action the server menu
// (admin.dart) already has, pointed at this server.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'admin.dart' show showServerSettings;
import 'chat_style_page.dart' show chatStyleTile;
import 'copied.dart';
import 'copy_ids.dart' show CopyTiles;
import 'emoji.dart' show EmojiText;
import 'mod_reason.dart' show confirmAsk;
import 'notify_menu.dart' show NotifyMenu, notifyTiles;
import 'pure.dart';
import 'row_sheet.dart';
import 'server_folders.dart' show arrangeTiles;
import 'store.dart';
import 'theme.dart';

/// What the sheet offers for one server: from its rail entry, and its
/// channel tree for our permissions and the invite link.
class ServerSheetInfo {
  const ServerSheetInfo({required this.name, this.markRead = false, this.settings = false, this.invite, this.leave = false});

  /// [server] as the rail lists it; [tree] as `channels` gives it (null if
  /// it couldn't be read: nothing that needs a permission is offered).
  factory ServerSheetInfo.of(Json server, Json? tree) {
    // Core's answers: what we may do there, and its settings pages.
    return ServerSheetInfo(
      name: server['name'] as String? ?? '',
      // Something to read, by the rule mark_server_read reads by (muted
      // channels too, which the rail doesn't count).
      markRead: tree?['can_mark_read'] == true,
      // Core's: some settings page is ours (the computer's rule too).
      settings: (tree?['caps'] as Map?)?['settings'] == true,
      // Core's: the link only for those who may invite (the computer's too).
      invite: tree?['invite_link'] as String?,
      // Core's: not a server we own (the owner hands it on first, with the
      // server menu's Transfer ownership).
      leave: tree?['can_leave'] == true,
    );
  }

  final String name;

  /// Mark as read does something: the tree's `can_mark_read`, from core.
  final bool markRead;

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
  // Its mute and notification rows, from core.
  final notify = await NotifyMenu.load(store, id, {'kind': 'server'});
  if (!context.mounted) return;
  final info = ServerSheetInfo.of(server, tree);
  await showServerSheet(
    context,
    info,
    title: EmojiText(info.name, store: store, maxLines: 1, style: _titleStyle),
    onMarkRead: () => store.markServerRead(id),
    notify: (sheet) => [...notifyTiles(context, sheet, store, notify), chatStyleTile(context, sheet, store, 'server:$id')],
    // Its folder and its place, for whoever doesn't drag.
    arrange: (sheet) => arrangeTiles(context, sheet, store, {'server': id}),
    onSettings: () async {
      // Its settings work on the open server.
      if (store.serverId != id) await store.selectServer(id, openFirst: true);
      if (context.mounted) await showServerSettings(context, store);
    },
    onCopyInvite: () => copyText(info.invite!, Pure.serverWords('invites')['link_copied'] as String, store.showNotice, what: Copying.link),
    // Asked first, with the server menu's question from core.
    onLeave: () async {
      if (await confirmAsk(context, store, Pure.leaveServerConfirm(info.name))) await store.leaveServer(id);
    },
    // Developer Mode's ids (copy_ids.dart).
    footer: CopyTiles(store: store, target: {'kind': 'server', 'server': id}),
  );
}

TextStyle get _titleStyle => TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header);

/// The sheet itself: each goes to its action once the sheet is down
/// (`onLeave` asks first), [notify]'s rows after Mark As Read, [arrange]'s
/// above Leave, with [footer] below them.
Future<void> showServerSheet(
  BuildContext context,
  ServerSheetInfo info, {
  Widget? title,
  required Future<void> Function() onMarkRead,
  List<Widget> Function(BuildContext sheet)? notify,
  List<Widget> Function(BuildContext sheet)? arrange,
  required Future<void> Function() onSettings,
  required void Function() onCopyInvite,
  required Future<void> Function() onLeave,
  Widget? footer,
}) async {
  void go(BuildContext ctx, void Function() f) {
    Navigator.pop(ctx);
    f();
  }

  await showRows<void>(context, (ctx) => [
    Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
      child: title ?? Text(info.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: _titleStyle),
    ),
    ListTile(
      key: const ValueKey('server-mark-read'),
      leading: const Icon(Icons.mark_chat_read_outlined),
      title: Text(Pure.appWords['mark_read'] as String),
      enabled: info.markRead,
      onTap: () => go(ctx, onMarkRead),
    ),
    ...?notify?.call(ctx),
    if (info.settings)
      ListTile(
        key: const ValueKey('server-settings'),
        leading: const Icon(Icons.settings_rounded),
        // Core's words, the computer's rail menu's too.
        title: Text(Pure.appWords['server_settings'] as String),
        onTap: () => go(ctx, onSettings),
      ),
    if (info.invite != null)
      ListTile(
        key: const ValueKey('server-copy-invite'),
        leading: const Icon(Icons.link_rounded),
        title: Text(Pure.appWords['copy_invite_link'] as String),
        onTap: () => go(ctx, onCopyInvite),
      ),
    ...?arrange?.call(ctx),
    if (info.leave)
      ListTile(
        key: const ValueKey('server-leave'),
        leading: Icon(Icons.logout_rounded, color: Palette.danger),
        title: Text(Pure.appWords['leave_server'] as String, style: TextStyle(color: Palette.danger)),
        onTap: () => go(ctx, onLeave),
      ),
    if (footer != null) footer,
  ]);
}
