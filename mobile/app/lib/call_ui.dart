// What calls look like (see calls.dart for what runs them): the full-screen
// call screen (Signal's: avatar, name, Calling…/Ringing…/0:42, mute,
// speaker, hang up; accept or decline when it's for us), the bar that takes
// you back to it, voice channels as Discord's phone app shows them (who's
// in, Join Voice, the chat a tap away), stages (speakers and an audience
// that raises hands) and the soundboard. Signal's call links are in
// call_links.dart. Whoever's talking gets Discord's green ring; a Signal group's call can ring its
// members, and rings us.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'activities.dart';
import 'call_tiles.dart';
import 'call_requests.dart';
import 'call_route.dart';
import 'calls.dart';
import 'copied.dart';
import 'dms.dart' show PersonAvatar;
import 'emoji.dart' show EmojiText;
import 'emoji_use.dart' show quickReactionsOf;
import 'mod_reason.dart' show confirmAsk;
import 'pure.dart';
import 'row_sheet.dart';
import 'screen_reader.dart' show Said;
import 'store.dart';
import 'system_bars.dart' show BehindBars;
import 'theme.dart';
import 'video.dart';

String _w(String word) => Pure.chat('calls', word);

/// Full-screen calls stay dark in every theme, as Discord's do; text on
/// that backdrop uses Dark's colours.
const _night = darkPalette;

/// Call [peer] (a DM's person) and show the call.
Future<void> startDirectCall(BuildContext context, GuildStore store, String peer) async {
  final calls = store.calls;
  if (calls.active) {
    showCallScreen(context, store);
    return;
  }
  if (!calls.service.available) {
    store.showNotice(calls.service.unavailable);
    return;
  }
  final done = calls.call(peer, title: store.nameOf(peer));
  showCallScreen(context, store);
  try {
    await done;
  } catch (e) {
    store.showNotice('$e');
  }
}

/// Join [group]'s call (a voice channel, a group chat) and show it;
/// [ring]: ring the group's members once we're in. In another group call,
/// this switches (core leaves it first, as Discord does); in a 1:1 call,
/// core says to hang up first.
Future<void> joinGroupCall(BuildContext context, GuildStore store, String group, String title, {bool ring = false}) async {
  final calls = store.calls;
  if (calls.inGroup && calls.group == group) {
    showCallScreen(context, store);
    return;
  }
  if (!calls.service.available) {
    store.showNotice(calls.service.unavailable);
    return;
  }
  // A stage: its speakers talk, everyone else listens (joining muted).
  final ch = store.allChannels.where((c) => c['group'] == group).firstOrNull;
  final stage = ch?['kind'] == 'stage';
  final done = calls.join(group,
      title: title,
      stage: stage,
      speakers: ((ch?['speakers'] as List?) ?? const []).cast<String>(),
      moderator: ch?['stage_moderator'] == true,
      ring: ring);
  if (calls.inGroup) showCallScreen(context, store);
  try {
    await done;
  } catch (e) {
    store.showNotice('$e');
  }
}

/// Start a Signal group's call (nobody's in it yet): for groups core says
/// ring (Pure.ringsMembers: 2 to 16, as Signal), first ask whether to ring
/// its members (on by default).
Future<void> startGroupCall(BuildContext context, GuildStore store, String group, String title) async {
  final calls = store.calls;
  if (calls.active || !calls.service.available) return joinGroupCall(context, store, group, title);
  List<String> members;
  try {
    members = await calls.service.groupMembers(group);
  } catch (_) {
    members = const [];
  }
  if (!context.mounted) return;
  if (!Pure.ringsMembers(members.length)) return joinGroupCall(context, store, group, title);
  final ring = await showModalBottomSheet<bool>(
    context: context,
    backgroundColor: Palette.sidebar,
    isScrollControlled: true,
    builder: (_) => StartCallSheet(store: store, title: title, members: members),
  );
  if (ring == null || !context.mounted) return;
  await joinGroupCall(context, store, group, title, ring: ring);
}

/// Before a Signal group's call starts: who's in the group, "Ring members"
/// (on by default), Start call. Pops with whether to ring.
class StartCallSheet extends StatefulWidget {
  const StartCallSheet({super.key, required this.store, required this.title, required this.members});
  final GuildStore store;
  final String title;
  final List<String> members;
  @override
  State<StartCallSheet> createState() => _StartCallSheetState();
}

class _StartCallSheetState extends State<StartCallSheet> {
  bool ring = true;

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final others = widget.members.where((m) => m != store.me).toList();
    return SafeArea(
      child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(20, 20, 20, 16),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Row(children: [
            CircleAvatar(radius: 24, backgroundColor: Palette.input, child: Icon(Icons.group_rounded, color: Palette.header)),
            const SizedBox(width: 14),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                EmojiText(widget.title,
                    store: store,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
                const SizedBox(height: 2),
                Text(Pure.chatLine('starting_call', {'members': widget.members.length}), style: TextStyle(color: Palette.muted, fontSize: 13.5)),
              ]),
            ),
          ]),
          const SizedBox(height: 14),
          SizedBox(
            height: 36,
            child: ListView(scrollDirection: Axis.horizontal, children: [
              for (final m in others)
                Padding(
                  padding: const EdgeInsets.only(right: 6),
                  child: Tooltip(
                    message: store.nameOf(m),
                    child: PersonAvatar(store: store, name: store.nameOf(m), seed: m, radius: 18),
                  ),
                ),
            ]),
          ),
          const SizedBox(height: 8),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            value: ring,
            onChanged: (v) => setState(() => ring = v),
            secondary: Icon(ring ? Icons.notifications_active_rounded : Icons.notifications_off_outlined, color: Palette.header),
            title: Text(_w('ring'), style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
            subtitle: Text(_w(ring ? 'rings' : 'rings_not'),
                style: TextStyle(color: Palette.muted, fontSize: 13)),
          ),
          const SizedBox(height: 10),
          FilledButton.icon(
            style: FilledButton.styleFrom(backgroundColor: Palette.green, padding: const EdgeInsets.symmetric(vertical: 14)),
            onPressed: () => Navigator.pop(context, ring),
            icon: const Icon(Icons.call_rounded),
            label: Text(Pure.callButton('group', widget.title)['label'] as String, style: const TextStyle(fontWeight: FontWeight.w700)),
          ),
        ]),
      ),
    );
  }
}

/// Join a call link's call and show it.
Future<void> joinCallLink(BuildContext context, GuildStore store, String link, String title) async {
  final calls = store.calls;
  if (calls.link == link && calls.inGroup) {
    showCallScreen(context, store);
    return;
  }
  if (!calls.service.available) {
    store.showNotice(calls.service.unavailable);
    return;
  }
  try {
    // In a call already, core says why not (a 1:1 call only ringing us
    // doesn't count: it's declined).
    await calls.joinLink(link, title: title, joining: () {
      if (context.mounted) showCallScreen(context, store);
    });
  } catch (e) {
    store.showNotice('$e');
  }
}

CallRoute? _callRoute;

/// The call screen, over everything (once), while there's a call to show or
/// one that just ended.
void showCallScreen(BuildContext context, GuildStore store) {
  final calls = store.calls;
  if (!calls.showing || (_callRoute?.isActive ?? false)) return;
  final route = _callRoute = CallRoute(
    calls: calls,
    wanted: () => calls.showing,
    screen: CallScreen(store: store),
    transitionsBuilder: (_, anim, __, child) => SlideTransition(
      position: Tween(begin: const Offset(0, 0.08), end: Offset.zero).animate(CurvedAnimation(parent: anim, curve: Curves.easeOut)),
      child: FadeTransition(opacity: anim, child: child),
    ),
  );
  Navigator.of(context, rootNavigator: true).push(route);
}

/// A clock that ticks while [on].
mixin _Ticking<T extends StatefulWidget> on State<T> {
  Timer? _tick;
  void ticking(bool on) {
    if (on && _tick == null) {
      _tick = Timer.periodic(const Duration(seconds: 1), (_) {
        if (mounted) setState(() {});
      });
    } else if (!on) {
      _tick?.cancel();
      _tick = null;
    }
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }
}

class CallScreen extends StatefulWidget {
  const CallScreen({super.key, required this.store});
  final GuildStore store;
  @override
  State<CallScreen> createState() => _CallScreenState();
}

class _CallScreenState extends State<CallScreen> with _Ticking {
  GuildStore get store => widget.store;
  CallController get calls => store.calls;

  /// The reactions and soundboard picker (screenshots open it).
  bool picking = screenshotFlags.remove('call-picker');

  /// As it last was with a call: what it fades out as, never as nobody's.
  Widget _last = const ColoredBox(color: Color(0xFF17181B));

  /// The activity tray, and its lists (read when it opened).
  bool showActivities = false;
  List<Json> _offered = const [];
  List<Json> _running = const [];

  /// The call's chat: the group's, or the 1:1's.
  Future<String?> _callChat() async {
    if (calls.group != null) return calls.group;
    final p = calls.peer;
    if (p == null) return null;
    return await store.guild.call('open_dm', {'member': p}) as String;
  }

  Future<void> _toggleActivities() async {
    if (showActivities) {
      setState(() => showActivities = false);
      return;
    }
    try {
      final g = await _callChat();
      if (g == null) return;
      final offered = ((await store.guild.call('activities_here', {'group': g})) as List).cast<Json>();
      final running = ((await store.guild.call('running_activities', {'group': g})) as List).cast<Json>();
      if (!mounted) return;
      setState(() {
        showActivities = true;
        picking = false;
        _offered = offered;
        _running = running;
      });
    } catch (e) {
      store.showNotice('$e');
    }
  }

  /// Post the activity's line in the call's chat, and open its session.
  Future<void> _startActivity(Json a) async {
    setState(() => showActivities = false);
    try {
      final g = await _callChat();
      if (g == null) return;
      final url = await store.guild.call('start_activity', {'group': g, 'bot': a['bot'], 'name': a['name']}) as String;
      openActivity(url);
    } catch (e) {
      store.showNotice('$e');
    }
  }

  @override
  void initState() {
    super.initState();
    calls.addListener(_changed);
    ticking(true);
  }

  @override
  void dispose() {
    calls.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  /// In a call we can send video into: connected, and (core says) not a
  /// stage's audience.
  bool get _canSend => (calls.inGroup && calls.groupPhase == 'joined' && calls.canSendVideo) || (calls.inDirect && calls.phase == 'connected');


  Future<void> _shareScreen() async {
    try {
      await calls.toggleScreen();
      // What the others won't see of us (app_lock.dart).
      final hidden = calls.screenOn ? Pure.appLockSharing() : null;
      if (hidden != null) store.showNotice(hidden);
    } catch (e) {
      store.showNotice('$e');
    }
  }

  String _groupStatus() => switch (calls.groupPhase) {
        'joined' => Pure.facts([calls.groupStatus, Pure.clock(DateTime.now().difference(calls.joinedAt ?? DateTime.now()).inMilliseconds)]),
        '' => _w('ended'),
        _ => calls.groupStatus,
      };

  @override
  Widget build(BuildContext context) => calls.showing ? _last = _screen(context) : _last;

  Widget _screen(BuildContext context) {
    final group = calls.group != null;
    final incoming = calls.ringingUs;
    return BehindBars(color: const Color(0xFF17181B), child: Scaffold(
      backgroundColor: const Color(0xFF17181B),
      body: Container(
        decoration: const BoxDecoration(
          gradient: LinearGradient(begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [Color(0xFF26283A), Color(0xFF17181B)]),
        ),
        child: SafeArea(
          child: Stack(children: [
            Column(children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 4, 12, 0),
                child: Row(children: [
                  IconButton(
                    tooltip: Pure.spoken('back_to_chat'),
                    icon: Icon(Icons.keyboard_arrow_down_rounded, size: 30, color: _night.header),
                    onPressed: () => Navigator.of(context).maybePop(),
                  ),
                  Expanded(
                    child: Row(mainAxisAlignment: MainAxisAlignment.end, children: [
                      Icon(Icons.lock_rounded, size: 13, color: _night.muted),
                      const SizedBox(width: 4),
                      // On two lines rather than push the buttons out.
                      Flexible(
                        child: Text(_w('encrypted'), maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: _night.muted, fontSize: 12.5)),
                      ),
                    ]),
                  ),
                  if (calls.service.canShareScreen && _canSend)
                    IconButton(
                      tooltip: _w(calls.screenOn ? 'stop_share' : 'share'),
                      icon: Icon(calls.screenOn ? Icons.stop_screen_share_rounded : Icons.screen_share_outlined,
                          color: calls.screenOn ? Palette.green : _night.header),
                      onPressed: _shareScreen,
                    ),
                  if (calls.link != null)
                    IconButton(
                      tooltip: Pure.callLinkWords['copy'] as String,
                      icon: Icon(Icons.link_rounded, color: _night.header),
                      onPressed: () => copyText(calls.link!, '${Pure.callLinkWords['copied']}.', store.showNotice, what: Copying.link),
                    ),
                  if (calls.stage && calls.moderator && _stageChannel != null)
                    PopupMenuButton<String>(
                      tooltip: Pure.stageWords['options'] as String,
                      icon: Icon(Icons.more_vert, color: _night.header),
                      onSelected: (_) => _endStage(),
                      itemBuilder: (_) => [PopupMenuItem(value: 'end', child: Text(Pure.stageWords['end_stage'] as String))],
                    ),
                ]),
              ),
              Expanded(child: group ? _group() : _direct()),
              if (picking && (group || calls.sendingVideo)) _reactionPicker(group),
              if (showActivities) ActivityTray(offered: _offered, running: _running, onStart: _startActivity),
              Padding(padding: const EdgeInsets.fromLTRB(16, 8, 16, 28), child: incoming ? _answer() : _controls(group)),
            ]),
            if (group) Positioned.fill(child: IgnorePointer(child: ReactionLayer(store: store))),
          ]),
        ),
      ),
    ));
  }

  Widget _direct() {
    final peer = calls.peer ?? '';
    final name = store.nameOf(peer);
    final theirs = calls.remoteVideo && calls.phase == 'connected';
    return Stack(children: [
      Positioned.fill(
        child: theirs
            ? Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(16),
                  child: Stack(fit: StackFit.expand, children: [
                    VideoView(
                      feed: calls.service.feed(aci: peer, screen: calls.remoteScreen, label: name),
                      fit: calls.remoteScreen ? BoxFit.contain : BoxFit.cover,
                    ),
                    Positioned(
                      left: 12,
                      right: 12,
                      bottom: 12,
                      child: Align(alignment: Alignment.centerLeft, child: Container(
                        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                        decoration: BoxDecoration(color: const Color(0xB3000000), borderRadius: BorderRadius.circular(10)),
                        child: Row(mainAxisSize: MainAxisSize.min, children: [
                          if (calls.remoteMuted)
                            const Padding(
                                padding: EdgeInsets.only(right: 4), child: Icon(Icons.mic_off_rounded, size: 15, color: Colors.white)),
                          // (The name gives way, not how long it's been.)
                          Flexible(
                            child: EmojiText(calls.remoteScreen ? Pure.chatLine('their_screen', {'name': name}) : name,
                                store: store,
                                ours: true,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(color: Colors.white, fontSize: 14, fontWeight: FontWeight.w600)),
                          ),
                          Text('  ·  ${calls.directStatus}', style: const TextStyle(color: Colors.white70, fontSize: 13)),
                        ]),
                      )),
                    ),
                  ]),
                ),
              )
            : _directFace(peer, name),
      ),
      // Our own picture, small in the corner (the other camera on it).
      if (calls.sendingVideo)
        Positioned(
          right: 18,
          top: 10,
          width: 104,
          height: 148,
          child: Container(
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: const Color(0x33FFFFFF)),
              boxShadow: const [BoxShadow(color: Color(0x66000000), blurRadius: 12)],
            ),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(12),
              child: Stack(fit: StackFit.expand, children: [
                VideoView(feed: VideoFeed.local, mirror: _mirrorUs),
                if (calls.cameraOn) Positioned(right: 4, top: 4, child: _FlipButton(onTap: () => calls.flipCamera())),
              ]),
            ),
          ),
        ),
    ]);
  }

  Widget _directFace(String peer, String name) {
    final waiting = calls.phase == 'incoming' || calls.phase == 'ringing' || calls.phase == 'outgoing' || calls.phase == 'starting';
    return Center(
      child: Column(mainAxisSize: MainAxisSize.min, children: [
        _Pulse(on: waiting, child: PersonAvatar(store: store, name: name, seed: peer, radius: 64)),
        const SizedBox(height: 22),
        EmojiText(name, store: store, style: TextStyle(fontSize: 26, fontWeight: FontWeight.w800, color: _night.header)),
        const SizedBox(height: 8),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 24),
          child: Text(calls.directStatus, textAlign: TextAlign.center, style: TextStyle(fontSize: 16, color: _night.text)),
        ),
        if (calls.remoteMuted && calls.phase == 'connected') ...[
          const SizedBox(height: 14),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
            decoration: BoxDecoration(color: Colors.black38, borderRadius: BorderRadius.circular(16)),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(Icons.mic_off_rounded, size: 16, color: _night.header),
              const SizedBox(width: 6),
              Flexible(
                child: EmojiText(Pure.chatLine('is_muted', {'name': name}),
                    store: store, ours: true, style: TextStyle(color: _night.header, fontSize: 13.5)),
              ),
            ]),
          ),
        ],
      ]),
    );
  }

  Map<String, dynamic>? get _stageChannel => store.allChannels.where((c) => c['group'] == calls.group && c['kind'] == 'stage').firstOrNull;

  Future<void> _endStage() async {
    final ch = _stageChannel;
    if (ch == null) return;
    // Core's question, the desktop's too: we leave the call after, on both.
    if (await confirmAsk(context, store, Pure.endStageConfirm())) {
      await store.endStage(ch);
      await calls.hangup();
    }
  }

  /// A moderator's choices for someone on the stage's call.
  Future<void> _stageMenu(String aci) async {
    final ch = _stageChannel;
    if (ch == null || !calls.moderator) return;
    final up = calls.speakers.contains(aci);
    final name = aci == store.me ? Pure.notice('you') : store.nameOf(aci);
    // Core's words, the computer's too.
    final words = Pure.stagePerson(speaking: up, hand: calls.hands.contains(aci), me: aci == store.me);
    await showRows<void>(context, (ctx) => [
      ListTile(
        leading: PersonAvatar(store: store, name: name, seed: aci, radius: 18),
        title: EmojiText(name, store: store, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
        subtitle: Text(words['line'] as String),
      ),
      const Divider(height: 1),
      ListTile(
        leading: Icon(up ? Icons.arrow_downward_rounded : Icons.record_voice_over_rounded),
        title: Text(words['move'] as String),
        onTap: () {
          Navigator.pop(ctx);
          // Off the stage and still talking: core asks them to mute
          // once the stage says so.
          store.setSpeaker(ch, aci, !up);
        },
      ),
    ], color: Palette.sidebar);
  }

  /// Our front camera shows as a mirror does (not the demo's pattern).
  bool get _mirrorUs => calls.cameraOn && calls.frontCamera && !calls.service.fakeVideo;

  /// Someone's tile: their video when it's on (ours too), else their face.
  /// [big]: whose screen is shown big (their tile shows their face).
  Widget _tile(Map<String, dynamic> p, {Map<String, dynamic>? big, bool small = false}) {
    final aci = p['aci'] as String;
    final us = aci == store.me;
    VideoFeed? feed;
    if (us && calls.sendingVideo) {
      feed = VideoFeed.local;
    } else if (!us && p['video'] == true && !identical(p, big)) {
      feed = calls.service.feed(aci: aci, demux: p['demux'] as int?, screen: p['presenting'] == true, label: store.nameOf(aci));
    }
    return _PersonTile(
      store: store,
      aci: aci,
      muted: p['muted'] == true,
      deafened: p['deafened'] == true,
      speaking: calls.talking(aci, muted: p['muted'] == true),
      hand: calls.hands.contains(aci),
      onTap: calls.stage && calls.moderator
          ? () => _stageMenu(aci)
          : calls.canRemove && !us
              ? () => askRemoveFromCall(context, store, aci)
              : null,
      feed: feed,
      mirror: us && _mirrorUs,
      onFlip: us && calls.cameraOn && !small ? () => calls.flipCamera() : null,
      small: small,
    );
  }

  /// [room]: none, and the tiles keep their shape (call_tiles.dart).
  Widget _grid(List<Map<String, dynamic>> people, {double aspect = 0.95, Size room = Size.infinite}) {
    final shape = callTiles(people.length, room, aspect: aspect);
    return SliverPadding(
      padding: const EdgeInsets.symmetric(horizontal: callTileEdge),
      sliver: SliverGrid.count(
        crossAxisCount: shape.columns,
        mainAxisSpacing: callTileGap,
        crossAxisSpacing: callTileGap,
        childAspectRatio: shape.aspect,
        children: [for (final p in people) _tile(p)],
      ),
    );
  }

  static const _strip = Size(112, 128);

  /// Someone's screen big, everyone's tile in a strip under it.
  Widget _presenting(TileLayout layout) {
    final p = layout.presenter!;
    final aci = p['aci'] as String;
    final name = store.nameOf(aci);
    return Column(children: [
      Expanded(
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(14),
            child: Stack(fit: StackFit.expand, children: [
              VideoView(feed: calls.service.feed(aci: aci, demux: p['demux'] as int?, screen: true, label: name), fit: BoxFit.contain),
              Positioned(
                left: 10,
                right: 10,
                top: 10,
                child: Align(alignment: Alignment.centerLeft, child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                  decoration: BoxDecoration(color: const Color(0xB3000000), borderRadius: BorderRadius.circular(8)),
                  child: Row(mainAxisSize: MainAxisSize.min, children: [
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                      decoration: BoxDecoration(color: Palette.dangerFill, borderRadius: BorderRadius.circular(4)),
                      child: Text(_w('live'), style: const TextStyle(color: Colors.white, fontSize: 10.5, fontWeight: FontWeight.w800)),
                    ),
                    const SizedBox(width: 6),
                    Flexible(
                      child: EmojiText(Pure.chatLine('their_screen', {'name': name}),
                          store: store,
                          ours: true,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(color: Colors.white, fontSize: 13, fontWeight: FontWeight.w600)),
                    ),
                  ]),
                )),
              ),
            ]),
          ),
        ),
      ),
      const SizedBox(height: 10),
      SizedBox(
        height: _strip.height,
        child: ListView.separated(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.symmetric(horizontal: 12),
          itemCount: layout.tiles.length,
          separatorBuilder: (_, __) => const SizedBox(width: 8),
          itemBuilder: (_, i) => SizedBox(width: _strip.width, child: _tile(layout.tiles[i], big: p, small: true)),
        ),
      ),
    ]);
  }

  /// Ask for the video the screen shows, at the size it shows it.
  void _askVideo(TileLayout layout) {
    final width = MediaQuery.sizeOf(context).width;
    final (columns: cols, :aspect) = callTiles(layout.tiles.length, Size.infinite);
    final w = (width - 2 * callTileEdge - callTileGap * (cols - 1)) / cols;
    final reqs = videoRequests(layout, me: store.me, tile: Size(w, w / aspect), strip: _strip, dpr: MediaQuery.devicePixelRatioOf(context));
    final big = layout.presenter == null ? 0 : (width * MediaQuery.devicePixelRatioOf(context) * 9 / 16).round();
    WidgetsBinding.instance.addPostFrameCallback((_) => calls.wantVideo(reqs, big));
  }

  static Widget _section(String text) => SliverToBoxAdapter(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(20, 14, 20, 8),
          child: Text(text.toUpperCase(),
              style: TextStyle(color: _night.muted, fontWeight: FontWeight.w700, fontSize: 12.5, letterSpacing: 0.4)),
        ),
      );

  Widget _group() {
    final everyone = [
      {'aci': store.me, 'muted': calls.muted, 'deafened': calls.deafened, 'video': calls.sendingVideo, 'presenting': calls.screenOn},
      ...calls.people,
    ];
    // Someone's screen goes big (not on a stage).
    final layout = calls.stage ? TileLayout(tiles: everyone) : tileLayout(everyone, me: store.me);
    _askVideo(layout);
    // The call state's order (stage_order): speakers, then the audience with
    // hands up first, in the order they went up.
    final byAci = {for (final p in everyone) p['aci'] as String: p};
    final speakers = [
      for (final a in calls.stageSpeakers)
        if (byAci[a] != null) byAci[a]!
    ];
    final audience = [
      for (final a in calls.stageAudience)
        if (byAci[a] != null) byAci[a]!
    ];
    // Core's headings and empty stage, the computer's too.
    final stageLines = Pure.stageLines(speakers.length, audience.length,
        hands: audience.where((p) => calls.hands.contains(p['aci'])).length, moderator: calls.moderator);
    return Column(children: [
      const SizedBox(height: 12),
      Row(mainAxisAlignment: MainAxisAlignment.center, children: [
        Icon(
            calls.stage
                ? Icons.podcasts_rounded
                : calls.link != null
                    ? Icons.link_rounded
                    : store.isVoiceGroup(calls.group)
                        ? Icons.volume_up_rounded
                        : Icons.groups_rounded,
            color: _night.muted,
            size: 22),
        const SizedBox(width: 6),
        Flexible(
          child: EmojiText(calls.title ?? Pure.callPlaceLabel(''),
              store: store,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: _night.header)),
        ),
      ]),
      const SizedBox(height: 6),
      Text(_groupStatus(),
          style: TextStyle(
              fontSize: 14.5, color: calls.groupPhase == 'joined' ? const Color(0xFF3BD67F) : _night.text, fontWeight: FontWeight.w600)),
      if (calls.stage && calls.audience)
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
          child: Text(Pure.stageWords['audience_note'] as String, textAlign: TextAlign.center, style: TextStyle(color: _night.muted)),
        ),
      Expanded(
        child: LayoutBuilder(builder: (context, rest) => Column(children: [
          // (Of what's left under the title, for letters twice as large.)
          ConstrainedBox(constraints: BoxConstraints(maxHeight: rest.maxHeight * 0.6), child: JoinRequests(store: store)),
          SizedBox(height: math.min(14, rest.maxHeight * 0.4)),
          Expanded(child: _tiles(layout, everyone, speakers, audience, stageLines)),
        ])),
      ),
      if (calls.people.isEmpty && calls.groupPhase == 'joined' && !picking && !showActivities)
        Padding(
          padding: const EdgeInsets.only(bottom: 8),
          child: Text(_w('alone'), textAlign: TextAlign.center, style: TextStyle(color: _night.muted)),
        ),
    ]);
  }

  Widget _tiles(TileLayout layout, List<Map<String, dynamic>> everyone, List<Map<String, dynamic>> speakers,
          List<Map<String, dynamic>> audience, Map<String, dynamic> stageLines) =>
      layout.presenter != null
          ? _presenting(layout)
          : LayoutBuilder(builder: (context, box) => CustomScrollView(slivers: [
              if (!calls.stage)
                _grid(everyone, room: box.biggest)
              else ...[
                _section(stageLines['speakers'] as String),
                if (speakers.isEmpty)
                  SliverToBoxAdapter(
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 6),
                      child: Text(stageLines['empty'] as String, style: TextStyle(color: _night.muted)),
                    ),
                  ),
                _grid(speakers),
                _section(stageLines['audience'] as String),
                _grid(audience, aspect: 0.85),
              ],
              const SliverToBoxAdapter(child: SizedBox(height: callTileGap)),
            ]));

  Widget _answer() => Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
        _RoundButton(icon: Icons.call_end_rounded, label: _w('decline'), color: Palette.dangerFill, size: 72, onTap: () => calls.hangup()),
        _RoundButton(
          icon: Icons.call_rounded,
          label: _w('accept'),
          color: Palette.green,
          size: 72,
          onTap: () => calls.accept().catchError((Object e) => store.showNotice('$e')),
        ),
      ]);

  /// The call's buttons, each an equal share of the width, which they
  /// shrink to (six of them don't fit a small phone at full size).
  Widget _controls(bool group) => Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        for (final b in _controlButtons(group)) Expanded(child: b),
      ]);

  List<Widget> _controlButtons(bool group) => [
        _RoundButton(
          icon: calls.speaker ? Icons.volume_up_rounded : Icons.phone_in_talk_rounded,
          label: _w('speaker'),
          on: calls.speaker,
          onTap: calls.toggleSpeaker,
        ),
        if (calls.canSendVideo && calls.phase != 'ended')
          _RoundButton(
            icon: calls.cameraOn ? Icons.videocam_rounded : Icons.videocam_off_rounded,
            label: _w('camera'),
            on: calls.cameraOn,
            onTap: () => calls.toggleCamera().catchError((Object e) => store.showNotice('$e')),
          ),
        ...micButtons(
          calls,
          onError: (e) => store.showNotice('$e'),
          hand: group && calls.audience
              ? _RoundButton(
                  icon: Icons.back_hand_rounded,
                  label: (calls.handRaised ? Pure.stageWords['lower_hand'] : Pure.stageWords['raise_hand']) as String,
                  on: calls.handRaised,
                  onTap: calls.toggleHand,
                )
              : null,
        ),
        if (group)
          _RoundButton(
            icon: Icons.add_reaction_outlined,
            label: _w('react'),
            on: picking,
            onTap: () => setState(() {
              picking = !picking;
              showActivities = false;
            }),
          )
        // A 1:1 call's reactions go into our video: none without it.
        else if (calls.canVideoReact)
          _RoundButton(
            icon: Icons.add_reaction_outlined,
            label: _w('react'),
            on: picking && calls.sendingVideo,
            dim: calls.videoReactHint != null,
            onTap: () {
              final hint = calls.videoReactHint;
              if (hint != null) return store.showNotice(hint);
              setState(() {
                picking = !picking;
                showActivities = false;
              });
            },
          ),
        if (calls.phase != 'ended')
          _RoundButton(icon: Icons.rocket_launch_rounded, label: _w('activities'), on: showActivities, onTap: _toggleActivities),
        _RoundButton(
          icon: Icons.call_end_rounded,
          // A stage's is Discord's Leave Quietly (core's), as the computer's.
          label: calls.stage ? Pure.stageWords['leave'] as String : _w(group ? 'leave' : 'hang_up'),
          color: Palette.dangerFill,
          onTap: () {
            // Over already: only its end is still being said.
            calls.active ? calls.hangup() : Navigator.of(context).maybePop();
          },
        ),
      ];

  /// Reactions, and the soundboard under them (a sound plays for everyone).
  /// In a 1:1 call, reactions only: they go into our video.
  Widget _reactionPicker(bool group) {
    final List<Map<String, dynamic>> sounds = group ? calls.sounds?.sounds ?? const [] : const [];
    return Container(
      margin: const EdgeInsets.symmetric(horizontal: 16),
      padding: const EdgeInsets.fromLTRB(8, 6, 8, 8),
      decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(22)),
      constraints: BoxConstraints(maxHeight: trayHeight(context)),
      child: SingleChildScrollView(child: Column(mainAxisSize: MainAxisSize.min, children: [
        Row(children: [
          for (final r in quickReactionsOf(store).call)
            // (Smaller where letters twice as large wouldn't fit.)
            Expanded(child: FittedBox(fit: BoxFit.scaleDown, child: Semantics(button: true, label: Pure.spokenDoes('react_with', r), child: InkResponse(
              radius: 24,
              onTap: () {
                if (group) {
                  calls.react(r);
                } else {
                  calls.videoReact(r).catchError((Object e) => store.showNotice('$e'));
                }
                setState(() => picking = false);
              },
              child: Padding(padding: const EdgeInsets.all(6), child: ExcludeSemantics(child: EmojiText(r, store: store, style: const TextStyle(fontSize: 26)))),
            )))),
        ]),
        if (sounds.isNotEmpty) ...[
          Padding(
            padding: const EdgeInsets.fromLTRB(6, 4, 6, 6),
            child: Row(children: [
              Icon(Icons.graphic_eq_rounded, size: 15, color: Palette.muted),
              const SizedBox(width: 6),
              Text(_w('sounds_heading'), style: TextStyle(color: Palette.muted, fontSize: 11.5, fontWeight: FontWeight.w700, letterSpacing: 0.4)),
            ]),
          ),
          Wrap(spacing: 6, runSpacing: 6, alignment: WrapAlignment.center, children: [
            for (final s in sounds)
              ActionChip(
                backgroundColor: Palette.input,
                side: BorderSide.none,
                visualDensity: VisualDensity.compact,
                avatar: EmojiText(s['emoji'] as String, store: store, style: const TextStyle(fontSize: 16)),
                label: Text(s['name'] as String, style: TextStyle(color: Palette.header, fontSize: 13)),
                onPressed: () {
                  calls.react(s['emoji'] as String);
                  setState(() => picking = false);
                },
              ),
          ]),
        ],
      ])),
    );
  }
}

class _PersonTile extends StatelessWidget {
  const _PersonTile({
    required this.store,
    required this.aci,
    required this.muted,
    this.deafened = false,
    this.speaking = false,
    this.hand = false,
    this.onTap,
    this.feed,
    this.mirror = false,
    this.onFlip,
    this.small = false,
  });
  final GuildStore store;
  final String aci;
  final bool muted;

  /// Ours only: Signal's calls don't say whether others deafened.
  final bool deafened;

  /// Talking now: the green ring (round the tile, when it's video).
  final bool speaking;

  /// Their hand's up (a stage's audience).
  final bool hand;
  final VoidCallback? onTap;

  /// Their video (null: their face); [mirror] it (our front camera).
  final VideoFeed? feed;
  final bool mirror;

  /// Our own tile: the other camera.
  final VoidCallback? onFlip;

  /// In the strip under someone's screen.
  final bool small;

  static const _bg = Color(0xFF232428);

  Widget _badge(IconData icon, Color color, {Color fg = Colors.white}) => Container(
        padding: const EdgeInsets.all(4),
        decoration: BoxDecoration(color: color, shape: BoxShape.circle, border: Border.all(color: _bg, width: 3)),
        child: Icon(icon, size: 14, color: fg),
      );

  @override
  Widget build(BuildContext context) => Said(
        Pure.spokenInCall(aci == store.me ? Pure.notice('you') : store.nameOf(aci),
            talking: speaking, hand: hand, video: feed != null, muted: muted, deafened: deafened),
        button: onTap != null,
        onTap: onTap,
        actions: {if (onFlip != null) _w('flip'): onFlip!},
        child: _tile(context),
      );

  Widget _tile(BuildContext context) {
    final name = store.nameOf(aci);
    final label = aci == store.me ? Pure.notice('you') : name;
    final f = feed;
    if (f != null) {
      return Container(
        foregroundDecoration: BoxDecoration(
          borderRadius: BorderRadius.circular(14),
          border: Border.all(color: speaking ? Palette.green : Colors.transparent, width: 3),
        ),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(14),
          child: Material(
            color: Colors.black,
            // Spoken: the tile, above.
            child: InkWell(
              onTap: onTap,
              child: Stack(fit: StackFit.expand, children: [
                VideoView(feed: f, mirror: mirror),
                const DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                        begin: Alignment.center, end: Alignment.bottomCenter, colors: [Colors.transparent, Color(0xAA000000)]),
                  ),
                ),
                Positioned(
                  left: 10,
                  right: 10,
                  bottom: 8,
                  child: Row(children: [
                    if (muted)
                      const Padding(padding: EdgeInsets.only(right: 4), child: Icon(Icons.mic_off_rounded, size: 16, color: Colors.white)),
                    if (deafened)
                      const Padding(padding: EdgeInsets.only(right: 4), child: Icon(Icons.headset_off_rounded, size: 16, color: Colors.white)),
                    Flexible(
                      child: EmojiText(label,
                          store: store,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(color: Colors.white, fontWeight: FontWeight.w600, fontSize: 14)),
                    ),
                  ]),
                ),
                if (hand)
                  Positioned(left: 6, top: 6, child: _badge(Icons.back_hand_rounded, const Color(0xFFF0B232), fg: const Color(0xFF17181B))),
                if (onFlip != null)
                  Positioned(
                    right: 6,
                    top: 6,
                    child: _FlipButton(onTap: onFlip!),
                  ),
              ]),
            ),
          ),
        ),
      );
    }
    return Material(
      color: _bg,
      borderRadius: BorderRadius.circular(14),
      // Spoken: the tile, above.
      child: InkWell(
        borderRadius: BorderRadius.circular(14),
        onTap: onTap,
        child: Column(mainAxisAlignment: MainAxisAlignment.center, children: [
          // The face gives way where the name wouldn't fit under it: three
          // to a row, or few on a short screen.
          Flexible(
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: Stack(clipBehavior: Clip.none, children: [
                SpeakingRing(
                    speaking: speaking,
                    width: small ? 2 : 3,
                    child: PersonAvatar(store: store, name: name, seed: aci, radius: small ? 26 : 36)),
                if (hand)
                  Positioned(left: -6, top: -6, child: _badge(Icons.back_hand_rounded, const Color(0xFFF0B232), fg: const Color(0xFF17181B))),
                // Deafened is muted too: the headphones say both.
                if (muted || deafened)
                  Positioned(right: -4, bottom: -4, child: _badge(deafened ? Icons.headset_off_rounded : Icons.mic_off_rounded, Palette.dangerFill)),
              ]),
            ),
          ),
          SizedBox(height: small ? 6 : 10),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8),
            child: EmojiText(label,
                store: store,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: _night.header, fontWeight: FontWeight.w600, fontSize: small ? 13 : 15)),
          ),
        ]),
      ),
    );
  }
}

/// The other camera: a small round button over our own picture.
class _FlipButton extends StatelessWidget {
  const _FlipButton({required this.onTap});
  final VoidCallback onTap;
  @override
  Widget build(BuildContext context) => Material(
        color: const Color(0x99000000),
        shape: const CircleBorder(),
        // Spoken: an action of the tile it's on.
        child: InkWell(
          customBorder: const CircleBorder(),
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.all(6),
            child: Icon(Icons.flip_camera_android_rounded, size: 18, color: Colors.white, semanticLabel: _w('flip')),
          ),
        ),
      );
}

/// Mute, and next to it Deafen when the engine can silence the call
/// (Discord's pair), as the call screen's round buttons. [hand]: a stage
/// listener's raise-hand button, in Mute's place.
List<Widget> micButtons(CallController calls, {required void Function(Object) onError, Widget? hand}) => [
      hand ??
          _RoundButton(
            icon: calls.muted ? Icons.mic_off_rounded : Icons.mic_rounded,
            label: _w(calls.muted ? 'unmute' : 'mute'),
            turns: true,
            on: calls.muted,
            onTap: () => calls.toggleMute().catchError(onError),
          ),
      if (calls.service.canDeafen && calls.active)
        _RoundButton(
          icon: calls.deafened ? Icons.headset_off_rounded : Icons.headset_rounded,
          label: _w(calls.deafened ? 'undeafen' : 'deafen'),
          turns: true,
          on: calls.deafened,
          onTap: () => calls.toggleDeafen().catchError(onError),
        ),
    ];

class _RoundButton extends StatelessWidget {
  const _RoundButton(
      {required this.icon, required this.label, required this.onTap, this.color, this.on = false, this.size = 60, this.dim = false, this.turns = false});
  final IconData icon;
  final String label;

  /// Its label turns with it, to what a tap does then.
  final bool turns;
  final VoidCallback onTap;
  final Color? color;
  final bool on;
  final double size;

  /// Shown faded: it can't do anything now (a tap says why).
  final bool dim;
  @override
  Widget build(BuildContext context) {
    final bg = color ?? (on ? _night.header : const Color(0xFF34363C));
    final fg = color != null ? Colors.white : (on ? const Color(0xFF17181B) : _night.header);
    final button = Semantics(
      button: true,
      label: label,
      // Mute and Deafen say what a tap does ("Unmute"): "on" beside that
      // would say the opposite.
      toggled: color == null && !turns ? on : null,
      enabled: true,
      onTap: onTap,
      excludeSemantics: true,
      child: LayoutBuilder(builder: (context, box) {
        final circle = math.min(size, box.maxWidth - 4);
        return Column(mainAxisSize: MainAxisSize.min, children: [
          Material(
            color: bg,
            shape: const CircleBorder(),
            child: InkWell(
              customBorder: const CircleBorder(),
              onTap: onTap,
              child: SizedBox(width: circle, height: circle, child: Icon(icon, color: fg, size: circle * 0.45)),
            ),
          ),
          const SizedBox(height: 6),
          // (As far from the next one's as the circles are.)
          _under(context, math.min(box.maxWidth - 4, size + 60)),
        ]);
      }),
    );
    return dim ? Opacity(opacity: 0.45, child: button) : button;
  }

  /// The label in [room]: on two lines where one won't do, and smaller
  /// where its longest word won't, so the circles stay alike.
  Widget _under(BuildContext context, double room) {
    final usual = DefaultTextStyle.of(context).style;
    final it = TextPainter(textDirection: Directionality.of(context), textScaler: MediaQuery.textScalerOf(context));
    // (Measured again at each size: the space between letters is the
    // theme's, and large letters are scaled less than small ones.)
    var size = 12.5;
    TextStyle style() => TextStyle(color: _night.text, fontSize: size, letterSpacing: (usual.letterSpacing ?? 0) * size / 12.5);
    for (var i = 0; i < 4; i++) {
      it
        ..text = TextSpan(text: label, style: usual.merge(style()))
        ..layout();
      // (Half a point over: a width just enough isn't always.)
      final over = it.minIntrinsicWidth / math.max(room - 0.5, 1);
      if (over <= 1) break;
      size /= over;
    }
    it.dispose();
    return ConstrainedBox(
      constraints: BoxConstraints(maxWidth: room),
      child: Text(label, textAlign: TextAlign.center, maxLines: 2, overflow: TextOverflow.ellipsis, style: style()),
    );
  }
}

/// Rings around the avatar while a call rings.
class _Pulse extends StatefulWidget {
  const _Pulse({required this.on, required this.child});
  final bool on;
  final Widget child;
  @override
  State<_Pulse> createState() => _PulseState();
}

class _PulseState extends State<_Pulse> with SingleTickerProviderStateMixin {
  late final c = AnimationController(vsync: this, duration: const Duration(milliseconds: 1600));

  @override
  void initState() {
    super.initState();
    if (widget.on) c.repeat();
  }

  @override
  void didUpdateWidget(_Pulse old) {
    super.didUpdateWidget(old);
    if (widget.on && !c.isAnimating) c.repeat();
    if (!widget.on && c.isAnimating) c.stop();
  }

  @override
  void dispose() {
    c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
        animation: c,
        builder: (_, child) => CustomPaint(painter: widget.on ? _Rings(c.value) : null, child: child),
        child: Padding(padding: const EdgeInsets.all(18), child: widget.child),
      );
}

class _Rings extends CustomPainter {
  _Rings(this.t);
  final double t;
  @override
  void paint(Canvas canvas, Size size) {
    final center = size.center(Offset.zero);
    final base = size.shortestSide / 2 - 18;
    for (final k in [0.0, 0.5]) {
      final v = (t + k) % 1.0;
      canvas.drawCircle(
          center,
          base + 18 * v,
          Paint()
            ..style = PaintingStyle.stroke
            ..strokeWidth = 2
            ..color = Palette.blurple.withValues(alpha: 0.55 * (1 - v)));
    }
  }

  @override
  bool shouldRepaint(_Rings old) => old.t != t;
}

/// Reactions in the group call, floating up and away.
class ReactionLayer extends StatefulWidget {
  const ReactionLayer({super.key, required this.store});
  final GuildStore store;
  @override
  State<ReactionLayer> createState() => _ReactionLayerState();
}

class _Floating {
  _Floating(this.value, this.name, this.x, this.c);
  final String value;
  final String name;
  final double x;
  final AnimationController c;
}

class _ReactionLayerState extends State<ReactionLayer> with TickerProviderStateMixin {
  late final StreamSubscription<Map<String, dynamic>> _sub;
  final _live = <_Floating>[];
  final _rnd = math.Random();

  @override
  void initState() {
    super.initState();
    _sub = widget.store.calls.reactions.listen((r) {
      if (!mounted) return;
      final c = AnimationController(vsync: this, duration: const Duration(milliseconds: 3200));
      final f = _Floating(r['value'] as String? ?? '', widget.store.nameOf(r['aci'] as String? ?? ''), 0.15 + _rnd.nextDouble() * 0.7, c);
      c.forward().whenComplete(() {
        if (!mounted) return;
        setState(() => _live.remove(f));
        c.dispose();
      });
      setState(() => _live.add(f));
    });
  }

  @override
  void dispose() {
    _sub.cancel();
    for (final f in _live) {
      f.c.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
        builder: (context, box) => Stack(children: [
          for (final f in _live)
            AnimatedBuilder(
              animation: f.c,
              builder: (_, __) {
                final v = Curves.easeOut.transform(f.c.value);
                return Positioned(
                  left: f.x * box.maxWidth - 40,
                  top: box.maxHeight * (0.78 - 0.55 * v),
                  width: 80,
                  child: Opacity(
                    opacity: f.c.value < 0.75 ? 1 : (1 - f.c.value) * 4,
                    child: Column(mainAxisSize: MainAxisSize.min, children: [
                      EmojiText(f.value, store: widget.store, style: const TextStyle(fontSize: 40)),
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                        decoration: BoxDecoration(color: Colors.black54, borderRadius: BorderRadius.circular(8)),
                        child: EmojiText(f.name,
                            store: widget.store,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(color: Colors.white, fontSize: 11)),
                      ),
                    ]),
                  ),
                );
              },
            ),
        ]),
      );
}

/// While in a call: a bar back to it (tap), with mute and hang up.
class InCallBar extends StatefulWidget {
  const InCallBar({super.key, required this.store});
  final GuildStore store;
  @override
  State<InCallBar> createState() => _InCallBarState();
}

class _InCallBarState extends State<InCallBar> with _Ticking {
  GuildStore get store => widget.store;

  @override
  void initState() {
    super.initState();
    store.calls.addListener(_changed);
  }

  @override
  void dispose() {
    store.calls.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  /// "Lounge · 3 in call · 0:42": where there's no room, the name is cut,
  /// not the time; and where the rest would leave it less than a third
  /// (large letters), it's above the rest.
  Widget _line(String what, String when) {
    const style = TextStyle(color: Colors.white, fontWeight: FontWeight.w700, fontSize: 14);
    Widget text(String t, [int lines = 1]) =>
        EmojiText(t, store: store, ours: true, maxLines: lines, overflow: TextOverflow.ellipsis, style: style);
    final all = Pure.facts([what, when]);
    // A language that puts them another way: in one.
    if (!all.startsWith(what)) return text(all, 2);
    final rest = all.substring(what.length);
    return LayoutBuilder(builder: (context, box) {
      final it = TextPainter(
        text: TextSpan(text: rest, style: DefaultTextStyle.of(context).style.merge(style)),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
      )..layout();
      final beside = it.width <= box.maxWidth * 2 / 3;
      it.dispose();
      return beside
          ? Row(children: [Flexible(child: text(what)), text(rest)])
          : Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [text(what), text(when, 2)]);
    });
  }

  @override
  Widget build(BuildContext context) {
    final c = store.calls;
    final show = c.active && !c.ringingUs;
    ticking(show);
    if (!show) return const SizedBox.shrink();
    final String what;
    final String when;
    if (c.inGroup) {
      what = c.title ?? Pure.callPlaceLabel('');
      when = askingLine(store) ??
          (c.groupPhase == 'joined'
          ? Pure.facts([
              Pure.chatLine('in_call', {'n': c.people.length + 1}),
              Pure.clock(DateTime.now().difference(c.joinedAt ?? DateTime.now()).inMilliseconds),
            ])
          : c.groupStatus);
    } else {
      what = store.nameOf(c.peer ?? '');
      when = c.directStatus;
    }
    return Semantics(
      button: true,
      label: Pure.chatLine('back_to_call', {'call': what, 'status': when}),
      child: Material(
        color: Palette.green,
        child: InkWell(
          onTap: () => showCallScreen(context, store),
          child: Padding(
            padding: const EdgeInsets.fromLTRB(14, 4, 4, 4),
            child: Row(children: [
              Icon(
                  c.stage
                      ? Icons.podcasts_rounded
                      : c.inGroup && store.isVoiceGroup(c.group)
                          ? Icons.volume_up_rounded
                          : Icons.call_rounded,
                  color: Colors.white,
                  size: 18),
              const SizedBox(width: 8),
              Expanded(
                child: ExcludeSemantics(child: _line(what, when)),
              ),
              IconButton(
                tooltip: _w(c.muted ? 'unmute' : 'mute'),
                visualDensity: VisualDensity.compact,
                icon: Icon(c.muted ? Icons.mic_off_rounded : Icons.mic_rounded, color: Colors.white, size: 20),
                onPressed: c.toggleMute,
              ),
              if (c.service.canDeafen)
                IconButton(
                  tooltip: _w(c.deafened ? 'undeafen' : 'deafen'),
                  visualDensity: VisualDensity.compact,
                  icon: Icon(c.deafened ? Icons.headset_off_rounded : Icons.headset_rounded, color: Colors.white, size: 20),
                  onPressed: () => c.toggleDeafen().catchError((Object e) => store.showNotice('$e')),
                ),
              IconButton(
                tooltip: _w(c.inGroup ? 'leave' : 'hang_up'),
                visualDensity: VisualDensity.compact,
                icon: const Icon(Icons.call_end_rounded, color: Colors.white, size: 20),
                onPressed: c.hangup,
              ),
            ]),
          ),
        ),
      ),
    );
  }
}

/// Who's in a voice channel, under it in the channel list.
class VoicePeople extends StatelessWidget {
  const VoicePeople({super.key, required this.store, required this.group});
  final GuildStore store;
  final String group;
  @override
  Widget build(BuildContext context) {
    final people = store.inVoice(group);
    if (people.isEmpty) return const SizedBox.shrink();
    final calls = store.calls;
    final ours = calls.inGroup && calls.group == group;
    return Padding(
      padding: const EdgeInsets.fromLTRB(42, 0, 12, 4),
      child: Column(children: [
        for (final p in people)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 2),
            child: Builder(builder: (_) {
              final talking = ours && calls.talking(p['aci'] as String, muted: p['muted'] == true);
              final you = p['aci'] == store.me;
              return Said(Pure.spokenInCall(you ? Pure.notice('you') : store.nameOf(p['aci'] as String),
                  talking: talking,
                  presenting: p['presenting'] == true,
                  video: p['video'] == true,
                  muted: p['muted'] == true,
                  deafened: ours && you && calls.deafened), button: false, child: Row(children: [
                SpeakingRing(
                  speaking: talking,
                  width: 2,
                  child: PersonAvatar(store: store, name: store.nameOf(p['aci'] as String), seed: p['aci'] as String, radius: 10),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: EmojiText(p['aci'] == store.me ? Pure.notice('you') : store.nameOf(p['aci'] as String),
                      store: store,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(color: talking ? Palette.header : Palette.muted, fontSize: 14)),
                ),
                if (p['presenting'] == true)
                  Container(
                    margin: const EdgeInsets.only(left: 4),
                    padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                    decoration: BoxDecoration(color: Palette.dangerFill, borderRadius: BorderRadius.circular(4)),
                    child: Text(_w('live'), style: const TextStyle(color: Colors.white, fontSize: 10, fontWeight: FontWeight.w800)),
                  )
                else if (p['video'] == true)
                  Padding(padding: const EdgeInsets.only(left: 4), child: Icon(Icons.videocam_rounded, size: 15, color: Palette.muted)),
                if (p['muted'] == true)
                  Padding(padding: const EdgeInsets.only(left: 4), child: Icon(Icons.mic_off_rounded, size: 15, color: Palette.muted)),
                // Only ours: Signal's calls don't say whether others deafened.
                if (ours && p['aci'] == store.me && calls.deafened)
                  Padding(padding: const EdgeInsets.only(left: 4), child: Icon(Icons.headset_off_rounded, size: 15, color: Palette.muted)),
              ]));
            }),
          ),
      ]),
    );
  }
}

/// Discord's green ring around whoever's talking ([speaking]); room for it
/// either way, so nothing moves.
class SpeakingRing extends StatelessWidget {
  const SpeakingRing({super.key, required this.speaking, required this.child, this.width = 3});
  final bool speaking;
  final double width;
  final Widget child;
  @override
  Widget build(BuildContext context) => AnimatedContainer(
        duration: const Duration(milliseconds: 120),
        padding: EdgeInsets.all(width),
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          border: Border.all(color: speaking ? Palette.green : Colors.transparent, width: width),
        ),
        child: child,
      );
}

CallRoute? _ringRoute;

/// A Signal group's call ringing us, over everything (once), until it's
/// answered, turned down or over (here or on another device, cancelled, a
/// minute gone).
void showGroupRing(BuildContext context, GuildStore store) {
  final calls = store.calls;
  final ring = calls.groupRing;
  if (ring == null || (_ringRoute?.isActive ?? false)) return;
  final route = _ringRoute = CallRoute(
    calls: calls,
    wanted: () => calls.groupRing?.ring == ring.ring,
    screen: GroupRingScreen(store: store, ring: ring),
    transitionsBuilder: (_, anim, __, child) => FadeTransition(opacity: anim, child: child),
  );
  Navigator.of(context, rootNavigator: true).push(route);
}

/// "{from} is calling {group}": Join or Decline.
class GroupRingScreen extends StatefulWidget {
  const GroupRingScreen({super.key, required this.store, required this.ring});
  final GuildStore store;
  final GroupRing ring;
  @override
  State<GroupRingScreen> createState() => _GroupRingScreenState();
}

class _GroupRingScreenState extends State<GroupRingScreen> {
  GuildStore get store => widget.store;
  CallController get calls => store.calls;
  GroupRing get ring => widget.ring;
  Map<String, dynamic>? chat;

  @override
  void initState() {
    super.initState();
    calls.addListener(_changed);
    store.addListener(_answered);
    store.channelOfGroup(ring.group).then((c) {
      if (mounted) setState(() => chat = c);
      _answered();
    });
  }

  /// Answer on the ring's notification (once we know the chat's name).
  void _answered() {
    if (store.answerRing != ring.ring || chat == null || !mounted) return;
    store.answerRing = null;
    _join();
  }

  @override
  void dispose() {
    calls.removeListener(_changed);
    store.removeListener(_answered);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  Future<void> _join() async {
    final title = Pure.callPlaceLabel(chat?['name'] as String? ?? '');
    final server = chat?['server'] as String?;
    // Joining answers the ring (this screen goes, under the call's).
    await joinGroupCall(context, store, ring.group, title);
    // The chat too, for when the call's done.
    store.openGroup(ring.group, server: server);
  }

  @override
  Widget build(BuildContext context) {
    final from = store.nameOf(ring.from);
    // Where and who, as the desktop's card and both notifications say it.
    final sid = chat?['server'] as String?;
    final words = Pure.ringWords(
        from: from, place: chat?['name'] as String? ?? '', server: store.servers.where((s) => s['id'] == sid).firstOrNull?['name'] as String?);
    return BehindBars(color: const Color(0xFF17181B), child: Scaffold(
      backgroundColor: const Color(0xFF17181B),
      body: Container(
        decoration: const BoxDecoration(
          gradient: LinearGradient(begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [Color(0xFF26283A), Color(0xFF17181B)]),
        ),
        child: SafeArea(
          child: Column(children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
              child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                Icon(Icons.lock_rounded, size: 13, color: _night.muted),
                const SizedBox(width: 4),
                Text(_w('encrypted'), style: TextStyle(color: _night.muted, fontSize: 12.5)),
              ]),
            ),
            Expanded(
              child: Center(
                child: Column(mainAxisSize: MainAxisSize.min, children: [
                  _Pulse(
                    on: true,
                    child: Stack(clipBehavior: Clip.none, children: [
                      CircleAvatar(
                          radius: 64, backgroundColor: Palette.input, child: const Icon(Icons.group_rounded, size: 64, color: Colors.white)),
                      Positioned(
                        right: -4,
                        bottom: -4,
                        child: Container(
                          decoration: BoxDecoration(shape: BoxShape.circle, border: Border.all(color: const Color(0xFF1E1F25), width: 4)),
                          child: PersonAvatar(store: store, name: from, seed: ring.from, radius: 24),
                        ),
                      ),
                    ]),
                  ),
                  const SizedBox(height: 22),
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 28),
                    child: EmojiText(words['title'] as String,
                        store: store,
                        textAlign: TextAlign.center,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 26, fontWeight: FontWeight.w800, color: _night.header)),
                  ),
                  const SizedBox(height: 8),
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 28),
                    child: EmojiText(words['body'] as String,
                        store: store, ours: true,
                        textAlign: TextAlign.center,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 16, color: _night.text)),
                  ),
                  const SizedBox(height: 4),
                  Text(_w('group_ring'), style: TextStyle(fontSize: 13.5, color: _night.muted)),
                ]),
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 28),
              child: Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
                _RoundButton(
                    icon: Icons.call_end_rounded, label: _w('decline'), color: Palette.dangerFill, size: 72, onTap: () => calls.declineRing()),
                _RoundButton(icon: Icons.call_rounded, label: _w('join'), color: Palette.green, size: 72, onTap: _join),
              ]),
            ),
          ]),
        ),
      ),
    ));
  }
}

/// A voice channel, as Discord's phone app opens one: who's in, Join Voice,
/// and its text chat a tap away.
Future<void> showVoiceChannel(BuildContext context, GuildStore store, Map<String, dynamic> ch, {VoidCallback? onChat}) async {
  final group = ch['group'] as String;
  store.peekVoice(force: true);
  await showModalBottomSheet<void>(
    context: context,
    useSafeArea: true,
    backgroundColor: Palette.sidebar,
    builder: (ctx) => AnimatedBuilder(
      animation: Listenable.merge([store, store.calls]),
      builder: (ctx, _) {
        final here = store.calls.inGroup && store.calls.group == group;
        // A stage: its speakers first.
        final live = store.allChannels.where((c) => c['group'] == group).firstOrNull ?? ch;
        final stage = live['kind'] == 'stage';
        final words = Pure.callButton(stage ? 'stage' : 'voice', '', here: here);
        final speakers = ((live['speakers'] as List?) ?? const []).cast<String>();
        final people = [...store.inVoice(group)]
          ..sort((a, b) => (speakers.contains(a['aci']) ? 0 : 1).compareTo(speakers.contains(b['aci']) ? 0 : 1));
        return Padding(
          padding: const EdgeInsets.fromLTRB(16, 14, 16, 18),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Row(children: [
              Icon(stage ? Icons.podcasts_rounded : Icons.volume_up_rounded, color: Palette.muted),
              const SizedBox(width: 8),
              Expanded(
                child: EmojiText(ch['name'] as String? ?? '',
                    store: store,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 19, fontWeight: FontWeight.w800, color: Palette.header)),
              ),
              IconButton.filledTonal(
                tooltip: _w('open_chat'),
                icon: const Icon(Icons.chat_bubble_rounded, size: 20),
                onPressed: () {
                  Navigator.pop(ctx);
                  onChat?.call();
                },
              ),
            ]),
            const SizedBox(height: 4),
            Text(
              here
                  ? (stage ? _w('on_stage') : store.calls.groupStatus)
                  : people.isEmpty
                      ? _w('none_here')
                      : stage
                          ? Pure.chatLine('on_stage', {
                              'speaking': speakers.length,
                              'listening': people.length - people.where((p) => speakers.contains(p['aci'])).length,
                            })
                          : Pure.chatLine('in_voice', {'n': people.length, 'short': false}),
              style: TextStyle(color: here ? const Color(0xFF3BD67F) : Palette.muted, fontWeight: FontWeight.w600),
            ),
            if (people.isNotEmpty) ...[
              const SizedBox(height: 12),
              ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 240),
                child: ListView(shrinkWrap: true, children: [
                  for (final p in people)
                    ListTile(
                      dense: true,
                      contentPadding: EdgeInsets.zero,
                      leading: SpeakingRing(
                        speaking: here && store.calls.talking(p['aci'] as String, muted: p['muted'] == true),
                        width: 2,
                        child: PersonAvatar(store: store, name: store.nameOf(p['aci'] as String), seed: p['aci'] as String, radius: 15),
                      ),
                      title: EmojiText(p['aci'] == store.me ? Pure.notice('you') : store.nameOf(p['aci'] as String),
                          store: store, style: TextStyle(fontSize: 15.5, color: Palette.header, fontWeight: FontWeight.w600)),
                      subtitle: stage && speakers.contains(p['aci'])
                          ? Text(Pure.stagePerson(speaking: true, hand: false, me: false)['line'] as String, style: TextStyle(color: Palette.muted, fontSize: 12))
                          : null,
                      trailing: here && p['aci'] == store.me && store.calls.deafened
                          ? Icon(Icons.headset_off_rounded, size: 18, color: Palette.muted)
                          : p['muted'] == true
                              ? Icon(Icons.mic_off_rounded, size: 18, color: Palette.muted)
                              : null,
                    ),
                ]),
              ),
            ],
            const SizedBox(height: 16),
            if (here)
              Row(children: [
                Expanded(
                  child: FilledButton.icon(
                    style: FilledButton.styleFrom(backgroundColor: Palette.selected, minimumSize: const Size(0, 48)),
                    onPressed: () {
                      Navigator.pop(ctx);
                      showCallScreen(context, store);
                    },
                    icon: const Icon(Icons.open_in_full_rounded),
                    label: Text(words['label'] as String),
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: FilledButton.icon(
                    style: FilledButton.styleFrom(backgroundColor: Palette.dangerFill, minimumSize: const Size(0, 48)),
                    onPressed: () => store.calls.hangup(),
                    icon: const Icon(Icons.call_end_rounded),
                    label: Text(_w('leave')),
                  ),
                ),
              ])
            else
              FilledButton.icon(
                style: FilledButton.styleFrom(backgroundColor: Palette.green, minimumSize: const Size(0, 50)),
                onPressed: () {
                  Navigator.pop(ctx);
                  joinGroupCall(context, store, group, Pure.callPlaceLabel(ch['name'] as String? ?? ''));
                },
                icon: Icon(stage ? Icons.podcasts_rounded : Icons.volume_up_rounded),
                label: Text(words['label'] as String, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.w700)),
              ),
          ]),
        );
      },
    ),
  );
}

/// Above a voice channel's chat: who's in voice, and Join Voice.
class VoiceJoinBar extends StatelessWidget {
  const VoiceJoinBar({super.key, required this.store, required this.ch});
  final GuildStore store;
  final Map<String, dynamic> ch;
  @override
  Widget build(BuildContext context) => AnimatedBuilder(
        animation: store.calls,
        builder: (context, _) {
          final group = ch['group'] as String;
          final here = store.calls.inGroup && store.calls.group == group;
          final people = store.inVoice(group);
          final stage = ch['kind'] == 'stage';
          final words = here
              ? _w('in_voice')
              : people.isEmpty
                  ? Pure.chatLine('no_one_there', {'stage': stage})
                  : Pure.chatLine('in_voice', {'n': people.length, 'short': true});
          return Container(
            width: double.infinity,
            color: Palette.blurple.withValues(alpha: 0.16),
            padding: const EdgeInsets.fromLTRB(14, 6, 8, 6),
            child: Row(children: [
              Icon(stage ? Icons.podcasts_rounded : Icons.volume_up_rounded, color: Palette.blurple, size: 20),
              const SizedBox(width: 10),
              if (people.isNotEmpty && !here) ...[
                for (final p in people.take(3))
                  Padding(
                    padding: const EdgeInsets.only(right: 4),
                    child: PersonAvatar(store: store, name: store.nameOf(p['aci'] as String), seed: p['aci'] as String, radius: 11),
                  ),
                const SizedBox(width: 4),
              ],
              Expanded(child: Text(words, style: TextStyle(fontSize: 13.5, color: Palette.header))),
              FilledButton(
                style: FilledButton.styleFrom(
                  backgroundColor: here ? Palette.selected : Palette.green,
                  visualDensity: VisualDensity.compact,
                  padding: const EdgeInsets.symmetric(horizontal: 14),
                ),
                onPressed: () =>
                    here ? showCallScreen(context, store) : joinGroupCall(context, store, group, Pure.callPlaceLabel(ch['name'] as String? ?? '')),
                child: Text(Pure.callButton(stage ? 'stage' : 'voice', '', here: here)['label'] as String),
              ),
            ]),
          );
        },
      );
}

/// In a group chat's header: Join call (someone's in it) or Start call.
class GroupCallButton extends StatefulWidget {
  const GroupCallButton({super.key, required this.store, required this.ch});
  final GuildStore store;
  final Map<String, dynamic> ch;
  @override
  State<GroupCallButton> createState() => _GroupCallButtonState();
}

class _GroupCallButtonState extends State<GroupCallButton> {
  @override
  void initState() {
    super.initState();
    widget.store.peekGroupChat(widget.ch['group'] as String);
  }

  @override
  void didUpdateWidget(GroupCallButton old) {
    super.didUpdateWidget(old);
    if (old.ch['group'] != widget.ch['group']) widget.store.peekGroupChat(widget.ch['group'] as String);
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final group = widget.ch['group'] as String;
    final title = Pure.callPlaceLabel(widget.ch['name'] as String? ?? '');
    final people = store.inVoice(group);
    final here = store.calls.inGroup && store.calls.group == group;
    // Core's words, tip and what it does, the computer's too.
    final b = Pure.callButton(widget.ch['kind'] as String? ?? 'group', title,
        here: here, people: people.length, busy: !here && store.calls.active);
    final action = b['action'] as String;
    if (action == 'start') {
      return IconButton(
        tooltip: b['tip'] as String,
        visualDensity: VisualDensity.compact,
        icon: const Icon(Icons.call_outlined),
        onPressed: () => startGroupCall(context, store, group, title),
      );
    }
    return Padding(
      padding: const EdgeInsets.only(left: 4),
      child: Tooltip(
        message: b['tip'] as String,
        child: FilledButton.icon(
          style: FilledButton.styleFrom(
            backgroundColor: b['green'] == true ? Palette.green : null,
            visualDensity: VisualDensity.compact,
            padding: const EdgeInsets.symmetric(horizontal: 12),
          ),
          onPressed: action == 'none' ? null : () => joinGroupCall(context, store, group, title),
          icon: const Icon(Icons.call_rounded, size: 18),
          label: Text(b['label'] as String),
        ),
      ),
    );
  }
}
