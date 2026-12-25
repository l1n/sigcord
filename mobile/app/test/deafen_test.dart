import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/call_ui.dart' show micButtons;
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/native.dart' show Guild;

/// A call engine that records what it's asked; [deafens]: it can silence a
/// call (the demo, both phones' RingRTC), or not.
class _Engine extends CallService {
  _Engine({this.deafens = true});
  final bool deafens;
  final events$ = StreamController<Map<String, dynamic>>.broadcast(sync: true);
  final asked = <String>[];

  @override
  Stream<Map<String, dynamic>> get events => events$.stream;
  void send(Map<String, dynamic> e) => events$.add({'type': 'call', ...e});

  @override
  bool get canDeafen => deafens;
  @override
  Future<void> setDeafened(bool deafened) async => asked.add('deafen $deafened');
  @override
  Future<void> setMuted(bool muted) async => asked.add('mute $muted');
  @override
  Future<void> joinGroup(String group, {String? title, bool muted = false}) async => asked.add('join $group${muted ? ' muted' : ''}');
  @override
  Future<void> place(String peer, {String? title}) async => asked.add('place $peer');
  @override
  Future<void> accept(String call, {String? title}) async {}
  @override
  Future<void> hangup() async {}
  @override
  Future<bool> setSpeaker(bool on) async => on;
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
  Future<Map<String, dynamic>> createLink(String name) async => const {};
  @override
  Future<Map<String, dynamic>> askLink(String link, {String? admin, Map<String, dynamic>? change}) async => const {};
  @override
  Future<String> linkRoom(String link) async => 'room';
  @override
  Future<void> joinLink(String link, {String? title, bool muted = false}) async {}
}

/// The soundboard, recording what it plays.
class _Sounds implements Soundboard {
  final played = <String>[];
  @override
  Guild get guild => throw UnimplementedError();
  @override
  List<Map<String, dynamic>> sounds = const [
    {'emoji': '🥁', 'name': 'Drum roll'},
  ];
  @override
  Future<void> load() async {}
  @override
  bool isSound(String value) => value == '🥁';
  @override
  Future<void> play(String emoji) async => played.add(emoji);
}

/// The session RingRtcCallService asks for keys and credentials: a group's
/// call credentials come when [auth] completes.
class _Guild extends Fake implements Guild {
  final auth = Completer<Map<String, dynamic>>();
  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) async =>
      method == 'group_call_auth' ? auth.future : throw UnimplementedError(method);
}

/// RingRtcCallService over a stand-in for the native calls plugin, which
/// records what it's asked ([canDeafen]: what it answers to canDeafen).
Future<(RingRtcCallService, _Guild, List<String>)> _ringRtc(WidgetTester tester, {bool canDeafen = true}) async {
  final asked = <String>[];
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), MockStreamHandler.inline(onListen: (_, __) {}));
  messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), (call) async {
    final args = call.arguments as Map?;
    switch (call.method) {
      case 'canDeafen':
        return canDeafen;
      case 'micPermission':
        return true;
      case 'begin':
        asked.add('begin ${args!['muted']}');
      case 'accept':
        asked.add('accept');
      case 'mute':
        asked.add('mute ${args!['on'] ?? args['muted']}');
      case 'deafen':
        asked.add('deafen ${args!['on']}');
      case 'joinGroup':
        asked.add('joinGroup ${args!['group']}');
    }
    return null;
  });
  addTearDown(() {
    messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), null);
    messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), null);
  });
  final g = _Guild();
  final s = RingRtcCallService(g);
  addTearDown(s.dispose);
  await s.start('me');
  return (s, g, asked);
}

/// Group ids as Signal's are (32 bytes, base64): core reads them.
final g1 = base64Encode(List<int>.filled(32, 1)), g2 = base64Encode(List<int>.filled(32, 2));

Future<(CallController, _Engine)> _inCall({bool deafens = true, Soundboard? sounds}) async {
  final f = _Engine(deafens: deafens);
  final c = CallController(f, sounds: sounds);
  c.me = 'me';
  await c.join(g1, title: 'Lounge');
  f.send({'event': 'group', 'group': g1, 'phase': 'joined'});
  f.asked.clear();
  return (c, f);
}

/// The round button labelled [label] (its circle: the label is under it).
Finder _button(String label) => find.ancestor(of: find.text(label), matching: find.byType(Column)).first;

/// Taps [label]'s round button.
Future<void> _press(WidgetTester tester, String label) async {
  final icon = find.descendant(of: _button(label), matching: find.byType(Icon));
  await tester.tap(icon);
  await tester.pump();
}

/// The call screen's Mute and Deafen, redrawn as the call changes.
Widget _buttons(CallController c, List<Object> errors) => MaterialApp(
      home: Scaffold(
        body: ListenableBuilder(
          listenable: c,
          builder: (_, __) => Row(children: micButtons(c, onError: errors.add)),
        ),
      ),
    );

void main() {
  group('MuteState, as core\'s', () {
    test('deafening mutes, and undeafening gives the microphone back', () {
      final s = MuteState();
      s.toggleDeafen();
      expect((s.deafened, s.micOff, s.muted), (true, true, false));
      s.toggleDeafen();
      expect((s.deafened, s.micOff), (false, false));
    });

    test('muted first stays muted after undeafening', () {
      final s = MuteState()..toggleMute();
      s.toggleDeafen();
      s.toggleDeafen();
      expect((s.deafened, s.micOff), (false, true));
    });

    test('unmuting while deafened undeafens too', () {
      for (final first in [false, true]) {
        final s = MuteState(muted: first)..toggleDeafen();
        s.toggleMute();
        expect((s.deafened, s.micOff), (false, false), reason: 'muted first: $first');
      }
    });

    test('the engine hears only what changed', () {
      final quiet = MuteState();
      final deaf = quiet.copy()..toggleDeafen();
      expect(quiet.changes(deaf), (true, true));
      expect(deaf.changes(quiet), (false, false));
      final muted = MuteState(muted: true);
      final both = muted.copy()..toggleDeafen();
      expect(muted.changes(both), (null, true));
      expect(both.changes(muted), (null, false));
    });
  });

  test('deafening in a call mutes the microphone; undeafening turns it back on', () async {
    final (c, f) = await _inCall();
    await c.toggleDeafen();
    expect((c.deafened, c.muted), (true, true));
    expect(f.asked, ['mute true', 'deafen true']);
    await c.toggleDeafen();
    expect((c.deafened, c.muted), (false, false));
    expect(f.asked, ['mute true', 'deafen true', 'mute false', 'deafen false']);
    c.dispose();
  });

  test('muted before deafening: only the hearing changes, and the mute holds', () async {
    final (c, f) = await _inCall();
    await c.toggleMute();
    await c.toggleDeafen();
    await c.toggleDeafen();
    expect((c.deafened, c.muted), (false, true));
    expect(f.asked, ['mute true', 'deafen true', 'deafen false']);
    c.dispose();
  });

  test('Mute while deafened undeafens and unmutes', () async {
    final (c, f) = await _inCall();
    await c.toggleDeafen();
    await c.toggleMute();
    expect((c.deafened, c.muted), (false, false));
    expect(f.asked, ['mute true', 'deafen true', 'mute false', 'deafen false']);
    c.dispose();
  });

  test('asked to mute while deafened: still muted after undeafening', () async {
    final (c, f) = await _inCall();
    await c.toggleDeafen();
    f.send({'event': 'muted_by', 'group': g1, 'by': 'ada'});
    expect(f.asked, ['mute true', 'deafen true'], reason: 'the microphone was off already');
    await c.toggleDeafen();
    expect((c.deafened, c.muted), (false, true));
    c.dispose();
  });

  test('deafened, the soundboard is silent; others still show talking', () async {
    final sounds = _Sounds();
    final (c, f) = await _inCall(sounds: sounds);
    f.send({'event': 'reactions', 'group': g1, 'reactions': [{'aci': 'ada', 'value': '🥁'}]});
    expect(sounds.played, ['🥁']);
    await c.toggleDeafen();
    f.send({'event': 'reactions', 'group': g1, 'reactions': [{'aci': 'ada', 'value': '🥁'}]});
    expect(sounds.played, ['🥁'], reason: 'not heard while deafened');
    f.send({'event': 'speaking', 'group': g1, 'who': ['ada']});
    expect(c.talking('ada'), isTrue);
    c.dispose();
  });

  test('each call starts heard', () async {
    final (c, f) = await _inCall();
    await c.toggleDeafen();
    f.send({'event': 'group', 'group': g1, 'phase': 'left'});
    expect((c.deafened, c.muted), (false, false));
    await c.join(g2);
    expect(c.deafened, isFalse);
    c.dispose();
  });

  test('an engine that can\'t deafen says so and changes nothing', () async {
    final (c, f) = await _inCall(deafens: false);
    await expectLater(c.toggleDeafen(), throwsA(isA<CallError>()));
    expect((c.deafened, c.muted), (false, false));
    expect(f.asked, isEmpty);
    c.dispose();
  });

  testWidgets('Deafen sits by Mute; deafened shows muted, and undeafening restores it', (tester) async {
    final (c, _) = await _inCall();
    final errors = <Object>[];
    await tester.pumpWidget(_buttons(c, errors));
    expect(find.text('Mute'), findsOneWidget);
    expect(find.text('Deafen'), findsOneWidget);
    expect(find.byIcon(Icons.headset_rounded), findsOneWidget);

    await _press(tester, 'Deafen');
    expect(find.text('Undeafen'), findsOneWidget);
    expect(find.text('Unmute'), findsOneWidget, reason: 'deafened is muted');
    expect(find.byIcon(Icons.headset_off_rounded), findsOneWidget);
    expect(find.byIcon(Icons.mic_off_rounded), findsOneWidget);

    await _press(tester, 'Undeafen');
    expect(find.text('Deafen'), findsOneWidget);
    expect(find.text('Mute'), findsOneWidget, reason: 'talking again');
    expect(errors, isEmpty);
    c.dispose();
  });

  testWidgets('muted, then deafened, then undeafened: still muted', (tester) async {
    final (c, _) = await _inCall();
    await tester.pumpWidget(_buttons(c, []));
    await _press(tester, 'Mute');
    expect(find.text('Unmute'), findsOneWidget);
    expect(find.text('Deafen'), findsOneWidget, reason: 'muted isn\'t deafened');
    await _press(tester, 'Deafen');
    expect(find.text('Unmute'), findsOneWidget);
    expect(find.text('Undeafen'), findsOneWidget);
    await _press(tester, 'Undeafen');
    expect(find.text('Unmute'), findsOneWidget, reason: 'the earlier mute comes back');
    expect(find.text('Deafen'), findsOneWidget);
    // Unmute while deafened: both off.
    await _press(tester, 'Deafen');
    await _press(tester, 'Unmute');
    expect(find.text('Mute'), findsOneWidget);
    expect(find.text('Deafen'), findsOneWidget);
    c.dispose();
  });

  testWidgets('RingRTC: each call we start starts afresh, and a Mute or Deafen during its set-up holds', (tester) async {
    final (s, g, asked) = await _ringRtc(tester);
    expect(s.canDeafen, isTrue);
    final joining = s.joinGroup('g1');
    await tester.pump();
    // Pressed while the call's credentials are on their way.
    await s.setMuted(true);
    await s.setDeafened(true);
    g.auth.complete({'sfu_url': 'https://sfu.example', 'members': <Object>[]});
    await joining;
    expect(asked, ['begin false', 'mute true', 'deafen true', 'joinGroup g1'], reason: 'the native side keeps it for the call it makes');
  });

  testWidgets('RingRTC: answering starts afresh; the audience joins muted', (tester) async {
    final (s, g, asked) = await _ringRtc(tester);
    await s.accept('7');
    g.auth.complete({'sfu_url': 'https://sfu.example', 'members': <Object>[]});
    await s.joinGroup('g1', muted: true);
    expect(asked, ['begin false', 'accept', 'begin true', 'joinGroup g1']);
  });

  testWidgets('RingRTC without Deafen: nothing said of it', (tester) async {
    final (s, g, asked) = await _ringRtc(tester, canDeafen: false);
    expect(s.canDeafen, isFalse);
    g.auth.complete({'sfu_url': 'https://sfu.example', 'members': <Object>[]});
    await s.joinGroup('g1');
    expect(asked, ['begin false', 'joinGroup g1']);
  });

  testWidgets('no Deafen where the engine can\'t silence a call', (tester) async {
    final (c, _) = await _inCall(deafens: false);
    await tester.pumpWidget(_buttons(c, []));
    expect(find.text('Mute'), findsOneWidget);
    expect(find.text('Deafen'), findsNothing);
    c.dispose();
  });
}
