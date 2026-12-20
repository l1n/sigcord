import 'dart:async';
import 'dart:ui' show AppLifecycleState;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notify.dart' show NativeNotify, Notifier;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart' show avatarColor;

/// The demo's chats by the last world's ids (FFI demo_chat).
class _Guild extends Fake implements Guild {
  final chats = <String, String>{};
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    expect(method, 'demo_chat');
    return chats[params['group']];
  }
}

/// Just what [Notifier] needs to show notifications and handle Mark read
/// and Reply.
class _Store extends Fake implements GuildStore {
  _Store({this.demo = false, this.group});
  final log = <String>[];
  @override
  final bool demo;
  @override
  final _Guild guild = _Guild();

  /// Why a reply fails (null: it sends).
  String? why;

  /// Holds replies until completed (a slow send).
  Completer<void>? slow;

  final notes = StreamController<Json>.broadcast();
  @override
  Stream<Json> get notifications => notes.stream;
  @override
  final String? group;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
  @override
  Future<void> markReadIn(String group) async {
    if (group == 'gone') throw StateError('no such chat');
    log.add('read $group');
  }

  @override
  Future<String?> replyIn(String group, String text) async {
    await slow?.future;
    log.add('reply $group: $text');
    return why;
  }

  @override
  Future<void> backInFront() async => log.add('back in front');
}

void main() {
  Map<String, dynamic> note(String author, String name, String body, {bool direct = false, bool canSend = true, bool request = false}) => {
        'group': 'g',
        'title': direct ? name : '#general · Night Owls',
        'author': author,
        'author_name': name,
        'body': body,
        'sent_at': 1000,
        'direct': direct,
        'can_send': canSend,
        'request': request,
      };

  /// What core folds [batch] into: what to show, one per chat.
  List<Json> shown(List<Json> batch) => (Pure.notifyFold(batch, {})['shown'] as List).cast<Map>().map((m) => m.cast<String, dynamic>()).toList();

  test('a chat notification is a conversation with photos and Reply where it works', () {
    final photo = Uint8List.fromList([1, 2, 3]);
    final s = shown([note('a1', 'ada', 'hi'), note('b2', 'Bo', 'hey')]).single;
    expect(s['body'], 'Bo: hey (+1 more)', reason: 'core folds a chat into one');
    final c = Notifier.conversation(s, {'a1': photo, 'b2': null});
    expect(c['conversation'], '#general · Night Owls');
    expect(c['groupChat'], true);
    expect(c['canReply'], true);
    final ms = (c['messages'] as List).cast<Map>();
    expect(ms.map((m) => m['text']), ['hi', 'hey']);
    expect(ms.map((m) => m['initial']), ['A', 'B']);
    expect(ms[0]['avatar'], photo);
    expect(ms[1]['avatar'], isNull);
    expect(ms[0]['color'], isA<int>());

    final dm = Notifier.conversation(shown([note('b2', 'Bo', 'hey', direct: true)]).single, {});
    expect(dm['groupChat'], false, reason: 'a 1:1 shows no chat title');
    expect(Notifier.conversation(shown([note('b2', 'Bo', 'x', canSend: false)]).single, {})['canReply'], false, reason: 'announcement-only');
    expect(Notifier.conversation(shown([note('b2', 'Bo', 'x', request: true)]).single, {})['canReply'], false,
        reason: 'a message request is answered in the app');
  });

  test('a bridged author is their own person in the conversation, with their own picture', () {
    final pic = Uint8List.fromList([4, 5, 6]);
    Map<String, dynamic> bridged(String name, String body) => {...note('host', name, body), 'webhook': name};
    final s = shown([note('host', 'Ada', 'hi'), bridged('Dee', 'from Discord'), bridged('Eve', 'me too')]).single;
    final senders = (s['messages'] as List).cast<Map>().map((m) => m['sender'] as String).toList();
    expect(senders.toSet().length, 3, reason: 'one bridge account posts as many people');
    expect(senders[0], 'host', reason: 'a member is their account');
    final c = Notifier.conversation(s, {'host': null, senders[1]: pic});
    final ms = (c['messages'] as List).cast<Map>();
    expect(ms.map((m) => m['name']), ['Ada', 'Dee', 'Eve']);
    expect(ms.map((m) => m['author']).toSet().length, 3);
    expect(ms[1]['avatar'], pic, reason: 'the picture the bridge sent');
    expect(ms[2]['avatar'], isNull, reason: 'no picture: her initial');
    expect(ms[2]['initial'], 'E');
    expect(ms[1]['color'], avatarColor('webhook:Dee').toARGB32(), reason: 'coloured as in the chat');
  });

  group('Mark read and Reply', () {
    TestWidgetsFlutterBinding.ensureInitialized();
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    late List<MethodCall> calls;
    late List queued;

    setUp(() {
      calls = [];
      queued = [];
      messenger.setMockMethodCallHandler(NativeNotify.ch, (call) async {
        calls.add(call);
        return call.method == 'takeActions' ? queued : null;
      });
    });
    tearDown(() => messenger.setMockMethodCallHandler(NativeNotify.ch, null));

    test('presses from before Dart listened are handled, then the platform is told', () async {
      final store = _Store();
      queued = [
        {'kind': 'read', 'group': 'g1', 'id': 3},
        {'kind': 'read', 'group': 'gone', 'id': 4},
        {'kind': 'reply', 'group': 'g2', 'id': 5, 'text': 'on my way'},
      ];
      final n = Notifier(store);
      await n.start();
      expect(store.log, ['read g1', 'reply g2: on my way'], reason: 'one that fails doesn’t stop the rest');
      expect(calls.map((c) => c.method), ['launchTarget', 'takeActions', 'actionsDone'],
          reason: 'iOS ends its background time once they are all done');
      n.stop();
    });

    test('in the demo, a press from before a restart finds its chat in the new world', () async {
      final store = _Store(demo: true);
      store.guild.chats.addAll({'old-general': 'general', 'general': 'general'});
      queued = [
        {'kind': 'reply', 'group': 'old-general', 'id': 5, 'text': 'on my way'},
        {'kind': 'read', 'group': 'old-general', 'id': 5},
        {'kind': 'read', 'group': 'general', 'id': 6},
        // Not in this world: left as it was, to fail as it would.
        {'kind': 'read', 'group': 'old-gone', 'id': 7},
      ];
      final n = Notifier(store);
      await n.start();
      expect(store.log, ['reply general: on my way', 'read general', 'read general', 'read old-gone']);
      n.stop();
    });

    test('back in front, the open chat is read (it wasn’t while away)', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      final binding = TestWidgetsFlutterBinding.instance;
      binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      expect(store.log, isEmpty);
      binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      expect(store.log, ['back in front']);
      n.stop();
    });

    test('a burst is gathered and folded by core: one per chat, the chat on screen left out', () async {
      final store = _Store(group: 'open');
      final n = Notifier(store);
      await n.start();
      store.notes
        ..add(note('a1', 'Ada', 'one'))
        ..add(note('b2', 'Bo', 'two'))
        ..add({...note('a1', 'Ada', 'here'), 'group': 'open'});
      await Future<void>.delayed(Notifier.gather + const Duration(milliseconds: 200));
      final shows = calls.where((c) => c.method == 'show').map((c) => c.arguments as Map).toList();
      expect(shows.length, 1, reason: 'the open chat is seen already');
      expect(shows[0]['body'], 'Bo: two (+1 more)');
      expect(shows[0]['group'], 'g');
      expect(shows[0]['id'], Notifier.idFor('g'), reason: 'a chat’s next one replaces it');
      expect((shows[0]['messages'] as List).length, 2);
      n.stop();
    });

    test('nothing queued: no actionsDone', () async {
      final n = Notifier(_Store());
      await n.start();
      expect(calls.map((c) => c.method), ['launchTarget', 'takeActions']);
      n.stop();
    });

    test('a live press is answered only once the reply has gone, and a failed one says so', () async {
      final store = _Store()..slow = Completer();
      final n = Notifier(store);
      await n.start();
      var answered = false;
      final press = messenger
          .handlePlatformMessage(
              NativeNotify.ch.name,
              NativeNotify.ch.codec.encodeMethodCall(const MethodCall('action', {'kind': 'reply', 'group': 'g2', 'id': 5, 'text': 'hi'})),
              null)
          .then((_) => answered = true);
      await Future<void>.delayed(Duration.zero);
      expect(answered, false, reason: 'iOS keeps the app running until the answer');
      store
        ..why = 'Slowmode is on: wait 10s.'
        ..slow!.complete();
      await press;
      expect(store.log, ['reply g2: hi']);
      final shown = calls.where((c) => c.method == 'show').single.arguments as Map;
      expect(shown['title'], 'Couldn’t send your reply');
      expect(shown['body'], 'Slowmode is on: wait 10s.');
      expect(shown['group'], 'g2');
      expect(shown['id'], isNot(Notifier.idFor('g2')), reason: 'the chat’s next message mustn’t replace it');
      n.stop();
    });
  });
}
