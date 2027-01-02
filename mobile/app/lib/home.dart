import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_lock.dart';
import 'appearance.dart';
import 'admin.dart';
import 'background.dart' show showBackgroundSettings, NativeBackground;
import 'age_gate.dart';
import 'arrive.dart';
import 'attachments.dart';
import 'chat_style.dart' show ChatWallpaper, Shows;
import 'chat_style_page.dart' show chatStyleTile;
import 'chat_style_shots.dart' show openChatStyleShot;
import 'core_icons.dart';
import 'history_card.dart';
import 'home_button.dart';
import 'image_viewer.dart' show viewAttachment;
import 'audit.dart';
import 'automod.dart';
import 'backup_import.dart';
import 'backups.dart';
import 'call_links.dart';
import 'call_ui.dart';
import 'calls.dart';
import 'captcha.dart';
import 'chat_folders.dart';
import 'commands.dart';
import 'copy_ids.dart' show DeveloperModeTile;
import 'enter_key.dart' show EnterSendsTile;
import 'pure.dart';
import 'row_sheet.dart';
import 'scheduled.dart';
import 'screen_reader.dart';
import 'stickers.dart';
import 'sticker_perf.dart' show openStickerShot;
import 'sticker_pack.dart' show showStickerPack;
import 'discover.dart';
import 'friend_map.dart';
import 'map_extras.dart' show openMapExtra;
import 'map_play/shown.dart';
import 'debug_log.dart';
import 'dms.dart';
import 'emoji.dart';
import 'events.dart';
import 'fit_title.dart';
import 'follows.dart';
import 'forms.dart';
import 'expressions.dart' show Expression;
import 'panel_dock.dart';
import 'gifs.dart';
import 'forum.dart';
import 'inbox.dart';
import 'invites.dart';
import 'language.dart' show LanguageTile;
import 'link_again.dart';
import 'members.dart';
import 'messages.dart';
import 'bring_over.dart' show MoveOut;
import 'move.dart' show openMoveOf;
import 'move_in.dart';
import 'move_offer.dart' show MoveTile;
import 'my_profile.dart';
import 'name_tag.dart' show afterName;
import 'new_group.dart';
import 'notice_lift.dart';
import 'notify_away_demo.dart';
import 'notify_menu.dart';
import 'notify_profiles.dart';
import 'onboarding.dart';
import 'overrides.dart';
import 'polls.dart';
import 'privacy_page.dart';
import 'people_sheet.dart';
import 'profiles.dart';
import 'data_storage.dart' show DataStorageTile, showDataStorage;
import 'reaction_notify.dart' show ReactionNotifyTile;
import 'read_at_newest.dart' show ReadAtNewestTile;
import 'removing.dart';
import 'search.dart';
import 'server_folders.dart' show RailItems;
import 'server_sheet.dart';
import 'shake.dart';
import 'share_in.dart';
import 'store.dart';
import 'stories/stories_screen.dart';
import 'text_spacing.dart';
import 'theme.dart';
import 'video.dart';
import 'webhooks.dart';
import 'templates.dart';
import 'switcher.dart';
import 'threads.dart';
import 'trays.dart';
import 'update_demo.dart';
import 'updates.dart';

class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key, required this.store});
  final GuildStore store;
  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  /// The chat's trays (trays.dart), which open and close like drawers did.
  final scaffold = GlobalKey<TraysState>();
  GuildStore get store => widget.store;
  late final notifier = store.notifier;
  late final presence = PresenceKeeper(store);
  late final StreamSubscription<void> _rings;
  late final StreamSubscription<GroupRing> _groupRings;
  late final _shake = ShakeAccount.of(store);

  @override
  void initState() {
    super.initState();
    store.addListener(_onStore);
    // A shake opens this account's Debug log, but not in a call (shake.dart).
    ShakeToOpen.instance.enter(_shake);
    // The quick switcher's recents (core's) start here.
    noteVisits(store);
    notifier.onEvent = (_) {
      if (mounted) showEvents(context, store);
    };
    // A friend's burst, ask or answer, pressed: the map at them, or the
    // settings for sharing with them.
    notifier.onMap = (person, share) {
      if (!mounted) return;
      if (FriendMapHub.goTo case final goTo?) return goTo(person, share);
      showFriendMap(context, store, at: share ? null : person['aci'] as String?, shareWith: share ? person : null);
    };
    notifier.onArrive = _arrive;
    notifier.onThread = (thread, at) => unawaited(_openThreadAt(thread, at));
    notifier.homeReady();
    notifier.start();
    presence.start();
    // Someone's calling: the call screen, over whatever's open.
    _rings = store.calls.rings.listen((_) {
      if (mounted) showCallScreen(context, store);
    });
    // A Signal group's call rings us: Join or Decline, over whatever's open.
    _groupRings = store.calls.groupRings.listen((_) {
      if (mounted) showGroupRing(context, store);
    });
    // Already ringing (the app was opened from a ring's notification).
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (store.calls.ringingUs) {
        showCallScreen(context, store);
      } else if (store.calls.groupRing != null) {
        showGroupRing(context, store);
      }
    });
    store.refreshPresence();
    // A signal.group invite link the app was opened with (Android).
    NativeFiles.onLink((url) {
      AppLock.instance.whenOpen(() {
        if (mounted) showJoinServer(context, store, url: url);
      });
    });
    NativeFiles.launchLink().then((url) {
      if (url != null && mounted) showJoinServer(context, store, url: url);
    });
    // Shared to us from another app (Android, iOS): now, or while we're open.
    NativeFiles.shareReady.addListener(_takeShare);
    _takeShare();
    // `--dart-define=SG_OPEN=drawer|members|picker|...` opens a panel at
    // start (for screenshots on simulators without input injection); see
    // _openForScreenshot for the rest. Debug and profile builds also take
    // it from the launch environment (`SIMCTL_CHILD_SG_OPEN=... xcrun simctl
    // launch`, or `am start --es sg_open`), so one build covers every screen
    // (profile: for timings, as the sticker ones).
    // Screenshot runs (SG_OPEN) don't ask for notifications, whose system
    // prompt would cover them; "notify-…" ones show that prompt.
    const open = String.fromEnvironment('SG_OPEN');
    if (open.isNotEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _openForScreenshot(open));
      if (open.startsWith('notify-')) notifier.ask();
    } else if (!kReleaseMode) {
      _launchEnvOpen().then((o) {
        if (o.isNotEmpty && mounted) _openForScreenshot(o);
        if (o.isEmpty || o.startsWith('notify-')) notifier.ask();
      });
    } else {
      notifier.ask();
    }
  }

  /// SG_OPEN from the process environment. Dart sees none on iOS, so the
  /// app's debug channel (AppDelegate.swift) reads it there.
  static Future<String> _launchEnvOpen() async {
    final env = Platform.environment['SG_OPEN'];
    if (env != null) return env;
    try {
      return await const MethodChannel('signal_guilds/debug').invokeMethod<String>('sgOpen') ?? '';
    } on MissingPluginException {
      return '';
    }
  }

  // Not translated: the demo's own chats, people and messages.
  Future<void> _openForScreenshot(String open) async {
    // Screenshot runs make no sound (an incoming call would ring).
    NativeCalls.quiet = true;
    // Give the demo's bots a moment to post their attachments.
    await Future<void>.delayed(const Duration(milliseconds: 1500));
    if (!mounted) return;
    final general = store.allChannels.where((c) => c['name'] == 'general').firstOrNull;
    String? aciOf(String name) => store.memberList.where((m) => m['name'] == name).firstOrNull?['aci'] as String?;
    Future<void> until(bool Function() ok) async {
      for (var i = 0; i < 80 && mounted && !ok(); i++) {
        await Future<void>.delayed(const Duration(milliseconds: 250));
      }
    }

    // For shots whose moment matters (a call ringing): the log says when.
    void ready() => debugPrint('SGSHOT ready $open');
    Future<Json?> seatLounge() async {
      final lounge = store.allChannels.where((c) => c['kind'] == 'voice').firstOrNull;
      if (lounge == null) return null;
      for (final n in ['Ada', 'Grace']) {
        final a = aciOf(n);
        if (a != null) await store.guild.call('demo_call_seat', {'group': lounge['group'], 'who': a});
      }
      await store.peekVoice(force: true);
      return lounge;
    }

    if (open.startsWith('${mapPlayStates}away-')) return unawaited(sendMapPlay(StoreMapSource(store), open));
    if (open.startsWith(mapPlayStates)) {
      mapPlayShow = open;
      return unawaited(showFriendMap(context, store));
    }
    switch (open) {
      case 'drawer':
        scaffold.currentState?.openDrawer();
      case 'members':
        scaffold.currentState?.openEndDrawer();
      case 'switcher':
        showQuickSwitcher(context, store);
      case 'inbox':
        showInbox(context, store);
      case 'picker':
        showEmojiPicker(context, store);
      case 'stickers':
        PanelDock.showOn(Expression.stickers);
      case 'server-menu':
        showServerMenu(context, store);
      case 'server-settings':
        showServerSettings(context, store);
      case 'roles':
        showRoles(context, store);
      case 'role-edit':
        final r = ((store.members?['roles'] as List?) ?? []).cast<Map<String, dynamic>>().firstOrNull;
        if (r != null) showRoleEditor(context, store, role: r);
      case 'bans':
        final linus = [
          for (final s in ((store.members?['sections'] as List?) ?? []).cast<Map<String, dynamic>>())
            for (final m in (s['members'] as List).cast<Map<String, dynamic>>())
              if (m['name'] == 'Linus') m,
        ].firstOrNull;
        if (linus != null) await store.run(() => store.guild.call('ban', {'server': store.serverId, 'member': linus['aci']}));
        if (mounted) showBans(context, store);
      case 'emoji':
        showEmojiManager(context, store);
      case 'nickname':
        showNickname(context, store);
      case 'transfer':
        showTransferOwnership(context, store);
      case 'channel-sheet' || 'channel-edit':
        if (general == null) return;
        open == 'channel-sheet' ? showChannelSheet(context, store, general) : showChannelEditor(context, store, channel: general);
      case 'create-channel':
        showCreateChannel(context, store);
      case 'voice-create':
        showCreateChannel(context, store, kind: 'voice');
      case 'voice-list' || 'voice-channel':
        final lounge = store.allChannels.where((c) => c['kind'] == 'voice').firstOrNull;
        if (lounge == null) return;
        await store.selectChannel(lounge);
        if (open == 'voice-list' && mounted) scaffold.currentState?.openDrawer();
      case 'optin':
        // An opt-in channel to follow, shown in the drawer.
        await store.run(() => store.guild.call('create_channel', {'server': store.serverId, 'name': 'book-club', 'opt_in': true}));
        await Future<void>.delayed(const Duration(milliseconds: 400));
        scaffold.currentState?.openDrawer();
      case 'following':
        await store.run(() => store.guild.call('create_channel', {'server': store.serverId, 'name': 'book-club', 'opt_in': true}));
        await Future<void>.delayed(const Duration(milliseconds: 400));
        final ch = store.allChannels.where((c) => c['name'] == 'book-club').firstOrNull;
        if (ch == null) return;
        await store.follow(ch, true);
        final fresh = store.allChannels.where((c) => c['name'] == 'book-club').firstOrNull;
        if (fresh != null) await store.selectChannel(fresh);
      case 'edit':
        final mine =
            store.messages.lastWhere((m) => m['is_me'] == true && (m['body'] as String? ?? '').isNotEmpty, orElse: () => <String, dynamic>{});
        if (mine.isNotEmpty) store.setEditing(mine);
      case 'edited':
        final mine =
            store.messages.lastWhere((m) => m['is_me'] == true && (m['body'] as String? ?? '').isNotEmpty, orElse: () => <String, dynamic>{});
        if (mine.isNotEmpty) await store.editMessage(mine, '${mine['body']} (tonight, really)');
      case 'image':
        await _attachmentsPosted();
        final m =
            store.messages.lastWhere((m) => store.attachmentsOf(m).any((a) => a['content_type'] == 'image/png'), orElse: () => <String, dynamic>{});
        if (m.isEmpty) return;
        final a = store.attachmentsOf(m).firstWhere((a) => a['content_type'] == 'image/png');
        final b = await store.attachmentBytes(a);
        if (b != null && mounted) viewAttachment(context, store, a, msg: m, thumb: b);
      case 'open-file' || 'share-file':
        await _attachmentsPosted();
        final m =
            store.messages.lastWhere((m) => store.attachmentsOf(m).any((a) => a['content_type'] != 'image/png'), orElse: () => <String, dynamic>{});
        if (m.isNotEmpty) store.openAttachment(store.attachmentsOf(m).first, share: open == 'share-file');
      case 'pick-photo' || 'pick-file':
        await NativeFiles.pick(images: open == 'pick-photo');
      case 'extras' || 'mention':
        // The channel with the demo's poll, pinned link and mention.
        await _extrasPosted();
      case 'spoiler':
        screenshotFlags.add('spoiler');
        await _extrasPosted();
        if (mounted) setState(() {});
      case 'pins':
        await _extrasPosted();
        if (mounted) showPinned(context, store);
      case 'poll-create':
        showCreatePoll(context, store);
      case 'search':
        await _extrasPosted();
        if (mounted) {
          Navigator.of(context).push(MaterialPageRoute(
              builder: (_) => SearchScreen(store: store, scope: store.serverId, scopeName: store.tree?['name'] as String?, initial: 'has:poll')));
        }
      case 'search-home':
        await _extrasPosted();
        if (mounted) {
          Navigator.of(context).push(MaterialPageRoute(builder: (_) => SearchScreen(store: store, initial: 'owl')));
        }
      case 'home' || 'request':
        await _extrasPosted();
        await store.selectServer('home', openFirst: open == 'request');
        if (open == 'home') scaffold.currentState?.openDrawer();
      case 'dm' || 'dm-menu' || 'dm-intro' || 'timer' || 'safety' || 'blocked-bar':
        await _extrasPosted();
        final ada = store.memberList.where((m) => m['name'] == 'Ada').firstOrNull;
        if (ada == null) return;
        await store.openDm(ada['aci'] as String);
        if (open == 'timer' || open == 'dm') {
          await store.setDmTimer(300);
          await store.send('see you at the **2am build**');
        }
        if (open == 'blocked-bar') await store.setBlocked(ada['aci'] as String, true);
        await Future<void>.delayed(const Duration(milliseconds: 400));
        if (!mounted) return;
        if (open == 'dm-menu') showChatMenu(context, store, store.channel!);
        if (open == 'safety') showSafetyNumber(context, store, ada['aci'] as String, 'Ada');
      case 'gif-save' || 'gifs' || 'gifs-empty' || 'gif-sent':
        // Grace's owl GIF in #memes.
        final memes = store.allChannels.where((c) => c['name'] == 'memes').firstOrNull;
        if (memes == null) break;
        await store.selectChannel(memes);
        final owl = store.messages.where((m) => gifAttachmentIndex(m) != null).lastOrNull;
        if (owl == null) break;
        if (open == 'gif-save') {
          store.openActions(owl['sent_at'] as int);
          break;
        }
        if (open != 'gifs-empty') await saveGif(store, owl);
        if (open == 'gif-sent') {
          final saved = ((await store.guild.call('gifs')) as List).cast<Json>();
          if (saved.isNotEmpty) await store.sendGif(saved.first['id'] as String);
          break;
        }
        if (mounted) PanelDock.showOn(Expression.gifs);
      case 'gif-search' || 'gif-search-nokey' || 'gif-search-sent':
        final memes = store.allChannels.where((c) => c['name'] == 'memes').firstOrNull;
        if (memes != null) await store.selectChannel(memes);
        if (open == 'gif-search-nokey') await store.run(() => store.guild.call('set_gif_search_key', {'key': null}));
        if (open == 'gif-search-sent') {
          final found = ((await store.guild.callApart('search_gifs', {'query': 'owl'})) as List).cast<Json>();
          if (found.length > 2) await store.sendFoundGif(found[2]);
          break;
        }
        if (mounted) PanelDock.showOn(Expression.gifs);
      case 'gif-settings':
        if (mounted) showGifSearchSettings(context, store);
      case 'discover' || 'discover-search':
        if (mounted) showDiscover(context, store);
        if (open == 'discover-search') {
          await Future<void>.delayed(const Duration(milliseconds: 300));
          if (mounted) await Navigator.of(context).push(MaterialPageRoute(builder: (_) => DiscoverScreen(store: store, query: 'moth')));
        }
      case 'discovery-settings':
        if (mounted) showDiscoverySettings(context, store);
      case 'friend-map' || 'friend-map-pin' || 'friend-map-share' || 'friend-map-places' || 'friend-map-footprint' || 'friend-map-onboarding' || 'friend-map-sticker' || 'friend-map-sticker-put':
        if (mounted) showFriendMap(context, store, open: open);
      case 'map-explored' || 'map-recap' || 'map-closest' || 'map-listening' || 'map-listening-ask' || 'map-widgets' || 'map-gates':
        if (mounted) openMapExtra(Navigator.of(context), StoreMapSource(store), open);
      case 'vanity':
        screenshotFlags.add('vanity');
        if (mounted) showInvite(context, store);
      case 'join-vanity':
        if (mounted) showJoinServer(context, store, url: 'nightowls.01');
      case 'channel-directory':
        final ann = store.allChannels.where((c) => c['name'] == 'announcements').firstOrNull;
        if (ann != null && mounted) showChannelEditor(context, store, channel: ann);
      case 'call-dm' || 'call-ringing':
        // The demo's call from Grace: ringing at first, then missed (after
        // 60 s; the store fetches again then).
        final grace = store.memberList.where((m) => m['name'] == 'Grace').firstOrNull;
        if (grace != null) await store.openDm(grace['aci'] as String);
        bool ringing() => store.messages.any((m) => m['call'] is Map && (m['call'] as Map)['state'] == 'ringing');
        for (var i = 0; i < 80 && mounted && open == 'call-dm' && ringing(); i++) {
          await Future<void>.delayed(const Duration(seconds: 1));
        }
      case 'call-group':
        // Ada's group call, at the bottom of #memes.
        final memes = store.allChannels.where((c) => c['name'] == 'memes').firstOrNull;
        if (memes != null) await store.selectChannel(memes);
      case 'call-dm-ringing' || 'call-dm-connected':
        // Calling Grace from her DM: ringing, then (the demo's Grace picks
        // up after 3 s) connected. "SGSHOT ready" says when to shoot.
        final grace = aciOf('Grace');
        if (grace == null) return;
        await store.openDm(grace);
        if (!mounted) return;
        unawaited(startDirectCall(context, store, grace));
        final want = open == 'call-dm-ringing' ? 'ringing' : 'connected';
        await until(() => store.calls.phase == want);
        if (open == 'call-dm-connected') {
          await store.calls.toggleSpeaker();
          await Future<void>.delayed(const Duration(seconds: 6));
        }
        ready();
      case 'ring-later' || 'group-ring-later':
        // Stay connected (as a linked account would), then Ada calls in 20 s
        // (or Linus rings the Family group): time to close the app, or lock
        // the phone, and see the ring.
        await NativeBackground.setStay(true);
        // Who, while the server's members are in view.
        final ada = aciOf('Ada'), linus = aciOf('Linus');
        String? family;
        if (open == 'group-ring-later') {
          await store.selectServer('home');
          family = store.allChannels.where((c) => c['name'] == 'Family').firstOrNull?['group'] as String?;
        }
        ready();
        await Future<void>.delayed(const Duration(seconds: 20));
        if (family != null && linus != null) {
          await store.guild.call('demo_call_group_ring', {'group': family, 'who': linus});
        } else if (family == null && ada != null) {
          await store.guild.call('demo_call_ring', {'peer': ada});
        }
      case 'call-incoming':
        // Ada calls us.
        final ada = aciOf('Ada');
        if (ada != null) await store.guild.call('demo_call_ring', {'peer': ada});
        await until(() => store.calls.ringingUs);
        ready();
      case 'voice-sheet' || 'voice-seated':
        // Ada and Grace in #Lounge: the channel list shows them under it,
        // and tapping it opens who's in and Join Voice.
        final lounge = await seatLounge();
        if (lounge == null || !mounted) return;
        scaffold.currentState?.openDrawer();
        if (open == 'voice-sheet') {
          await Future<void>.delayed(const Duration(milliseconds: 600));
          if (mounted) unawaited(showVoiceChannel(context, store, lounge, onChat: () => store.selectChannel(lounge)));
        }
        await Future<void>.delayed(const Duration(seconds: 1));
        ready();
      case 'voice-joined' || 'in-call-bar' || 'voice-in-list':
        // In #Lounge with Ada, Grace (muted) and Linus (joins after us);
        // reactions float up.
        final lounge = await seatLounge();
        if (lounge == null || !mounted) return;
        unawaited(joinGroupCall(context, store, lounge['group'] as String, lounge['name'] as String? ?? 'Lounge'));
        await until(() => store.calls.groupPhase == 'joined');
        final linus = aciOf('Linus'), grace = aciOf('Grace'), ada = aciOf('Ada');
        if (grace != null) await store.guild.call('demo_call_join_by', {'who': grace, 'muted': true});
        if (linus != null) await store.guild.call('demo_call_join_by', {'who': linus, 'muted': false});
        await Future<void>.delayed(const Duration(seconds: 3));
        if (!mounted) return;
        if (open == 'voice-joined') {
          ready();
          // Someone reacts every second (for a minute).
          final who = [ada, grace, linus].whereType<String>().toList();
          for (var i = 0; i < 60 && mounted && store.calls.inGroup && who.isNotEmpty; i++) {
            await store.guild.call('demo_call_react_by', {'who': who[i % who.length], 'value': callReactions[(i * 5) % callReactions.length]});
            await Future<void>.delayed(const Duration(milliseconds: 1000));
          }
          return;
        }
        // Back to the chat: the in-call bar (and us in the channel list).
        Navigator.of(context, rootNavigator: true).maybePop();
        if (general != null) await store.selectChannel(general);
        if (open == 'voice-in-list') scaffold.currentState?.openDrawer();
        await Future<void>.delayed(const Duration(seconds: 1));
        ready();
      case 'stage' || 'stage-hands':
        // A stage, "Town Hall": Ada speaks, we moderate (we own Night Owls),
        // Grace and Linus listen; Grace's hand is up.
        await store.run(() => store.guild.call('create_channel', {'server': store.serverId, 'name': 'Town Hall', 'kind': 'stage'}));
        await until(() => store.allChannels.any((c) => c['kind'] == 'stage'));
        var stage = store.allChannels.where((c) => c['kind'] == 'stage').firstOrNull;
        final ada = aciOf('Ada'), grace = aciOf('Grace'), linus = aciOf('Linus');
        if (stage == null || ada == null || grace == null || linus == null || !mounted) return;
        await store.setSpeaker(stage, ada, true);
        await until(() => ((store.allChannels.where((c) => c['kind'] == 'stage').firstOrNull?['speakers'] as List?) ?? []).isNotEmpty);
        stage = store.allChannels.where((c) => c['kind'] == 'stage').first;
        for (final a in [ada, grace, linus]) {
          await store.guild.call('demo_call_seat', {'group': stage['group'], 'who': a});
        }
        if (open == 'stage') {
          await store.peekVoice(force: true);
          scaffold.currentState?.openDrawer();
          await Future<void>.delayed(const Duration(milliseconds: 600));
          if (mounted) unawaited(showVoiceChannel(context, store, stage));
          await Future<void>.delayed(const Duration(seconds: 1));
          ready();
          return;
        }
        if (!mounted) return;
        unawaited(joinGroupCall(context, store, stage['group'] as String, stage['name'] as String? ?? 'Stage'));
        await until(() => store.calls.groupPhase == 'joined');
        // Linus talks from the audience: our app (a moderator's) asks him to mute.
        await store.guild.call('demo_call_join_by', {'who': linus, 'muted': false});
        await store.guild.call('demo_call_hand_by', {'who': grace, 'raised': true});
        await Future<void>.delayed(const Duration(seconds: 2));
        ready();
      case 'soundboard':
        // In #Lounge with the reaction and soundboard picker open (no sound
        // plays in screenshot runs).
        final lounge = await seatLounge();
        if (lounge == null || !mounted) return;
        screenshotFlags.add('call-picker');
        unawaited(joinGroupCall(context, store, lounge['group'] as String, lounge['name'] as String? ?? 'Lounge'));
        await until(() => store.calls.groupPhase == 'joined');
        await Future<void>.delayed(const Duration(seconds: 2));
        ready();
      case 'call-link' || 'call-link-joined':
        // A call link we made, then its call with Ada in it.
        await store.selectServer('home');
        if (!mounted) return;
        final made = (await linksOf(store).make('Book club')).link;
        if (!mounted) return;
        if (open == 'call-link') {
          unawaited(showCallLink(context, store, made['link'] as String, view: made));
          await Future<void>.delayed(const Duration(seconds: 1));
          ready();
          return;
        }
        unawaited(joinCallLink(context, store, made['link'] as String, 'Book club'));
        await until(() => store.calls.groupPhase == 'joined');
        final ada = aciOf('Ada') ?? (await store.contacts()).where((c) => c['name'] == 'Ada').firstOrNull?['aci'] as String?;
        if (ada != null) await store.guild.call('demo_call_join_by', {'who': ada, 'muted': false});
        await Future<void>.delayed(const Duration(seconds: 2));
        ready();
      case 'call-link-asking':
        // The demo's Board meeting is ours: two people ask to join its call.
        await store.selectServer('home');
        final board = (await linksOf(store).list()).firstWhere((l) => l['title'] == 'Board meeting');
        if (!mounted) return;
        unawaited(joinCallLink(context, store, board['link'] as String, board['title'] as String));
        await until(() => store.calls.requests.length == 2);
        await Future<void>.delayed(const Duration(seconds: 1));
        ready();
      case 'call-links':
        await store.selectServer('home');
        scaffold.currentState?.openDrawer();
        await Future<void>.delayed(const Duration(milliseconds: 600));
        if (mounted) unawaited(showCallLinks(context, store));
        await Future<void>.delayed(const Duration(seconds: 1));
        ready();
      case 'group-join':
        // Linus is in the Family group's call: its header offers Join call.
        final linus = aciOf('Linus');
        await store.selectServer('home');
        final family = store.allChannels.where((c) => c['name'] == 'Family').firstOrNull;
        if (family == null || linus == null) return;
        await store.guild.call('demo_call_seat', {'group': family['group'], 'who': linus});
        await store.selectChannel(family);
        await Future<void>.delayed(const Duration(seconds: 2));
        ready();
      case 'voice-speaking' || 'voice-speaking-list':
        // In #Lounge: Ada and we are talking (green rings), Grace is muted,
        // Linus listens; then the channel list shows the same.
        final lounge = await seatLounge();
        if (lounge == null || !mounted) return;
        unawaited(joinGroupCall(context, store, lounge['group'] as String, lounge['name'] as String? ?? 'Lounge'));
        await until(() => store.calls.groupPhase == 'joined');
        final linus = aciOf('Linus'), grace = aciOf('Grace'), ada = aciOf('Ada');
        if (grace != null) await store.guild.call('demo_call_join_by', {'who': grace, 'muted': true});
        if (linus != null) await store.guild.call('demo_call_join_by', {'who': linus, 'muted': false});
        for (final a in [ada, store.me].whereType<String>()) {
          await store.guild.call('demo_call_speaking', {'who': a, 'on': true});
        }
        await until(() => store.calls.speaking.length == 2);
        await Future<void>.delayed(const Duration(seconds: 2));
        if (!mounted) return;
        if (open == 'voice-speaking-list') {
          Navigator.of(context, rootNavigator: true).maybePop();
          if (general != null) await store.selectChannel(general);
          scaffold.currentState?.openDrawer();
          await Future<void>.delayed(const Duration(seconds: 1));
        }
        ready();
      case 'call-video' || 'camera-preview':
        // A 1:1 call with Grace: her video (call-video) and our camera's
        // preview in the corner. Test patterns only: the demo never opens a
        // camera.
        final grace = aciOf('Grace');
        if (grace == null) return;
        await store.openDm(grace);
        if (!mounted) return;
        unawaited(startDirectCall(context, store, grace));
        await until(() => store.calls.phase == 'connected');
        if (open == 'call-video') await store.guild.call('demo_call_remote_video', {'on': true});
        await store.calls.toggleCamera();
        await Future<void>.delayed(const Duration(seconds: 3));
        ready();
      case 'voice-video' || 'voice-presenting':
        // In #Lounge: Ada's and our cameras on, Grace muted (her camera on
        // too, or her screen, big); Linus without video.
        final lounge = await seatLounge();
        if (lounge == null || !mounted) return;
        unawaited(joinGroupCall(context, store, lounge['group'] as String, lounge['name'] as String? ?? 'Lounge'));
        await until(() => store.calls.groupPhase == 'joined');
        final linus = aciOf('Linus'), grace = aciOf('Grace'), ada = aciOf('Ada');
        if (grace != null) await store.guild.call('demo_call_join_by', {'who': grace, 'muted': true});
        if (linus != null) await store.guild.call('demo_call_join_by', {'who': linus, 'muted': false});
        if (ada != null) await store.guild.call('demo_call_video_by', {'who': ada, 'video': true});
        if (grace != null) {
          await store.guild.call('demo_call_video_by', {'who': grace, 'video': true, 'presenting': open == 'voice-presenting'});
        }
        if (ada != null) await store.guild.call('demo_call_speaking', {'who': ada, 'on': true});
        await store.calls.toggleCamera();
        await Future<void>.delayed(const Duration(seconds: 3));
        ready();
      case 'screen-check' || 'camera-check':
        // Debug, by hand on the emulator only: the real capture paths
        // (MediaProjection of the emulator's screen; Camera2 on the
        // emulator's emulated camera), shown as our preview. The system
        // asks first. Never in screenshot runs.
        final screen = open == 'screen-check';
        if (!screen && await NativeCalls.invoke<bool>('cameraPermission') != true) return;
        final ok = await NativeCalls.invoke<bool>('video', {'on': true, 'screen': screen, 'fake': false});
        if (ok != true || !mounted) return;
        await Navigator.of(context).push(MaterialPageRoute<void>(
          builder: (_) => Scaffold(
            appBar: AppBar(title: Text(screen ? 'Screen share check' : 'Camera check')),
            body: const VideoView(feed: VideoFeed.local, fit: BoxFit.contain),
          ),
        ));
        await NativeCalls.invoke('video', {'on': false, 'screen': false, 'fake': false});
      case 'group-ring':
        // Linus starts the Family group's call and rings us.
        final linus = aciOf('Linus');
        await store.selectServer('home');
        final family = store.allChannels.where((c) => c['name'] == 'Family').firstOrNull;
        if (family == null || linus == null) return;
        await store.guild.call('demo_call_group_ring', {'group': family['group'], 'who': linus});
        await until(() => store.calls.groupRing != null);
        await Future<void>.delayed(const Duration(seconds: 2));
        ready();
      case 'ring-members':
        // Starting the Family group's call: Ring members (on).
        await store.selectServer('home');
        final family = store.allChannels.where((c) => c['name'] == 'Family').firstOrNull;
        if (family == null || !mounted) return;
        await store.selectChannel(family);
        if (!mounted) return;
        unawaited(startGroupCall(context, store, family['group'] as String, family['name'] as String? ?? 'Family'));
        await Future<void>.delayed(const Duration(seconds: 2));
        ready();
      case 'call-loopback':
        // The calls glue's self-test (Android, iOS): two RingRTC call managers
        // in this process call each other.
        final r = await NativeCalls.loopback();
        if (!mounted) return;
        await showDialog<void>(
          context: context,
          builder: (_) => AlertDialog(
            scrollable: true,
            title: Text(r['ok'] == true ? 'Loopback call: passed' : 'Loopback call: failed'),
            content: Text(const JsonEncoder.withIndent('  ').convert(r), style: const TextStyle(fontSize: 11.5, fontFamily: 'monospace')),
          ),
        );
      case 'blocked':
        await _extrasPosted();
        final linus = store.memberList.where((m) => m['name'] == 'Linus').firstOrNull;
        if (linus != null) await store.setBlocked(linus['aci'] as String, true);
        if (mounted) showBlocked(context, store);
      case 'new-message':
        await store.selectServer('home');
        if (mounted) showNewMessage(context, store);
      case 'notify':
        if (general != null) {
          showNotifyMenu(context, store, target: general['group'] as String, place: channelPlace(store, general));
        }
      case 'move-linked':
        // The demo as a linked account, which the old app's backup can't go
        // into (scripts/update-itest.sh).
        OldApp.standsForAccount = true;
        OldApp.instance.start(store);
      case 'update-demo':
        // Android's updater on the demo's update group (scripts/update-itest.sh).
        await openUpdateDemo(store);
      case 'notify-actions' || 'notify-fail' || 'notify-scheduled':
        // Mark read and Reply in the notifications (scripts/notify-itest.sh):
        // a quiet channel open, so #general's messages notify; with
        // notify-fail our next text fails on its way, as a reply then would;
        // with notify-scheduled one goes to #general a little later.
        await clearLeft();
        final quiet = store.allChannels.where((c) => c['name'] == 'announcements').firstOrNull;
        if (quiet != null) await store.selectChannel(quiet);
        if (open == 'notify-fail') {
          await store.guild.call('demo_send_trouble', {
            'plan': [
              [0, true]
            ]
          });
        }
        if (open == 'notify-scheduled' && general != null) {
          final due = DateTime.now().add(const Duration(seconds: 75));
          await store.schedule(due.millisecondsSinceEpoch, group: general['group'] as String, text: 'sent at its time');
        }
      case 'notify-away':
        await notifyAwayDemo(store);
      case 'notify-reactions':
        await notifyReactionsDemo(store);
      case 'notify-thread':
        await _extrasPosted();
        await notifyThreadDemo(store);
      case 'notify-profile':
        await notifyProfileDemo(store);
      case 'notify-wait':
        await notifyWaitDemo(store);
      case 'muted':
        final memes = store.allChannels.where((c) => c['name'] == 'memes').firstOrNull;
        if (memes != null) await store.setNotify(memes['group'] as String, level: 'default', forever: true);
        scaffold.currentState?.openDrawer();
      case 'events':
        await _extrasPosted();
        if (mounted) showEvents(context, store);
      case 'event-form':
        showEventForm(context, store);
      case 'threads' || 'thread':
        await _extrasPosted();
        final root = store.messages.where((m) => m['poll'] != null).lastOrNull;
        if (root == null) return;
        if (root['thread'] == null) {
          await store.run(() => store.guild
              .call('create_thread', {'group': root['group'], 'author': root['author'], 'sent_at': root['sent_at'], 'name': 'snack logistics'}));
          final t = (await store.threads()).firstOrNull;
          if (t != null) {
            await store.run(() => store.guild.call('send_in_thread', {'server': store.serverId, 'id': t['id'], 'text': 'I can bring the ramen'}));
            await store.run(() => store.guild.call('send_in_thread', {'server': store.serverId, 'id': t['id'], 'text': 'coffee is on Grace'}));
          }
          await store.reload();
        }
        final t = (await store.threads()).firstOrNull;
        if (t != null && mounted) open == 'thread' ? openThread(context, store, t) : showThreads(context, store);
      case 'timeout':
        final ada = store.memberList.where((m) => m['name'] == 'Ada').firstOrNull;
        if (ada == null) return;
        await store.timeoutMember(ada['aci'] as String, DateTime.now().add(const Duration(hours: 1)));
        final fresh = store.memberList.where((m) => m['name'] == 'Ada').firstOrNull;
        if (fresh != null && mounted) showMemberSheet(context, store, fresh);
      case 'slowmode':
        if (general == null) return;
        await store.run(() => store.guild.call('edit_channel', {'server': store.serverId, 'channel': general['id'], 'slowmode': 30}));
        await store.reload();
        await store.send('slowmode test');
      case 'text-sending' || 'text-failed':
        // Texts on their way (sending.dart): one goes, then two more are
        // slow (text-sending: faded) or fail (text-failed: Retry, Delete).
        if (general == null) return;
        await store.selectChannel(general);
        await store.send('back in a bit');
        // Sent before the trouble starts, so it takes none of it.
        await until(() => store.messages.any((m) => m['body'] == 'back in a bit' && m['sending'] == null));
        await store.guild.call('demo_send_trouble', {
          'plan': open == 'text-failed'
              ? [
                  [800, true],
                  [0, true]
                ]
              : [
                  [60000, false]
                ]
        });
        await store.send('on my way, five minutes');
        await store.send('can someone grab the door?');
        await Future<void>.delayed(const Duration(milliseconds: 1500));
        ready();
      case 'files-blocked':
        // On a messaging-only network (an airplane's): Signal's file
        // servers fail, texts still go. The bots post new pictures, which
        // can't load, and say so with Retry (unreachable.dart).
        await store.guild.call('demo_block_files', {'mode': 'fail'});
        if (general == null) return;
        await store.selectChannel(general);
        await store.seedDemoAttachments();
        await store.send('landing in an hour');
        await Future<void>.delayed(const Duration(seconds: 5));
        ready();
      case 'challenge' || 'challenge-verify' || 'challenge-page':
        if (general == null || !mounted) return;
        await challengeForScreenshot(context, store, general, open: open, until: until, ready: ready);
      case 'forum' || 'new-post' || 'post-failed':
        await _seedForum();
        // post-failed: the post made in the form fails after a moment, and
        // stays with Retry (forum.dart); Retry sends it.
        if (open == 'post-failed') await store.guild.call('demo_send_trouble', {'plan': [[1500, true]]});
        if (open != 'forum' && mounted) showNewPost(context, store);
      case 'automod' || 'automod-settings':
        await _extrasPosted();
        await store.run(() async {
          await store.guild.call('set_automod', {
            'server': store.serverId,
            'words': ['cardboard*', 'darn'],
            'exempt_roles': []
          });
          final staff = store.allChannels.where((c) => c['name'] == 'mod-chat' || c['name'] == 'night-shift').firstOrNull;
          await store.guild.call('set_automod_actions', {
            'server': store.serverId,
            'mention_limit': 5,
            'alert_channel': staff?['id'],
            'timeout_secs': 600,
          });
          await store.guild.call('set_automod_filters', {
            'server': store.serverId,
            'presets': ['profanity'],
            'allow': ['dickhead', 'bloody'],
            'spam': true,
          });
        });
        await store.reload();
        if (open == 'automod-settings' && mounted) showAutomod(context, store);
      case 'rules' || 'rules-sheet' || 'rules-edit':
        await store.run(() => store.guild.call('set_rules', {
              'server': store.serverId,
              'rules': [
                'Be kind. Night Owls is for people who are up at 2am, not for arguing with them.',
                'Spoilers go in ||spoiler tags||.',
                'No selling, no spam, no screenshots of DMs.',
              ],
            }));
        // We own the demo server, so it never asks us to agree; show what a
        // member sees.
        if (open != 'rules-edit') screenshotFlags.add('must-agree');
        await store.reload();
        if (!mounted) break;
        if (open == 'rules-sheet') showRulesSheet(context, store);
        if (open == 'rules-edit') showRulesEditor(context, store);
      case 'invite' || 'join-requests' || 'join' || 'join-asked' || 'imported' || 'older-history' || 'older-history-done':
        await _extrasPosted();
        await store.run(() => store.guild.call('set_invites', {'server': store.serverId, 'mode': 'approval'}));
        for (var i = 0; i < 40 && mounted && store.tree?['invite_link'] == null; i++) {
          await store.reload();
          await Future<void>.delayed(const Duration(milliseconds: 150));
        }
        if (!mounted) break;
        Json? demo;
        if (open != 'invite') {
          try {
            demo = await store.guild.call('demo.invites') as Json;
          } catch (e) {
            store.showNotice('$e');
          }
          for (var i = 0; i < 20 && mounted && ((store.tree?['join_requests'] as int?) ?? 0) == 0; i++) {
            await store.reload();
            await Future<void>.delayed(const Duration(milliseconds: 150));
          }
        }
        if (!mounted) break;
        switch (open) {
          case 'invite':
            showInvite(context, store);
          case 'join-requests':
            showJoinRequests(context, store);
          case 'imported' || 'older-history' || 'older-history-done':
            final url = demo?['link'] as String?;
            if (url == null) break;
            await store.guild.call('join_by_link', {'url': url});
            final sid = await store.guild.call('demo.welcome') as String;
            for (var i = 0; i < 40 && mounted && !store.servers.any((x) => x['id'] == sid); i++) {
              await store.reload();
              await Future<void>.delayed(const Duration(milliseconds: 200));
            }
            await store.selectServer(sid, openFirst: true);
            if (open == 'imported') break;
            // Scrolled to the top of the shared history: ask for more.
            for (var i = 0; i < 40 && mounted && !store.messages.any((m) => m['imported'] == true); i++) {
              await Future<void>.delayed(const Duration(milliseconds: 200));
              if (store.channel != null) await store.selectChannel(store.channel!);
            }
            if (open == 'older-history') store.historyWait = const Duration(minutes: 1);
            await store.reachedTop();
          default:
            final url = demo?['link'] as String?;
            if (url == null) break;
            if (open == 'join-asked') await store.guild.call('join_by_link', {'url': url});
            if (mounted) showJoinServer(context, store, url: url);
        }
      case 'template' || 'from-template' || 'add-server':
        if (open == 'add-server') {
          _addServer(context, store);
          break;
        }
        if (open == 'template') {
          showTemplate(context, store);
          break;
        }
        final json = await store.guild.call('export_template', {'server': store.serverId}) as String;
        if (mounted) showCreateFromTemplate(context, store, template: json);
      case 'profile' || 'my-status' || 'custom-status' || 'presence' || 'member-presence':
        await _extrasPosted();
        // The bots share presence once demo.extras ran; give it a moment.
        for (var i = 0; i < 20 && mounted && !store.memberList.any((m) => (m['presence'] as String? ?? '').isNotEmpty); i++) {
          await store.reload();
          await Future<void>.delayed(const Duration(milliseconds: 200));
        }
        if (!mounted) break;
        switch (open) {
          case 'profile':
            final linus = store.memberList.where((m) => m['name'] == 'Linus').firstOrNull;
            if (linus != null) showProfile(context, store, linus['aci'] as String);
          case 'my-status' || 'custom-status':
            await store.setPresence(share: true, state: 'idle');
            await store.setCustomStatus('watching the build', '👀', DateTime.now().add(const Duration(hours: 1)).millisecondsSinceEpoch);
            if (!mounted) break;
            if (open == 'my-status') {
              scaffold.currentState?.openDrawer();
              showMyStatus(context, store);
            } else {
              showCustomStatus(context, store);
            }
          case 'presence':
            scaffold.currentState?.openEndDrawer();
          default:
            final grace = store.memberList.where((m) => m['name'] == 'Grace').firstOrNull;
            if (grace != null) showMemberSheet(context, store, grace);
        }
      case 'group-mention':
        await _extrasPosted();
        await store.send('@everyone the 2am build is green 🎉 @Night Shift you’re up next');
      case 'permissions':
        if (general == null) break;
        final mod = ((store.members?['roles'] as List?) ?? []).cast<Json>().where((r) => r['name'] == 'Moderator').firstOrNull;
        await store.run(() async {
          await store.guild.call('set_channel_override', {
            'server': store.serverId,
            'channel': general['id'],
            'target_kind': 'everyone',
            'deny': ['add_reactions'],
          });
          if (mod != null) {
            await store.guild.call('set_channel_override', {
              'server': store.serverId,
              'channel': general['id'],
              'target_kind': 'role',
              'target_id': mod['id'],
              'allow': ['add_reactions', 'send_messages'],
            });
          }
        });
        if (mounted) showChannelPermissions(context, store, general);
      case 'audit':
        await _extrasPosted();
        if (mounted) Navigator.of(context).push(MaterialPageRoute(builder: (_) => AuditLogScreen(store: store)));
      case 'media' || 'new-media-post' || 'media-settings' || 'media-post-failed':
        await _seedMedia();
        if (!mounted) break;
        if (open == 'new-media-post') showNewMediaPost(context, store);
        if (open == 'media-settings' && store.channel != null) showChannelEditor(context, store, channel: store.channel!);
        // A new media post whose upload stops halfway: its tile shows at
        // once, uploading, then Couldn't send with Retry (forum.dart).
        if (open == 'media-post-failed') await _failingMediaPost();
      case 'age-gate' || 'age-channels':
        var late = store.allChannels.where((c) => c['name'] == 'late-night').firstOrNull;
        if (late == null) {
          await store.run(() => store.guild.call('create_channel', {'server': store.serverId, 'name': 'late-night', 'age_restricted': true}));
          for (var i = 0; i < 40 && mounted && late == null; i++) {
            await store.reload();
            late = store.allChannels.where((c) => c['name'] == 'late-night' && c['joined'] == true).firstOrNull;
            if (late == null) await Future<void>.delayed(const Duration(milliseconds: 250));
          }
        }
        if (late == null || !mounted) break;
        await store.selectChannel(late);
        if (open == 'age-channels') scaffold.currentState?.openDrawer();
      case 'invite-limits' || 'invite-used-up':
        await store.run(() async {
          await store.guild.call('set_invites', {'server': store.serverId, 'mode': 'open'});
          await store.guild.call('set_invite_limits', {
            'server': store.serverId,
            'expires_at': DateTime.now().add(const Duration(days: 1)).millisecondsSinceEpoch,
            'max_uses': open == 'invite-used-up' ? 1 : 10,
          });
        });
        if (open == 'invite-used-up') {
          // Hedy comes in through the one-use link.
          try {
            await store.guild.call('demo.invites');
          } catch (_) {}
        }
        for (var i = 0; i < 40 && mounted; i++) {
          await store.reload();
          final t = store.tree;
          final done = open == 'invite-limits' ? (t?['invite_link'] != null) : (t?['invite_live'] == false);
          if (done) break;
          await Future<void>.delayed(const Duration(milliseconds: 200));
        }
        if (mounted) showInvite(context, store);
      case 'onboarding' || 'channels-roles' || 'onboard-bar':
        // Grace's server asks newcomers questions; we join it.
        await _extrasPosted();
        await store.run(() => store.guild.call('set_invites', {'server': store.serverId, 'mode': 'approval'}));
        for (var i = 0; i < 40 && mounted && store.tree?['invite_link'] == null; i++) {
          await store.reload();
          await Future<void>.delayed(const Duration(milliseconds: 150));
        }
        final demo = await store.guild.call('demo.invites') as Json;
        await store.guild.call('demo.onboarding');
        await store.guild.call('join_by_link', {'url': demo['link']});
        final sid = await store.guild.call('demo.welcome') as String;
        for (var i = 0; i < 40 && mounted && !store.servers.any((x) => x['id'] == sid); i++) {
          await store.reload();
          await Future<void>.delayed(const Duration(milliseconds: 200));
        }
        if (open != 'onboarding') store.onboardOffer = null;
        await store.selectServer(sid, openFirst: true);
        if (open == 'onboard-bar' || open == 'channels-roles') {
          // Close the flow the arrival opened.
          await Future<void>.delayed(const Duration(milliseconds: 600));
          store.onboardOffer = null;
          if (mounted) Navigator.of(context).popUntil((r) => r.isFirst);
        }
        if (open == 'channels-roles') {
          await store.run(() => store.guild.call('answer_onboarding', {
                'server': sid,
                'answers': {
                  'why': ['spot', 'photos'],
                  'when': ['late']
                }
              }));
          await store.reload();
          store.onboardOffer = null;
          if (mounted) Navigator.of(context).popUntil((r) => r.isFirst);
          if (mounted) showChannelsAndRoles(context, store);
        }
      case 'onboarding-settings' || 'onboarding-question':
        if (open == 'onboarding-question') screenshotFlags.add('onboarding-question');
        await store.run(() async {
          final roles = ((await store.guild.call('onboarding_settings', {'server': store.serverId}) as Json)['roles'] as List).cast<Json>();
          var artist = roles.where((r) => r['name'] == 'Night Shift').firstOrNull;
          artist ??= roles.firstOrNull;
          final opt = store.allChannels.where((c) => c['opt_in'] == true).firstOrNull;
          await store.guild.call('set_onboarding', {
            'server': store.serverId,
            'questions': [
              {
                'id': '',
                'title': 'What keeps you up at night?',
                'multiple': true,
                'required': true,
                'options': [
                  {
                    'id': '',
                    'label': 'The 2am build',
                    'emoji': '🛠️',
                    'roles': [if (artist != null) artist['id']]
                  },
                  {
                    'id': '',
                    'label': 'Memes',
                    'emoji': '😂',
                    'channels': [if (opt != null) opt['id']]
                  },
                  {'id': '', 'label': 'Owls', 'emoji': '🦉', 'description': 'Real ones, outside'},
                ],
              },
              {
                'id': '',
                'title': 'Which time zone?',
                'options': [
                  {'id': '', 'label': 'Americas', 'emoji': '🌎'},
                  {'id': '', 'label': 'Europe & Africa', 'emoji': '🌍'},
                  {'id': '', 'label': 'Asia & Pacific', 'emoji': '🌏'},
                ],
              },
            ],
          });
        });
        await store.reload();
        if (!mounted) break;
        await showOnboardingSettings(context, store);
      case 'follow' || 'follow-picker' || 'crosspost' || 'channel-follows':
        await _extrasPosted();
        // A second server of ours to follow Night Owls' announcements into.
        var den = store.servers.where((x) => x['name'] == 'Owl Den').firstOrNull?['id'] as String?;
        if (den == null) {
          den = await store.guild.call('create_server', {'name': 'Owl Den', 'icon': '🪵'}) as String;
          for (var i = 0; i < 40 && mounted; i++) {
            await store.reload();
            final t = ((await store.guild.call('follow_targets', {
              'group': store.allChannels.firstWhere((c) => c['kind'] == 'announcement')['group'],
            })) as List);
            if (t.isNotEmpty) break;
            await Future<void>.delayed(const Duration(milliseconds: 200));
          }
        }
        final news = store.allChannels.where((c) => c['kind'] == 'announcement').firstOrNull;
        if (news == null || !mounted) break;
        await store.selectChannel(news);
        if (open == 'follow-picker') {
          if (mounted) showFollowPicker(context, store);
          break;
        }
        if (open == 'follow') break;
        if (store.followTargets.isNotEmpty) await store.followInto(store.followTargets.first);
        // Our own post: our app passes it on to the follow.
        await store.send('Tonight’s 2am build ships the new emoji picker. **Thanks, everyone!** 🦉');
        await store.selectServer(den, openFirst: true);
        for (var i = 0; i < 40 && mounted && !store.messages.any((m) => m['crosspost'] != null); i++) {
          await store.reload();
          if (store.channel != null) await store.selectChannel(store.channel!);
          await Future<void>.delayed(const Duration(milliseconds: 250));
        }
        if (open == 'channel-follows' && mounted) showChannelFollows(context, store);
      case 'webhooks' || 'webhook-new' || 'webhook-post':
        await _extrasPosted();
        await store.guild.call('demo.webhooks');
        for (var i = 0; i < 40 && mounted; i++) {
          if (((await store.guild.call('webhook_hosts', {'server': store.serverId})) as List).isNotEmpty) break;
          await Future<void>.delayed(const Duration(milliseconds: 150));
        }
        if (!mounted || general == null) break;
        if (open == 'webhook-new') {
          screenshotFlags.add('webhook-new');
          await showWebhooks(context, store);
          break;
        }
        final made = await store.guild.call('create_webhook', {
          'server': store.serverId,
          'channel': general['id'],
          'name': 'Builds',
          'host': ((await store.guild.call('webhook_hosts', {'server': store.serverId})) as List).first['aci'],
        }) as Json;
        if (open == 'webhooks') {
          if (mounted) showWebhooks(context, store);
          break;
        }
        await store.guild.call('demo.webhooks', {'id': made['id'], 'token': made['token'], 'content': '✅ nightly #412 passed in 41m 12s'});
        await store.guild.call('demo.webhooks', {
          'id': made['id'],
          'token': made['token'],
          'content': 'Deploy to staging finished. 3 crates changed.',
          'username': 'Deploy bot',
        });
        for (var i = 0; i < 40 && mounted && !store.messages.any((m) => m['webhook'] != null); i++) {
          await store.selectChannel(general);
          await Future<void>.delayed(const Duration(milliseconds: 200));
        }
      case 'super-react' || 'reactors' || 'super-picker':
        await _extrasPosted();
        final pinned = store.messages.where((m) => m['mentions_me'] == true).firstOrNull;
        if (pinned == null) break;
        if (open == 'super-picker') {
          screenshotFlags.add('super');
          store.openActions(pinned['sent_at'] as int);
          break;
        }
        await store.react(pinned, {'t': 'unicode', 'v': '🔥'}, true, burst: true);
        await store.react(pinned, {'t': 'unicode', 'v': '👀'}, true);
        if (open == 'reactors' && mounted) {
          final fresh = store.messages.where((m) => m['sent_at'] == pinned['sent_at']).firstOrNull ?? pinned;
          final fire = ((fresh['reactions'] as List?) ?? []).cast<Json>().where((r) => r['label'] == '🔥').firstOrNull;
          if (fire != null) showReactors(context, store, fresh, fire);
        }
      case 'commands' || 'slash' || 'slash-answer':
        await store.run(() => store.guild.call('demo.commands'));
        final general = store.allChannels.where((c) => c['name'] == 'general').firstOrNull;
        if (general != null) await store.selectChannel(general);
        if (open == 'commands') {
          if (mounted) showSlashCommands(context, store);
        } else if (open == 'slash') {
          store.offerDraft('/');
        } else {
          await store.send('/weather Reykjavík');
        }
      case 'backup':
        // Where a real one goes: from anywhere else it could always be shared.
        final dir = Directory(backupsDir());
        await dir.create(recursive: true);
        final path = '${dir.path}/sigcord-demo.sgbackup';
        final key = await store.guild.call('export_backup', {'path': path}) as String;
        if (mounted) {
          showDialog<void>(context: context, builder: (_) => RecoveryKeyDialog(recoveryKey: key, path: path, store: store));
        }
      case 'chat':
        // As it opens: only without the question about notifications.
        break;
      case 'restore':
        Navigator.of(context).push(MaterialPageRoute(builder: (_) => RestoreScreen(guild: store.guild, preview: true)));
      case 'view-once' || 'view-once-sent':
        final path = '${await NativeFiles.tempDir()}/owl-at-dusk.png';
        await File(path).writeAsBytes(await _demoPicture('1f989', [const Color(0xFF3D2C8D), const Color(0xFF916BBF)]), flush: true);
        final file = PickedFile(path: path, name: 'owl-at-dusk.png', size: await File(path).length(), mime: 'image/png');
        if (open == 'view-once') {
          store.offerAttachment(file, viewOnce: true);
        } else {
          await store.sendViewOnce(file);
        }
      case 'sticker-chat' || 'sticker-picker' || 'sticker-preview' || 'sticker-manage' || 'sticker-card' || 'sticker-perf':
        await openStickerShot(context, store, open);
        ready();
      case _ when open.startsWith('chat-style') || open == 'chat-color' || open.startsWith('wallpaper-'):
        await openChatStyleShot(context, store, open);
        ready();
      case 'sticker-add' || 'sticker-pack' || 'sticker-packs':
        await _extrasPosted();
        final st = await store.guild.call('demo.stickers') as Json;
        for (var i = 0; i < 40 && mounted && !store.messages.any((m) => m['sent_at'] == st['sent_at']); i++) {
          await Future<void>.delayed(const Duration(milliseconds: 200));
          if (store.channel != null) await store.selectChannel(store.channel!);
        }
        if (!mounted) break;
        if (open == 'sticker-add') {
          // A tap on Grace's sticker: its pack, with Add to this server.
          unawaited(showStickerPack(context, store, {'pack_id': st['pack_id'], 'pack_key': st['pack_key']}, marked: 0));
        } else if (open == 'sticker-pack') {
          await showAddStickerPack(context, store, st['pack_id'] as String, st['pack_key'] as String);
        } else {
          await store.run(() => store.guild
              .call('add_sticker_pack', {'server': store.serverId, 'pack_id': st['pack_id'], 'pack_key': st['pack_key'], 'title': 'Night Birds'}));
          if (mounted) showEmojiManager(context, store);
        }
      case 'reordered':
        // As a drag would: #memes first in INFO, and STAFF above INFO.
        await store.reload();
        final cats = ((store.tree?['categories'] as List?) ?? []).cast<Json>();
        final memes = store.allChannels.where((c) => c['name'] == 'memes').firstOrNull;
        final info = cats.where((k) => k['name'] == 'Info').firstOrNull;
        final staff = cats.where((k) => k['name'] == 'Staff').firstOrNull;
        if (memes != null && info != null) {
          final first = (info['channels'] as List).cast<Json>().firstOrNull;
          await store.moveChannel(memes, category: info['id'] as String?, before: first?['id'] as String?);
        }
        if (staff != null && info != null) await store.moveCategory(staff['id'] as String, before: info['id'] as String?);
        scaffold.currentState?.openDrawer();
      case 'bot-form' || 'bot-form-error' || 'bot-form-filled' || 'bot-form-done':
        await _extrasPosted();
        await store.run(() => store.guild.call('demo.commands'));
        if (open == 'bot-form-error') screenshotFlags.add('form-submit-empty');
        if (open == 'bot-form-filled') screenshotFlags.add('form-fill');
        if (open == 'bot-form-done') screenshotFlags.addAll(['form-fill', 'form-submit']);
        await store.send('/report');
        if (open == 'bot-form-done') {
          for (var i = 0; i < 40 && mounted && !store.messages.any((m) => (m['body'] as String? ?? '').startsWith('Thanks,')); i++) {
            await Future<void>.delayed(const Duration(milliseconds: 250));
            if (store.channel != null) await store.selectChannel(store.channel!);
          }
        }
      case 'bot-buttons' || 'bot-pressed':
        await _extrasPosted();
        await store.run(() => store.guild.call('demo.commands'));
        await store.send('/vote Owl walk at 2am tonight?');
        Json? vote;
        for (var i = 0; i < 40 && mounted && vote == null; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 250));
          if (store.channel != null) await store.selectChannel(store.channel!);
          vote = store.messages.where((m) => ((m['buttons'] as List?) ?? const []).isNotEmpty).lastOrNull;
        }
        if (vote == null || open != 'bot-pressed') break;
        await store.pressButton(vote, 'yes');
        for (var i = 0; i < 40 && mounted && !store.messages.any((m) => (m['body'] as String? ?? '').contains('voted yes')); i++) {
          await Future<void>.delayed(const Duration(milliseconds: 250));
          if (store.channel != null) await store.selectChannel(store.channel!);
        }
      case 'my-profile':
        showMyProfile(context, store);
      case 'find-username':
        await showNewMessage(context, store);
      case 'find-link':
        await showNewMessage(context, store, findUsername: 'signal.me/#eu/LinusOwlNightLinusOwlNightLinusOwlNightLinusOwlNightLinusOwlNigh');
      case 'voice':
        // Play the demo's voice message.
        screenshotFlags.add('voice');
        await _attachmentsPosted();
        if (mounted) setState(() {});
    }
  }

  /// A #help forum with tags and two posts, opened.
  // Not translated: the demo's posts.
  Future<void> _seedForum() async {
    var help = store.allChannels.where((c) => c['name'] == 'help').firstOrNull;
    if (help == null) {
      await store.run(() => store.guild.call('create_channel', {
            'server': store.serverId,
            'name': 'help',
            'forum': true,
            'tags': ['bug', 'question', 'idea', 'solved']
          }));
      for (var i = 0; i < 40 && mounted; i++) {
        await store.reload();
        help = store.allChannels.where((c) => c['name'] == 'help' && c['joined'] == true).firstOrNull;
        if (help != null) break;
        await Future<void>.delayed(const Duration(milliseconds: 250));
      }
      if (help == null) return;
      for (final (title, body, tags) in [
        ('Build fails on step 3', 'The 2am build dies at **crate 3** since last night. Anyone else?', ['bug']),
        ('Best snack for long builds?', 'Asking for the poll in #general.', ['question', 'idea']),
      ]) {
        await store.run(() => store.guild.call('create_post', {'group': help!['group'], 'title': title, 'body': body, 'tags': tags}));
      }
    }
    await store.selectChannel(help);
  }

  /// A #gallery media channel with three pictures, opened.
  // Not translated: the demo's posts.
  Future<void> _seedMedia() async {
    var gallery = store.allChannels.where((c) => c['name'] == 'gallery').firstOrNull;
    if (gallery == null) {
      await store.run(() => store.guild.call('create_channel', {
            'server': store.serverId,
            'name': 'gallery',
            'media': true,
            'tags': ['sightings', 'sky', 'desk setups']
          }));
      for (var i = 0; i < 40 && mounted; i++) {
        await store.reload();
        gallery = store.allChannels.where((c) => c['name'] == 'gallery' && c['joined'] == true).firstOrNull;
        if (gallery != null) break;
        await Future<void>.delayed(const Duration(milliseconds: 250));
      }
      if (gallery == null) return;
      final dir = await NativeFiles.tempDir();
      for (final (title, emoji, colors, tags) in [
        ('Barn owl, north field', '1f989', [const Color(0xFF3D2C8D), const Color(0xFF916BBF)], ['sightings']),
        ('Moonrise at 1am', '1f319', [const Color(0xFF0B1D51), const Color(0xFF725CAD)], ['sky']),
        ('Milky Way over the lab', '1f30c', [const Color(0xFF16222A), const Color(0xFF3A6073)], ['sky']),
        ('My 2am build desk', '1f4f8', [const Color(0xFFE96443), const Color(0xFF904E95)], ['desk setups']),
      ]) {
        final path = '$dir/${title.toLowerCase().replaceAll(RegExp(r'[^a-z0-9]+'), '-')}.png';
        await File(path).writeAsBytes(await _demoPicture(emoji, colors), flush: true);
        await store.run(() => store.guild.call('create_media_post', {'group': gallery!['group'], 'title': title, 'tags': tags, 'path': path}));
      }
    }
    await store.selectChannel(gallery);
  }

  /// Post a picture in the open #gallery, its upload set to stop halfway.
  // Not translated: the demo's post.
  Future<void> _failingMediaPost() async {
    final gallery = store.channel;
    if (gallery == null) return;
    final path = '${await NativeFiles.tempDir()}/saturn-first-light.png';
    await File(path).writeAsBytes(await _demoPicture('1fa90', [const Color(0xFF1F1C2C), const Color(0xFF928DAB)]), flush: true);
    await store.guild.call('demo_send_trouble', {'uploads': 1});
    await store.run(() => store.guild.call('start_media_post', {'group': gallery['group'], 'title': 'Saturn, first light', 'tags': ['sky'], 'path': path}));
  }

  /// A square picture for the demo: a Twemoji on a gradient.
  Future<Uint8List> _demoPicture(String emoji, List<Color> colors) async {
    const size = 480.0;
    final rec = ui.PictureRecorder();
    final c = Canvas(rec);
    c.drawRect(
      const Rect.fromLTWH(0, 0, size, size),
      Paint()..shader = ui.Gradient.linear(Offset.zero, const Offset(size, size), colors),
    );
    final data = await rootBundle.load('assets/twemoji/72x72/$emoji.png');
    final codec = await ui.instantiateImageCodec(data.buffer.asUint8List(), targetWidth: 240);
    final img = (await codec.getNextFrame()).image;
    c.drawImage(img, const Offset((size - 240) / 2, (size - 240) / 2), Paint()..filterQuality = FilterQuality.medium);
    final out = await rec.endRecording().toImage(size.toInt(), size.toInt());
    final png = await out.toByteData(format: ui.ImageByteFormat.png);
    return png!.buffer.asUint8List();
  }

  /// Until the demo bots' poll and pinned mention are in the open channel (or ~15s).
  Future<void> _extrasPosted() async {
    for (var i = 0; i < 60 && mounted; i++) {
      if (store.messages.any((m) => m['poll'] != null) && store.messages.any((m) => m['mentions_me'] == true)) return;
      await Future<void>.delayed(const Duration(milliseconds: 250));
    }
  }

  /// Until the demo bots' photo and file are in the open channel (or ~15s).
  Future<void> _attachmentsPosted() async {
    for (var i = 0; i < 60 && mounted; i++) {
      final files = store.messages.expand(store.attachmentsOf).map((a) => a['content_type']).toSet();
      if (files.contains('image/png') && files.any((t) => t != 'image/png')) return;
      await Future<void>.delayed(const Duration(milliseconds: 250));
    }
  }

  void _onStore() {
    final n = store.notice;
    if (n != null && mounted) {
      store.notice = null;
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(n), backgroundColor: Palette.input));
    }
    // Onboarding questions on arriving in a server (once per run).
    final offer = store.onboardOffer;
    if (offer != null && mounted) {
      store.onboardOffer = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && store.serverId == offer) showOnboarding(context, store);
      });
    }
    // A call link someone tapped.
    final link = store.callLinkOffer;
    if (link != null && mounted) {
      store.callLinkOffer = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) showCallLink(context, store, link);
      });
    }
    // A bot's form: one at a time.
    if (store.formOffers.isNotEmpty && !_formOpen && mounted) {
      final form = store.formOffers.removeAt(0);
      _formOpen = true;
      WidgetsBinding.instance.addPostFrameCallback((_) async {
        if (mounted) await showBotForm(context, store, form);
        _formOpen = false;
        if (mounted) _onStore();
      });
    }
    if (mounted) setState(() {});
  }

  bool _formOpen = false;

  /// Going to a chat from outside the app: it isn't left out of sight under
  /// what was open (arrive.dart), a tray, or the keyboard.
  Future<void> _arrive() async {
    if (!mounted) return;
    FocusManager.instance.primaryFocus?.unfocus();
    await closeOver(Navigator.of(context));
    if (!mounted) return;
    scaffold.currentState?.closeDrawer();
  }

  /// A thread of the open chat, at a message ("author:time"), flashed.
  Future<void> _openThreadAt(String thread, String at) async {
    final group = store.group;
    final t = (await store.threads(group: group)).where((t) => t['id'] == thread).firstOrNull;
    if (t == null || !mounted || store.group != group) return;
    unawaited(Navigator.of(context).push(MaterialPageRoute(builder: (_) => ThreadScreen(store: store, thread: t, flash: at))));
  }

  @override
  void dispose() {
    notifier.stop();
    presence.stop();
    _rings.cancel();
    _groupRings.cancel();
    store.removeListener(_onStore);
    NativeFiles.shareReady.removeListener(_takeShare);
    ShakeToOpen.instance.leave(_shake);
    super.dispose();
  }

  void _takeShare() => AppLock.instance.whenOpen(_shareTaken);

  void _shareTaken() {
    if (!mounted) return;
    NativeFiles.takeShare().then((s) async {
      if (s == null) return;
      await _arrive();
      if (mounted) await showSharePicker(context, store, s);
    });
  }

  // Discord's panels: swipe the chat aside for the channels or members.
  // Notices keep above Jump to present, and go over whatever shows
  // (notice_lift.dart).
  @override
  Widget build(BuildContext context) => NoticeLift.over(
        child: Trays(
          key: scaffold,
          resetKey: store.group,
          left: ServerAndChannels(store: store, onPicked: () => scaffold.currentState?.closeDrawer()),
          leftFoot: const ServerAndChannelsFoot(),
          right: store.members == null
              ? null
              : Builder(builder: (context) => NestFrame(color: Palette.on(context).sidebar, child: MemberPanel(store: store))),
          // iOS's edge swipe, as Android's back in _chat.
          canEdgeBack: () => store.backTo != null,
          onEdgeBack: store.jumpBack,
          // Its wallpaper is behind all of it (chat_style.dart).
          child: ChatWallpaper(store: store, shows: _shows(store.channel), child: Builder(builder: _chat)),
        ),
      );

  /// What of the open chat's look there is to draw: a forum's posts and an
  /// age gate aren't on its wallpaper.
  static Shows _shows(Json? ch) => ch == null
      ? Shows.nothing
      : ch['age_gate'] == true || ch['kind'] == 'forum' || ch['kind'] == 'media'
          ? Shows.tints
          : Shows.wallpaper;

  Widget _chat(BuildContext context) {
    final ch = store.channel;
    final on = Palette.on(context);
    // Back opens the channel drawer instead of leaving the app, like Discord,
    // or returns to the chat a jump came from (trays.dart's chatBack).
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && !PanelDock.back()) chatBack(scaffold.currentState, store.jumpBack);
      },
      child: Scaffold(
        appBar: AppBar(
          titleSpacing: 0,
          leading: IconButton(
            tooltip: MaterialLocalizations.of(context).openAppDrawerTooltip,
            icon: const Icon(Icons.menu),
            onPressed: () => scaffold.currentState?.openDrawer(),
          ),
          // Spoken: a heading that opens the menu, on its row.
          title: InkWell(
            // Channel options (follow, edit, delete), like long-pressing it
            // in the list; a chat's menu under Signal.
            onTap: ch == null
                ? null
                : store.isHome
                    ? () => showChatMenu(context, store, ch)
                    : () => showChannelSheet(context, store, ch),
            child: Row(children: [
              if (ch?['note_to_self'] == true)
                const NoteToSelfAvatar(radius: 13)
              else if (ch?['kind'] == 'dm')
                PersonAvatar(store: store, name: ch!['name'] as String? ?? '', seed: ch['peer'] as String? ?? '', radius: 13)
              else
                Icon(channelIcon(ch), size: 22, color: Palette.muted),
              const SizedBox(width: 6),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Row(children: [
                    Flexible(
                      child: EmojiText(ch?['name'] as String? ?? 'sigcord',
                          store: store,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: textAt(context, 17).copyWith(fontWeight: FontWeight.w700)),
                    ),
                    ...afterName(ch?['bridged'], quiet: true, spoken: true),
                    if (ch?['age_restricted'] == true) const Padding(padding: EdgeInsets.only(left: 6), child: AgeBadge()),
                  ]),
                  if (ch?['disappearing'] != null || (ch?['slowmode'] as int? ?? 0) > 0)
                    Row(children: [
                      if (ch?['disappearing'] != null) ...[
                        Icon(Icons.timer_outlined, size: 13, color: Palette.muted),
                        const SizedBox(width: 2),
                        Text('${Pure.chatLine('disappearing', {'secs': ch!['disappearing']})}  ', style: textAt(context, 12).copyWith(color: Palette.muted)),
                      ],
                      if ((ch?['slowmode'] as int? ?? 0) > 0) ...[
                        Icon(Icons.hourglass_top_rounded, size: 13, color: Palette.muted),
                        const SizedBox(width: 2),
                        Text(Pure.chatLine('slowmode', {'secs': ch!['slowmode']}), style: textAt(context, 12).copyWith(color: Palette.muted)),
                      ],
                    ])
                  else if ((ch?['topic'] as String? ?? '').isNotEmpty)
                    EmojiText(ch!['topic'] as String,
                        store: store, maxLines: 1, overflow: TextOverflow.ellipsis, style: textAt(context, 12).copyWith(color: Palette.muted)),
                ]),
              ),
            ]),
          ),
          actions: [
            if (ch != null && ch['opt_in'] == true && ch['following'] == true)
              Padding(
                padding: const EdgeInsets.only(left: 4),
                child: OutlinedButton(
                  style: OutlinedButton.styleFrom(
                    foregroundColor: Palette.muted,
                    side: BorderSide(color: on.divider),
                    visualDensity: VisualDensity.compact,
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                  ),
                  onPressed: () => confirmUnfollow(context, store, ch),
                  child: Text(Pure.serverWords('channel')['unfollow'] as String),
                ),
              ),
            if (ch != null && ch['kind'] == 'announcement' && store.followTargets.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(left: 4),
                child: OutlinedButton.icon(
                  style: OutlinedButton.styleFrom(
                    foregroundColor: Palette.text,
                    side: BorderSide(color: on.divider),
                    visualDensity: VisualDensity.compact,
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                  ),
                  onPressed: () => showFollowPicker(context, store),
                  icon: const Icon(Icons.campaign_outlined, size: 18),
                  label: Text(Pure.serverWords('follows')['follow'] as String),
                ),
              ),
            // The chat's can_call: not Note to Self, someone blocked, or a
            // message request we haven't accepted.
            if (ch != null && ch['can_call'] == true && ch['peer'] != null)
              IconButton(
                tooltip: 'Voice call',
                visualDensity: VisualDensity.compact,
                icon: const Icon(Icons.call_outlined),
                onPressed: () => startDirectCall(context, store, ch['peer'] as String),
              ),
            if (ch != null && ch['kind'] == 'group') GroupCallButton(key: ValueKey('gc:${ch['group']}'), store: store, ch: ch),
            if (ch != null && !store.isHome)
              IconButton(
                tooltip: Pure.chat('posts', 'threads'),
                visualDensity: VisualDensity.compact,
                icon: const Icon(Icons.forum_outlined),
                onPressed: () => showThreads(context, store),
              ),
            if (ch != null)
              IconButton(
                tooltip: Pure.appWords['pinned_messages'] as String,
                visualDensity: VisualDensity.compact,
                icon: const Icon(Icons.push_pin_outlined),
                onPressed: () => showPinned(context, store),
              ),
            IconButton(
              tooltip: Pure.chat('find', store.isHome ? 'everywhere' : 'here'),
              visualDensity: VisualDensity.compact,
              icon: const Icon(Icons.search_rounded),
              onPressed: () => openSearch(context, store,
                  scope: store.isHome ? null : store.serverId, scopeName: store.isHome ? null : store.tree?['name'] as String?),
            ),
            if (ch != null && store.isHome)
              IconButton(
                tooltip: Pure.chat('home', 'options'),
                visualDensity: VisualDensity.compact,
                icon: const Icon(Icons.more_vert),
                onPressed: () => showChatMenu(context, store, ch),
              ),
            if (store.members != null)
              IconButton(
                tooltip: Pure.serverWords('people')['members'] as String,
                visualDensity: VisualDensity.compact,
                icon: const Icon(Icons.people_alt_rounded),
                onPressed: () => scaffold.currentState?.openEndDrawer(),
              ),
          ],
          bottom: PreferredSize(preferredSize: const Size.fromHeight(1), child: Divider(height: 1, thickness: 1, color: on.bar == null ? on.rail : Colors.transparent)),
        ),
        body: Column(children: [
          ColoredBox(color: on.bar ?? Colors.transparent, child: Column(children: [
          UpdateBanner(updates: store.updates, out: MoveOut(store)),
          // The new app, with the old one still on the phone (move_in.dart).
          OldAppBanner(),
          InCallBar(store: store),
          HistoryCard(call: store.guild.call, changes: store.guild.changes, onLinkAgain: () => linkAgain(store), onImport: () => showBackupImport(context, store.guild.call)),
          ])),
          Expanded(child: NestFrame(color: on.bar == null ? on.chat : null, margin: const EdgeInsets.fromLTRB(6, 0, 6, 6), child: _body(ch))),
        ]),
      ),
    );
  }

  Widget _body(Json? ch) => ch == null
      ? Center(
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Text(Pure.chat('message', store.isHome ? 'no_chat' : 'pick_channel'), style: TextStyle(color: Palette.muted)),
            if (store.isHome)
              TextButton.icon(onPressed: () => showNewMessage(context, store), icon: const Icon(Icons.edit_square), label: Text(Pure.newMessageWords['open'] as String)),
          ]),
        )
      : ch['age_gate'] == true
          ? AgeGate(store: store, onBack: () => scaffold.currentState?.openDrawer())
          : ch['kind'] == 'forum' || ch['kind'] == 'media'
              ? ForumView(store: store)
              : ChannelView(store: store);
}

/// A channel's icon, the one core names for its kind (core_icons.dart).
IconData channelIcon(Map<String, dynamic>? ch) {
  final kind = ch?['kind'];
  return chatIcon(kind is String ? kind : null, locked: ch?['locked'] == true);
}

/// The colours at the foot of [ServerAndChannels], to go on under it: the
/// rail's, and that of the bar with our own name (in a frame of its own in
/// the themes that have them).
class ServerAndChannelsFoot extends StatelessWidget {
  const ServerAndChannelsFoot({super.key});

  /// The rail's width.
  static const rail = Trays.rail;

  @override
  Widget build(BuildContext context) => Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        SizedBox(width: rail, child: ColoredBox(color: Palette.rail)),
        Expanded(child: ColoredBox(color: Palette.outline == null ? Palette.on(context).panel : Palette.rail)),
      ]);
}

/// The left panel: server rail plus the selected server's channel list.
class ServerAndChannels extends StatelessWidget {
  const ServerAndChannels({super.key, required this.store, required this.onPicked});
  final GuildStore store;
  final VoidCallback onPicked;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: store,
      builder: (context, _) => Row(children: [
        Container(
          width: ServerAndChannelsFoot.rail,
          color: Palette.rail,
          child: ListView(
            padding: const EdgeInsets.symmetric(vertical: 10),
            children: [
              for (final s in store.servers.where((s) => s['id'] == 'home')) ...[
                _icon(context, s),
                // Discord's inbox: recent mentions everywhere.
                InboxRailButton(store: store, onJumped: onPicked),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 6),
                  child: Divider(color: Palette.divider, thickness: 2),
                ),
              ],
              // Servers and their folders, to drag about (server_folders.dart).
              RailItems(
                store: store,
                tile: (s) => _icon(context, s),
                // Mark as read, mute, settings, invite, leave (server_sheet.dart).
                onServerMenu: (s) => showServerActions(context, store, s),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 4),
                child: Center(
                  child: Semantics(button: true, label: Pure.spoken('add_server'), child: InkWell(
                    customBorder: const CircleBorder(),
                    onTap: () => _addServer(context, store),
                    child: CircleAvatar(
                      radius: 24,
                      backgroundColor: Palette.sidebar,
                      child: Icon(Icons.add, color: Palette.green),
                    ),
                  )),
                ),
              ),
              // Discord's compass: servers listed in our directory channels.
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 4),
                child: Center(
                  child: Tooltip(
                    message: Pure.serverWords('discovery')['title'] as String,
                    child: Semantics(button: true, child: InkWell(
                      customBorder: const CircleBorder(),
                      onTap: () => showDiscover(context, store),
                      child: CircleAvatar(
                        radius: 24,
                        backgroundColor: Palette.sidebar,
                        child: Icon(Icons.explore_rounded, color: Palette.green),
                      ),
                    )),
                  ),
                ),
              ),
              // Stories (gone while they're off).
              StoriesRailButton(store: store),
              // The friend map (off until turned on, inside).
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 4),
                child: Center(
                  child: Tooltip(
                    message: 'Friend Map',
                    child: Semantics(button: true, child: InkWell(
                      customBorder: const CircleBorder(),
                      onTap: () => showFriendMap(context, store),
                      child: CircleAvatar(
                        radius: 24,
                        backgroundColor: Palette.sidebar,
                        child: Icon(Icons.share_location, color: Palette.green),
                      ),
                    )),
                  ),
                ),
              ),
            ],
          ),
        ),
        Expanded(child: ChannelList(store: store, onPicked: onPicked)),
      ]),
    );
  }

  Widget _icon(BuildContext context, Json s) {
    // The channel list stays out to pick from, as in Discord.
    void open() => keepTrayOpen(context, () => store.selectServer(s['id'] as String, openFirst: true));
    final selected = s['id'] == store.serverId;
    return Said(
      s['spoken'] as String? ?? s['name'] as String,
      selected: selected,
      onTap: open,
      onMenu: s['id'] == 'home' ? null : () => showServerActions(context, store, s),
      child: _ServerIcon(store: store, server: s, selected: selected, onTap: open),
    );
  }
}

class _ServerIcon extends StatelessWidget {
  const _ServerIcon({required this.store, required this.server, required this.selected, required this.onTap});
  final GuildStore store;
  final Map<String, dynamic> server;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final home = server['id'] == 'home';
    final name = server['name'] as String;
    final icon = server['icon_emoji'] as String?;
    final unread = (server['unread'] as int?) ?? 0;
    final muted = server['muted'] == true;
    // Core's badge (Discord's rule): a server's mentions; Home's unread messages.
    final badge = server['badge'] as Map?;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(children: [
        AnimatedContainer(
          duration: const Duration(milliseconds: 150),
          width: 4,
          height: selected ? 40 : (unread > 0 && !muted ? 8 : 0),
          decoration: BoxDecoration(color: Palette.unread, borderRadius: const BorderRadius.horizontal(right: Radius.circular(4))),
        ),
        const SizedBox(width: 8),
        Stack(clipBehavior: Clip.none, children: [
          Tooltip(
            message: name,
            // Holding a server lifts it (server_folders.dart).
            triggerMode: home ? null : TooltipTriggerMode.manual,
            // Spoken: by _icon, with its menu.
            child: InkWell(
              onTap: onTap,
              borderRadius: BorderRadius.circular(selected ? 16 : 24),
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 150),
                width: 48,
                height: 48,
                foregroundDecoration:
                    muted && !selected ? BoxDecoration(color: Palette.rail.withValues(alpha: 0.5), borderRadius: BorderRadius.circular(24)) : null,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  color: home ? null : selected ? Palette.blurple : Palette.sidebar,
                  borderRadius: BorderRadius.circular(selected ? 16 : 24),
                ),
                child: home
                    ? HomeButton(store: store, home: server, selected: selected)
                    : icon != null
                        ? EmojiText(icon, store: store, maxLines: 1, emojiSize: 28)
                        : Text(initialOf(name),
                            style: TextStyle(fontSize: 16, color: selected ? Palette.onAccent : Palette.header, fontWeight: FontWeight.w600)),
              ),
            ),
          ),
          if (badge != null && !selected)
            Positioned(
              right: -4,
              bottom: -4,
              // A tap on the count is one on the button.
              child: IgnorePointer(
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                  decoration: BoxDecoration(
                      color: Palette.dangerFill, borderRadius: BorderRadius.circular(10), border: Border.all(color: Palette.rail, width: 3)),
                  child: Text(badge['text'] as String, style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w700, color: Colors.white)),
                ),
              ),
            ),
        ]),
      ]),
    );
  }

}

class ChannelList extends StatefulWidget {
  const ChannelList({super.key, required this.store, required this.onPicked});
  final GuildStore store;
  final VoidCallback onPicked;
  @override
  State<ChannelList> createState() => _ChannelListState();
}

class _ChannelListState extends State<ChannelList> {
  GuildStore get store => widget.store;
  VoidCallback get onPicked => widget.onPicked;

  /// Who's in the open server's voice channels, while the list shows (the
  /// store peeks each at most every 30 s).
  Timer? _peeks;

  @override
  void initState() {
    super.initState();
    store.peekVoice();
    _peeks = Timer.periodic(const Duration(seconds: 5), (_) {
      if (WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) store.peekVoice();
    });
  }

  @override
  void dispose() {
    _peeks?.cancel();
    super.dispose();
  }

  /// A drop's new order, shown until the server's tree catches up.
  List<Json>? _pending;
  Object? _pendingTree;
  int? _dragFrom;

  /// Category headers and channels, top to bottom.
  List<Json> _entries(List<Json> cats) => [
        for (final cat in cats) ...[
          if ((cat['name'] as String).isNotEmpty && !store.isHome) {'kind': 'cat', 'cat': cat},
          for (final ch in (cat['channels'] as List).cast<Json>()) {'kind': 'ch', 'ch': ch},
        ],
      ];

  /// Dropped: a channel goes into the category above it, before the
  /// channel below it; a category before the next one.
  // `to` is where it lands once taken out (onReorderItem's indices).
  void _onReorder(List<Json> entries, List<Json> cats, int from, int to) {
    if (to == from) return;
    final list = [...entries];
    final e = list.removeAt(from);
    list.insert(to, e);
    if (e['kind'] == 'ch') {
      String? category;
      for (var i = to - 1; i >= 0; i--) {
        if (list[i]['kind'] == 'cat') {
          category = (list[i]['cat'] as Json)['id'] as String?;
          break;
        }
      }
      final next = to + 1 < list.length ? list[to + 1] : null;
      final before = next?['kind'] == 'ch' ? (next!['ch'] as Json)['id'] as String : null;
      setState(() {
        _pending = list;
        _pendingTree = store.tree;
      });
      store.moveChannel(e['ch'] as Json, category: category, before: before);
    } else {
      final cat = e['cat'] as Json;
      Json? next;
      for (var i = to + 1; i < list.length; i++) {
        if (list[i]['kind'] == 'cat') {
          next = list[i]['cat'] as Json;
          break;
        }
      }
      // Its channels move with it.
      final order = [...cats]..remove(cat);
      final at = next == null ? order.length : order.indexOf(next);
      order.insert(at < 0 ? order.length : at, cat);
      setState(() {
        _pending = _entries(order);
        _pendingTree = store.tree;
      });
      store.moveCategory(cat['id'] as String, before: next?['id'] as String?);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tree = store.tree;
    if (tree == null) return const SizedBox();
    final cats = ((tree['categories'] as List?) ?? []).cast<Map<String, dynamic>>();
    final on = Palette.on(context);
    final title = TextStyle(fontWeight: FontWeight.w800, fontSize: 16, color: Palette.header);
    return NestFrame(
      color: on.sidebar,
      margin: const EdgeInsets.fromLTRB(0, 6, 6, 6),
      child: Container(
        color: on.sidebar,
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          // Spoken: its name below, a heading.
          InkWell(
            onTap: store.serverId == 'home' ? null : () => showServerMenu(context, store),
            child: Container(
              height: 52,
              padding: EdgeInsets.only(left: 16, right: store.isHome ? 4 : 16),
              decoration: BoxDecoration(border: Border(bottom: BorderSide(color: on.rail))),
              child: Row(children: [
                Expanded(
                  // At Home it's only a title; in a server its menu too.
                  child: Semantics(
                    header: true,
                    button: store.isHome ? null : true,
                    onTapHint: store.isHome ? null : Pure.spoken('menu_hint'),
                    child: store.isHome
                        ? FitTitle(Pure.chat('home', 'direct'), style: title)
                        : EmojiText(tree['name'] as String? ?? '', store: store, maxLines: 1, overflow: TextOverflow.ellipsis, style: title),
                  ),
                ),
                if (store.isHome) ...[
                  IconButton(
                    tooltip: Pure.chat('find', 'everywhere'),
                    icon: Icon(Icons.search_rounded, color: Palette.muted),
                    onPressed: () => openSearch(context, store),
                  ),
                  IconButton(
                    tooltip: Pure.newMessageWords['open'] as String,
                    icon: Icon(Icons.edit_square, color: Palette.muted, size: 21),
                    onPressed: () => showNewMessage(context, store),
                  ),
                  IconButton(
                    key: const ValueKey('new-group'),
                    tooltip: Pure.newGroupWords['new_group'] as String,
                    icon: Icon(Icons.group_add_outlined, color: Palette.muted),
                    onPressed: () => showNewGroup(context, store),
                  ),
                ] else
                  Icon(Icons.expand_more, color: Palette.header),
              ]),
            ),
          ),
          // Discord's quick switcher: anywhere, by name.
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 10, 10, 2),
            child: Material(
              color: on.rail,
              borderRadius: BorderRadius.circular(6),
              child: Semantics(button: true, child: InkWell(
                key: const ValueKey('open-switcher'),
                borderRadius: BorderRadius.circular(6),
                onTap: () => showQuickSwitcher(context, store, onJumped: onPicked),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                  child: Row(children: [
                    Icon(Icons.search_rounded, size: 18, color: Palette.muted),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Text(Pure.chat('home', 'find'),
                          maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 14, color: Palette.muted)),
                    ),
                  ]),
                ),
              )),
            ),
          ),
          Expanded(child: _list(context, cats)),
          _SelfBar(store: store, onPicked: onPicked),
        ]),
      ),
    );
  }

  // Where we don't manage channels a long-press opens its sheet (its mute
  // and notification rows, Developer Mode's ids); where we do, it drags,
  // and letting go opens the same sheet with the managers' rows.
  Widget _categoryHeader(BuildContext context, Json cat, {bool reorderable = false, Map<String, VoidCallback> moves = const {}}) {
    final menu = reorderable || cat['id'] == null ? null : () => showCategorySheet(context, store, cat);
    void add() => showCreateChannel(context, store, category: cat['id'] as String?);
    return Semantics(
      header: true,
      child: Said(
      // As it's named, not in the capitals it's drawn in: those are spelled out.
      cat['name'] as String,
      button: false,
      stop: !reorderable,
      onMenu: menu,
      actions: {if (store.canManage && !reorderable) Pure.menuWords['create_channel'] as String: add, ...moves},
      child: GestureDetector(
      onLongPress: menu,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 16, 8, 4),
        child: Row(children: [
          Icon(Icons.expand_more, size: 14, color: Palette.muted),
          const SizedBox(width: 2),
          Expanded(
            child: EmojiText((cat['name'] as String).toUpperCase(),
                store: store,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, letterSpacing: 0.4, color: Palette.muted)),
          ),
          if (store.canManage)
            // Spoken: an action of the category it adds to.
            InkWell(
              onTap: add,
              child: Icon(Icons.add, size: 18, color: Palette.muted),
            ),
        ]),
      ))));
  }

  Widget _channelRow(BuildContext context, Json ch, {bool reorderable = false, Map<String, VoidCallback> moves = const {}}) {
    final row = _channelRowOnly(context, ch, reorderable: reorderable, moves: moves);
    if (!isCallChannel(ch['kind'] as String?)) return row;
    // Who's in voice, under it, as on Discord.
    return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      row,
      VoicePeople(store: store, group: ch['group'] as String),
    ]);
  }

  Widget _channelRowOnly(BuildContext context, Json ch, {bool reorderable = false, Map<String, VoidCallback> moves = const {}}) => _ChannelRow(
        store: store,
        ch: ch,
        selected: ch['group'] == store.group,
        moves: moves,
        onTap: () async {
          if (ch['joined'] != true) {
            if (ch['opt_in'] == true && ch['following'] != true) {
              showChannelSheet(context, store, ch);
            } else {
              // Core's words, the computer's tip too.
              store.showNotice(ch['join_note'] as String? ?? '');
            }
            return;
          }
          // A voice channel: who's in, and Join Voice (its chat a tap away).
          if (isCallChannel(ch['kind'] as String?)) {
            await showVoiceChannel(context, store, ch, onChat: () async {
              await store.selectChannel(ch);
              onPicked();
            });
            return;
          }
          await store.selectChannel(ch);
          onPicked();
        },
        onLongPress: reorderable
            ? null
            : store.isHome
                ? () => showChatMenu(context, store, ch)
                : () => showChannelSheet(context, store, ch),
      );

  Widget _list(BuildContext context, List<Json> cats) {
    final header = <Widget>[
      if (!store.isHome && (store.events.isNotEmpty || store.can('manage_events')))
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
          child: Semantics(button: true, child: InkWell(
            borderRadius: BorderRadius.circular(6),
            onTap: () => showEvents(context, store),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
              child: Row(children: [
                Icon(Icons.event_rounded, size: 20, color: Palette.muted),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(store.eventsSummary['label'] as String,
                      style: TextStyle(fontSize: 15.5, fontWeight: FontWeight.w600, color: Palette.muted)),
                ),
                if (store.eventsSummary['live'] == true)
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                    decoration: BoxDecoration(color: Palette.green, borderRadius: BorderRadius.circular(9)),
                    child: Text(Pure.chat('message', 'live'), style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w800, color: Colors.white)),
                  ),
              ]),
            ),
          )),
        ),
      if (store.isHome)
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
          child: Semantics(button: true, child: InkWell(
            borderRadius: BorderRadius.circular(6),
            onTap: () => showCallLinks(context, store),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
              child: Row(children: [
                Icon(Icons.add_link_rounded, size: 20, color: Palette.muted),
                const SizedBox(width: 8),
                Text('Call links', style: TextStyle(fontSize: 15.5, fontWeight: FontWeight.w600, color: Palette.muted)),
              ]),
            ),
          )),
        ),
      if (store.homeChats.view['unfinished'] case final Json left when store.isHome) RemovingCard(store: store, view: left),
      if (store.homeChats.view['scheduled'] case final String line when store.isHome)
        ScheduledLine(text: line, alert: true, onTap: () => showScheduled(context, store)),
      if (store.isHome)
        HomeFolderBar(
          view: store.homeChats.view,
          archive: store.homeChats.archive,
          onFolder: store.homeChats.pick,
          onReveal: store.homeChats.setReveal,
          onArchive: store.homeChats.openArchive,
        ),
      if (store.isHome && store.allChannels.isEmpty)
        Padding(
          padding: const EdgeInsets.all(16),
          child: Column(children: [
            Text(Pure.chat('home', 'none'), style: TextStyle(color: Palette.muted)),
            TextButton.icon(onPressed: () => showNewMessage(context, store), icon: const Icon(Icons.edit_square), label: Text(Pure.newMessageWords['open'] as String)),
          ]),
        ),
    ];
    // Under Signal: the picked folder's chats (pinned first), or the archive.
    var entries = store.isHome
        ? [
            for (final ch in store.homeChats.chats) {'kind': 'ch', 'ch': ch}
          ]
        : _entries(cats);
    if (_pending != null && identical(_pendingTree, store.tree)) {
      entries = _pending!;
    } else {
      _pending = null;
    }
    // People who manage channels drag them (and categories) into place:
    // long-press and move. Long-press and let go is the channel's sheet.
    // With a screen reader on there's no dragging: the same moves are
    // actions of the row, beside its sheet.
    final manages = !store.isHome && store.can('manage_channels');
    if (!manages || MediaQuery.accessibleNavigationOf(context)) {
      Map<String, VoidCallback> moves(int i) => !manages
          ? const {}
          : {
              if (i > 0) Pure.spoken('move_up'): () => _onReorder(entries, cats, i, i - 1),
              if (i < entries.length - 1) Pure.spoken('move_down'): () => _onReorder(entries, cats, i, i + 1),
            };
      return ListView(padding: const EdgeInsets.only(top: 8, bottom: 16), children: [
        ...header,
        for (final (i, e) in entries.indexed)
          e['kind'] == 'cat'
              ? _categoryHeader(context, e['cat'] as Json, moves: moves(i))
              : _channelRow(context, e['ch'] as Json, moves: moves(i)),
        if (store.isHome)
          ArchivedEntry(view: store.homeChats.view, archive: store.homeChats.archive, onOpen: () => store.homeChats.openArchive(true)),
      ]);
    }
    return ReorderableListView.builder(
      padding: const EdgeInsets.only(top: 8, bottom: 16),
      header: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: header),
      buildDefaultDragHandles: false,
      itemCount: entries.length,
      proxyDecorator: (child, i, anim) => Material(
        color: Palette.on(context).selected,
        elevation: 6,
        borderRadius: BorderRadius.circular(6),
        child: child,
      ),
      onReorderStart: (i) {
        _dragFrom = i;
        HapticFeedback.selectionClick();
      },
      onReorderEnd: (i) {
        final from = _dragFrom;
        _dragFrom = null;
        if (from == null || (i != from && i != from + 1)) return;
        // Not moved: the channel's (or category's) sheet, as a long-press
        // is elsewhere.
        final e = entries[from];
        if (e['kind'] == 'ch') {
          showChannelSheet(context, store, e['ch'] as Json);
        } else {
          showCategorySheet(context, store, e['cat'] as Json);
        }
      },
      onReorderItem: (from, to) => _onReorder(entries, cats, from, to),
      itemBuilder: (context, i) {
        final e = entries[i];
        final key = e['kind'] == 'cat' ? 'cat:${(e['cat'] as Json)['id']}' : 'ch:${(e['ch'] as Json)['id']}';
        return ReorderableDelayedDragStartListener(
          key: ValueKey(key),
          index: i,
          child: e['kind'] == 'cat'
              ? _categoryHeader(context, e['cat'] as Json, reorderable: true)
              : _channelRow(context, e['ch'] as Json, reorderable: true),
        );
      },
    );
  }
}

class _ChannelRow extends StatelessWidget {
  const _ChannelRow(
      {required this.store, required this.ch, required this.selected, required this.onTap, this.onLongPress, this.moves = const {}});
  final GuildStore store;
  final Map<String, dynamic> ch;
  final bool selected;
  final VoidCallback onTap;
  final VoidCallback? onLongPress;

  /// Up and down the list, for a screen reader.
  final Map<String, VoidCallback> moves;

  @override
  Widget build(BuildContext context) => Said(
        ch['spoken'] as String? ?? ch['name'] as String,
        selected: selected,
        onTap: onTap,
        onMenu: onLongPress,
        // While it can be dragged its words go on the list's own node.
        stop: onLongPress != null,
        actions: {
          if (ch['can_follow'] == true && onLongPress != null) Pure.spoken('follow'): () => store.follow(ch, true),
          ...moves,
        },
        child: _row(context),
      );

  Widget _row(BuildContext context) {
    final unread = (ch['unread'] as int?) ?? 0;
    final mentions = (ch['mentions'] as int?) ?? 0;
    final muted = ch['muted'] == true;
    // Core's badge (Discord's rule): mentions; every unread message in a DM
    // or a plain Signal group that isn't muted.
    final badge = selected ? null : ch['badge'] as Map?;
    final joined = ch['joined'] == true;
    // As on desktop: no Follow on channels we can't see into.
    final canFollow = ch['can_follow'] == true;
    // Core's: followed, and its group is still adding us.
    final waiting = ch['follow_waiting'] == true;
    // Signal's "mark as unread" reads as unread (until read here).
    final marked = ch['marked_unread'] == true;
    final bright = selected || ((unread > 0 || marked) && !muted);
    final color = bright ? Palette.header : Palette.muted;
    final dm = ch['kind'] == 'dm';
    final row = Padding(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
      child: Material(
        color: selected ? Palette.on(context).selected : Colors.transparent,
        // Nested: the open channel gets the logo's inset outline.
        shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(6),
            side: selected && Palette.ring != null ? BorderSide(color: Palette.ring!, width: 1.5) : BorderSide.none),
        // Spoken: by build, above.
        child: InkWell(
          borderRadius: BorderRadius.circular(6),
          onTap: onTap,
          onLongPress: onLongPress,
          child: Padding(
            padding: EdgeInsets.symmetric(horizontal: 8, vertical: canFollow ? 4 : 8),
            child: Row(children: [
              if (ch['note_to_self'] == true)
                const NoteToSelfAvatar(radius: 13)
              else if (dm)
                PersonAvatar(store: store, name: ch['name'] as String? ?? '', seed: ch['peer'] as String? ?? '', radius: 13)
              else
                Icon(channelIcon(ch), size: 20, color: Palette.muted),
              const SizedBox(width: 8),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                  Row(children: [
                    Flexible(
                      child: EmojiText(ch['name'] as String,
                          store: store,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                              fontSize: 15.5,
                              color: joined ? color : Palette.muted.withValues(alpha: 0.5),
                              fontWeight: bright ? FontWeight.w600 : FontWeight.w500)),
                    ),
                    ...afterName(ch['bridged'], quiet: true),
                  ]),
                  if (ch['request'] == true || ch['blocked'] == true)
                    Text(ch['blocked'] == true ? Pure.chat('home', 'blocked') : Pure.chat('home', 'request'),
                        style:
                            TextStyle(fontSize: 11.5, color: ch['blocked'] == true ? Palette.muted : Palette.blurple, fontWeight: FontWeight.w600)),
                ]),
              ),
              if (ch['age_restricted'] == true) const Padding(padding: EdgeInsets.only(right: 4), child: AgeBadge()),
              if (ch['disappearing'] != null)
                Padding(
                  padding: const EdgeInsets.only(right: 4),
                  child: Tooltip(message: Pure.chat('home', 'disappearing'), child: Icon(Icons.timer_outlined, size: 15, color: Palette.muted)),
                ),
              if (ch['pinned'] == true)
                Padding(
                  padding: const EdgeInsets.only(right: 4),
                  child: Tooltip(message: Pure.chat('home', 'pinned'), child: Icon(Icons.push_pin_outlined, size: 15, color: Palette.muted)),
                ),
              if (muted)
                Padding(
                  padding: const EdgeInsets.only(right: 4),
                  child: Tooltip(message: Pure.chat('home', 'muted'), child: Icon(Icons.notifications_off_outlined, size: 15, color: Palette.muted)),
                ),
              if (badge != null)
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                  decoration: BoxDecoration(color: Palette.dangerFill, borderRadius: BorderRadius.circular(9)),
                  child: Text(badge['text'] as String, style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w700, color: Colors.white)),
                )
              else if (marked && !selected && !muted)
                Container(width: 10, height: 10, decoration: BoxDecoration(color: Palette.blurple, shape: BoxShape.circle)),
              if (waiting)
                Tooltip(
                  message: ch['join_note'] as String? ?? '',
                  child: Icon(Icons.hourglass_top_rounded, size: 16, color: Palette.muted),
                ),
              if (canFollow)
                Tooltip(
                  message: ch['join_note'] as String? ?? '',
                  child: OutlinedButton(
                    style: OutlinedButton.styleFrom(
                      foregroundColor: Palette.text,
                      side: BorderSide(color: Palette.divider),
                      visualDensity: VisualDensity.compact,
                      minimumSize: const Size(0, 30),
                      padding: const EdgeInsets.symmetric(horizontal: 10),
                      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
                    ),
                    onPressed: () => store.follow(ch, true),
                    child: Text(Pure.serverWords('channel')['follow'] as String, style: const TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600)),
                  ),
                ),
            ]),
          ),
        ),
      ),
    );
    // Muted channels sit back, as in Discord.
    return muted && !selected && mentions == 0 ? Opacity(opacity: 0.55, child: row) : row;
  }
}

class _SelfBar extends StatelessWidget {
  const _SelfBar({required this.store, required this.onPicked});
  final GuildStore store;

  /// Closes the drawer.
  final VoidCallback onPicked;
  @override
  Widget build(BuildContext context) {
    final on = Palette.on(context);
    return Container(
      color: on.panel,
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      child: Row(children: [
        Expanded(
          child: Semantics(button: true, child: InkWell(
            borderRadius: BorderRadius.circular(8),
            onTap: () => showMyStatus(context, store),
            child: Row(children: [
              PersonAvatar(
                store: store,
                name: store.myName.isEmpty ? Pure.notice('you') : store.myName,
                seed: store.me,
                radius: 16,
                // Our presence when shared (core's MyPresenceView.dot).
                presence: store.myPresence['dot'] as String?,
                ring: on.panel,
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(store.myName.isEmpty ? Pure.notice('you') : store.myName,
                      maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: FontWeight.w600, color: Palette.header)),
                  // Core's line: not connected, our status, our state, or connected.
                  EmojiText(store.myPresence['line'] as String? ?? '',
                      store: store,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                          fontSize: 11,
                          color: switch (store.myPresence['line_kind']) {
                            'disconnected' => Palette.danger,
                            'connected' => Palette.green,
                            _ => Palette.muted,
                          })),
                ]),
              ),
            ]),
          )),
        ),
        NotifyProfileSign(store: store),
        IconButton(
          tooltip: Pure.settingsWords['title'] as String,
          icon: Icon(Icons.settings_rounded, color: Palette.muted, size: 20),
          onPressed: () => showModalBottomSheet<void>(
            context: context,
            builder: (ctx) => SafeArea(
              // More tiles than a short phone's sheet holds: it scrolls.
              child: SingleChildScrollView(
                  child: Column(mainAxisSize: MainAxisSize.min, children: [
                ListTile(
                  leading: const Icon(Icons.account_circle_outlined),
                  title: Text(Pure.settingsTitle('profile')),
                  subtitle: Text(Pure.settingsNote('profile')),
                  onTap: () {
                    Navigator.pop(ctx);
                    showMyProfile(context, store);
                  },
                ),
                ListTile(
                  leading: const Icon(Icons.palette_outlined),
                  title: Text(Pure.settingsWords['appearance'] as String),
                  subtitle: Text(Pure.themeLine(Appearance.instance.choice)),
                  onTap: () {
                    Navigator.pop(ctx);
                    showAppearanceSettings(context);
                  },
                ),
                const LanguageTile(),
                chatStyleTile(context, ctx, store, ''),
                ListTile(
                  leading: const Icon(Icons.block_rounded),
                  title: Text(Pure.settingsTitle('blocked')),
                  subtitle: Text(Pure.settingsNote('blocked')),
                  onTap: () {
                    Navigator.pop(ctx);
                    showBlocked(context, store);
                  },
                ),
                HidePlainTile(chats: store.homeChats),
                ReactionNotifyTile(store: store),
                NotifyProfilesTile(
                  store: store,
                  onTap: () {
                    Navigator.pop(ctx);
                    showNotifyProfilesPage(context, store);
                  },
                ),
                ReadAtNewestTile(store: store),
                PrivacyTile(onTap: () {
                  Navigator.pop(ctx);
                  showPrivacy(context);
                }),
                EnterSendsTile(store: store),
                DataStorageTile(onTap: () {
                  Navigator.pop(ctx);
                  showDataStorage(context, store, onGoTo: onPicked);
                }),
                StoriesSettingsTile(
                  store: store,
                  onTap: () {
                    Navigator.pop(ctx);
                    showStories(context, store);
                  },
                ),
                ListTile(
                  leading: const Icon(Icons.gif_box_outlined),
                  title: Text(Pure.settingsTitle('gifs')),
                  subtitle: Text(Pure.settingsNote('gifs')),
                  onTap: () {
                    Navigator.pop(ctx);
                    showGifSearchSettings(context, store);
                  },
                ),
                if (Platform.isAndroid && !store.demo)
                  ListTile(
                    leading: const Icon(Icons.wifi_tethering_rounded),
                    title: Text(Pure.settingsTitle('background')),
                    subtitle: Text(Pure.settingsNote('background')),
                    onTap: () {
                      Navigator.pop(ctx);
                      showBackgroundSettings(context);
                    },
                  ),
                // Android, where updates come from the update group, or Play.
                AutoUpdateTile(updates: store.updates),
                // The old app and the new one, both on this phone.
                MoveTile(
                  offer: store.updates.beside,
                  offered: store.updates.phase == 'move',
                  onTap: () {
                    final nav = Navigator.of(ctx)..pop();
                    openMoveOf(nav, store);
                  },
                ),
                OldAppTile(),
                if (store.atRest != null)
                  ListTile(
                    leading: const Icon(Icons.enhanced_encryption_outlined),
                    title: Text(Pure.settingsWords['encryption'] as String),
                    subtitle: Text(store.atRest!),
                  ),
                ListTile(
                  leading: const Icon(Icons.backup_outlined),
                  title: Text(Pure.settingsTitle('backup')),
                  subtitle: Text(Pure.settingsNote('backup')),
                  onTap: () {
                    Navigator.pop(ctx);
                    showCreateBackup(context, store);
                  },
                ),
                BackupImportTile(
                  call: store.guild.call,
                  onTap: () async {
                    Navigator.pop(ctx);
                    // Settings opens from the drawer, which would cover the card.
                    if (await showBackupImport(context, store.guild.call) == true) onPicked();
                  },
                ),
                ListTile(
                  leading: const Icon(Icons.bug_report_outlined),
                  title: Text(Pure.settingsTitle('debug_log')),
                  subtitle: Text(Pure.settingsNote('debug_log')),
                  onTap: () {
                    Navigator.pop(ctx);
                    showAccountDebugLog(context, store);
                  },
                ),
                const ShakeTile(),
                DeveloperModeTile(store: store),
                ListTile(
                  leading: const Icon(Icons.info_outline_rounded),
                  title: Text(Pure.settingsWords['about'] as String),
                  onTap: () {
                    Navigator.pop(ctx);
                    showAbout(context);
                  },
                ),
              ])),
            ),
          ),
        ),
      ]),
    );
  }
}

/// The rail's "+": make a server or join one by its invite link.
Future<void> _addServer(BuildContext context, GuildStore store) async {
  // Core's words, the computer's too.
  final w = Pure.serverWords('overview');
  final pick = await showRows<String>(context, (ctx) => [
    ListTile(
      leading: const Icon(Icons.add_circle_outline_rounded),
      title: Text(w['create_title'] as String),
      subtitle: Text(w['create_line'] as String),
      onTap: () => Navigator.pop(ctx, 'create'),
    ),
    ListTile(
      leading: const Icon(Icons.dashboard_customize_outlined),
      title: Text(Pure.serverWords('template')['create_title'] as String),
      subtitle: Text(w['template_line'] as String),
      onTap: () => Navigator.pop(ctx, 'template'),
    ),
    ListTile(
      leading: const Icon(Icons.link_rounded),
      title: Text(Pure.serverWords('invites')['join_title'] as String),
      subtitle: Text(w['join_line'] as String),
      onTap: () => Navigator.pop(ctx, 'join'),
    ),
  ]);
  if (!context.mounted) return;
  switch (pick) {
    case 'create':
      await showCreateServer(context, store);
    case 'template':
      await showCreateFromTemplate(context, store);
    case 'join':
      await showJoinServer(context, store);
  }
}
