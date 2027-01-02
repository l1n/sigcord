// Calls: 1:1 calls in DMs, group calls in Signal groups, and voice channels
// (a channel whose Signal group has a call you join, as on Discord).
//
// Under real Signal the phone's own RingRTC runs the call: Signal's
// ringrtc-android or SignalRingRTC, through the "signal_guilds/calls" plugin
// (Calls.kt on Android, Calls.swift on iOS, one channel API). The bridge
// carries the signaling: its `call_signal` events go into the plugin, and
// what the plugin wants sent goes out through `call_signal_send`. In the
// demo the bridge acts calls out instead (`call_place`, …). Both send `call`
// events in one shape (mobile/rust/guild-ffi/src/calls.rs), so one UI
// (call_ui.dart) serves both.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'attachments.dart' show NativeFiles;
import 'call_link_keys.dart';
import 'mute_state.dart';
import 'native.dart';
import 'pure.dart';
import 'video_reactions.dart';

export 'mute_state.dart';

/// Channels with a call: voice channels and stages.
bool isCallChannel(String? kind) => kind == 'voice' || kind == 'stage';

/// Why a call couldn't start, in words for the user.
class CallError implements Exception {
  const CallError(this.message);
  final String message;
  @override
  String toString() => message;
}

/// The calls plugin's channels. Platform-neutral: JSON travels as strings.
///
/// Methods: available, init {self}, place {peer, device, relays, title},
/// accept {call, title}, hangup, mute {muted}, canDeafen → bool (whether
/// deafen can silence the call here), deafen {on}, speaker {on} → bool,
/// received {json}, sent {call, ok}, joinGroup {group, sfu, auth, title},
/// groupAuth {group, auth}, react {value}, peekGroup {sfu, auth} → [aci],
/// ring_group, decline_ring {group, ring}, alert {on}, quiet {on} (Do Not
/// Disturb: nothing rings), micPermission → bool,
/// loopback → json.
/// Video: videoTexture {source, pattern?} → a Flutter texture id, where
/// source is "local" (our camera or screen), "peer" (the 1:1 call's other
/// side), `"demux:<n>"` (a device in the group call) or `"pattern:<name>"` (a
/// test pattern drawn natively: pattern is JSON {label, style: "camera" |
/// "screen", seed}); releaseTexture {id}; video {on, screen, fake} → bool
/// (our camera, or a screen share; fake: a test pattern instead, as the demo
/// sends; false: the screen share was refused, or on iPhone not started
/// yet); flipCamera → front?; cameraPermission → bool; requestVideo
/// {requests: JSON [{demux, width, height}], active_speaker_height};
/// videoReaction {png} → bool (an emoji floats up in the video we send;
/// false: we send none).
/// Events: the bridge's `call` events; `send`, `send_group`, `need_auth`
/// (what RingRTC wants done); `call_ui` {action} (Android's notification's
/// "hangup"; "video_stopped" when the system ends our screen share;
/// "screen_started" when iPhone's broadcast starts it); `video_size`
/// {texture, width, height} (a texture's picture, upright).
class NativeCalls {
  static const _m = MethodChannel('signal_guilds/calls');
  static const _e = EventChannel('signal_guilds/calls/events');
  static Stream<Map<String, dynamic>>? _events;

  static Stream<Map<String, dynamic>> get events =>
      _events ??= _e.receiveBroadcastStream().map((s) => jsonDecode(s as String) as Map<String, dynamic>);

  static Future<T?> invoke<T>(String method, [Map<String, Object?>? args]) => _m.invokeMethod<T>(method, args);

  /// Whether this platform has the plugin.
  static Future<bool> available() async {
    try {
      return await _m.invokeMethod<bool>('available') == true;
    } on MissingPluginException {
      return false;
    }
  }

  /// No ringing (screenshot runs).
  static bool quiet = false;

  /// Do Not Disturb (MyPresence::do_not_disturb in guild-core): nothing rings,
  /// though the call screen and a group's ring still show. The native side
  /// rings 1:1 calls itself, so it's told too.
  static bool dnd = false;
  static Future<void> setDnd(bool on) async {
    dnd = on;
    try {
      await _m.invokeMethod('quiet', {'on': on});
    } catch (_) {}
  }

  /// Ring and vibrate for an incoming call (the demo's; RingRTC's ring by
  /// themselves). Quietly nothing without the plugin.
  static Future<void> alert(bool on) async {
    if ((quiet || dnd) && on) return;
    try {
      await _m.invokeMethod('alert', {'on': on});
    } catch (_) {}
  }

  static Future<bool> micPermission() async => await _m.invokeMethod<bool>('micPermission') == true;

  /// Float [emoji] up the video we send (see video_reactions.dart); false
  /// if it couldn't be (no picture for it, our video's off, no plugin).
  static Future<bool> videoReact(String emoji) async {
    final png = await twemojiPng(emoji);
    if (png == null) return false;
    try {
      return await _m.invokeMethod<bool>('videoReaction', {'png': png}) == true;
    } on MissingPluginException {
      return false;
    }
  }

  /// The glue's self-test (Loopback.kt, Loopback.swift): two RingRTC CallManagers in this
  /// process call each other, with no network. {ok, steps, …}.
  /// [group]: a group call, as far as it goes without Signal's call server.
  static Future<Map<String, dynamic>> loopback({bool group = false}) async =>
      jsonDecode(await _m.invokeMethod<String>('loopback', {'group': group}) ?? '{}') as Map<String, dynamic>;
}

/// Where a video tile's picture comes from (see [NativeCalls]): a source,
/// and for a test pattern how it looks.
class VideoFeed {
  const VideoFeed(this.source, {this.pattern});
  final String source;

  /// {label, style: "camera" | "screen", seed}: a test pattern (the demo).
  final Map<String, Object?>? pattern;

  static const local = VideoFeed('local');

  @override
  bool operator ==(Object other) => other is VideoFeed && other.source == source;
  @override
  int get hashCode => source.hashCode;
}

/// What every call engine does: the demo's (the bridge acts calls out) and
/// RingRTC's (the phone's own).
abstract class CallService {
  const CallService();

  /// The bridge's `call` events (calls.rs), whatever runs the call.
  Stream<Map<String, dynamic>> get events;

  /// False: calls can't be made here ([unavailable] says why).
  bool get available => true;
  String get unavailable => '';

  /// Once we know who we are.
  Future<void> start(String me) async {}

  /// Call [peer] (voice); [title] names them for the call's notification.
  Future<void> place(String peer, {String? title});
  Future<void> accept(String call, {String? title});

  /// Hang up, or decline a call that's ringing.
  Future<void> hangup();

  /// Turn a 1:1 call away as busy (the call state says so while another
  /// call has us). The phones' engines already do for a call coming in
  /// during one of theirs; this is for the rest. Never by hanging up:
  /// [hangup] ends the call we're in (Calls.kt's and Calls.swift's leave a
  /// group call). An engine with no way to say busy says so in the log,
  /// and the call rings out at the caller's end.
  Future<void> busy(String peer, String call) async => debugPrint('call $call: no way to turn it away busy here');
  Future<void> setMuted(bool muted);

  /// Whether [setDeafened] can silence the call here (Deafen shows then).
  bool get canDeafen => false;

  /// Hear nothing of the call, or hear it again. Only what we hear: the
  /// microphone goes off with [setMuted], as the controller's [MuteState]
  /// says. Each call starts heard.
  Future<void> setDeafened(bool deafened) async {}

  /// The loudspeaker on or off; whether it's on.
  Future<bool> setSpeaker(bool on);

  /// Join [group]'s call (a voice channel's, a group chat's), starting one
  /// if nobody's in it; [muted]: with our microphone off (a stage's
  /// audience).
  Future<void> joinGroup(String group, {String? title, bool muted = false});
  Future<void> leaveGroup();

  /// Who's in [group]'s call now, without joining; throws if the look
  /// failed.
  Future<List<String>> peekGroup(String group);

  /// An emoji reaction in the group call we're in (a soundboard sound is
  /// one too: its emoji).
  Future<void> react(String value);

  /// Raise or lower our hand in the group call (a stage's audience).
  Future<void> raiseHand(bool raise);

  /// Ask [aci] to mute (a stage's moderators, for unmuted listeners).
  Future<void> remoteMute(String aci);

  /// Ring the members of the group whose call we're in (a Signal group's).
  Future<void> ringGroup();

  /// Turn down [group]'s ring [ring] (a `group_ring` "requested").
  Future<void> declineRing(String group, String ring);

  /// A Signal group's members (ACIs, us too), as its calls know them:
  /// whether "Ring members" makes sense (Signal rings groups of up to 16).
  Future<List<String>> groupMembers(String group) async => const [];

  /// Ring and vibrate (a group call ringing us), or stop.
  Future<void> alert(bool on) => NativeCalls.alert(on);

  /// Our camera (front at first), or with [screen] a screen share, on or
  /// off. False: the screen share was turned down (or, when
  /// [screenStartsLater], hasn't started yet).
  Future<bool> setVideo(bool on, {bool screen = false}) async => throw CallError(unavailable);

  /// The other camera; whether it's the front one now.
  Future<bool> flipCamera() async => true;

  /// Screen sharing: Android (MediaProjection) and iPhone (the ScreenShare
  /// broadcast extension).
  bool get canShareScreen => Platform.isAndroid || Platform.isIOS;

  /// The screen share starts outside the app (iPhone: iOS's broadcast
  /// sheet, then Start Broadcast), so `setVideo(true, screen: true)` only
  /// asks; a `call_ui` "screen_started" event says it began.
  bool get screenStartsLater => false;

  /// Our "camera" is a test pattern (the demo): not mirrored.
  bool get fakeVideo => false;

  /// Reactions drawn into the video we send (a 1:1 call's; see
  /// video_reactions.dart): Android and iPhone.
  bool get videoReactions => false;

  /// Float [emoji] up our video for a moment; false if it couldn't be.
  Future<bool> videoReact(String emoji) async => videoReactions && await NativeCalls.videoReact(emoji);

  /// The video wanted in the group call: each device's [{demux, width,
  /// height}] (its tile's size in pixels), and the active speaker's height.
  Future<void> requestVideo(List<Map<String, int>> requests, int activeSpeakerHeight) async {}

  /// Someone else's video: a 1:1 call's other side, or a device ([demux])
  /// in the group call. [label] and [aci] name it for the demo's patterns.
  VideoFeed feed({required String aci, int? demux, bool screen = false, String label = ''}) =>
      VideoFeed(demux == null ? 'peer' : 'demux:$demux');

  /// Make a call link: {link, info: {link, name, approval, revoked,
  /// expires_at}}, or {link, fail} (see [askLink]).
  Future<Map<String, dynamic>> createLink(String name);

  /// Ask Signal's call server about [link]: how it is, or with [change]
  /// (core's LinkChange) and its [admin] passkey to change it. Its answer, as
  /// core takes it: {info}, {deleted: true} or {fail: {status}}. Throws if it
  /// couldn't be asked.
  Future<Map<String, dynamic>> askLink(String link, {String? admin, Map<String, dynamic>? change});

  /// Let [aci] into the call on our link, or refuse them.
  Future<void> answerRequest(String aci, bool letIn) async {}

  /// Put [aci] out of the call on our link; [block]: for good.
  Future<void> removeFromCall(String aci, bool block) async {}

  /// The room id (b64) a call link's call goes by in the `group` events.
  Future<String> linkRoom(String link);

  /// Join a call link's call.
  Future<void> joinLink(String link, {String? title, bool muted = false});

  void dispose() {}

  /// The demo's calls, or RingRTC's (Android and iOS).
  static CallService pick(Guild guild, {required bool demo}) {
    if (demo) return DemoCallService(guild);
    if (Platform.isAndroid || Platform.isIOS) return RingRtcCallService(guild);
    // Not translated: for us: no other app is made of this.
    return const UnavailableCallService('Calls need the Android or iPhone app.');
  }
}

/// The demo: the bridge's DemoCalls act calls out.
class DemoCallService extends CallService {
  DemoCallService(this.guild);

  final Guild guild;

  @override
  Stream<Map<String, dynamic>> get events => guild.changes.where((c) => c['type'] == 'call');

  @override
  Future<void> place(String peer, {String? title}) => guild.call('call_place', {'peer': peer});

  @override
  Future<void> accept(String call, {String? title}) => guild.call('call_accept', {'call': call});

  @override
  Future<void> hangup() => guild.call('call_hangup');

  @override
  Future<void> busy(String peer, String call) => guild.call('call_busy', {'peer': peer, 'call': call});

  @override
  Future<void> setMuted(bool muted) => guild.call('call_mute', {'muted': muted});

  /// The demo plays no call audio: deafening only shows (and stops the
  /// soundboard, which the controller plays).
  @override
  bool get canDeafen => true;

  @override
  Future<bool> setSpeaker(bool on) async => on;

  @override
  Future<void> joinGroup(String group, {String? title, bool muted = false}) async {
    await guild.call('call_join_group', {'group': group, 'muted': muted});
  }

  @override
  Future<void> leaveGroup() => guild.call('call_leave_group');

  @override
  Future<List<String>> peekGroup(String group) async => ((await guild.call('call_peek_group', {'group': group})) as List).cast<String>();

  @override
  Future<void> react(String value) => guild.call('call_react', {'value': value});

  @override
  Future<void> raiseHand(bool raise) => guild.call('call_raise_hand', {'raise': raise});

  @override
  Future<void> remoteMute(String aci) => guild.call('call_remote_mute', {'aci': aci});

  @override
  Future<void> ringGroup() => guild.call('call_ring_group');

  @override
  Future<void> declineRing(String group, String ring) => guild.call('call_decline_ring', {'group': group, 'ring': ring});

  @override
  bool get fakeVideo => true;

  @override
  bool get videoReactions => drawsVideoReactions(Platform.operatingSystem);

  /// The demo never opens a camera or captures the screen: a test pattern
  /// stands in (drawn natively).
  @override
  Future<bool> setVideo(bool on, {bool screen = false}) async {
    try {
      return await NativeCalls.invoke<bool>('video', {'on': on, 'screen': screen, 'fake': true}) ?? true;
    } on MissingPluginException {
      return true;
    }
  }

  @override
  Future<bool> flipCamera() async {
    try {
      return await NativeCalls.invoke<bool>('flipCamera') ?? true;
    } on MissingPluginException {
      return true;
    }
  }

  @override
  VideoFeed feed({required String aci, int? demux, bool screen = false, String label = ''}) => VideoFeed(
        'pattern:$aci:${screen ? 'screen' : 'camera'}',
        pattern: {'label': label, 'style': screen ? 'screen' : 'camera', 'seed': aci},
      );

  @override
  Future<List<String>> groupMembers(String group) async {
    final a = await guild.call('group_call_auth', {'group': group}) as Map<String, dynamic>;
    return [for (final m in ((a['members'] as List?) ?? const []).cast<Map<String, dynamic>>()) m['aci'] as String];
  }

  @override
  Future<Map<String, dynamic>> createLink(String name) async {
    final info = await guild.call('call_link_create', {'name': name}) as Map<String, dynamic>;
    return {'link': info['link'], 'info': info};
  }

  @override
  Future<Map<String, dynamic>> askLink(String link, {String? admin, Map<String, dynamic>? change}) async =>
      await guild.call('call_link_ask', {'link': link, 'admin': admin, 'change': change}) as Map<String, dynamic>;

  @override
  Future<void> answerRequest(String aci, bool letIn) => guild.call('call_answer_request', {'aci': aci, 'let_in': letIn});

  @override
  Future<void> removeFromCall(String aci, bool block) => guild.call('call_remove', {'aci': aci, 'block': block});

  @override
  Future<String> linkRoom(String link) async {
    final info = (await askLink(link))['info'] as Map<String, dynamic>?;
    // Not translated: the demo's.
    if (info == null) throw const CallError("Couldn't look the link up");
    return info['room'] as String;
  }

  @override
  Future<void> joinLink(String link, {String? title, bool muted = false}) async {
    await guild.call('call_link_join', {'link': link});
    if (muted) await guild.call('call_mute', {'muted': true});
  }
}

/// None here yet: every call says why.
class UnavailableCallService extends CallService {
  const UnavailableCallService(this.reason);
  final String reason;

  @override
  bool get available => false;
  @override
  String get unavailable => reason;
  @override
  Stream<Map<String, dynamic>> get events => const Stream.empty();
  Never _no() => throw CallError(reason);
  @override
  Future<void> place(String peer, {String? title}) async => _no();
  @override
  Future<void> accept(String call, {String? title}) async => _no();
  @override
  Future<void> hangup() async {}
  @override
  Future<void> setMuted(bool muted) async {}
  @override
  Future<bool> setSpeaker(bool on) async => false;
  @override
  Future<void> joinGroup(String group, {String? title, bool muted = false}) async => _no();
  @override
  Future<void> leaveGroup() async {}
  @override
  Future<List<String>> peekGroup(String group) async => const [];
  @override
  Future<void> react(String value) async {}
  @override
  Future<void> raiseHand(bool raise) async {}
  @override
  Future<void> remoteMute(String aci) async {}
  @override
  Future<void> ringGroup() async {}
  @override
  Future<void> declineRing(String group, String ring) async {}
  @override
  Future<Map<String, dynamic>> createLink(String name) async => _no();
  @override
  Future<Map<String, dynamic>> askLink(String link, {String? admin, Map<String, dynamic>? change}) async => _no();
  @override
  Future<String> linkRoom(String link) async => _no();
  @override
  Future<void> joinLink(String link, {String? title, bool muted = false}) async => _no();
}

/// Signal's RingRTC on the phone (Calls.kt, Calls.swift), signalled through the bridge.
class RingRtcCallService extends CallService {
  RingRtcCallService(this.guild) {
    _native = NativeCalls.events.listen(_fromNative);
    _signals = guild.changes.where((c) => c['type'] == 'call_signal').listen((c) {
      // In order: an offer's keys are fetched before its ICE goes in.
      _in = _in.then((_) => _incoming(c));
    });
  }

  final Guild guild;
  late final _linkKeys = CallLinkKeys(guild.call);
  String _me = '';
  late final StreamSubscription<Map<String, dynamic>> _native;
  late final StreamSubscription<Map<String, dynamic>> _signals;
  final _events = StreamController<Map<String, dynamic>>.broadcast();
  Future<void> _in = Future.value();
  Future<void> _out = Future.value();

  /// Our device id (from `call_keys`).
  int? _device;

  /// Each group's members, from `group_call_auth` (for group call messages).
  final _members = <String, List<String>>{};

  /// The 1:1 calls to log in their chats when they end (CallLog in
  /// guild-core, through call_log_track).
  Map<String, dynamic>? _log;

  @override
  Stream<Map<String, dynamic>> get events => _events.stream;

  @override
  Future<void> start(String me) async {
    _me = me;
    unawaited(_linkKeys.moveOld());
    await NativeCalls.invoke('init', {'self': me});
    try {
      _canDeafen = await NativeCalls.invoke<bool>('canDeafen') == true;
    } on MissingPluginException {
      _canDeafen = false;
    }
  }

  /// Both phones can: iPhone stops WebRTC's audio; Android has our patched
  /// RingRTC's Deafen (third_party/ringrtc).
  bool _canDeafen = false;
  @override
  bool get canDeafen => _canDeafen;

  @override
  Future<void> setDeafened(bool deafened) => NativeCalls.invoke('deafen', {'on': deafened});

  /// A call of ours is starting: heard, and with the microphone off only
  /// if [muted], however the last one ended. Said first of all: the native
  /// side keeps it, and any Mute or Deafen pressed while we ask for the
  /// microphone or fetch keys, and starts the call so.
  Future<void> _begin({bool muted = false}) => NativeCalls.invoke('begin', {'muted': muted});

  Future<Map<String, dynamic>> _keys(String peer) async {
    final k = await guild.callApart('call_keys', {'peer': peer}) as Map<String, dynamic>;
    _device = k['device'] as int?;
    return k;
  }

  Future<List<dynamic>> _relays() async => await guild.callApart('call_relays') as List;

  Future<Map<String, dynamic>> _auth(String group) async {
    final a = await guild.callApart('group_call_auth', {'group': group}) as Map<String, dynamic>;
    _members[group] = [for (final m in ((a['members'] as List?) ?? const []).cast<Map<String, dynamic>>()) m['aci'] as String];
    if (a['sfu_url'] is String) _sfu = a['sfu_url'] as String;
    return a;
  }

  /// Signal's calling server, as `group_call_auth` names it.
  String _sfu = 'https://sfu.voip.signal.org';

  Future<Map<String, dynamic>> _json(String method, [Map<String, Object?>? args]) async =>
      jsonDecode(await NativeCalls.invoke<String>(method, args) ?? '{}') as Map<String, dynamic>;

  /// A link's credentials from the bridge, for its root key.
  Future<Map<String, dynamic>> _linkAuth(String rootKey) async =>
      await guild.callApart('call_link_auth', {'root_key': rootKey}) as Map<String, dynamic>;

  Future<void> _incoming(Map<String, dynamic> c) async {
    final kind = (c['signal'] as Map<String, dynamic>?)?['kind'];
    final j = Map<String, dynamic>.of(c);
    try {
      if (kind == 'offer' || kind == 'answer') {
        j['keys'] = await _keys(c['peer'] as String);
      } else if (_device != null) {
        j['keys'] = {'device': _device};
      }
      if (kind == 'offer') j['relays'] = await _relays();
      await NativeCalls.invoke('received', {'json': jsonEncode(j)});
    } catch (e) {
      debugPrint('call signal $kind: $e');
    }
  }

  void _fromNative(Map<String, dynamic> e) {
    switch (e['type']) {
      case 'call':
        // The call log's trouble is never the call's: an event it can't
        // take still goes on (one dropped here once kept a call ringing
        // for hours).
        try {
          _track(e);
        } catch (err) {
          debugPrint('call log: $err');
          _log = null;
        }
        _events.add(e);
      case 'call_ui':
        _events.add(e);
      case 'send':
        // In order (an offer before its ICE), off the main worker.
        _out = _out.then((_) async {
          var ok = true;
          try {
            await guild.callApart('call_signal_send', {
              'peer': e['peer'],
              if (e['to_device'] != null) 'to_device': e['to_device'],
              'signal': e['signal'],
            });
          } catch (err) {
            ok = false;
            debugPrint('call signal not sent: $err');
          }
          if (e['call'] != null) await NativeCalls.invoke('sent', {'call': e['call'], 'ok': ok});
        });
      case 'send_group':
        _out = _out.then((_) async {
          final group = e['group'] as String;
          var to = ((e['recipients'] as List?) ?? const []).cast<String>();
          if (to.isEmpty) to = _members[group] ?? (await _auth(group).then((_) => _members[group]!));
          for (final p in to.where((a) => a != _me)) {
            try {
              await guild.callApart('call_signal_send', {'peer': p, 'signal': e['signal']});
            } catch (_) {}
          }
        });
      case 'need_auth':
        final group = e['group'] as String;
        _auth(group).then((a) => NativeCalls.invoke('groupAuth', {'group': group, 'auth': jsonEncode(a)})).catchError((Object err) {
          debugPrint('group call auth: $err');
          return null;
        });
    }
  }

  /// A 1:1 call's line in its chat, when it ends (the demo logs its own):
  /// core tracks each call by its id (call_log_track).
  void _track(Map<String, dynamic> e) {
    if (e['event'] != 'phase') return;
    final r = Pure.callLogTrack(_log, e);
    _log = r['log'] as Map<String, dynamic>;
    final line = r['line'] as Map<String, dynamic>?;
    if (line != null) guild.call('call_log', line).catchError((_) => null);
  }

  Future<void> _mic() async {
    if (!await NativeCalls.micPermission()) {
      throw CallError(Pure.chatLine('call_needs_mic', {'ios': Platform.isIOS}));
    }
  }

  @override
  Future<void> place(String peer, {String? title}) async {
    await _begin();
    await _mic();
    final k = await _keys(peer);
    final relays = await _relays();
    await NativeCalls.invoke('place', {'peer': peer, 'device': k['device'] ?? 1, 'relays': jsonEncode(relays), 'title': title});
  }

  @override
  Future<void> accept(String call, {String? title}) async {
    await _begin();
    await _mic();
    await NativeCalls.invoke('accept', {'call': call, 'title': title});
  }

  @override
  Future<void> hangup() => NativeCalls.invoke('hangup');

  /// The busy the native engine sends for a call coming in during one of
  /// its own, sent here instead, in order with its other signals; through
  /// the bridge, so core writes the missed line as it goes
  /// (calls::log_busy). The engine drops that call, and says nothing of it
  /// to them. Not the plugin's hangup, which would leave the group call
  /// we're in, or end the call we have.
  @override
  Future<void> busy(String peer, String call) async {
    final dropped = NativeCalls.invoke('drop', {'call': call});
    await (_out = _out.then((_) async {
      try {
        await guild.callApart('call_signal_send', {
          'peer': peer,
          'signal': {'kind': 'busy', 'id': call},
        });
      } catch (e) {
        debugPrint('call $call: busy not sent: $e');
      }
    }));
    await dropped;
  }

  @override
  Future<void> setMuted(bool muted) => NativeCalls.invoke('mute', {'muted': muted});

  @override
  Future<bool> setSpeaker(bool on) async => await NativeCalls.invoke<bool>('speaker', {'on': on}) == true;

  @override
  Future<void> joinGroup(String group, {String? title, bool muted = false}) async {
    await _begin(muted: muted);
    await _mic();
    final a = await _auth(group);
    await NativeCalls.invoke('joinGroup', {'group': group, 'sfu': a['sfu_url'], 'auth': jsonEncode(a), 'title': title});
  }

  @override
  Future<void> leaveGroup() => NativeCalls.invoke('hangup');

  @override
  Future<List<String>> peekGroup(String group) async {
    final a = await _auth(group);
    final who = await NativeCalls.invoke<List<Object?>>('peekGroup', {'sfu': a['sfu_url'], 'auth': jsonEncode(a)});
    // Null: the look failed (the call server said no, or didn't answer),
    // which isn't an empty call: the store waits longer before the next.
    // Not translated: for us: the store only waits longer.
    if (who == null) throw const CallError("Couldn't look into the call");
    return who.cast<String>();
  }

  @override
  Future<void> react(String value) => NativeCalls.invoke('react', {'value': value});

  @override
  Future<void> raiseHand(bool raise) => NativeCalls.invoke('raiseHand', {'on': raise});

  @override
  Future<void> remoteMute(String aci) => NativeCalls.invoke('remoteMute', {'aci': aci});

  @override
  Future<void> ringGroup() => NativeCalls.invoke('ring_group');

  @override
  Future<void> declineRing(String group, String ring) => NativeCalls.invoke('decline_ring', {'group': group, 'ring': ring});

  @override
  Future<bool> setVideo(bool on, {bool screen = false}) async {
    if (on && !screen && await NativeCalls.invoke<bool>('cameraPermission') != true) {
      throw CallError(Pure.chatLine('call_needs_camera', {'ios': Platform.isIOS}));
    }
    return await NativeCalls.invoke<bool>('video', {'on': on, 'screen': screen, 'fake': false}) ?? false;
  }

  @override
  Future<bool> flipCamera() async => await NativeCalls.invoke<bool>('flipCamera') ?? true;

  @override
  bool get screenStartsLater => Platform.isIOS;

  @override
  bool get videoReactions => drawsVideoReactions(Platform.operatingSystem);

  @override
  Future<void> requestVideo(List<Map<String, int>> requests, int activeSpeakerHeight) =>
      NativeCalls.invoke('requestVideo', {'requests': jsonEncode(requests), 'active_speaker_height': activeSpeakerHeight});

  @override
  Future<List<String>> groupMembers(String group) async {
    if (!_members.containsKey(group)) await _auth(group);
    return _members[group] ?? const [];
  }

  // Call links, as Signal-Android makes and joins them (RtcEngine.kt).

  @override
  Future<Map<String, dynamic>> createLink(String name) async {
    final fresh = await _json('newLink');
    final create = await guild.callApart('call_link_create_auth', {'root_key': fresh['root_key'], 'room_id': fresh['room_id']});
    final auth = await _linkAuth(fresh['root_key'] as String);
    // Kept first: a link we couldn't change or delete isn't worth making.
    await _linkKeys.keep(fresh['room_id'] as String, fresh['admin'] as String);
    final answer = await _json('createLink', {
      'sfu': _sfu,
      'link': fresh['link'],
      'admin': fresh['admin'],
      'name': name,
      'create': jsonEncode(create),
      'auth': auth['presentation'],
    });
    return {'link': fresh['link'], ...answer};
  }

  @override
  Future<Map<String, dynamic>> askLink(String link, {String? admin, Map<String, dynamic>? change}) async {
    final keys = await _json('linkKeys', {'link': link});
    final auth = await _linkAuth(keys['root_key'] as String);
    return _json('askLink', {
      'sfu': _sfu,
      'link': link,
      'presentation': auth['presentation'],
      'admin': admin,
      'change': change == null ? null : jsonEncode(change),
    });
  }

  @override
  Future<void> answerRequest(String aci, bool letIn) => NativeCalls.invoke('answerRequest', {'aci': aci, 'let_in': letIn});

  @override
  Future<void> removeFromCall(String aci, bool block) => NativeCalls.invoke('removeFromCall', {'aci': aci, 'block': block});

  @override
  Future<String> linkRoom(String link) async => (await _json('linkKeys', {'link': link}))['room_id'] as String;

  @override
  Future<void> joinLink(String link, {String? title, bool muted = false}) async {
    await _begin(muted: muted);
    await _mic();
    final keys = await _json('linkKeys', {'link': link});
    final auth = await _linkAuth(keys['root_key'] as String);
    final admin = await _linkKeys.of(keys['room_id'] as String);
    await NativeCalls.invoke('joinLink', {'sfu': _sfu, 'link': link, 'auth': jsonEncode(auth), 'admin': admin, 'title': title});
  }

  @override
  void dispose() {
    _native.cancel();
    _signals.cancel();
  }
}

/// The demo's others react with these. Ours are the quick reactions
/// (emoji_use.dart), as a message's.
const callReactions = ['👍', '❤️', '😂', '😮', '🎉', '👏'];

/// The soundboard (core's guild_core::soundboard): short sounds anyone in a
/// group call plays for everyone. One travels as a reaction whose value is
/// its emoji; we play it when that reaction comes (ours come back too).
class Soundboard {
  Soundboard(this.guild);
  final Guild guild;

  /// [{emoji, name}], once loaded.
  List<Map<String, dynamic>> sounds = const [];
  final _files = <String, Future<String?>>{};

  Future<void> load() async {
    try {
      sounds = ((await guild.call('soundboard')) as List).cast<Map<String, dynamic>>();
    } catch (_) {}
  }

  bool isSound(String value) => sounds.any((s) => s['emoji'] == value);

  /// Play [emoji]'s sound (nothing in screenshot runs).
  Future<void> play(String emoji) async {
    if (NativeCalls.quiet || !isSound(emoji)) return;
    final path = await (_files[emoji] ??= _file(emoji));
    if (path == null) return;
    try {
      await NativeCalls.invoke('playSound', {'path': path});
    } catch (_) {}
  }

  Future<String?> _file(String emoji) async {
    try {
      final wav = base64Decode(await guild.call('sound_wav', {'emoji': emoji}) as String);
      final name = emoji.runes.map((r) => r.toRadixString(16)).join('-');
      // Not translated: a file's name.
      final f = File('${await NativeFiles.tempDir()}/sound-$name.wav');
      await f.writeAsBytes(wav, flush: true);
      return f.path;
    } catch (_) {
      return null;
    }
  }
}

/// A group call ringing us: [from] started [group]'s call and rang its
/// members.
class GroupRing {
  const GroupRing({required this.group, required this.ring, required this.from});
  final String group;

  /// RingRTC's ring id (a signed 64-bit number, as a string).
  final String ring;
  final String from;
}

/// The call we're in (or being rung for), as the UI shows it: one at a time.
/// Core holds it (guild_core::calls::GroupCallState, through guild-ffi's
/// call_state; the desktop holds the same): a 1:1 call, a group call and
/// the rings coming in. This feeds it the engine's events and the user's
/// presses, does what it says, and reads back what to draw.
class CallController extends ChangeNotifier {
  CallController(this.service, {this.sounds}) {
    _sub = service.events.listen(_on);
    sounds?.load();
  }

  final CallService service;
  final Soundboard? sounds;
  late final StreamSubscription<Map<String, dynamic>> _sub;

  /// Our ACI (for stages: are we a speaker, is our hand up).
  String me = '';

  // A 1:1 call: the call state's `direct` (on now) and `ended` (just
  // over, said for a moment), as its view has them.
  Map<String, dynamic>? get _direct => _view['direct'] as Map<String, dynamic>?;
  Map<String, dynamic>? get _gone => _view['ended'] as Map<String, dynamic>?;

  /// Who it's with (on now, or just over).
  String? get peer => _direct?['peer'] as String? ?? _gone?['peer'] as String?;

  /// The engine's id for it (null while it's starting).
  String? get callId {
    final id = _direct?['call'] as String?;
    return id == '0' ? null : id;
  }

  /// "starting", "incoming", "outgoing", "ringing", "connecting",
  /// "connected", "ended" ('' when none).
  String get phase => _direct?['phase'] as String? ?? (_gone != null ? 'ended' : '');
  bool get outgoing => (_direct ?? _gone)?['incoming'] == false;
  bool get video => _direct?['video'] == true;
  DateTime? get connectedAt {
    final at = _direct?['connected_at'] as int?;
    return at == null ? null : DateTime.fromMillisecondsSinceEpoch(at);
  }

  /// Why it ended (the engine's reason, or ours).
  String? get reason => _gone?['reason'] as String?;

  /// Why it ended in words, {text, bad} (calls/words.rs, as both apps'
  /// cards say it); null once it's cleared.
  Map<String, dynamic>? get endWords {
    final e = _gone;
    if (e == null) return null;
    return Pure.callEndWords(
        rejected: e['phase'] == 'rejected',
        reason: e['reason'] as String?,
        incoming: e['incoming'] == true,
        answered: e['answered'] == true,
        name: nameOf?.call(e['peer'] as String) ?? title ?? Pure.notice('someone'));
  }

  /// How the 1:1 call is going, as both apps say it: "Calling…",
  /// "Incoming voice call", "Connected · 0:42", or why it ended.
  String get directStatus {
    if (phase == 'ended') return endWords?['text'] as String? ?? Pure.chat('calls', 'ended');
    final at = connectedAt;
    return Pure.callStatus(phase, video: video, elapsedMs: at == null ? 0 : now().difference(at).inMilliseconds);
  }

  /// Someone's name, for the words ("Ada is on another call"); and where
  /// a group call's end is said (the store's notice).
  String Function(String aci)? nameOf;
  void Function(String text)? notice;
  bool get remoteMuted => _direct?['remote_muted'] == true;

  /// The 1:1 call's other side sends video; it's their screen.
  bool get remoteVideo => _direct?['remote_video'] == true;
  bool get remoteScreen => _direct?['remote_screen'] == true;

  /// What we send: our camera (which one), or our screen.
  bool cameraOn = false;
  bool screenOn = false;
  bool frontCamera = true;
  bool get sendingVideo => cameraOn || screenOn;

  // The calls: GroupCallState in guild-core (through guild-ffi's
  // call_state, as the desktop holds it), kept here between steps: a 1:1
  // call, a group call (a voice channel's, a group chat's or a call
  // link's), its stage, and the group calls ringing us. One call at a
  // time, joining a stage muted, refusing its audience video, muting a
  // speaker taken down, which rings show and ring out loud, and switching
  // calls are decided there.
  Map<String, dynamic>? _g;
  Map<String, dynamic> _view = const {};

  /// The call state as core keeps it (for its other answers: the call
  /// screen over the lock screen, lock_call.dart).
  Map<String, dynamic>? get state => _g;
  Map<String, dynamic>? get _live => _g?['live'] as Map<String, dynamic>?;

  /// Whom we've blocked: their rings never show (the store keeps it).
  Set<String> blocked = {};

  /// Whether a call from this group rings now, core says: the notification
  /// profile that's on may hold it back (the store sets it).
  Future<bool> Function(String group)? mayRing;

  /// The group rings' news, in the order it came: [mayRing] is asked first.
  Future<void> _ringing = Future.value();
  bool _disposed = false;

  /// Do Not Disturb: rings show, silently (the store sets it).
  bool get dnd => _dnd;
  bool _dnd = false;
  set dnd(bool on) {
    if (on == _dnd) return;
    _dnd = on;
    NativeCalls.setDnd(on);
  }

  /// The clock the call state's steps go by (tests set it).
  DateTime Function() now = DateTime.now;

  String? get group => _live?['group'] as String?;

  /// "connecting", "joining", "waiting" (for a link's admin to let us in),
  /// "joined", "reconnecting" ('' when none).
  String get groupPhase => _view['phase'] as String? ?? '';
  DateTime? joinedAt;

  /// Who else is in it: [{aci, muted, demux, video, presenting}], one per
  /// person (people_of in guild-core).
  List<Map<String, dynamic>> get people => ((_live?['people'] as List?) ?? const []).cast<Map<String, dynamic>>();

  /// Our microphone and hearing (mute_state.dart): a group call's as core
  /// has it, else the 1:1 call's.
  MuteState get mute {
    final m = (_live?['mute'] ?? ((_g?['direct'] as Map?)?['live'] as Map?)?['mute']) as Map<String, dynamic>?;
    if (m == null) return MuteState();
    return MuteState(muted: m['muted'] == true)..setDeafened(m['deafened'] == true);
  }

  /// Our microphone is off (muted, or deafened).
  bool get muted => mute.micOff;

  /// We hear nothing of the call: its people, the soundboard.
  bool get deafened => mute.deafened;
  bool speaker = false;

  /// What the call is called (a channel, a group), for the in-call bar.
  String? title;

  /// A stage's call: only [speakers] talk; [moderator]s pick them.
  bool get stage => _g?['stage'] != null && inGroup;
  Set<String> get speakers => (((_g?['stage'] as Map?)?['speakers'] as List?) ?? const []).cast<String>().toSet();
  bool get moderator => _view['moderator'] == true;

  /// A stage's call in order: its speakers, then the audience with hands
  /// up first, in the order they went up (us included).
  List<String> get stageSpeakers => ((_view['speakers'] as List?) ?? const []).cast<String>();
  List<String> get stageAudience => ((_view['audience'] as List?) ?? const []).cast<String>();

  /// Whose hands are up, in the order they went up.
  List<String> get hands => ((_g?['hands'] as List?) ?? const []).cast<String>();

  /// A call link's call (its [group] is the link's room).
  String? link;

  /// Who's asking to join a call on a link we made.
  List<String> get requests => ((_view['requests'] as List?) ?? const []).cast<String>();

  /// It's our link's call: we can remove people from it.
  bool get canRemove => _view['requests'] != null;

  /// How the group call we're in is going, in a few words: "Waiting to be
  /// let in…", "Voice connected".
  String get groupStatus => _view['status'] as String? ?? '';

  Future<void> answerRequests(List<String> who, {required bool letIn}) => _input({'input': 'answer_requests', 'who': who, 'let_in': letIn});

  Future<void> removeFromCall(String aci, {bool block = false}) => _input({'input': 'remove_from_call', 'who': aci, 'block': block});

  /// The link whose call we may be in has a new name.
  void linkRenamed(String room, String title) {
    if (link == null || group != room) return;
    this.title = title;
    notifyListeners();
  }

  /// Who's talking in the group call now (us too), less anyone muted.
  Set<String> get speaking => ((_view['speaking'] as List?) ?? const []).cast<String>().toSet();

  /// Whether [aci] shows as talking: speaking and not muted.
  bool talking(String aci, {bool muted = false}) => !muted && speaking.contains(aci);

  /// The group call ringing us (until it's answered elsewhere, cancelled,
  /// a minute passes, or we join or decline): the newest. Not while a 1:1
  /// call rings us: its card goes on top (the call state's `card`).
  GroupRing? get groupRing {
    final r = _view['ring'] as Map<String, dynamic>?;
    if (r == null || _view['card'] != 'ring') return null;
    return GroupRing(group: r['group'] as String, ring: r['ring'] as String, from: r['from'] as String);
  }

  /// The ringtone is going (a group's ring, or a 1:1 call; not on Do Not
  /// Disturb).
  bool get alerting => _view['alerting'] == true;

  /// What the ring's system notification is for: "incoming" (a 1:1
  /// call), "ring" (a group's), or null (nothing, or Do Not Disturb).
  String? get ringNotice => _view['notice'] as String?;

  /// That notification as core keeps it: one for each ring, by [key] (the
  /// same for as long as it rings), gone by [until] (ms) at the latest.
  ({String key, int until})? get ringNoticeKey {
    final n = _view['ring_notice'] as Map<String, dynamic>?;
    return n == null ? null : (key: n['key'] as String, until: n['until'] as int);
  }
  String? _shownRing;
  String? _shownCall;
  Timer? _tick;

  bool get handRaised => hands.contains(me);

  /// On a stage but not on it: listening, muted, hand to raise.
  bool get audience => _view['listener'] == true;

  /// We may send video: not as a stage's audience (the call state says).
  bool get canSendVideo => _view['can_send_video'] != false;

  final _reactions = StreamController<Map<String, dynamic>>.broadcast();
  final _ring = StreamController<void>.broadcast();
  final _groupRings = StreamController<GroupRing>.broadcast();
  final _mutedBy = StreamController<String>.broadcast();

  /// Reactions in the group call ({aci, value}), as they come.
  Stream<Map<String, dynamic>> get reactions => _reactions.stream;

  /// Someone in the group call muted us (their ACI): the UI says so.
  Stream<String> get mutedBy => _mutedBy.stream;

  /// Someone's calling us: the UI shows the call screen.
  Stream<void> get rings => _ring.stream;

  /// A group call rings us: the UI shows it ([groupRing]) until it's over.
  Stream<GroupRing> get groupRings => _groupRings.stream;

  bool get inDirect => _direct != null;
  bool get inGroup => group != null && groupPhase.isNotEmpty;
  bool get active => inDirect || inGroup;
  /// A call has us (one only ringing us doesn't).
  bool get busy => _view['busy'] == true;
  bool get ringingUs => _direct?['ringing_us'] == true;

  /// A screen to show: a call, or one that just ended.
  bool get showing => active || _gone != null;

  /// A new call: the speaker off, no video.
  void _reset() {
    speaker = false;
    _videoOff();
  }

  /// The call's over: our camera or screen goes off.
  void _videoOff() {
    if (sendingVideo) service.setVideo(false).catchError((Object _) => false);
    cameraOn = false;
    screenOn = false;
    frontCamera = true;
    _requested = '';
  }

  /// Our camera on or off (front at first). Not for a stage's audience
  /// (core says).
  Future<void> toggleCamera() async {
    final no = _view['camera_refusal'] as String?;
    if (no != null && !cameraOn) throw CallError(no);
    final on = !cameraOn;
    final (wasCamera, wasScreen) = (cameraOn, screenOn);
    cameraOn = on;
    screenOn = false;
    notifyListeners();
    try {
      // Not now (iOS before the call itself is up): try again once it is.
      if (!await service.setVideo(on) && on) throw CallError(Pure.chat('calls', 'camera_soon'));
    } catch (_) {
      cameraOn = wasCamera;
      screenOn = wasScreen;
      notifyListeners();
      rethrow;
    }
  }

  /// Share our screen, or stop (turned down: nothing changes). On iPhone
  /// this only shows iOS's broadcast sheet: the share starts with the
  /// broadcast ("screen_started").
  Future<void> toggleScreen() async {
    final no = _view['screen_refusal'] as String?;
    if (no != null && !screenOn) throw CallError(no);
    final on = !screenOn;
    if (on && service.screenStartsLater) {
      await service.setVideo(true, screen: true);
      return;
    }
    final (wasCamera, wasScreen) = (cameraOn, screenOn);
    screenOn = on;
    cameraOn = false;
    notifyListeners();
    try {
      final ok = await service.setVideo(on, screen: true);
      if (!ok && on) {
        cameraOn = wasCamera;
        screenOn = wasScreen;
        notifyListeners();
      }
    } catch (_) {
      cameraOn = wasCamera;
      screenOn = wasScreen;
      notifyListeners();
      rethrow;
    }
  }

  /// The other camera.
  Future<void> flipCamera() async {
    if (!cameraOn) return;
    frontCamera = await service.flipCamera();
    notifyListeners();
  }

  String _requested = '';

  /// The group call's video as the screen shows it (see [videoRequests]):
  /// asked of the engine when it changes.
  void wantVideo(List<Map<String, int>> requests, int activeSpeakerHeight) {
    final key = '$requests $activeSpeakerHeight';
    if (key == _requested || !inGroup) return;
    _requested = key;
    service.requestVideo(requests, activeSpeakerHeight).catchError((Object _) {});
  }

  /// Call [peer] (voice). Not while another call has us (the call state
  /// says so). If the engine can't, why shows on the call's screen too.
  Future<void> call(String peer, {String? title}) async {
    if (!service.available) throw CallError(service.unavailable);
    final was = this.title;
    if (!active) _reset();
    this.title = title;
    final said = _step(input: {'input': 'place', 'peer': peer}, awaited: true);
    if (said.isNotEmpty) {
      this.title = was;
      throw CallError(said.first);
    }
    final placing = _placing;
    _placing = null;
    if (placing == null) return;
    try {
      await placing;
    } catch (e) {
      _step(input: {'input': 'place_failed', 'peer': peer, 'why': '$e'});
      rethrow;
    }
  }

  /// Answer the 1:1 call ringing us. If the engine can't, it's hung up,
  /// and why shows.
  Future<void> accept() async {
    if (!ringingUs) return;
    _step(input: {'input': 'accept'});
    final accepting = _accepting;
    _accepting = null;
    if (accepting == null) return;
    try {
      await accepting;
    } catch (e) {
      _step(input: {'input': 'accept_failed', 'why': '$e'});
      rethrow;
    }
  }

  /// The engine asked to place or answer a 1:1 call (a step's).
  Future<void>? _placing;
  Future<void>? _accepting;

  /// Hang up (or decline) the 1:1 call, else leave the group call.
  Future<void> hangup() async {
    if (active) await _input({'input': 'hangup'});
  }

  /// Mute or unmute: the 1:1 call's once it's ours, else the group
  /// call's (a stage's audience can't: core says why).
  Future<void> toggleMute() => _input({'input': 'toggle_mute'});

  /// Deafen or undeafen: the microphone goes off with it, and comes back
  /// as it was.
  Future<void> toggleDeafen() async {
    if (!active) return;
    if (!service.canDeafen) throw CallError(Pure.chat('calls', 'no_deafen'));
    return _input({'input': 'toggle_deafen'});
  }

  Future<void> toggleHand() => _input({'input': 'toggle_hand'});

  /// The stage's speakers and our part (from its channel, as it changes):
  /// core mutes us at once off the stage, and asks talking listeners to
  /// mute if we moderate.
  void stageChanged(Iterable<String> speakers, {required bool moderator}) {
    final next = speakers.toSet();
    if (setEquals(next, this.speakers) && moderator == this.moderator) return;
    _input({
      'input': 'stage_changed',
      'stage': {'speakers': next.toList(), 'moderator': moderator},
    });
  }

  /// One step of the call state for something the user did: what it
  /// says, or the engine's refusal to join, is thrown as a [CallError].
  Future<void> _input(Map<String, dynamic> input) async {
    final said = _step(input: input, awaited: true);
    if (said.isNotEmpty) throw CallError(said.first);
    final (joining, g) = (_joining, _joiningGroup);
    if (joining == null) return;
    try {
      await joining;
    } catch (_) {
      _step(input: {'input': 'join_failed', 'group': g});
      rethrow;
    }
  }

  /// The engine asked to join (a step's), and which group's call.
  Future<void>? _joining;
  String? _joiningGroup;

  /// The call state's step, done as it says. What it says for the user comes back;
  /// a join nobody awaits (a switch going ahead) says its failure itself.
  List<String> _step({Map<String, dynamic>? input, Map<String, dynamic>? event, bool awaited = false, bool held = false}) {
    if (_g != null && _g!['me'] != me) _g = {..._g!, 'me': me};
    final wasIn = inGroup;
    final r = Pure.callState(_g, me: me, input: input, event: event, around: {'blocked': blocked.toList(), 'dnd': _dnd, 'held': held}, now: now());
    _g = r['state'] as Map<String, dynamic>;
    _view = r['view'] as Map<String, dynamic>;
    if (!wasIn && inGroup) joinedAt = null;
    if (groupPhase == 'joined') joinedAt ??= DateTime.now();
    final said = <String>[];
    _joining = null;
    for (final a in (r['actions'] as List).cast<Map<String, dynamic>>()) {
      _do(a, said);
    }
    final (joining, g) = (_joining, _joiningGroup);
    if (joining != null && !awaited) {
      joining.catchError((Object e) {
        _step(input: {'input': 'join_failed', 'group': g});
        notice?.call(Pure.chatLine('call_not_joined', {'why': '$e'}));
      });
    }
    for (final w in said.where((_) => !awaited)) {
      notice?.call(w);
    }
    // A new ring shows (silently too, on Do Not Disturb): a 1:1 call's
    // screen, or a group's.
    final calling = ringingUs ? callId : null;
    if (calling != null && calling != _shownCall) _ring.add(null);
    _shownCall = calling;
    final ring = groupRing;
    if (ring != null && ring.ring != _shownRing) _groupRings.add(ring);
    _shownRing = ring?.ring;
    _keepTicking();
    notifyListeners();
    return said;
  }

  void _do(Map<String, dynamic> a, List<String> said) {
    void quietly(Future<void> f) => f.catchError((Object _) {});
    switch (a['do']) {
      case 'join':
        _joiningGroup = a['group'] as String;
        _joining = service.joinGroup(_joiningGroup!, title: title, muted: a['muted'] == true);
      case 'leave':
        quietly(service.leaveGroup());
      case 'set_muted':
        quietly(service.setMuted(a['muted'] == true));
      case 'set_deafened':
        quietly(service.setDeafened(a['deafened'] == true));
      case 'remote_mute':
        quietly(service.remoteMute(a['who'] as String));
      case 'raise_hand':
        quietly(service.raiseHand(a['raise'] == true));
      case 'ring_group':
        quietly(service.ringGroup());
      case 'answer_request':
        quietly(service.answerRequest(a['who'] as String, a['let_in'] == true));
      case 'remove_from_call':
        quietly(service.removeFromCall(a['who'] as String, a['block'] == true));
      case 'decline_ring':
        quietly(service.declineRing(a['group'] as String, '${a['ring']}'));
      case 'stop_video':
        _videoOff();
      case 'ringing':
        quietly(service.alert(true));
      case 'stop_ringing':
        quietly(service.alert(false));
      case 'muted_by':
        _mutedBy.add(a['by'] as String? ?? '');
      case 'note':
        said.add(a['text'] as String);
      case 'over':
        // Why we're out, unless we left (group_end_words in guild-core).
        final why = a['words'] as String?;
        if (why != null) notice?.call(why);
        _videoOff();
        joinedAt = null;
        speaker = false;
        link = null;
      // A 1:1 call's.
      case 'place':
        _placing = service.place(a['peer'] as String, title: title);
      case 'accept':
        _accepting = service.accept('${a['call']}', title: title);
      case 'hangup':
        quietly(service.hangup());
      case 'busy':
        quietly(service.busy(a['peer'] as String, '${a['call']}'));
      case 'incoming_call':
        // The ringtone (its screen shows from the call state's card, on Do
        // Not Disturb too).
        title = null;
        quietly(service.alert(true));
      case 'direct_over':
        _videoOff();
        speaker = false;
        // The phone's engine stops the ringtone as any 1:1 call ends; a
        // group's ring still sounding starts it again.
        if (alerting) quietly(service.alert(true));
    }
  }

  /// Each second while the call state wants it: rings run out, a stuck
  /// switch goes ahead, a talking listener is asked again, why a 1:1 call
  /// ended goes.
  void _keepTicking() {
    if (_view['tick'] != true) {
      _tick?.cancel();
      _tick = null;
    } else {
      _tick ??= Timer.periodic(const Duration(seconds: 1), (_) => tick());
    }
  }

  /// The second's step (the timer's; tests call it).
  @visibleForTesting
  void tick() => _step(input: {'input': 'tick'});

  Future<void> toggleSpeaker() async {
    speaker = await service.setSpeaker(!speaker);
    notifyListeners();
  }

  /// Join [group]'s call; a [stage]'s with its [speakers] (its audience
  /// joins muted). [ring]: ring the group's members once we're in
  /// (starting a Signal group's call). In another group call, core leaves
  /// it first and joins this once it's let go (Discord's switch).
  Future<void> join(String group,
      {String? title, bool stage = false, Iterable<String> speakers = const [], bool moderator = false, bool ring = false}) async {
    if (!service.available) throw CallError(service.unavailable);
    if (!inGroup) _reset();
    this.title = title;
    link = null;
    await _input({
      'input': 'join',
      'group': group,
      if (stage) 'stage': {'speakers': speakers.toList(), 'moderator': moderator},
      'ring': ring,
    });
  }

  /// Join a call link's call (its room's events come as a group call's).
  /// [joining]: there's a call to show, which takes finding its room first.
  Future<void> joinLink(String link, {String? title, void Function()? joining}) async {
    if (!service.available) throw CallError(service.unavailable);
    // Core says why not, or declines a 1:1 call only ringing us.
    final said = _step(input: {'input': 'join_link'}, awaited: true);
    if (said.isNotEmpty) throw CallError(said.first);
    final room = await service.linkRoom(link);
    _reset();
    this.title = title;
    this.link = link;
    _step(input: {'input': 'joining', 'group': room});
    joining?.call();
    try {
      await service.joinLink(link, title: title);
    } catch (e) {
      _step(input: {'input': 'join_failed', 'group': room});
      this.link = null;
      rethrow;
    }
  }

  Future<void> react(String value) => service.react(value);

  /// A 1:1 call's Reactions button, drawn into our own video: asked of
  /// core ({hint}: why it rests; null: no button).
  Map<String, dynamic>? get _videoReact =>
      Pure.videoReact(connected: inDirect && phase == 'connected', canVideo: service.videoReactions, sending: sendingVideo);

  /// A 1:1 call where we can react in our own video (once it's on).
  bool get canVideoReact => _videoReact != null;

  /// Why the Reactions button rests (our camera and screen are off).
  String? get videoReactHint => _videoReact?['hint'] as String?;

  /// [emoji] in our own video (a 1:1 call): whoever we call sees it there.
  Future<void> videoReact(String emoji) async {
    final hint = videoReactHint;
    if (hint != null) throw CallError(hint);
    if (!await service.videoReact(emoji)) throw CallError(Pure.chat('message', 'reaction_failed'));
  }

  /// Turn down the group call that's ringing us.
  Future<void> declineRing() async {
    final r = groupRing;
    if (r == null) return;
    await _input({'input': 'decline_ring', 'group': r.group});
  }

  void _on(Map<String, dynamic> e) {
    // The call notification's Hang up (Android).
    if (e['type'] == 'call_ui') {
      if (e['action'] == 'hangup') hangup();
      // The system stopped our screen share.
      if (e['action'] == 'video_stopped' && sendingVideo) {
        cameraOn = false;
        screenOn = false;
        notifyListeners();
      }
      // Our screen share began (iPhone: the broadcast started); it takes the
      // camera's place. Not in a call, or not a speaker: stopped again.
      if (e['action'] == 'screen_started') {
        if (!active || _view['can_send_video'] == false) {
          service.setVideo(false, screen: true).catchError((Object _) => false);
          return;
        }
        screenOn = true;
        cameraOn = false;
        notifyListeners();
      }
      return;
    }
    switch (e['event']) {
      // The calls, their stage, and rings: the call state's (see [_step]).
      case 'phase' || 'remote_audio' || 'remote_video' || 'remote_sharing_screen':
      case 'group' || 'group_people' || 'raised_hands' || 'speaking' || 'group_ring' || 'muted_by' || 'join_requests':
        if (e['event'] == 'phase' && e['phase'] == 'concluded') return;
        if (e['event'] == 'group_ring' && mayRing != null) {
          _ringing = _ringing.then((_) async {
            final held = e['update'] == 'requested' && !await mayRing!(e['group'] as String);
            if (!_disposed) _step(event: e, held: held);
          });
          return;
        }
        // A new call coming in, if it rings: the speaker off, no video.
        if (e['event'] == 'phase' && e['phase'] == 'incoming' && !active) _reset();
        _step(event: e);
        return;
      case 'reactions':
        if (e['group'] != group) return;
        for (final r in ((e['reactions'] as List?) ?? const []).cast<Map<String, dynamic>>()) {
          _reactions.add(r);
          final v = r['value'] as String? ?? '';
          // Deafened: the soundboard is silent too, as the call is.
          if (!deafened && sounds?.isSound(v) == true) sounds!.play(v);
        }
        return;
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _sub.cancel();
    _tick?.cancel();
    service.dispose();
    super.dispose();
  }
}

/// How a group call's tiles go: someone else presenting goes big (their
/// screen), with everyone in a strip under it; otherwise a grid.
class TileLayout {
  const TileLayout({this.presenter, required this.tiles});

  /// Whose screen goes big (null: a grid of [tiles]).
  final Map<String, dynamic>? presenter;

  /// Everyone else's tile (with the presenter's too, under their screen).
  final List<Map<String, dynamic>> tiles;
}

/// [everyone]: the people in the call, us included ([me]); the first
/// presenter other than us goes big.
TileLayout tileLayout(List<Map<String, dynamic>> everyone, {required String me}) {
  final presenter = everyone.where((p) => p['presenting'] == true && p['aci'] != me).firstOrNull;
  return TileLayout(presenter: presenter, tiles: everyone);
}

/// The video to ask for: a presenter's screen at 1080p, each other tile
/// with its camera on at its size in pixels ([tile], [strip] in logical
/// pixels, times [dpr]). Only others' devices (with a demux id).
List<Map<String, int>> videoRequests(TileLayout layout,
    {required String me, required Size tile, required Size strip, required double dpr}) {
  final out = <Map<String, int>>[];
  final big = layout.presenter;
  if (big != null && big['demux'] is int) out.add({'demux': big['demux'] as int, 'width': 1920, 'height': 1080});
  final size = big == null ? tile : strip;
  for (final p in layout.tiles) {
    if (p['aci'] == me || p['video'] != true || p['demux'] is! int || identical(p, big)) continue;
    out.add({'demux': p['demux'] as int, 'width': (size.width * dpr).round(), 'height': (size.height * dpr).round()});
  }
  return out;
}

