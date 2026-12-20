// A chat open while the app runs in the background (Android's Stay
// connected, or a notification's Mark read or Reply starting it) isn't
// being read: what comes there stays unread, without read receipts, and
// notifies, until the app is in front again (GuildStore.inFront).
import 'dart:async';
import 'dart:ui' show AppLifecycleState;

import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore;

class _Guild extends Fake implements Guild {
  final calls = <String>[];
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add(method);
    return method == 'messages' ? <dynamic>[] : null;
  }
}

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  const general = {'group': 'g1', 'name': 'general', 'kind': 'text'};

  test('in front, opening a chat reads it', () async {
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final g = _Guild();
    await GuildStore(g).selectChannel(general);
    expect(g.calls, contains('mark_read'));
  });

  test('in the background a chat opens unread, and is read once the app is back in front', () async {
    binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    final g = _Guild();
    final store = GuildStore(g);
    await store.selectChannel(general);
    expect(g.calls, contains('messages'));
    expect(g.calls, isNot(contains('mark_read')));
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await store.backInFront();
    expect(g.calls, contains('mark_read'));
  });
}
