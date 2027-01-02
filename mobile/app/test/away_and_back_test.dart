// To the photo picker and back, which on Android is another app in front
// for a while: the open chat's NEW line stays as it was, and a bar put away
// or a line that went when we wrote doesn't come back. Only what came
// meanwhile gets a line. On core's demo.
import 'dart:async';

import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final changesOut = StreamController<Json>.broadcast(sync: true);
  @override
  Stream<Json> get changes => changesOut.stream;
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async => core.call(method, params);
}

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  test('the picker brings no NEW line back', () async {
    final core = CoreDemo.start();
    addTearDown(core.stop);
    final guild = _Guild(core);
    final store = GuildStore(guild, demo: true)..serverId = core.server;
    final general = core.channel('general');

    Future<void> until(bool Function() what) async {
      for (var i = 0; !what(); i++) {
        expect(i, lessThan(1000), reason: 'waited too long');
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
    }

    List<Object?> bodies() => [for (final m in core.call('messages', {'group': general, 'limit': 50}) as List) (m as Map)['body']];
    Future<void> post(String text) async {
      core.call('demo_post', {'group': general, 'text': text});
      await until(() => bodies().contains(text));
    }

    Future<void> picker({String? meanwhile}) async {
      for (final s in [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]) {
        binding.handleAppLifecycleStateChanged(s);
      }
      if (meanwhile != null) await post(meanwhile);
      for (final s in [AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]) {
        binding.handleAppLifecycleStateChanged(s);
      }
      await store.backInFront();
    }

    // The message the line is over, and whether its bar shows.
    (Object?, bool) line() {
      final at = store.unreadMarker;
      return (store.messages.where((m) => m['sent_at'] == at?['sent_at']).firstOrNull?['body'], at != null && !store.unreadDismissed);
    }

    await store.openGroup(core.channel('memes'), server: core.server);
    await post('owls?');
    await store.openGroup(general, server: core.server);
    expect(line(), ('owls?', true));
    final back = store.back;
    await picker();
    expect((line(), store.back), (('owls?', true), back), reason: 'as it was, and the chat stays where it is');
    store.dismissUnread();
    await picker();
    expect(line(), ('owls?', false), reason: 'its bar stays away');
    await store.send('two');
    // It counts once it has left, and core says so then.
    await until(() => (core.call('acted_in', {'group': general}) as int) > 0);
    guild.changesOut.add({'type': 'messages', 'group': general});
    await until(() => store.unreadMarker == null);
    await picker();
    expect(line(), (null, false), reason: 'we wrote: it stays gone');
    await picker(meanwhile: 'three, then');
    expect(line(), ('three, then', true), reason: 'this one is new');
  });
}
