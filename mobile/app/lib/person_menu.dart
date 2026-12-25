// A person's rows, in every sheet about them (the member's, the profile's,
// their 1:1 chat's): core's (guild_core::person_menu, on `member_actions`),
// in its order and words, as the computer's right-click menu has them.
// Here: what each opens, and its icon.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'admin.dart' show moderationTile;
import 'commands.dart' show AppsTiles;
import 'dms.dart' show blockTile;
import 'emoji.dart' show EmojiText;
import 'friend_map.dart' show showFriendMap;
import 'new_group.dart' show showIntroduce;
import 'pure.dart';
import 'reports.dart' show reportMemberTile;
import 'store.dart';
import 'theme.dart';
import 'trays.dart' show TraysState;

/// What core says we may do to [aci] in the open server, or outside one.
Future<Json> personActions(GuildStore store, String aci, {String? server}) async {
  try {
    return await store.guild.call('member_actions', {'server': server ?? store.serverId, 'member': aci}) as Json? ?? const {};
  } catch (_) {
    return const {};
  }
}

/// [can]'s rows as tiles in [sheet], which closes first. Not Profile (the
/// sheet is that) nor Message (its button is above). [only]: just these,
/// for a chat's menu. [member]: them, as the member list has them.
List<Widget> personTiles(BuildContext context, BuildContext sheet, GuildStore store, Json can, Json member, {Set<String>? only}) {
  final aci = member['aci'] as String;
  final name = member['name'] as String? ?? '';
  final out = <Widget>[];
  var line = false;
  for (final r in ((can['rows'] as List?) ?? const []).cast<Json>()) {
    final key = r['key'] as String;
    final label = r['label'] as String;
    if (only != null && !only.contains(key)) continue;
    line |= r['first'] == true && only == null;
    final tile = switch (key) {
      'profile' || 'message' => null,
      'introduce' => ListTile(
          key: const ValueKey('introduce'),
          leading: const Icon(Icons.group_add_outlined),
          title: Text(label),
          onTap: () {
            Navigator.pop(sheet);
            showIntroduce(context, store, aci, name);
          },
        ),
      'invite' => ListTile(
          key: const ValueKey('invite-to-server'),
          leading: const Icon(Icons.person_add_alt_1_rounded),
          title: Text(label),
          trailing: const Icon(Icons.chevron_right_rounded),
          onTap: () {
            Navigator.pop(sheet);
            _inviteTo(context, store, aci, label, ((can['invite_to'] as List?) ?? const []).cast<Json>());
          },
        ),
      // The friend map's: how a buzz went is core's words.
      'buzz' => ListTile(
          key: const ValueKey('person-buzz'),
          leading: const Icon(Icons.vibration),
          title: Text(label),
          onTap: () {
            Navigator.pop(sheet);
            // From the member list: how it went shows over the chat, which
            // the list covers.
            context.findAncestorStateOfType<TraysState>()?.closeEndDrawer();
            store.run(() async {
              final said = await store.guild.call('map_buzz', {'aci': aci}) as String?;
              if (said != null) store.showNotice(said);
            });
          },
        ),
      // Its editor for them, on the map: nothing's shared until a mode is
      // chosen there.
      'share_location' => ListTile(
          key: const ValueKey('person-share-location'),
          leading: const Icon(Icons.share_location),
          title: Text(label),
          onTap: () {
            Navigator.pop(sheet);
            showFriendMap(context, store, shareWith: {'aci': aci, 'name': name});
          },
        ),
      // In a server, where the open channel takes ours.
      'apps' => Pure.memberApps(inServer: !store.isHome, canSend: store.channel?['can_send'] == true)
          ? AppsTiles(
              store: store,
              kind: 'user',
              onUse: (command) {
                Navigator.pop(sheet);
                store.useOnMember(aci, command);
              })
          : null,
      'report' => reportMemberTile(context, sheet, store, aci),
      'block' => blockTile(context, sheet, store, aci, name, can['blocked'] == true),
      _ => moderationTile(context, sheet, store, member, can, r),
    };
    if (tile == null) continue;
    // The apps' have a heading of their own, if there are any.
    if (line && out.isNotEmpty && key != 'apps') out.add(const Divider());
    line = false;
    out.add(tile);
  }
  return out;
}

/// The servers [aci] could be invited to; a tap invites them, as the
/// server's own Invite people does.
Future<void> _inviteTo(BuildContext context, GuildStore store, String aci, String title, List<Json> servers) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.85),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Padding(
              padding: const EdgeInsets.all(16),
              child: Text(title, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            ),
            Flexible(
              child: ListView(shrinkWrap: true, children: [
                for (final s in servers)
                  ListTile(
                    key: ValueKey('invite-to-${s['id']}'),
                    leading: CircleAvatar(
                      backgroundColor: Palette.rail,
                      child: EmojiText(s['icon_emoji'] as String? ?? initialOf(s['name'] as String?), store: store, style: TextStyle(color: Palette.text)),
                    ),
                    title: EmojiText(s['name'] as String, store: store),
                    onTap: () {
                      Navigator.pop(ctx);
                      store.invite(s['id'] as String, aci);
                    },
                  ),
              ]),
            ),
          ]),
        ),
      ),
    );
