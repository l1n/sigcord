import 'dart:isolate';

import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/worker.dart';

void _echo(SendPort out) {
  final inbox = ReceivePort();
  out.send(inbox.sendPort);
  inbox.listen((m) => out.send('$m back'));
}

void _noLibrary(SendPort out) => throw ArgumentError("Failed to lookup symbol 'sg_start'");

void _endsAtOnce(SendPort out) => Isolate.exit();

void main() {
  const soon = Timeout(Duration(seconds: 20));

  test('a worker answers', () async {
    final w = await Worker.start(_echo, name: 'echo');
    final answer = w.events.first;
    w.to.send('hello');
    expect(await answer, 'hello back');
    w.isolate.kill();
    w.from.close();
  }, timeout: soon);

  test('one that fails before it begins says why, and isn’t waited for', () async {
    await expectLater(Worker.start(_noLibrary, name: 'broken'),
        throwsA(isA<WorkerError>().having((e) => '$e', 'what a screen shows', contains("Failed to lookup symbol 'sg_start'"))));
  }, timeout: soon);

  test('nor is one that just ends', () async {
    await expectLater(Worker.start(_endsAtOnce, name: 'gone'), throwsA(isA<WorkerError>()));
  }, timeout: soon);
}
