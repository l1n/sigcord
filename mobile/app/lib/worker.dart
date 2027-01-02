// An isolate that answers messages, for the native library's slow calls.
// Its first message is the port it listens on; one that can't get that far
// (the library, or a function of it, isn't in the app) says why, where
// waiting for that message alone would wait for ever: on iPhones it did,
// behind a button that had only turned grey.

import 'dart:async';
import 'dart:isolate';

/// Why a worker never began.
class WorkerError implements Exception {
  WorkerError(this.why);
  final String why;
  // Not translated: the library that has the words may be what's missing.
  @override
  String toString() => "sigcord couldn't start: $why";
}

class Worker {
  Worker._(this.isolate, this.from, this.events, this.to);
  final Isolate isolate;

  /// To close when it's done with.
  final ReceivePort from;

  /// What it sends after its port, to whoever listens then.
  final Stream<dynamic> events;
  final SendPort to;

  /// Starts [entry], which sends its port before anything else.
  static Future<Worker> start(void Function(SendPort) entry, {required String name}) async {
    final from = ReceivePort();
    final ended = ReceivePort();
    final port = Completer<SendPort>();
    // Its error ([what, where]) comes before its end (null).
    // Not translated: the system's reason, or none.
    ended.listen((m) {
      if (!port.isCompleted) port.completeError(WorkerError(m is List && m.isNotEmpty ? '${m.first}' : '$name ended'));
    });
    final events = from.asBroadcastStream();
    final first = events.listen((m) {
      if (!port.isCompleted) port.complete(m as SendPort);
    });
    try {
      final isolate = await Isolate.spawn(entry, from.sendPort, debugName: name, onError: ended.sendPort, onExit: ended.sendPort);
      return Worker._(isolate, from, events, await port.future);
    } catch (_) {
      from.close();
      rethrow;
    } finally {
      await first.cancel();
      ended.close();
    }
  }
}
