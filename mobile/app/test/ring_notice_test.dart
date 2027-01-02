// A ring's system notification on Android (Background.kt): one for each
// ring, by core's key, never posted again for a ring that's over or said
// twice, and gone when the account closes. And the phone's RingRTC path,
// where a call id past 2^63 once dropped the call's end: the ring stayed
// up, and Android posted it again and again for hours. Against fakes: a
// fake session, the calls plugin's channels mocked; no call is made.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore;

/// A session with nothing in it; its changes are what the test says, and
/// the calls it's told to write in their chats are kept.
class _Guild extends Fake implements Guild {
  final logged = <Map<String, dynamic>>[];
  final changes$ = StreamController<Map<String, dynamic>>.broadcast(sync: true);
  @override
  Stream<Map<String, dynamic>> get changes => changes$.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'call_log') logged.add(params);
    return method == 'messages' ? <dynamic>[] : null;
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
}

/// Past 2^63, as half of Signal's call ids are.
const big = '17008902187523795001';

/// A Signal group's id, as core reads them (32 bytes, base64).
final fam = base64Encode(List<int>.filled(32, 3));

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  const background = MethodChannel('signal_guilds/background');

  test('one notification for each ring: posted once, cleared when over, never again for the same ring', () async {
    final messenger = binding.defaultBinaryMessenger;
    final rings = <Map<Object?, Object?>>[];
    messenger.setMockMethodCallHandler(background, (call) async {
      if (call.method == 'ring') rings.add(call.arguments as Map<Object?, Object?>);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(background, null));
    final g = _Guild();
    final store = GuildStore(g, demo: true);
    Future<void> say(Map<String, dynamic> e) async {
      g.changes$.add({'type': 'call', ...e});
      await Future<void>.delayed(Duration.zero);
    }

    Map<String, dynamic> phase(String p) => {'event': 'phase', 'peer': 'ada', 'call': big, 'phase': p, 'video': false, 'reason': 'RemoteHangup'};

    await say(phase('incoming'));
    expect(rings, hasLength(1));
    expect(rings.single['key'], 'call-$big');
    expect(rings.single['until'], isA<int>());
    // Said again while it rings: the same notification, not posted again.
    await say(phase('incoming'));
    expect(rings, hasLength(1));
    await say(phase('ended'));
    expect(rings.last, isEmpty, reason: 'over: taken down');
    // The same call said once more, after it's over: it rang once.
    await say(phase('incoming'));
    expect((rings.length, store.calls.ringingUs), (2, false));

    // A group's ring, said twice: one notification.
    final ring = {'event': 'group_ring', 'group': fam, 'ring': '7', 'from': 'bo', 'update': 'requested'};
    await say(ring);
    await say(ring);
    await Future<void>.delayed(const Duration(milliseconds: 10));
    expect(rings.where((r) => r['key'] == 'ring-$fam-7'), hasLength(1));
    // The account closes with it up: it goes.
    store.dispose();
    expect(rings.last, isEmpty);
  });

  testWidgets('the phone’s RingRTC: a call id past 2^63 rings, and its end takes the ring down and is written in their chat', (tester) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    MockStreamHandlerEventSink? native;
    messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), MockStreamHandler.inline(onListen: (_, sink) {
      native = sink;
    }));
    messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), (call) async => switch (call.method) {
          'canDeafen' => false,
          _ => null,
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

    say({'event': 'phase', 'peer': 'ada', 'call': big, 'phase': 'incoming', 'video': false});
    await tester.pumpAndSettle();
    expect((c.ringingUs, c.ringNotice, c.ringNoticeKey?.key), (true, 'incoming', 'call-$big'));
    // Android's engine names the call it ended.
    say({'event': 'phase', 'peer': 'ada', 'call': big, 'phase': 'ended', 'reason': 'RemoteHangup'});
    await tester.pumpAndSettle();
    expect((c.ringingUs, c.ringNotice, c.ringNoticeKey), (false, null, null), reason: 'the end reached the call state');
    // Its line in the chat, which says it was missed (core's log_call).
    expect([for (final l in g.logged) (l['peer'], l['call'], l['outgoing'], l['accepted'])], [('ada', big, false, false)]);
  });
}
