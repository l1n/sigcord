// Bindings to libguild_ffi (mobile/rust/guild-ffi): a C ABI that takes and
// returns JSON. Every native call blocks, so calls run on long-lived worker
// isolates (one shared for local calls, a few for the network: lanes.dart)
// and the change stream is polled on another.

import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import 'core_library.dart';
import 'lanes.dart';
import 'worker.dart';

typedef _StartC = Uint64 Function(Pointer<Utf8>);
typedef _StartD = int Function(Pointer<Utf8>);
typedef _CallC = Pointer<Utf8> Function(Uint64, Pointer<Utf8>);
typedef _CallD = Pointer<Utf8> Function(int, Pointer<Utf8>);
typedef _NextC = Pointer<Utf8> Function(Uint64, Uint32);
typedef _NextD = Pointer<Utf8> Function(int, int);
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeD = void Function(Pointer<Utf8>);
typedef _StopC = Void Function(Uint64);
typedef _StopD = void Function(int);
typedef _ErrC = Pointer<Utf8> Function();

/// What every session needs, and nothing else: one of these missing, and
/// nothing starts.
class _Lib {
  _Lib() {
    final lib = coreLibrary();
    start = lib.lookupFunction<_StartC, _StartD>('sg_start');
    call = lib.lookupFunction<_CallC, _CallD>('sg_call');
    next = lib.lookupFunction<_NextC, _NextD>('sg_next_change');
    free = lib.lookupFunction<_FreeC, _FreeD>('sg_free');
    stop = lib.lookupFunction<_StopC, _StopD>('sg_stop');
    lastError = lib.lookupFunction<_ErrC, _ErrC>('sg_last_error');
  }
  late final _StartD start;
  late final _CallD call;
  late final _NextD next;
  late final _FreeD free;
  late final _StopD stop;
  late final Pointer<Utf8> Function() lastError;

  String take(Pointer<Utf8> p) {
    final s = p.toDartString();
    free(p);
    return s;
  }
}

class NativeError implements Exception {
  NativeError(this.message, {this.code, this.until, this.wait, this.text});
  final String message;

  /// Core's refusals: "timed_out" (with [until], ms), "slowmode" (with
  /// [wait], seconds), "automod", "no_send", "rules_first" (agree to the
  /// server's rules first), "onboard_first" (answer its onboarding
  /// questions first), "not_joined", "admins_only" (and more: guild-ffi
  /// refusal.rs); and "unreachable" (Signal's file servers).
  final String? code;
  final int? until;
  final int? wait;

  /// A refusal in core's words for the person, as the desktop says it
  /// (guild-ffi refusal.rs).
  final String? text;

  /// Core's words where it has them, so every '$e' a screen shows (an
  /// activity's start, a call's) says what the computer says, not the
  /// raw error.
  @override
  String toString() => text ?? message;
}

// ------------------------------------------------------------- worker isolate

void _worker(SendPort out) {
  final lib = _Lib();
  final inbox = ReceivePort();
  out.send(inbox.sendPort);
  inbox.listen((msg) {
    final (int id, String kind, int handle, String payload) = msg as (int, String, int, String);
    final p = payload.toNativeUtf8();
    try {
      switch (kind) {
        case 'start':
          final h = lib.start(p);
          final err = h == 0 ? lib.take(lib.lastError()) : '';
          out.send((id, jsonEncode({'handle': h, 'error': err})));
        case 'call':
          out.send((id, lib.take(lib.call(handle, p))));
        case 'bytes':
          // Base64 in the answer, decoded here and handed over without a
          // copy: a sticker's bytes cost the UI isolate nothing (DESIGN.md,
          // Stickers). An error goes back as its JSON.
          final res = lib.take(lib.call(handle, p));
          final ok = res.startsWith('{"ok":"') ? (jsonDecode(res) as Map<String, dynamic>)['ok'] as String : null;
          out.send(ok != null ? (id, TransferableTypedData.fromList([base64Decode(ok)]), '') : (id, null, res));
        case 'stop':
          lib.stop(handle);
          out.send((id, '{}'));
      }
    } finally {
      malloc.free(p);
    }
  });
}

void _poller((SendPort, int) args) {
  final (out, handle) = args;
  final lib = _Lib();
  while (true) {
    final p = lib.next(handle, 500);
    if (p.address != 0) {
      out.send(lib.take(p));
    }
  }
}

/// One signal-guilds session (demo or a linked Signal account).
class Guild {
  Guild._(this._toWorker, this._fromWorker, this.handle);

  final SendPort _toWorker;
  final ReceivePort _fromWorker;
  final int handle;
  // Calls that wait on the network, and their workers (lanes.dart).
  Lanes _lanes = const Lanes();
  final _pool = NetPool();
  final _net = <SendPort>[];
  final _netPorts = <ReceivePort>[];
  final _netIsolates = <Isolate>[];
  final _pending = <int, Completer<String>>{};
  // What each of them asked, in a debug build.
  final _asked = <int, String>{};
  int _next = 1;
  Isolate? _pollIsolate;
  final _bytesPending = <int, Completer<Uint8List>>{};
  final _changes = StreamController<Map<String, dynamic>>.broadcast();

  /// The calls core hasn't answered yet, by name: a picture is taken once
  /// there are none (shots/shots.dart). Debug builds only.
  Iterable<String> get unanswered => _asked.entries.where((e) => _pending.containsKey(e.key) || _bytesPending.containsKey(e.key)).map((e) => e.value);

  bool _ask(int id, String method) {
    _asked
      ..removeWhere((id, _) => !_pending.containsKey(id) && !_bytesPending.containsKey(id))
      ..[id] = method;
    return true;
  }

  /// guild-core changes: {"type":"messages","group":...}, {"type":"servers"}, ...
  Stream<Map<String, dynamic>> get changes => _changes.stream;

  static Future<Guild> start(Map<String, dynamic> config) async {
    final Worker(:from, :events, :to) = await Worker.start(_worker, name: 'guild-ffi');
    final pending = <int, Completer<String>>{};
    final sub = events.listen((m) {
      final (int id, String res) = m as (int, String);
      pending.remove(id)?.complete(res);
    });
    final c = Completer<String>();
    pending[0] = c;
    to.send((0, 'start', 0, jsonEncode(config)));
    final r = jsonDecode(await c.future) as Map<String, dynamic>;
    final h = r['handle'] as int;
    if (h == 0) {
      await sub.cancel();
      from.close();
      // Not translated: core says why, always.
      throw NativeError(r['error'] as String? ?? 'could not start');
    }
    final g = Guild._(to, from, h);
    // Re-point the listener at the session's own pending map.
    await sub.cancel();
    events.listen(g._answer);
    await g._startPolling();
    await g._startNet();
    return g;
  }

  /// The network workers, once the library says which calls go there.
  Future<void> _startNet() async {
    try {
      _lanes = Lanes.fromJson(await call('lanes'));
    } catch (_) {
      return; // An older library: every call stays on the one worker.
    }
    for (var i = 0; i < _pool.size; i++) {
      // Not translated: for the log.
      final w = await Worker.start(_worker, name: 'guild-ffi net $i');
      w.events.listen(_answer);
      _net.add(w.to);
      _netPorts.add(w.from);
      _netIsolates.add(w.isolate);
    }
  }

  Future<void> _startPolling() async {
    final port = ReceivePort();
    port.listen((m) {
      try {
        _changes.add(jsonDecode(m as String) as Map<String, dynamic>);
      } catch (_) {}
    });
    _pollIsolate = await Isolate.spawn(_poller, (port.sendPort, handle), debugName: 'guild-changes');
  }

  /// Call a method; returns the "ok" value or throws [NativeError].
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    final id = _next++;
    final c = Completer<String>();
    _pending[id] = c;
    assert(_ask(id, method));
    final lane = _lanes.of(method);
    final w = lane == Lane.local || _net.isEmpty ? -1 : _pool.take(lane);
    (w < 0 ? _toWorker : _net[w]).send((id, 'call', handle, jsonEncode({'method': method, ...params})));
    final String res;
    try {
      res = await c.future;
    } finally {
      if (w >= 0) _pool.done(w);
    }
    final r = jsonDecode(res) as Map<String, dynamic>;
    if (r.containsKey('err')) {
      throw NativeError(r['err'] as String,
          code: r['code'] as String?, until: r['until'] as int?, wait: r['wait'] as int?, text: r['text'] as String?);
    }
    return r['ok'];
  }

  /// A worker's answer: a call's JSON, or a [bytes] call's bytes.
  void _answer(dynamic m) {
    switch (m) {
      case (int id, String res):
        _pending.remove(id)?.complete(res);
      case (int id, TransferableTypedData? data, String err):
        final c = _bytesPending.remove(id);
        if (data != null) {
          c?.complete(data.materialize().asUint8List());
        } else {
          c?.completeError(_error(err));
        }
    }
  }

  /// [call]'s error, from its answer's JSON.
  // Not translated: for an answer that isn't one, which is a bug.
  static Object _error(String res) {
    try {
      final r = jsonDecode(res) as Map<String, dynamic>;
      return NativeError(r['err'] as String? ?? 'no bytes',
          code: r['code'] as String?, until: r['until'] as int?, wait: r['wait'] as int?, text: r['text'] as String?);
    } catch (_) {
      return NativeError('no bytes');
    }
  }

  /// Bytes from a call that answers with base64 (`sticker_image`), on its
  /// lane, decoded on the worker.
  Future<Uint8List> bytes(String method, [Map<String, dynamic> params = const {}]) async {
    final id = _next++;
    final c = Completer<Uint8List>();
    _bytesPending[id] = c;
    assert(_ask(id, method));
    final lane = _lanes.of(method);
    final w = lane == Lane.local || _net.isEmpty ? -1 : _pool.take(lane);
    (w < 0 ? _toWorker : _net[w]).send((id, 'bytes', handle, jsonEncode({'method': method, ...params})));
    try {
      return await c.future;
    } finally {
      if (w >= 0) _pool.done(w);
    }
  }

  /// Like [call], on an isolate of its own: for calls that wait on other
  /// people (resolving a vanity name waits up to 20 s for an answer),
  /// so the calls behind them on the worker don't wait too.
  // Not translated: the isolate's name.
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) async {
    final h = handle;
    final payload = jsonEncode({'method': method, ...params});
    final res = await Isolate.run(() {
      final lib = _Lib();
      final p = payload.toNativeUtf8();
      try {
        return lib.take(lib.call(h, p));
      } finally {
        malloc.free(p);
      }
    }, debugName: 'guild-ffi $method');
    final r = jsonDecode(res) as Map<String, dynamic>;
    if (r.containsKey('err')) {
      throw NativeError(r['err'] as String,
          code: r['code'] as String?, until: r['until'] as int?, wait: r['wait'] as int?, text: r['text'] as String?);
    }
    return r['ok'];
  }

  Future<void> stop() async {
    _pollIsolate?.kill(priority: Isolate.immediate);
    final id = _next++;
    final c = Completer<String>();
    _pending[id] = c;
    _toWorker.send((id, 'stop', handle, ''));
    await c.future;
    // A worker inside a native call ends once it returns.
    for (final i in _netIsolates) {
      i.kill();
    }
    for (final p in _netPorts) {
      p.close();
    }
    _fromWorker.close();
    await _changes.close();
  }
}

/// This phone's key store, and a made-up account encrypted with it, in
/// [dir] (`sg_at_rest_selftest`): "PASS …", or why not.
Future<String> atRestSelftest(String dir) => Isolate.run(() {
      final test = coreLibrary().lookupFunction<Pointer<Utf8> Function(Pointer<Utf8>), Pointer<Utf8> Function(Pointer<Utf8>)>('sg_at_rest_selftest');
      final d = dir.toNativeUtf8();
      try {
        return _Lib().take(test(d));
      } finally {
        malloc.free(d);
      }
    });

/// HTTPS from Rust, checked on this device (`sg_tls_selftest`): a page with
/// a good certificate, then two with bad ones; one line each.
Future<String> tlsSelftest() => Isolate.run(() {
      final test = coreLibrary().lookupFunction<_ErrC, _ErrC>('sg_tls_selftest');
      return _Lib().take(test());
    });
