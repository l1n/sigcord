// Calls that wait on the network go to their own workers (lanes.dart), so
// a download stalled on a blocked file server never holds up a local call
// or a send; and a picture that can't load on a messaging-only network
// says so, calmly, with Retry (unreachable.dart). The native library isn't
// loaded under `flutter test`: guild-ffi's lanes test checks the lists and
// that its calls don't wait on each other; the store here is a fake.
import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart';
import 'package:signal_guilds/lanes.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart' show GuildStore, Json;

/// File servers that don't answer: every download fails as unreachable.
class _Blocked extends Fake implements Guild {
  int asked = 0;
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method != 'attachment') return null;
    asked++;
    throw NativeError('Signal’s file servers don’t answer on this network', code: 'unreachable');
  }
}

class _Store extends Fake implements GuildStore {
  @override
  bool filesUnreachable = true;
  int retries = 0;

  @override
  Future<Uint8List?> attachmentBytes(Json a) async => null;

  @override
  Future<void> retryFiles({bool ask = true}) async => retries++;
}

void main() {
  final lanes = Lanes.fromJson({
    'files': ['attachment', 'sticker_image', 'demo_attachments'],
    'net': ['send_text', 'react'],
  });

  test('each call has its lane', () {
    expect(lanes.of('attachment'), Lane.files);
    expect(lanes.of('send_text'), Lane.net);
    expect(lanes.of('messages'), Lane.local);
    expect(lanes.of('start_text'), Lane.local, reason: 'queued in the outbox at once');
    expect(lanes.of('demo.attachments'), Lane.files, reason: 'dotted names too');
    expect(Lanes.fromJson(null).of('attachment'), Lane.local, reason: 'an older library: one worker');
  });

  test('stalled downloads never take the workers sends need', () {
    final pool = NetPool();
    // Two downloads hang, one on each download worker.
    final d1 = pool.take(Lane.files);
    final d2 = pool.take(Lane.files);
    expect({d1, d2}, {1, 2});
    // A third waits behind one of them, never on worker 0.
    expect(pool.take(Lane.files), isNot(0));
    // Sends still get a free worker.
    final s1 = pool.take(Lane.net);
    expect(s1, 0);
    // A second send goes to the least busy (a tie with worker 2: 0).
    expect(pool.take(Lane.net), 0);
    pool.done(d2);
    pool.done(d1);
    expect(pool.take(Lane.net), anyOf(1, 2), reason: 'idle download workers take sends too');
  });

  testWidgets('a picture that can’t load here says so, with Retry', (tester) async {
    final store = _Store();
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: AttachmentView(store: store, a: const {'id': 'p1', 'content_type': 'image/jpeg', 'size': 2000, 'width': 400, 'height': 300, 'kind': 'picture'}),
      ),
    ));
    // Core says whether it may come by itself first (lib/downloads.dart).
    await tester.pump();
    await tester.pump();
    expect(find.text('Can’t load on this network'), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsNothing, reason: 'no endless spinner');
    await tester.tap(find.text('Tap to retry'));
    expect(store.retries, 1);

    // Any other failure is the plain file tile.
    store.filesUnreachable = false;
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: AttachmentView(key: UniqueKey(), store: store, a: const {'id': 'p2', 'content_type': 'image/jpeg', 'size': 2000, 'kind': 'picture'}),
      ),
    ));
    await tester.pump();
    await tester.pump();
    expect(find.text('Couldn’t load the image'), findsOneWidget);
  });

  testWidgets('a picture that can’t load here stays so until a retry, not asked again on every redraw', (tester) async {
    final g = _Blocked();
    final store = GuildStore(g);
    const a = {'id': 'p1', 'content_type': 'image/jpeg', 'kind': 'picture'};
    expect(await store.attachmentBytes(a), isNull);
    expect(store.filesUnreachable, isTrue);
    // The chat redraws: the same failure, no new download (and no spinner).
    expect(await store.attachmentBytes(a), isNull);
    expect(g.asked, 1);
    // Tap to retry (or the connection back): asked again.
    await store.retryFiles(ask: false);
    expect(await store.attachmentBytes(a), isNull);
    expect(g.asked, 2);
  });
}
