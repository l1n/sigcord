// Looking into groups' calls (who's there) asks Signal's call server each
// time: every 30 s while it answers, less often while it fails (as the
// desktop does, both by core's peek_wait). A failed look on the phone's
// RingRTC is a failure, not an empty call. Against a stand-in for the
// calls plugin; no call is made.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/peeks.dart';

class _Guild extends Fake implements Guild {
  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'group_call_auth') {
      return {
        'sfu_url': 'https://sfu.invalid',
        'members': [
          {'aci': 'me'},
        ],
      };
    }
    throw UnimplementedError(method);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('looks every 30 s; failing ones wait longer each time, till one answers', () {
    var now = DateTime.utc(2026, 12, 20);
    final p = PeekPacer(now: () => now);
    void later(int secs) => now = now.add(Duration(seconds: secs));
    const g = 'group';
    expect(p.take(g), isTrue);
    p.answered(g, ok: true);
    later(29);
    expect(p.take(g), isFalse);
    expect(p.take(g, force: true), isTrue, reason: 'forced: at once, while it answers');
    p.answered(g, ok: false);
    later(59);
    expect(p.take(g, force: true), isFalse, reason: 'failing: not even forced');
    later(1);
    expect(p.take(g), isTrue, reason: 'a minute after one failure');
    p.answered(g, ok: false);
    later(119);
    expect(p.take(g), isFalse);
    later(1);
    expect(p.take(g), isTrue, reason: 'two minutes after two');
    expect(p.take('another'), isTrue, reason: 'each group its own');
    p.answered(g, ok: true);
    later(30);
    expect(p.take(g), isTrue, reason: 'answered: every 30 s again');
  });

  test('ten minutes at most between looks that keep failing', () {
    var now = DateTime.utc(2026, 12, 20);
    final p = PeekPacer(now: () => now);
    p.take('g');
    for (var i = 0; i < 68; i++) {
      p.answered('g', ok: false);
    }
    now = now.add(const Duration(minutes: 10) - const Duration(seconds: 1));
    expect(p.take('g'), isFalse);
    now = now.add(const Duration(seconds: 1));
    expect(p.take('g'), isTrue);
  });

  testWidgets('the phone’s RingRTC: a look that failed throws, not an empty call', (tester) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    String? answer;
    messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), (call) async {
      return switch (call.method) {
        'peekGroup' => answer == null ? null : [answer],
        _ => null,
      };
    });
    messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), MockStreamHandler.inline(onListen: (_, __) {}));
    addTearDown(() {
      messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), null);
      messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), null);
    });
    final s = RingRtcCallService(_Guild());
    addTearDown(s.dispose);
    await expectLater(s.peekGroup('g'), throwsA(isA<CallError>()));
    answer = 'ada';
    expect(await s.peekGroup('g'), ['ada']);
  });
}
