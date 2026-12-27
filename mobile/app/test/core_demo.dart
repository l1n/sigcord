// Core's demo itself, for a test whose point is what core answers: a made-up
// list proves nothing about the order things come in. The host library
// lib/pure.dart opens (./dev builds it), called in place, on the mock
// network; no isolates, so it works on a widget test's fake clock.
import 'dart:convert';
import 'dart:ffi';
import 'dart:io' show zlib;
import 'dart:typed_data';

import 'package:ffi/ffi.dart';
import 'package:signal_guilds/pure.dart';

typedef _CallC = Pointer<Utf8> Function(Uint64, Pointer<Utf8>);
typedef _CallD = Pointer<Utf8> Function(int, Pointer<Utf8>);

class CoreDemo {
  CoreDemo._(this._lib, this._handle);
  final DynamicLibrary _lib;
  final int _handle;

  /// With [more] in its config, as Guild.start takes one.
  factory CoreDemo.start([Map<String, dynamic> more = const {}]) {
    final lib = DynamicLibrary.open(Pure.hostLibrary);
    final config = jsonEncode({'mode': 'demo', 'live': false, ...more}).toNativeUtf8();
    final h = lib.lookupFunction<Uint64 Function(Pointer<Utf8>), int Function(Pointer<Utf8>)>('sg_start')(config);
    malloc.free(config);
    if (h == 0) throw StateError('the demo did not start');
    return CoreDemo._(lib, h);
  }

  void stop() => _lib.lookupFunction<Void Function(Uint64), void Function(int)>('sg_stop')(_handle);

  dynamic call(String method, [Map<String, dynamic> params = const {}]) {
    final req = jsonEncode({...params, 'method': method}).toNativeUtf8();
    final res = _lib.lookupFunction<_CallC, _CallD>('sg_call')(_handle, req);
    malloc.free(req);
    final out = jsonDecode(res.toDartString()) as Map<String, dynamic>;
    _lib.lookupFunction<Void Function(Pointer<Utf8>), void Function(Pointer<Utf8>)>('sg_free')(res);
    if (out.containsKey('err')) throw StateError('$method: ${out['err']}');
    return out['ok'];
  }

  Uint8List bytes(String method, Map<String, dynamic> params) => base64Decode(call(method, params) as String);

  String get server => ((call('servers') as List).firstWhere((s) => s['name'] == 'Night Owls') as Map)['id'] as String;

  String channel(String name) => [
        for (final c in (call('channels', {'server': server}) as Map)['categories'] as List)
          for (final ch in c['channels'] as List)
            if (ch['name'] == name) ch['group'] as String,
      ].single;
}

/// A picture of [side] by [side], each pixel as light as [grey] says (0 to
/// 255).
Uint8List greyPng(int side, int Function(int x, int y) grey) {
  final out = BytesBuilder()..add(const [137, 80, 78, 71, 13, 10, 26, 10]);
  void chunk(String type, List<int> data) {
    final body = [...ascii.encode(type), ...data];
    out
      ..add(_u32(data.length))
      ..add(body)
      ..add(_u32(_crc(body)));
  }

  chunk('IHDR', [..._u32(side), ..._u32(side), 8, 0, 0, 0, 0]);
  chunk('IDAT', zlib.encode([
    for (var y = 0; y < side; y++) ...[0, for (var x = 0; x < side; x++) grey(x, y)],
  ]));
  chunk('IEND', const []);
  return out.toBytes();
}

/// An animated PNG that shows [frames] (PNGs of one size) in turn, as a
/// moving server emoji is.
Uint8List apng(List<Uint8List> frames) {
  final out = BytesBuilder()..add(frames.first.sublist(0, 8));
  void chunk(String type, List<int> data) {
    final body = [...ascii.encode(type), ...data];
    out
      ..add(_u32(data.length))
      ..add(body)
      ..add(_u32(_crc(body)));
  }

  var seq = 0;
  for (final (i, f) in frames.indexed) {
    final idat = BytesBuilder();
    late List<int> size;
    for (final (type, data) in _chunks(f)) {
      if (type == 'IHDR') {
        size = data.sublist(0, 8);
        if (i == 0) {
          chunk('IHDR', data);
          chunk('acTL', [..._u32(frames.length), ..._u32(0)]);
        }
      } else if (type == 'IDAT') {
        idat.add(data);
      }
    }
    // Whole frame at 0,0 for a tenth of a second.
    chunk('fcTL', [..._u32(seq++), ...size, ..._u32(0), ..._u32(0), 0, 1, 0, 10, 0, 0]);
    i == 0 ? chunk('IDAT', idat.toBytes()) : chunk('fdAT', [..._u32(seq++), ...idat.toBytes()]);
  }
  chunk('IEND', const []);
  return out.toBytes();
}

Iterable<(String, Uint8List)> _chunks(Uint8List png) sync* {
  final d = ByteData.sublistView(png);
  for (var at = 8; at < png.length;) {
    final n = d.getUint32(at);
    yield (ascii.decode(png.sublist(at + 4, at + 8)), png.sublist(at + 8, at + 8 + n));
    at += 12 + n;
  }
}

List<int> _u32(int v) => [v >> 24 & 255, v >> 16 & 255, v >> 8 & 255, v & 255];

int _crc(List<int> data) {
  var c = 0xFFFFFFFF;
  for (final b in data) {
    c ^= b;
    for (var k = 0; k < 8; k++) {
      c = c & 1 == 1 ? 0xEDB88320 ^ (c >> 1) : c >> 1;
    }
  }
  return c ^ 0xFFFFFFFF;
}
