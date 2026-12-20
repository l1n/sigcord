// Map tiles from Rust (`sg_map_tile` in guild-ffi's map.rs): an OpenFreeMap
// tile, fetched (or, in the demo, recorded), cached and styled into a draw
// list. Fetching blocks, so tiles come from an isolate of their own and
// never hold up the calls on the main worker.

import 'dart:async';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

typedef _TileC = Pointer<Uint8> Function(Uint64, Uint32, Uint32, Uint32, Pointer<Size>);
typedef _TileD = Pointer<Uint8> Function(int, int, int, int, Pointer<Size>);
typedef _FreeC = Void Function(Pointer<Uint8>, Size);
typedef _FreeD = void Function(Pointer<Uint8>, int);

void _tileWorker(SendPort out) {
  final lib = Platform.isAndroid ? DynamicLibrary.open('libguild_ffi.so') : DynamicLibrary.process();
  final tile = lib.lookupFunction<_TileC, _TileD>('sg_map_tile');
  final free = lib.lookupFunction<_FreeC, _FreeD>('sg_free_bytes');
  final inbox = ReceivePort();
  out.send(inbox.sendPort);
  final len = malloc<Size>();
  inbox.listen((msg) {
    final (int id, int h, int z, int x, int y) = msg as (int, int, int, int, int);
    final p = tile(h, z, x, y, len);
    if (p.address == 0) {
      out.send((id, null));
      return;
    }
    final n = len.value;
    final bytes = Uint8List.fromList(p.asTypedList(n));
    free(p, n);
    out.send((id, TransferableTypedData.fromList([bytes])));
  });
}

/// Draw lists by tile, from the native library.
class NativeTiles {
  NativeTiles._(this._to, this.handle);
  final SendPort _to;
  final int handle;
  final _pending = <int, Completer<Uint8List?>>{};
  int _next = 1;

  static Future<NativeTiles> start(int handle) async {
    final from = ReceivePort();
    await Isolate.spawn(_tileWorker, from.sendPort, debugName: 'guild-map-tiles');
    final events = from.asBroadcastStream();
    final to = await events.first as SendPort;
    final t = NativeTiles._(to, handle);
    events.listen((m) {
      final (int id, TransferableTypedData? data) = m as (int, TransferableTypedData?);
      t._pending.remove(id)?.complete(data?.materialize().asUint8List());
    });
    return t;
  }

  /// The tile's encoded draw list, or null if there's none to be had.
  Future<Uint8List?> tile(int z, int x, int y) {
    final id = _next++;
    final c = Completer<Uint8List?>();
    _pending[id] = c;
    _to.send((id, handle, z, x, y));
    return c.future;
  }
}
