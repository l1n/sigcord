// A 1:1 call coming in while a group call has us is turned away busy
// (docs/design/calls.md, One call at a time), and never by hanging up:
// the plugin's hangup (Calls.kt's and Calls.swift's RtcEngine.hangup)
// leaves the group call when there is one. The phone's RingRTC sends the
// busy through the bridge instead, as its native side does for its own;
// an engine with no way to say busy does nothing. Against fakes: a
// stand-in for the calls plugin and a fake session; no call is made.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/native.dart' show Guild;

/// The session RingRtcCallService asks: a group's call credentials, and
/// what it sends.
class _Guild extends Fake implements Guild {
  final sent = <Map<String, dynamic>>[];
  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) => callApart(method, params);
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'group_call_auth':
        return {
          'sfu_url': 'https://sfu.invalid',
          'members': [
            {'aci': 'me'},
            {'aci': 'grace'},
          ],
        };
      case 'call_signal_send':
        sent.add(params);
        return null;
      case 'call_log':
        return null;
    }
    throw UnimplementedError(method);
  }
}

/// An engine that doesn't say how to turn a call away busy: CallService's
/// own [busy]. It records what it's asked.
class _Plain extends CallService {
  final events$ = StreamController<Map<String, dynamic>>.broadcast(sync: true);
  final asked = <String>[];
  @override
  Stream<Map<String, dynamic>> get events => events$.stream;
  void send(Map<String, dynamic> e) => events$.add({'type': 'call', ...e});

  @override
  Future<void> place(String peer, {String? title}) async => asked.add('place $peer');
  @override
  Future<void> accept(String call, {String? title}) async => asked.add('accept $call');
  @override
  Future<void> hangup() async => asked.add('hangup');
  @override
  Future<void> setMuted(bool muted) async {}
  @override
  Future<bool> setSpeaker(bool on) async => on;
  @override
  Future<void> joinGroup(String group, {String? title, bool muted = false}) async => asked.add('join');
  @override
  Future<void> leaveGroup() async => asked.add('leave');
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

/// A Signal group's id, as core reads them (32 bytes, base64).
final fam = base64Encode(List<int>.filled(32, 3));

/// Past 2^63, as Signal's call ids can be: they stay whole.
const ada = 'ada', rung = '18446744073709551610';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('the phone’s RingRTC, in a group call: a 1:1 call is turned away busy, never hung up', (tester) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    MockStreamHandlerEventSink? native;
    final plugin = <String>[];
    final dropped = <Object?>[];
    messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), MockStreamHandler.inline(onListen: (_, sink) {
      native = sink;
    }));
    messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), (call) async {
      plugin.add(call.method);
      if (call.method == 'drop') dropped.add((call.arguments as Map)['call']);
      return switch (call.method) {
        'canDeafen' => false,
        'micPermission' => true,
        _ => null,
      };
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), null);
      messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), null);
    });
    final g = _Guild();
    final s = RingRtcCallService(g);
    addTearDown(s.dispose);
    await s.start('me');
    final c = CallController(s)..me = 'me';
    addTearDown(c.dispose);
    void say(Map<String, dynamic> e) => native!.success(jsonEncode({'type': 'call', ...e}));

    await c.join(fam, title: 'Family');
    say({'event': 'group', 'group': fam, 'phase': 'joined'});
    await tester.pumpAndSettle();
    expect((c.inGroup, plugin.contains('joinGroup')), (true, true));

    // Ada calls; the native side let it in (a race with the join, say).
    say({'event': 'phase', 'peer': ada, 'call': rung, 'phase': 'incoming', 'video': false});
    await tester.pumpAndSettle();
    expect(g.sent, [
      {
        'peer': ada,
        'signal': {'kind': 'busy', 'id': rung},
      }
    ], reason: 'the busy goes through the bridge, where core logs the missed call');
    expect(dropped, [rung], reason: 'the engine lets it go, or it would refuse the next call');
    expect(plugin, isNot(contains('hangup')), reason: 'the plugin’s hangup would leave the group call');
    expect((c.inGroup, c.inDirect, c.ringingUs), (true, false, false));
  });

  test('an engine with no way to say busy does nothing: no hangup, no leaving', () async {
    final f = _Plain();
    await f.busy(ada, rung);
    expect(f.asked, isEmpty);

    // And through the call state, in a group call.
    final c = CallController(f)..me = 'me';
    await c.join(fam, title: 'Family');
    f.send({'event': 'group', 'group': fam, 'phase': 'joined'});
    f.send({'event': 'phase', 'peer': ada, 'call': rung, 'phase': 'incoming', 'video': false});
    await Future<void>.delayed(Duration.zero);
    expect(f.asked, ['join'], reason: 'turned away, not hung up or left');
    expect((c.inGroup, c.ringingUs), (true, false));
    c.dispose();
  });
}
