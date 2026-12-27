// Someone's name comes after their first message (docs/design/names.md):
// core says Home's (or the server's) people changed, and the open chat's
// messages are read again with its list, as on the desktop. The session is
// a fake whose answers have the name once it's found.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;

class _Guild extends Fake implements Guild {
  String name = 'User ada000';
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => switch (method) {
        'servers' => [
            {'id': 'home', 'name': 'Home'},
            {'id': 's1', 'name': 'Night Owls'},
          ],
        'rail' => const <Json>[],
        'channels' => {
            'categories': [
              {
                'name': 'Chats',
                'channels': [
                  {'group': 'g1', 'name': name, 'joined': true, 'can_send': true, 'kind': 'dm'}
                ]
              }
            ]
          },
        'home' => {'folder': '', 'chats': <dynamic>[]},
        'contacts' => [
            {'aci': 'ada', 'name': name}
          ],
        'messages' => [
            {'author': 'ada', 'author_name': name, 'sent_at': 1, 'text': 'hello'}
          ],
        'members' => {'sections': <dynamic>[], 'roles': <dynamic>[]},
        'follow_targets' || 'events' || 'animated_emoji' || 'emoji' => <dynamic>[],
        _ => null,
      };
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  setUp(() => messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async => null));
  tearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

  for (final server in ['home', 's1']) {
    testWidgets('a name found later shows in the open chat ($server)', (t) async {
      final guild = _Guild();
      final store = GuildStore(guild)..serverId = server;
      addTearDown(store.dispose);
      Future<void> settle() async {
        for (var i = 0; i < 5; i++) {
          await t.pump(const Duration(milliseconds: 100));
        }
      }

      unawaited(store.selectChannel({'group': 'g1', 'name': 'User ada000', 'kind': 'dm', 'joined': true, 'can_send': true}));
      await settle();
      expect(store.messages.single['author_name'], 'User ada000');
      expect((await store.contacts()).single['name'], 'User ada000');
      // As guild-core tells of it (engine/names.rs).
      guild.name = 'Ada';
      guild._changes.add({'type': 'servers'});
      for (final s in ['home', 's1']) {
        guild._changes.add({'type': 'members', 'server': s});
      }
      await settle();
      expect(store.channel?['name'], 'Ada', reason: 'the header');
      expect(store.messages.single['author_name'], 'Ada', reason: 'the messages');
      expect((await store.contacts()).single['name'], 'Ada', reason: 'the people to write to');
    });
  }
}
