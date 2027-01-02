// Profiles (Signal profile name, about, photo) and presence (online, idle,
// do not disturb, a custom status): the profile sheet, our own status
// picker, and keeping presence honest when the app goes to the background.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'copy_ids.dart' show CopyTiles;
import 'dms.dart';
import 'emoji.dart';
import 'image_viewer.dart' show viewAvatar;
import 'in_common.dart';
import 'notify_profiles.dart' show NotifyProfilesTile, showNotifyProfiles;
import 'own_username.dart';
import 'person_menu.dart' show personActions, personTiles;
import 'pure.dart';
import 'screen_reader.dart' show Said;
import 'store.dart';
import 'theme.dart';

/// The states' icons (the choices, their names and hints are core's:
/// MyPresenceView.choices).
const presenceStates = [
  ('online', Icons.circle),
  ('idle', Icons.dark_mode_rounded),
  ('dnd', Icons.do_not_disturb_on_rounded),
  ('offline', Icons.circle_outlined),
];

Color? presenceColor(String? p) => switch (p) {
      'online' => Palette.green,
      'idle' => const Color(0xFFF0B232),
      'dnd' => Palette.dangerFill,
      'offline' => const Color(0xFF80848E),
      _ => null,
    };

/// A member's custom status as one line ("🦉 on owl watch"), or null
/// (Pure.statusLine).
String? statusLine(Json m) => Pure.statusLine(m['status_text'] as String?, m['status_emoji'] as String?);

/// Goes offline while the app is in the background and back to the chosen
/// state when it returns (only when we share presence at all).
class PresenceKeeper with WidgetsBindingObserver {
  PresenceKeeper(this.store);
  final GuildStore store;

  void start() => WidgetsBinding.instance.addObserver(this);
  void stop() => WidgetsBinding.instance.removeObserver(this);

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    switch (state) {
      case AppLifecycleState.paused || AppLifecycleState.detached:
        store.guild.call('go_offline').catchError((_) => null);
        didHaveMemoryPressure();
      case AppLifecycleState.resumed:
        store.refreshPresence(resume: true);
      default:
    }
  }

  /// Core's own pictures (pictures.dart has the screen's).
  @override
  void didHaveMemoryPressure() => store.guild.call('let_go_of_memory').catchError((_) => null);
}

/// Someone's profile: photo, names, about, presence; Message and Safety
/// number for others.
Future<void> showProfile(BuildContext context, GuildStore store, String aci, {Json? member}) async {
  Json? p;
  try {
    p = await store.guild.call('profile', {'member': aci}) as Json;
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  final can = await personActions(store, aci);
  if (!context.mounted) return;
  final self = aci == store.me;
  final m = member ?? store.memberList.where((x) => x['aci'] == aci).firstOrNull;
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(16, 20, 16, 12),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          ProfileHeader(store: store, aci: aci, profile: p!, member: m),
          if (!self) ...[const SizedBox(height: 12), inCommonFor(store, aci, sheet: ctx)],
          const SizedBox(height: 16),
          if (!self)
            Row(children: [
              Expanded(
                child: FilledButton.icon(
                  onPressed: () {
                    Navigator.pop(ctx);
                    store.openDm(aci);
                  },
                  icon: const Icon(Icons.chat_bubble_rounded, size: 18),
                  label: Text(Pure.profile('message')),
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: OutlinedButton.icon(
                  onPressed: () {
                    Navigator.pop(ctx);
                    showSafetyNumber(context, store, aci, p!['name'] as String? ?? '');
                  },
                  icon: const Icon(Icons.verified_user_outlined, size: 18),
                  label: Text(Pure.dmWords['view_safety_number'] as String),
                ),
              ),
            ]),
          // Core's rows for them, as the member sheet's (person_menu.dart).
          ...personTiles(context, ctx, store, can, {'aci': aci, 'name': p['name'] ?? m?['name'] ?? ''}),
          // Developer Mode's ids (copy_ids.dart).
          CopyTiles(store: store, target: {'kind': 'user', 'aci': aci}),
        ]),
      ),
    ),
  );
}

/// Photo with presence, name, Signal profile name, custom status and about.
class ProfileHeader extends StatelessWidget {
  const ProfileHeader({super.key, required this.store, required this.aci, required this.profile, this.member});
  final GuildStore store;
  final String aci;
  final Json profile;
  final Json? member;

  @override
  Widget build(BuildContext context) {
    final name = profile['name'] as String? ?? member?['name'] as String? ?? '';
    final profileName = (profile['profile_name'] as String? ?? '').trim();
    final about = (profile['about'] as String? ?? '').trim();
    final aboutEmoji = (profile['about_emoji'] as String? ?? '').trim();
    final presence = member?['presence'] as String?;
    final status = member == null ? null : statusLine(member!);
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Row(children: [
        // Their photo, full size, on a tap (as Signal; nothing without one).
        Said(Pure.spoken('show_picture'), onTap: () => viewAvatar(context, store, aci, name), child: GestureDetector(
          key: const ValueKey('profile-photo'),
          onTap: () => viewAvatar(context, store, aci, name),
          child: PersonAvatar(store: store, name: name, seed: aci, radius: 34, presence: presence, ring: Palette.sidebar),
        )),
        const SizedBox(width: 14),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            EmojiText(name, store: store, style: TextStyle(fontSize: 21, fontWeight: FontWeight.w800, color: Palette.header)),
            if (profileName.isNotEmpty && profileName != name)
              EmojiText(profileName, store: store, style: TextStyle(color: Palette.muted)),
            if (Pure.presenceLabel(presence).isNotEmpty)
              Text(Pure.presenceLabel(presence), style: TextStyle(fontSize: 12.5, color: presenceColor(presence))),
          ]),
        ),
      ]),
      if (status != null) ...[
        const SizedBox(height: 12),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
          child: EmojiText(status, store: store, style: TextStyle(color: Palette.text)),
        ),
      ],
      if (about.isNotEmpty || aboutEmoji.isNotEmpty) ...[
        const SizedBox(height: 12),
        Text(Pure.profile('about_me'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        const SizedBox(height: 4),
        EmojiText([aboutEmoji, about].where((s) => s.isNotEmpty).join(' '), store: store, style: TextStyle(color: Palette.text)),
      ],
    ]);
  }
}

/// Our own status: share presence at all, which state, a custom status.
Future<void> showMyStatus(BuildContext context, GuildStore store) async {
  await store.refreshPresence();
  if (!context.mounted) return;
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => ListenableBuilder(
      listenable: store,
      builder: (ctx, _) {
        final me = store.myPresence;
        final share = me['share'] == true;
        final state = me['state'] as String? ?? 'online';
        final status = me['status_line'] as String? ?? '';
        final icons = {for (final (v, i) in presenceStates) v: i};
        return SafeArea(
          child: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
                child: Row(children: [
                  PersonAvatar(
                      store: store, name: Pure.notice('you'), seed: store.me, radius: 22, presence: share ? state : null, ring: Palette.sidebar),
                  const SizedBox(width: 12),
                  Text(Pure.profile('your_status'), style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
                ]),
              ),
              SwitchListTile(
                title: Text(Pure.profile('share')),
                // As the desktop's: your custom status is sent either way.
                subtitle: Text(Pure.profile('about_sharing')),
                value: share,
                onChanged: (v) => store.setPresence(share: v),
              ),
              const Divider(height: 1),
              for (final c in (me['choices'] as List? ?? const []).cast<Map>())
                ListTile(
                  enabled: share,
                  leading: Icon(icons[c['state']] ?? Icons.circle, color: share ? presenceColor(c['state'] as String?) : Palette.muted, size: 20),
                  title: Text(c['label'] as String? ?? ''),
                  subtitle: (c['hint'] as String? ?? '').isEmpty ? null : Text(c['hint'] as String),
                  trailing: share && state == c['state'] ? Icon(Icons.check_rounded, color: Palette.blurple) : null,
                  onTap: () => store.setPresence(state: c['state'] as String?),
                ),
              const Divider(height: 1),
              NotifyProfilesTile(
                store: store,
                onTap: () {
                  Navigator.pop(ctx);
                  showNotifyProfiles(context, store);
                },
              ),
              // Sent to our servers with sharing off too.
              ListTile(
                leading: const Icon(Icons.emoji_emotions_outlined),
                title: Text(status.isEmpty ? Pure.profile('set_status') : status),
                subtitle: me['until'] != null ? Text(Pure.statusClears(Pure.whenLabel(me['until'] as int))) : null,
                trailing: status.isEmpty
                    ? const Icon(Icons.chevron_right)
                    : IconButton(
                        tooltip: Pure.profile('clear_status'),
                        icon: const Icon(Icons.close_rounded),
                        onPressed: () => store.setCustomStatus(null, null, null),
                      ),
                onTap: () => showCustomStatus(ctx, store),
              ),
              OwnUsername(
                call: store.guild.call,
                changes: store.guild.changes,
                builder: (_, view) => CopyUsernameTile(view: view, say: store.showNotice),
              ),
              const SizedBox(height: 8),
            ]),
          ),
        );
      },
    ),
  );
}

/// Text, an emoji, and when to clear it.
Future<void> showCustomStatus(BuildContext context, GuildStore store) async {
  final me = store.myPresence;
  // Core's choices, Discord's order; the first (Today) is the default.
  final clearAfter = (me['clear_after'] as List? ?? const []).cast<String>();
  final text = TextEditingController(text: me['text'] as String? ?? '');
  var emoji = me['emoji'] as String? ?? '';
  var clear = 0;
  final ok = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Text(Pure.profile('status_title'), style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 12),
              Row(children: [
                InkWell(
                  borderRadius: BorderRadius.circular(24),
                  onTap: () async {
                    final picked = await showEmojiPicker(ctx, store);
                    final v = picked?.reaction['v'];
                    if (picked != null && picked.reaction['t'] == 'unicode' && v is String) set(() => emoji = v);
                  },
                  child: Semantics(
                    button: true,
                    label: Pure.spoken('set_status_emoji'),
                    child: CircleAvatar(
                      radius: 24,
                      backgroundColor: Palette.rail,
                      child: emoji.isEmpty
                          ? Icon(Icons.add_reaction_outlined, color: Palette.muted)
                          : EmojiGlyph(emoji, store: store, size: 26),
                    ),
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: TextField(
                    controller: text,
                    autofocus: true,
                    maxLength: Pure.limits['custom_status'] as int,
                    decoration: InputDecoration(labelText: Pure.profile('happening'), counterText: ''),
                  ),
                ),
              ]),
              const SizedBox(height: 16),
              Text(Pure.profile('clear_after'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              const SizedBox(height: 6),
              Wrap(spacing: 6, runSpacing: 4, children: [
                for (var i = 0; i < clearAfter.length; i++)
                  ChoiceChip(label: Text(clearAfter[i]), selected: clear == i, onSelected: (_) => set(() => clear = i)),
              ]),
              const SizedBox(height: 16),
              FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(Pure.button('save'))),
            ]),
          ),
        ),
      ),
    ),
  );
  if (ok != true) return;
  final words = text.text.trim();
  final until = words.isEmpty && emoji.isEmpty ? null : Pure.statusClearAt(clear);
  await store.setCustomStatus(words, emoji, until);
}
