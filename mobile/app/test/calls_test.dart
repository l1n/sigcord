import 'dart:async';
import 'dart:convert';

import 'package:flutter/painting.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/video_reactions.dart';

/// A call engine that records what it's asked and sends what the test says.
class FakeCalls extends CallService {
  final events$ = StreamController<Map<String, dynamic>>.broadcast(sync: true);
  final asked = <String>[];

  @override
  Stream<Map<String, dynamic>> get events => events$.stream;
  void send(Map<String, dynamic> e) => events$.add({'type': 'call', ...e});

  /// Placing fails, saying this.
  String? placeFails;
  @override
  Future<void> place(String peer, {String? title}) async {
    if (placeFails != null) throw CallError(placeFails!);
    asked.add('place $peer');
  }
  @override
  Future<void> accept(String call, {String? title}) async => asked.add('accept $call');
  @override
  Future<void> hangup() async => asked.add('hangup');
  @override
  Future<void> busy(String peer, String call) async => asked.add('busy $peer $call');
  @override
  Future<void> setMuted(bool muted) async => asked.add('mute $muted');
  @override
  Future<bool> setSpeaker(bool on) async => on;
  @override
  Future<void> joinGroup(String group, {String? title, bool muted = false}) async => asked.add('join $group${muted ? ' muted' : ''}');
  @override
  Future<void> leaveGroup() async => asked.add('leave');
  @override
  Future<List<String>> peekGroup(String group) async => const [];
  @override
  Future<void> react(String value) async => asked.add('react $value');
  @override
  Future<void> raiseHand(bool raise) async => asked.add('hand $raise');
  @override
  Future<void> remoteMute(String aci) async => asked.add('remote mute $aci');
  @override
  Future<Map<String, dynamic>> createLink(String name) async => {'link': 'L', 'name': name, 'room': room1};
  @override
  Future<Map<String, dynamic>> askLink(String link, {String? admin, Map<String, dynamic>? change}) async => const {};
  @override
  Future<String> linkRoom(String link) async => room1;
  @override
  Future<void> joinLink(String link, {String? title, bool muted = false}) async => asked.add('link $link');
  @override
  Future<void> ringGroup() async => asked.add('ring group');
  @override
  Future<void> declineRing(String group, String ring) async => asked.add('decline $group $ring');
  @override
  Future<List<String>> groupMembers(String group) async => ['me', 'ada', 'grace'];

  /// The ringtone: recorded, never played.
  final alerts = <bool>[];
  @override
  Future<void> alert(bool on) async => alerts.add(on);

  /// What setVideo answers (a screen share turned down, or the camera
  /// not yet possible: false); throws when [noCamera].
  bool screenOk = true;
  bool cameraOk = true;
  bool noCamera = false;
  @override
  Future<bool> setVideo(bool on, {bool screen = false}) async {
    if (on && !screen && noCamera) throw const CallError('Video needs the camera');
    asked.add('video $on${screen ? ' screen' : ''}');
    return !on || (screen ? screenOk : cameraOk);
  }

  bool front = true;
  @override
  Future<bool> flipCamera() async => front = !front;

  /// As on iPhone: a screen share starts with iOS's broadcast, later.
  bool later = false;
  @override
  bool get screenStartsLater => later;

  final requests = <String>[];
  @override
  Future<void> requestVideo(List<Map<String, int>> requests, int activeSpeakerHeight) async =>
      this.requests.add('$requests $activeSpeakerHeight');

  /// Reactions drawn into our video (Android's and iPhone's), and whether
  /// one was.
  bool drawsReactions = true;
  bool drew = true;
  @override
  bool get videoReactions => drawsReactions;
  @override
  Future<bool> videoReact(String emoji) async {
    asked.add('video react $emoji');
    return drew;
  }
}

/// Group ids as Signal's are (32 bytes, base64): core reads them.
String _gid(int n) => base64Encode(List<int>.filled(32, n));
final g1 = _gid(1), fam = _gid(3), s1 = _gid(4), other = _gid(5), room1 = _gid(6);

void main() {
  test('an outgoing call: calling, ringing, connected, ended', () async {
    final f = FakeCalls();
    final c = CallController(f);
    await c.call('grace', title: 'Grace');
    expect(f.asked, ['place grace']);
    expect((c.phase, c.active, c.outgoing), ('starting', true, true));
    f.send({'event': 'phase', 'peer': 'grace', 'call': '42', 'phase': 'outgoing'});
    expect(c.callId, '42');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '42', 'phase': 'ringing'});
    expect(c.phase, 'ringing');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '42', 'phase': 'connected'});
    expect((c.phase, c.connectedAt != null), ('connected', true));
    f.send({'event': 'remote_audio', 'peer': 'grace', 'on': false});
    expect(c.remoteMuted, isTrue);
    // Another call of theirs, turned away, doesn't end this one.
    f.send({'event': 'phase', 'peer': 'grace', 'call': '7', 'phase': 'ended', 'reason': 'RemoteBusy'});
    expect(c.phase, 'connected');
    await expectLater(c.call('linus'), throwsA(isA<CallError>()), reason: 'one call at a time');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '42', 'phase': 'ended', 'reason': 'RemoteHangup'});
    expect((c.phase, c.active, c.showing), ('ended', false, true));
    c.dispose();
  });

  test('a call to us: incoming (not "ringing"), accept, the notification hangs up', () async {
    final f = FakeCalls();
    final c = CallController(f);
    var rang = 0;
    c.rings.listen((_) => rang++);
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'incoming', 'video': false});
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'ringing'});
    await Future<void>.delayed(Duration.zero);
    expect((c.phase, c.ringingUs, rang), ('incoming', true, 1));
    await c.accept();
    expect(f.asked, ['accept 9']);
    expect(c.phase, 'connecting');
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'connected'});
    expect(c.phase, 'connected');
    f.events$.add({'type': 'call_ui', 'action': 'hangup'});
    expect(f.asked.last, 'hangup');
    c.dispose();
  });

  test('a failed start says why', () async {
    final f = FakeCalls();
    final c = CallController(f);
    await c.call('grace');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '0', 'phase': 'rejected', 'reason': 'NotStarted'});
    expect(c.phase, 'ended');
    expect(c.endWords, {'text': 'Call failed', 'bad': true});
    c.dispose();
  });

  test('how a call ended is core’s words; one another device took just goes', () async {
    final f = FakeCalls();
    final c = CallController(f)..nameOf = (aci) => aci == 'grace' ? 'Grace' : 'Someone';
    await c.call('grace');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '5', 'phase': 'outgoing'});
    f.send({'event': 'phase', 'peer': 'grace', 'call': '5', 'phase': 'ended', 'reason': 'RemoteBusy'});
    expect((c.phase, c.endWords?['text']), ('ended', 'Grace is on another call'));

    // Theirs, answered on our other device: no card left behind.
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'incoming', 'video': false});
    expect(c.phase, 'incoming');
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'ended', 'reason': 'RemoteHangupAccepted'});
    expect((c.phase, c.showing, c.endWords), ('', false, null));

    // Theirs, not answered: missed.
    f.send({'event': 'phase', 'peer': 'ada', 'call': '10', 'phase': 'incoming', 'video': false});
    f.send({'event': 'phase', 'peer': 'ada', 'call': '10', 'phase': 'ended', 'reason': 'RemoteHangup'});
    expect(c.endWords?['text'], 'Missed call');
    c.dispose();
  });

  test('out of a group call: why, unless we left', () async {
    final f = FakeCalls();
    final said = <String>[];
    final c = CallController(f)..notice = said.add;
    await c.join(g1, title: 'Lounge');
    f.send({'event': 'group', 'group': g1, 'phase': 'ended', 'reason': 'HasMaxDevices'});
    expect(c.inGroup, isFalse);
    expect(said, ['The call is full']);
    await c.join(g1, title: 'Lounge');
    f.send({'event': 'group', 'group': g1, 'phase': 'ended', 'reason': 'DeviceExplicitlyDisconnected'});
    f.send({'event': 'group', 'group': g1, 'phase': 'left'});
    expect(said, ['The call is full']);
    c.dispose();
  });

  test('a join the call server turned away: why, and Join waits with no new try', () async {
    final f = FakeCalls();
    final said = <String>[];
    final c = CallController(f)..notice = said.add;
    await c.join(g1, title: 'Lounge');
    expect(f.asked, ['join $g1']);
    f.send({'event': 'group', 'group': g1, 'phase': 'ended', 'reason': 'SfuClientFailedToJoin'});
    expect(c.inGroup, isFalse);
    expect(said, ["Couldn't connect to the call"]);
    // Pressed again at once: why and how long, as a failed start says it.
    await expectLater(
        c.join(g1, title: 'Lounge'), throwsA(isA<CallError>().having((e) => e.message, 'message', startsWith("Couldn't connect to the call. Try again in "))));
    expect(f.asked, ['join $g1'], reason: 'nothing asked of the engine');
    expect(c.inGroup, isFalse);
    c.dispose();
  });

  test('a group call: people (one entry each), reactions, leaving', () async {
    final f = FakeCalls();
    final c = CallController(f);
    await c.join(g1, title: 'Lounge');
    expect((c.inGroup, c.groupPhase, f.asked.last), (true, 'connecting', 'join $g1'));
    f.send({'event': 'group', 'group': g1, 'phase': 'joined'});
    f.send({
      'event': 'group_people',
      'group': g1,
      'people': [
        {'aci': 'ada', 'demux': 1, 'muted': false, 'video': false, 'presenting': false},
        {'aci': 'grace', 'demux': 2, 'muted': true, 'video': false, 'presenting': false},
        {'aci': 'grace', 'demux': 3, 'muted': true, 'video': false, 'presenting': false},
        {'aci': 'linus', 'demux': 4, 'muted': true},
        {'aci': 'linus', 'demux': 5, 'muted': false},
      ],
    });
    expect(c.people.map((p) => '${p['aci']} ${p['muted']}').toList(), ['ada false', 'grace true', 'linus false']);
    final got = <String>[];
    c.reactions.listen((r) => got.add('${r['aci']} ${r['value']}'));
    f.send({
      'event': 'reactions',
      'group': g1,
      'reactions': [
        {'aci': 'ada', 'value': '🎉'},
      ],
    });
    f.send({
      'event': 'reactions',
      'group': other,
      'reactions': [
        {'aci': 'x', 'value': '👍'},
      ],
    });
    await Future<void>.delayed(Duration.zero);
    expect(got, ['ada 🎉']);
    await c.react('👏');
    expect(f.asked.last, 'react 👏');
    await c.hangup();
    expect(f.asked.last, 'leave');
    f.send({'event': 'group', 'group': g1, 'phase': 'left'});
    expect((c.inGroup, c.active, c.people.length), (false, false, 0));
    c.dispose();
  });

  test('a stage: the audience comes in muted, raises a hand, is asked up; moderators keep it quiet', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    await c.join(s1, title: 'Town hall', stage: true, speakers: ['ada'], moderator: false);
    expect((c.audience, c.muted, f.asked.last), (true, true, 'join $s1 muted'));
    await expectLater(c.toggleMute(), throwsA(isA<CallError>()), reason: 'listeners can’t unmute');
    expect(c.muted, isTrue);
    await c.toggleHand();
    expect(f.asked.last, 'hand true');
    f.send({
      'event': 'raised_hands',
      'group': s1,
      'hands': ['grace', 'me'],
    });
    expect(c.hands, ['grace', 'me']);
    // A moderator invites us up: the hand comes down; we may unmute.
    c.stageChanged(['ada', 'me'], moderator: false);
    expect((c.audience, f.asked.last), (false, 'hand false'));
    f.send({
      'event': 'raised_hands',
      'group': s1,
      'hands': ['grace'],
    });
    await c.toggleMute();
    expect(c.muted, isFalse);
    // Back to the audience: the microphone goes off.
    c.stageChanged(['ada'], moderator: false);
    expect((c.muted, f.asked.last), (true, 'mute true'));
    // Someone mutes us (a moderator's app): we say who.
    c.stageChanged(['ada', 'me'], moderator: true);
    await c.toggleMute();
    final by = <String>[];
    c.mutedBy.listen(by.add);
    f.send({'event': 'muted_by', 'group': s1, 'by': 'ada'});
    await Future<void>.delayed(Duration.zero);
    expect(c.muted, isTrue);
    expect(by, ['ada']);
    // As a moderator: unmuted listeners are asked to mute, once a while.
    f.asked.clear();
    for (var i = 0; i < 2; i++) {
      f.send({
        'event': 'group_people',
        'group': s1,
        'people': [
          {'aci': 'ada', 'muted': false},
          {'aci': 'linus', 'muted': false},
          {'aci': 'grace', 'muted': true},
        ],
      });
    }
    expect(f.asked, ['remote mute linus']);
    // He mutes, then unmutes again: asked again straight away.
    for (final m in [true, false]) {
      f.send({
        'event': 'group_people',
        'group': s1,
        'people': [
          {'aci': 'linus', 'muted': m},
        ],
      });
    }
    expect(f.asked, ['remote mute linus', 'remote mute linus']);
    c.dispose();
  });

  test('who\'s talking: the speaking set, muted people not shown talking, cleared on leaving', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    await c.join(g1, title: 'Lounge');
    f.send({'event': 'group', 'group': g1, 'phase': 'joined'});
    f.send({
      'event': 'group_people',
      'group': g1,
      'people': [
        {'aci': 'ada', 'muted': false},
        {'aci': 'grace', 'muted': true},
      ],
    });
    // Another call's levels don't count.
    f.send({
      'event': 'speaking',
      'group': other,
      'who': ['ada']
    });
    expect(c.speaking, isEmpty);
    f.send({
      'event': 'speaking',
      'group': g1,
      'who': ['ada', 'me', 'grace']
    });
    // Grace is muted: her last sound doesn't show her talking (core's
    // speaking_now).
    expect(c.speaking, {'ada', 'me'});
    expect(c.talking('ada'), isTrue);
    expect(c.talking('grace', muted: true), isFalse);
    f.send({
      'event': 'speaking',
      'group': g1,
      'who': ['me']
    });
    expect((c.talking('ada'), c.talking('me')), (false, true));
    f.send({'event': 'group', 'group': g1, 'phase': 'left'});
    expect(c.speaking, isEmpty);
    c.dispose();
  });

  test('starting a Signal group\'s call with "Ring members": rings once joined', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    await c.join(fam, title: 'Family', ring: true);
    expect(f.asked, ['join $fam']);
    f.send({'event': 'group', 'group': fam, 'phase': 'joining'});
    expect(f.asked, ['join $fam'], reason: 'not before we are in');
    f.send({'event': 'group', 'group': fam, 'phase': 'joined'});
    f.send({'event': 'group', 'group': fam, 'phase': 'reconnecting'});
    f.send({'event': 'group', 'group': fam, 'phase': 'joined'});
    expect(f.asked, ['join $fam', 'ring group'], reason: 'once');
    f.send({'event': 'group', 'group': fam, 'phase': 'left'});
    // Without the switch: no ring.
    await c.join(fam, title: 'Family');
    f.send({'event': 'group', 'group': fam, 'phase': 'joined'});
    expect(f.asked.where((a) => a == 'ring group').length, 1);
    c.dispose();
  });

  test('a group call rings us: shown and ringing, then over (declined, answered elsewhere, joined, timed out)', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    final shown = <GroupRing>[];
    c.groupRings.listen(shown.add);
    Map<String, dynamic> ring(String id, String update, {String from = 'linus', String? group}) =>
        {'event': 'group_ring', 'group': group ?? fam, 'ring': id, 'from': from, 'update': update};

    // Decline: RingRTC is told, the ringing stops.
    f.send(ring('-5', 'requested'));
    await Future<void>.delayed(Duration.zero);
    expect((c.groupRing?.from, c.groupRing?.ring, shown.length), ('linus', '-5', 1));
    expect(f.alerts, [true]);
    await c.declineRing();
    expect((c.groupRing, f.asked.last, f.alerts.last), (null, 'decline $fam -5', false));

    // Answered on another device of ours: gone. Another ring's update: not.
    f.send(ring('6', 'requested'));
    f.send(ring('7', 'cancelled'));
    expect(c.groupRing?.ring, '6');
    f.send(ring('6', 'acceptedelsewhere'));
    expect((c.groupRing, f.alerts.last), (null, false));

    // Our own ring: nothing shows.
    f.send(ring('8', 'requested', from: 'me'));
    expect(c.groupRing, isNull);

    // Joining its call answers it.
    f.send(ring('9', 'requested'));
    await c.join(fam, title: 'Family');
    expect((c.groupRing, f.alerts.last), (null, false));
    // In a call, another rings: it shows, as on Discord and the desktop
    // (joining it switches); a ring for the call we're in doesn't.
    f.send(ring('10', 'requested', group: other));
    expect((c.groupRing?.ring, f.alerts.last), ('10', true));
    f.send(ring('11', 'requested'));
    expect(c.groupRing?.ring, '10');
    f.asked.clear();
    await c.join(other, title: 'Other');
    expect(c.groupRing, isNull);
    expect(f.asked, ['leave'], reason: 'the old call first');
    f.send({'event': 'group', 'group': fam, 'phase': 'left'});
    expect((c.group, f.asked.last), (other, 'join $other'));
    c.dispose();
  });

  test('rings from someone blocked never show; Do Not Disturb rings silently', () async {
    final f = FakeCalls();
    final c = CallController(f)
      ..me = 'me'
      ..blocked = {'eve'};
    final shown = <GroupRing>[];
    c.groupRings.listen(shown.add);
    f.send({'event': 'group_ring', 'group': fam, 'ring': '1', 'from': 'eve', 'update': 'requested'});
    await Future<void>.delayed(Duration.zero);
    expect(c.groupRing, isNull);
    expect((shown.length, f.alerts.length), (0, 0));
    c.dnd = true;
    f.send({'event': 'group_ring', 'group': fam, 'ring': '2', 'from': 'ada', 'update': 'requested'});
    await Future<void>.delayed(Duration.zero);
    expect((c.groupRing?.ring, shown.length, c.alerting), ('2', 1, false));
    expect(f.alerts, isEmpty, reason: 'shown, not rung');
    c.dnd = false;
    c.dispose();
  });

  test('a group ring the notification profile holds back never shows; what follows keeps its order', () async {
    final f = FakeCalls();
    final asked = <String>[];
    var let = false;
    final answers = <Completer<bool>>[];
    final c = CallController(f)
      ..me = 'me'
      ..mayRing = (g) {
        asked.add(g);
        answers.add(Completer<bool>());
        return answers.last.future;
      };
    Map<String, dynamic> ring(String id, String update) => {'event': 'group_ring', 'group': fam, 'ring': id, 'from': 'ada', 'update': update};
    Future<void> said() async {
      await Future<void>.delayed(Duration.zero);
      answers.last.complete(let);
      await Future<void>.delayed(Duration.zero);
    }

    f.send(ring('1', 'requested'));
    await said();
    expect((asked.single, c.groupRing, f.alerts.length), (fam, null, 0));
    let = true;
    f.send(ring('2', 'requested'));
    await said();
    expect((c.groupRing?.ring, f.alerts.last), ('2', true));
    // Over before core has answered: it's asked, shown and gone, not left.
    f.send(ring('2', 'cancelled'));
    f.send(ring('3', 'requested'));
    f.send(ring('3', 'cancelled'));
    await said();
    expect((asked.length, c.groupRing, f.alerts.last), (3, null, false));
    c.dispose();
  });

  test('one call at a time, as Signal: a 1:1 call during a group call is turned away busy', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    var rang = 0;
    c.rings.listen((_) => rang++);
    await c.join(fam, title: 'Family');
    f.send({'event': 'group', 'group': fam, 'phase': 'joined'});
    f.send({'event': 'phase', 'peer': 'ada', 'call': '18446744073709551610', 'phase': 'incoming', 'video': false});
    await Future<void>.delayed(Duration.zero);
    expect(f.asked.last, 'busy ada 18446744073709551610', reason: 'call ids past 2^63 stay whole');
    expect((c.inDirect, c.ringingUs, rang, f.alerts.length, c.inGroup), (false, false, 0, 0, true));
    // Placing one meanwhile: refused, from core.
    await expectLater(c.call('ada'), throwsA(predicate((e) => '$e' == "You're already in a call.")));
    // Hang up leaves the group call.
    await c.hangup();
    expect(f.asked.last, 'leave');
    c.dispose();
  });

  test('a 1:1 call ringing: the ringtone and its screen; on Do Not Disturb, the screen only', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    var rang = 0;
    c.rings.listen((_) => rang++);
    f.send({'event': 'phase', 'peer': 'ada', 'call': '3', 'phase': 'incoming', 'video': true});
    await Future<void>.delayed(Duration.zero);
    expect((rang, f.alerts.last, c.ringNotice, c.directStatus), (1, true, 'incoming', "Incoming video call · you'll answer with voice"));
    // Mute isn't ours before answering.
    await c.toggleMute();
    expect(f.asked.where((a) => a.startsWith('mute')), isEmpty);
    await c.hangup();
    f.send({'event': 'phase', 'peer': 'ada', 'call': '3', 'phase': 'ended', 'reason': 'LocalHangup'});
    expect((c.showing, f.alerts.last), (false, false), reason: 'declined: it just goes');
    c.dnd = true;
    f.send({'event': 'phase', 'peer': 'bo', 'call': '4', 'phase': 'incoming', 'video': false});
    await Future<void>.delayed(Duration.zero);
    expect((rang, f.alerts.length, c.ringNotice, c.ringingUs), (2, 2, null, true));
    c.dnd = false;
    c.dispose();
  });

  test('a 1:1 call rings over a group ring: its screen first; declined, the group ring is back', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    final shown = <GroupRing>[];
    c.groupRings.listen(shown.add);
    f.send({'event': 'group_ring', 'group': fam, 'ring': '5', 'from': 'linus', 'update': 'requested'});
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'incoming', 'video': false});
    expect((c.groupRing, c.ringingUs, c.ringNotice), (null, true, 'incoming'));
    await c.hangup();
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'ended', 'reason': 'LocalHangup'});
    await Future<void>.delayed(Duration.zero);
    expect((c.groupRing?.ring, shown.length, c.ringNotice, f.alerts.last), ('5', 2, 'ring', true));
    // Answering a 1:1 call lets the group's ring go.
    f.send({'event': 'phase', 'peer': 'ada', 'call': '10', 'phase': 'incoming', 'video': false});
    await c.accept();
    expect((f.asked.last, c.groupRing, f.alerts.last), ('accept 10', null, false));
    expect(c.directStatus, 'Connecting…');
    c.dispose();
  });

  test('a 1:1 call: Connected and its clock; why it ended, for a moment (longer for bad news)', () async {
    final f = FakeCalls();
    var t = DateTime(2026, 12, 20, 12);
    final c = CallController(f)
      ..me = 'me'
      ..now = (() => t)
      ..nameOf = ((a) => 'Grace');
    await c.call('grace', title: 'Grace');
    expect(c.directStatus, 'Calling…');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '2', 'phase': 'outgoing'});
    f.send({'event': 'phase', 'peer': 'grace', 'call': '2', 'phase': 'connected'});
    t = t.add(const Duration(seconds: 62));
    expect(c.directStatus, 'Connected · 1:02');
    await c.toggleMute();
    expect((f.asked.last, c.muted), ('mute true', true));
    await c.hangup();
    f.send({'event': 'phase', 'peer': 'grace', 'call': '2', 'phase': 'ended', 'reason': 'LocalHangup'});
    expect((c.phase, c.directStatus), ('ended', 'Call ended'));
    t = t.add(const Duration(milliseconds: 1999));
    c.tick();
    expect(c.showing, isTrue);
    t = t.add(const Duration(milliseconds: 1));
    c.tick();
    expect(c.showing, isFalse);
    // Busy: said for longer.
    await c.call('grace');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '3', 'phase': 'outgoing'});
    f.send({'event': 'phase', 'peer': 'grace', 'call': '3', 'phase': 'ended', 'reason': 'RemoteBusy'});
    expect(c.directStatus, 'Grace is on another call');
    t = t.add(const Duration(seconds: 4));
    c.tick();
    expect(c.showing, isTrue);
    t = t.add(const Duration(seconds: 1));
    c.tick();
    expect(c.showing, isFalse);
    // The engine can't place it: why, on the call's screen too.
    f.placeFails = 'no keys for Grace';
    await expectLater(c.call('grace'), throwsA(isA<CallError>()));
    expect(c.directStatus, "Couldn't call: no keys for Grace");
    c.dispose();
  });

  test('a group ring stops after a minute', () async {
    final f = FakeCalls();
    var t = DateTime(2026, 12, 20, 12);
    final c = CallController(f)
      ..me = 'me'
      ..now = (() => t);
    f.send({'event': 'group_ring', 'group': fam, 'ring': '1', 'from': 'linus', 'update': 'requested'});
    t = t.add(const Duration(seconds: 59));
    c.tick();
    expect(c.groupRing, isNotNull);
    t = t.add(const Duration(seconds: 2));
    c.tick();
    expect(c.groupRing, isNull);
    expect(f.alerts, [true, false]);
    c.dispose();
  });

  test('video in a 1:1 call: theirs (and their screen), our camera, flipped, off when it ends', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    await c.call('grace');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'outgoing'});
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'connected'});
    f.send({'event': 'remote_video', 'peer': 'someone else', 'on': true});
    expect(c.remoteVideo, isFalse);
    f.send({'event': 'remote_video', 'peer': 'grace', 'on': true});
    f.send({'event': 'remote_sharing_screen', 'peer': 'grace', 'on': true});
    expect((c.remoteVideo, c.remoteScreen), (true, true));
    f.send({'event': 'remote_video', 'peer': 'grace', 'on': false});
    expect((c.remoteVideo, c.remoteScreen), (false, false));
    await c.toggleCamera();
    expect((c.cameraOn, c.sendingVideo, c.frontCamera), (true, true, true));
    await c.flipCamera();
    expect(c.frontCamera, isFalse);
    // The screen instead: the camera goes off; turned down, nothing changes.
    f.screenOk = false;
    await c.toggleScreen();
    expect((c.cameraOn, c.screenOn), (true, false));
    f.screenOk = true;
    await c.toggleScreen();
    expect((c.cameraOn, c.screenOn), (false, true));
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'ended', 'reason': 'RemoteHangup'});
    expect((c.sendingVideo, c.frontCamera), (false, true));
    expect(f.asked.last, 'video false', reason: 'our video stops with the call');
    // Not possible yet (iOS before the call is up): says so, stays off.
    f.cameraOk = false;
    await expectLater(c.toggleCamera(), throwsA(isA<CallError>()));
    expect(c.cameraOn, isFalse);
    f.cameraOk = true;
    // No camera (permission): says so, stays off.
    f.noCamera = true;
    await expectLater(c.toggleCamera(), throwsA(isA<CallError>()));
    expect(c.cameraOn, isFalse);
    c.dispose();
  });

  test('group video: one entry per person, the presenter big, the video asked for', () async {
    // One entry each (core's people_of), as the call's people.
    final f0 = FakeCalls();
    final c0 = CallController(f0)..me = 'me';
    await c0.join(g1);
    f0.send({
      'event': 'group_people',
      'group': g1,
      'people': [
        {'aci': 'ada', 'demux': 1, 'muted': false, 'video': true, 'presenting': false},
        {'aci': 'grace', 'demux': 2, 'muted': true, 'video': false, 'presenting': false},
        // Grace's other device shares her screen.
        {'aci': 'grace', 'demux': 3, 'muted': true, 'video': true, 'presenting': true},
        {'aci': 'linus', 'demux': 4, 'muted': false, 'video': false, 'presenting': false},
      ],
    });
    final people = c0.people;
    c0.dispose();
    expect(people.map((p) => '${p['aci']} ${p['demux']} ${p['video']} ${p['presenting']} ${p['muted']}').toList(),
        ['ada 1 true false false', 'grace 3 true true true', 'linus 4 false false false']);
    final everyone = [
      {'aci': 'me', 'muted': false, 'video': true, 'presenting': false},
      ...people,
    ];
    // Grace presents: her screen big, everyone in the strip.
    final l = tileLayout(everyone, me: 'me');
    expect(l.presenter?['aci'], 'grace');
    expect(l.tiles.length, 4);
    expect(videoRequests(l, me: 'me', tile: const Size(150, 158), strip: const Size(112, 128), dpr: 2), [
      {'demux': 3, 'width': 1920, 'height': 1080},
      {'demux': 1, 'width': 224, 'height': 256},
    ]);
    // Nobody presenting (our own share doesn't go big for us): a grid.
    final grid = tileLayout([
      {'aci': 'me', 'video': true, 'presenting': true},
      people[0],
      people[2],
    ], me: 'me');
    expect(grid.presenter, isNull);
    expect(videoRequests(grid, me: 'me', tile: const Size(150, 158), strip: const Size(112, 128), dpr: 2), [
      {'demux': 1, 'width': 300, 'height': 316},
    ]);

    // The controller asks once per change, and only in a call.
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    c.wantVideo([
      {'demux': 1, 'width': 10, 'height': 10}
    ], 0);
    expect(f.requests, isEmpty);
    await c.join(g1);
    f.send({'event': 'group', 'group': g1, 'phase': 'joined'});
    for (var i = 0; i < 2; i++) {
      c.wantVideo([
        {'demux': 1, 'width': 10, 'height': 10}
      ], 0);
    }
    c.wantVideo([], 0);
    expect(f.requests.length, 2);
    c.dispose();
  });

  test('iPhone\'s screen share: the sheet asks; the broadcast starts and stops it', () async {
    final f = FakeCalls()..later = true;
    final c = CallController(f)..me = 'me';
    await c.call('grace');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'outgoing'});
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'connected'});
    await c.toggleCamera();
    // Share Screen only shows the sheet: nothing changes yet, the camera stays.
    await c.toggleScreen();
    expect(f.asked.last, 'video true screen');
    expect((c.cameraOn, c.screenOn), (true, false));
    // The broadcast starts: our screen takes the camera's place.
    f.events$.add({'type': 'call_ui', 'action': 'screen_started'});
    expect((c.cameraOn, c.screenOn, c.sendingVideo), (false, true, true));
    // Stopped from iOS (the status bar, Control Center): off.
    f.events$.add({'type': 'call_ui', 'action': 'video_stopped'});
    expect((c.screenOn, c.sendingVideo), (false, false));
    // Again, then Stop in the call.
    await c.toggleScreen();
    f.events$.add({'type': 'call_ui', 'action': 'screen_started'});
    expect(c.screenOn, isTrue);
    await c.toggleScreen();
    expect((c.screenOn, f.asked.last), (false, 'video false screen'));
    // The call ends while sharing: off, and the native side is told.
    await c.toggleScreen();
    f.events$.add({'type': 'call_ui', 'action': 'screen_started'});
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'ended', 'reason': 'RemoteHangup'});
    expect((c.screenOn, f.asked.last), (false, 'video false'));
    c.dispose();
  });

  test('a screen share that starts out of place is stopped again', () async {
    final f = FakeCalls()..later = true;
    final c = CallController(f)..me = 'me';
    // No call.
    f.events$.add({'type': 'call_ui', 'action': 'screen_started'});
    expect(c.screenOn, isFalse);
    expect(f.asked, ['video false screen']);
    // A stage's listener.
    await c.join(s1, stage: true, speakers: ['ada']);
    f.send({'event': 'group', 'group': s1, 'phase': 'joined'});
    f.asked.clear();
    f.events$.add({'type': 'call_ui', 'action': 'screen_started'});
    expect(c.screenOn, isFalse);
    expect(f.asked, ['video false screen']);
    c.dispose();
  });

  test('a stage\'s audience shares no video', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    await c.join(s1, stage: true, speakers: ['ada']);
    f.send({'event': 'group', 'group': s1, 'phase': 'joined'});
    await expectLater(c.toggleCamera(), throwsA(isA<CallError>()));
    await expectLater(c.toggleScreen(), throwsA(isA<CallError>()));
    expect(c.sendingVideo, isFalse);
    c.dispose();
  });

  test('a call link: joined by its room', () async {
    final f = FakeCalls();
    final c = CallController(f);
    await c.joinLink('https://signal.link/call/#key=abcd', title: 'Book club');
    expect((c.group, c.link, f.asked.last), (room1, 'https://signal.link/call/#key=abcd', 'link https://signal.link/call/#key=abcd'));
    f.send({'event': 'group', 'group': room1, 'phase': 'joined'});
    expect(c.groupPhase, 'joined');
    c.dispose();
  });

  test('a call link while a 1:1 call only rings us: declined, and joined', () async {
    final f = FakeCalls();
    final c = CallController(f);
    f.send({'event': 'phase', 'peer': 'grace', 'call': '7', 'phase': 'incoming', 'video': false});
    expect(c.ringingUs, isTrue);
    await c.joinLink('https://signal.link/call/#key=abcd');
    expect((c.group, c.inDirect), (room1, false));
    expect(f.asked, ['hangup', 'link https://signal.link/call/#key=abcd']);
    // In it: another link says to leave first.
    await expectLater(c.joinLink('https://signal.link/call/#key=efgh'), throwsA(predicate((e) => '$e' == "Leave the call you're in first.")));
    c.dispose();
  });

  test('no calls here: says why', () async {
    final c = CallController(const UnavailableCallService('Calls on iPhone are coming soon.'));
    await expectLater(c.call('grace'), throwsA(predicate((e) => '$e' == 'Calls on iPhone are coming soon.')));
    expect(c.active, isFalse);
    c.dispose();
  });

  test('reactions in our own video: a connected 1:1 call, with our camera or screen on', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    await c.call('grace');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'outgoing'});
    expect(c.canVideoReact, isFalse, reason: 'not connected yet');
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'connected'});
    expect(c.canVideoReact, isTrue);
    // Camera and screen off: says what to do, sends nothing.
    await expectLater(c.videoReact('👍'), throwsA(predicate((e) => '$e' == 'Turn on your camera to send reactions.' && c.videoReactHint == '$e')));
    expect(f.asked.where((a) => a.startsWith('video react')), isEmpty);
    await c.toggleCamera();
    await c.videoReact('👍');
    expect(f.asked.last, 'video react 👍');
    // The screen counts too.
    await c.toggleScreen();
    await c.videoReact('🎉');
    expect(f.asked.last, 'video react 🎉');
    // Not drawn (no picture for it): says so.
    f.drew = false;
    await expectLater(c.videoReact('👏'), throwsA(isA<CallError>()));
    // Where it isn't drawn natively (desktop builds of the app): no button for it.
    f.drawsReactions = false;
    expect(c.canVideoReact, isFalse);
    f.drawsReactions = true;
    f.send({'event': 'phase', 'peer': 'grace', 'call': '1', 'phase': 'ended', 'reason': 'RemoteHangup'});
    expect(c.canVideoReact, isFalse, reason: 'over');
    c.dispose();
  });

  test('a group call\'s reactions stay RingRTC\'s (Signal\'s apps show them), not drawn into video', () async {
    final f = FakeCalls();
    final c = CallController(f)..me = 'me';
    await c.join(g1, title: 'Family');
    f.send({'event': 'group', 'group': g1, 'phase': 'joined'});
    await c.toggleCamera();
    expect(c.canVideoReact, isFalse);
    await c.react('👍');
    expect(f.asked.last, 'react 👍');
    c.dispose();
  });

  test('every reaction on the bar has its picture bundled', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    for (final r in callReactions) {
      final png = await twemojiPng(r);
      expect(png, isNotNull, reason: r);
      expect(png!.sublist(1, 4), 'PNG'.codeUnits, reason: r);
    }
    expect(await twemojiPng('not an emoji'), isNull);
  });
}
