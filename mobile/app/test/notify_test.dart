import 'dart:async';
import 'dart:ui' show AppLifecycleState;

import 'package:flutter/foundation.dart' show TargetPlatform, debugDefaultTargetPlatformOverride;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notify.dart' show NativeNotify, Notifier;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart' show avatarColor;

/// The demo's chats by the last world's ids (FFI demo_chat), and the
/// app's badge (FFI app_badge: the count, and each chat's share).
class _Guild extends Fake implements Guild {
  final chats = <String, String>{};
  int badge = 0;
  final shares = <String, int>{};

  /// Chats with nothing unread as the app starts (FFI notes_at_start).
  List<Json> read = [];

  /// The server each channel is in (FFI server_of_group).
  final serverOf = <String, String>{};

  /// Answers to friends' asks (FFI map_answer).
  final answers = <Json>[];
  bool openShare = false;

  /// The ask is over: core takes no answer.
  bool over = false;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'app_badge') {
      final g = params['group'] as String?;
      return {'count': badge, if (g != null) 'chat': shares[g] ?? 0};
    }
    if (method == 'notes_at_start') return read;
    if (method == 'map_answer') {
      if (over) throw StateError('the ask is over');
      answers.add(params);
      return {'open_share': openShare};
    }
    if (method == 'server_of_group') return serverOf[params['group']];
    if (method == 'take_replies') return [];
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

  /// Holds reads until completed (slow to save and tell).
  Completer<void>? slowRead;

  final notes = StreamController<Json>.broadcast();
  @override
  Stream<Json> get notifications => notes.stream;
  @override
  final String? group;

  /// Holds the photos until completed (a slow network).
  Completer<void>? slowPhotos;
  @override
  Future<Uint8List?> avatarOf(String aci) async {
    await slowPhotos?.future;
    return null;
  }
  @override
  List<Json> servers = [];
  final listeners = <VoidCallback>[];
  @override
  void addListener(VoidCallback listener) => listeners.add(listener);
  @override
  void removeListener(VoidCallback listener) => listeners.remove(listener);
  void changed() {
    for (final l in [...listeners]) {
      l();
    }
  }
  @override
  Future<void> markReadIn(String group, {bool reported = false}) async {
    if (group == 'gone') throw StateError('no such chat');
    await slowRead?.future;
    // A press is answered once its read is saved and told.
    log.add(reported ? 'read $group' : 'read $group, not waited for');
  }

  @override
  Future<String?> replyIn(String group, String text) async {
    await slow?.future;
    log.add('reply $group: $text');
    return why;
  }

  @override
  Future<void> backInFront({bool toLine = false}) async => log.add('back in front');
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
      expect(calls.map((c) => c.method).where((m) => m != 'setBadge'), ['launchTarget', 'takeActions', 'actionsDone'],
          reason: 'the phone lets go of the process once they are all done');
      n.stop();
    });

    group('a friend’s ask', () {
      const later = {'kind': 'map', 'aci': 'ada', 'ask': 'hang', 'answer': 'later', 'id': 9};
      const yes = {'map': {'aci': 'ada', 'ask': 'location', 'answer': 'yes'}};
      late _Store store;
      late Notifier n;
      late List<(Object?, bool)> opened;
      setUp(() {
        store = _Store();
        opened = [];
        n = Notifier(store)
          ..onMap = ((p, share) => opened.add((p['aci'], share)))
          ..homeReady();
      });
      tearDown(() => n.stop());

      /// What the phone tells us of a press.
      Future<void> press(String method, Object args) async {
        await messenger.handlePlatformMessage(NativeNotify.ch.name, NativeNotify.ch.codec.encodeMethodCall(MethodCall(method, args)), (_) {});
        await pumpEventQueue();
      }

      test('answered from its notification reaches core, and nothing opens', () async {
        await n.start();
        await press('action', later);
        expect(store.guild.answers, [{'aci': 'ada', 'kind': 'hang', 'answer': 'later'}]);
        expect(opened, isEmpty);
      });

      test('answered before the app was up: once it is, core has it before the phone is told', () async {
        queued = [later];
        await n.start();
        expect(store.guild.answers.single['answer'], 'later');
        expect(calls.last.method, 'actionsDone');
        expect(opened, isEmpty);
      });

      test('yes to our location goes on to sharing with them', () async {
        store.guild.openShare = true;
        await n.start();
        await press('opened', yes);
        expect(store.guild.answers.single['answer'], 'yes');
        expect(opened, [('ada', true)]);
      });

      test('tapped, or an answer core won’t take: the map opens on them', () async {
        await n.start();
        await press('opened', {'map': {'aci': 'ada', 'ask': 'hang'}});
        expect(store.guild.answers, isEmpty);
        store.guild.over = true;
        await press('opened', yes);
        expect(opened, [('ada', false), ('ada', false)]);
      });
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

    /// Core's word that [group] was read up to [upTo], [left] still unread:
    /// here or on another device, all the same.
    Map<String, dynamic> read(String group, int upTo, [int left = 0]) => {'group': group, 'read_up_to': upTo, 'read': left};

    /// What reached the phone's side, in order: 'show <id> <body>' (and
    /// 'quietly'), 'cancel <id>'.
    List<String> done() => [
          for (final c in calls)
            if (c.method == 'show')
              '${(c.arguments as Map)['quiet'] == true ? 'quietly ' : ''}show ${(c.arguments as Map)['id']} ${(c.arguments as Map)['body']}'
            else if (c.method == 'cancel')
              'cancel ${(c.arguments as Map)['id']}'
        ];
    Future<void> gathered() => Future<void>.delayed(Notifier.gather + const Duration(milliseconds: 200));
    final g = Notifier.idFor('g');

    test('a chat read on another device takes its notification down, and only its own', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      store.notes
        ..add(note('a1', 'Ada', 'one'))
        ..add({...note('b2', 'Bo', 'lol'), 'group': 'h'});
      await gathered();
      store.notes.add(read('g', 1000));
      await gathered();
      expect(done(), ['show $g Ada: one', 'show ${Notifier.idFor('h')} Bo: lol', 'cancel $g']);
      n.stop();
    });

    test('read in part, it says what’s left without a sound', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      store.notes
        ..add(note('a1', 'Ada', 'one'))
        ..add({...note('a1', 'Ada', 'two'), 'sent_at': 2000});
      await gathered();
      store.notes.add(read('g', 1000, 1));
      await gathered();
      expect(done(), ['show $g Ada: two (+1 more)', 'quietly show $g Ada: two']);
      n.stop();
    });

    test('reactions to a message of ours: one of their own, saying more without a sound, gone once looked at', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      Map<String, dynamic> on(String what, String body) =>
          {'group': 'g', 'title': 'Friends', 'server': null, 'sent_at': 5, 'body': body, 'reacted': what};
      store.notes
        ..add(note('a1', 'Ada', 'one'))
        ..add(on('new', 'Ada reacted 👍 to “hi”'));
      await gathered();
      store.notes.add(on('more', 'Ada and Bo reacted 👍 to “hi”'));
      await gathered();
      store.notes.add(on('again', 'Bo reacted 👍 to “hi”'));
      await gathered();
      store.notes.add(on('gone', ''));
      await gathered();
      final r = Notifier.idFor('reactions:g:5');
      // The first two are posted together; the chat's loads its photos first.
      expect(done().take(2), unorderedEquals(['show $g Ada: one', 'show $r Ada reacted 👍 to “hi”']));
      expect(done().skip(2), ['show $r Ada and Bo reacted 👍 to “hi”', 'quietly show $r Bo reacted 👍 to “hi”', 'cancel $r']);
      final shows = [for (final c in calls) if (c.method == 'show' && (c.arguments as Map)['id'] == r) c.arguments as Map];
      // Right after the chat's own alert, too soon for another.
      expect([for (final s in shows) s['silent']], [true, true, null]);
      expect([for (final s in shows) (s['group'], s['message'], s['title'])], everyElement(('g', 5, 'Friends')));
      expect(shows.every((s) => s['messages'] == null && s['number'] == null), isTrue, reason: 'no buttons, no badge');
      n.stop();
    });

    test('a scheduled message that wasn’t sent: where and why, with nothing to answer', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      const tag = 'scheduled:g';
      store.notes.add({
        'group': 'g',
        'server': 's',
        'title': 'Scheduled message not sent',
        'body': '#general: you’re not in it any more.',
        'sent_at': 5,
        // As core's Shown goes over the bridge.
        'shown': {
          'tag': tag, 'stack': tag, 'title': 'Scheduled message not sent', 'body': '#general: you’re not in it any more.', 'group': 'g', 'server': 's', //
          'event': null, 'chat': '', 'mention': false, 'request': false, 'direct': false, 'reply': false, 'messages': <Json>[],
        },
      });
      await gathered();
      final one = calls.singleWhere((c) => c.method == 'show').arguments as Map;
      expect((one['id'], one['title'], one['group'], one['server'], one['stack']), (Notifier.idFor(tag), 'Scheduled message not sent', 'g', 's', tag));
      // A chat's has Mark As Read and Reply; this isn't its messages.
      expect((one['messages'], one['conversation'], one['number']), (null, null, null));
      n.stop();
    });

    test('with another device in use a message waits, the phone kept running for it, and never shows once read there', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      List<int> holds() => [for (final c in calls) if (c.method == 'hold') (c.arguments as Map)['ms'] as int];
      store.notes.add({...note('a1', 'Ada', 'one'), 'wait': true});
      await gathered();
      expect(done(), isEmpty);
      expect(holds().single, inInclusiveRange(4000, 5000));
      store.notes.add(read('g', 1000));
      await gathered();
      expect(done(), ['cancel $g']);
      expect(holds().last, 0, reason: 'nothing left to stay up for');
      n.stop();
    });

    test('one not read there comes when its wait is over, or at once if iOS is about to suspend us', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      store.notes.add({...note('a1', 'Ada', 'one'), 'wait': true});
      await gathered();
      await messenger.handlePlatformMessage(NativeNotify.ch.name, NativeNotify.ch.codec.encodeMethodCall(const MethodCall('showHeld')), null);
      await Future<void>.delayed(Duration.zero);
      expect(done(), ['show $g Ada: one']);
      expect(calls.last.method, 'hold', reason: 'let go only after it was posted');
      expect((calls.last.arguments as Map)['ms'], 0);
      calls.clear();
      final t = Stopwatch()..start();
      store.notes.add({...note('a1', 'Ada', 'two'), 'sent_at': 2000, 'wait': true});
      while (done().isEmpty) {
        await Future<void>.delayed(const Duration(milliseconds: 50));
      }
      expect(done(), ['show $g Ada: two (+1 more)']);
      expect(t.elapsedMilliseconds, greaterThanOrEqualTo(5000));
      n.stop();
    });

    test('one read before it was up never is: still gathered, or its photos still loading', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      // Gathered with the read that covers it.
      store.notes
        ..add(note('a1', 'Ada', 'one'))
        ..add(read('g', 1000));
      await gathered();
      expect(done(), ['cancel $g']);
      calls.clear();
      // Its photos are slow, and the chat's read first.
      store.slowPhotos = Completer();
      store.notes.add({...note('a1', 'Ada', 'two'), 'sent_at': 2000});
      await gathered();
      store.notes.add(read('g', 2000));
      await gathered();
      store.slowPhotos!.complete();
      await Future<void>.delayed(Duration.zero);
      expect(done(), ['cancel $g']);
      n.stop();
    });

    test('read in part while its photos load: what’s left alerts, as nothing has yet', () async {
      final store = _Store()..slowPhotos = Completer();
      final n = Notifier(store);
      await n.start();
      store.notes
        ..add(note('a1', 'Ada', 'one'))
        ..add({...note('a1', 'Ada', 'two'), 'sent_at': 2000});
      await gathered();
      store.notes.add(read('g', 1000, 1));
      await gathered();
      store.slowPhotos!.complete();
      await Future<void>.delayed(Duration.zero);
      expect(done(), ['show $g Ada: two'], reason: 'once, and not quietly');
      n.stop();
    });

    test('one from before a restart goes if its chat has nothing unread, by the same id', () async {
      expect(Notifier.idFor('g1+/='), 0x39df8517, reason: 'the same in every run and build (FNV-1a)');
      final store = _Store();
      store.guild.read = [read('g', 5000)];
      final n = Notifier(store);
      await n.start();
      await gathered();
      expect(done(), ['cancel $g']);
      // And later, read on the phone's own time: only its tag is known.
      store.notes.add(read('h', 5000));
      store.notes.add(read('i', 5000, 2));
      await gathered();
      expect(done(), ['cancel $g', 'cancel ${Notifier.idFor('h')}'], reason: 'i has two unread: its may say one of them');
      n.stop();
    });

    test('one replied in stays up with the reply, though replying reads the chat', () async {
      final store = _Store();
      final n = Notifier(store);
      await n.start();
      store.notes.add(note('a1', 'Ada', 'one'));
      await gathered();
      await messenger.handlePlatformMessage(NativeNotify.ch.name,
          NativeNotify.ch.codec.encodeMethodCall(const MethodCall('action', {'kind': 'reply', 'group': 'g', 'id': 5, 'text': 'hi'})), null);
      store.notes.add(read('g', 1000));
      await gathered();
      expect(done(), ['show $g Ada: one'], reason: 'as Signal’s app leaves it (Android)');
      // The next message takes its place; read, that one goes.
      store.notes.add({...note('a1', 'Ada', 'two'), 'sent_at': 2000, 'read_up_to': 1000});
      // Held until five seconds after the last.
      while (done().length < 2) {
        await Future<void>.delayed(const Duration(milliseconds: 50));
      }
      store.notes.add(read('g', 2000));
      await gathered();
      expect(done(), ['show $g Ada: one', 'show $g Ada: two', 'cancel $g']);
      n.stop();
    });

    test('the icon’s number is core’s, asked again when the counts change; a chat’s notification carries its share, not the count', () async {
      final store = _Store()..guild.badge = 3;
      final n = Notifier(store);
      await n.start();
      await Future<void>.delayed(Duration.zero);
      List<Object?> badges() => calls.where((c) => c.method == 'setBadge').map((c) => (c.arguments as Map)['count']).toList();
      expect(badges(), [3], reason: 'as it starts');
      // New counts (the store's servers again): asked again, set if changed.
      store.guild.badge = 5;
      store.servers = [
        {'id': 'home', 'unread': 5}
      ];
      store.changed();
      await Future<void>.delayed(Duration.zero);
      expect(badges(), [3, 5]);
      store.changed();
      store.servers = [...store.servers];
      store.changed();
      await Future<void>.delayed(Duration.zero);
      expect(badges(), [3, 5], reason: 'unchanged: not set again');
      // A chat's notification: its share for Android's launchers, and not
      // the count, which iOS would put on the icon later, over a newer one
      // (the icon stayed at 10 after a read made it 7: PhoneUITests).
      store.guild.shares['g'] = 2;
      store.notes.add(note('a1', 'Ada', 'one'));
      await Future<void>.delayed(Notifier.gather + const Duration(milliseconds: 200));
      final shown = calls.where((c) => c.method == 'show').single.arguments as Map;
      expect(shown['number'], 2);
      expect(shown.containsKey('stack'), isFalse, reason: 'it’s in its chat’s');
      expect(shown.containsKey('badge'), isFalse, reason: 'the icon’s number goes by setBadge alone');
      // Signed out: no number on the icon.
      n.stop();
      await Future<void>.delayed(Duration.zero);
      expect(badges().last, 0);
    });

    test('a live Mark read is answered only once the read is saved and told', () async {
      final store = _Store()..slowRead = Completer();
      final n = Notifier(store);
      await n.start();
      var answered = false;
      final press = messenger
          .handlePlatformMessage(NativeNotify.ch.name,
              NativeNotify.ch.codec.encodeMethodCall(const MethodCall('action', {'kind': 'read', 'group': 'g1', 'id': 3})), null)
          .then((_) => answered = true);
      await Future<void>.delayed(Duration.zero);
      expect(answered, false, reason: 'iOS may suspend the app once it has the answer');
      store.slowRead!.complete();
      await press;
      expect(store.log, ['read g1']);
      n.stop();
    });

    /// A live press, as the phone sends it: its answer (null: none).
    Future<ByteData?> press(Map<String, Object> a) =>
        messenger.handlePlatformMessage(NativeNotify.ch.name, NativeNotify.ch.codec.encodeMethodCall(MethodCall('action', a)), null);

    test('presses from before Dart listened are said done only once each read is saved and told', () async {
      final store = _Store()..slowRead = Completer();
      queued = [
        {'kind': 'read', 'group': 'g1', 'id': 3},
      ];
      final n = Notifier(store);
      final started = n.start();
      while (!calls.any((c) => c.method == 'takeActions')) {
        await Future<void>.delayed(Duration.zero);
      }
      for (var i = 0; i < 10; i++) {
        await Future<void>.delayed(Duration.zero);
      }
      expect(calls.map((c) => c.method), isNot(contains('actionsDone')),
          reason: 'both phones let go of the process at actionsDone, and may end it there');
      store.slowRead!.complete();
      await started;
      expect(store.log, ['read g1']);
      expect(calls.last.method, 'actionsDone');
      n.stop();
    });

    test('a live press that fails is still answered, so the phone lets go of it', () async {
      final n = Notifier(_Store());
      await n.start();
      final answer = await press({'kind': 'read', 'group': 'gone', 'id': 4});
      expect(answer, isNotNull, reason: 'no answer would hold the process until its time ran out');
      expect(() => NativeNotify.ch.codec.decodeEnvelope(answer!), throwsA(isA<PlatformException>()),
          reason: 'an error is an answer too (Notify.kt and Notify.swift let go on any)');
      n.stop();
    });

    test('both phones take the one path: the same calls, answered the same way', () async {
      final seen = <TargetPlatform, List<String>>{};
      for (final p in [TargetPlatform.android, TargetPlatform.iOS]) {
        debugDefaultTargetPlatformOverride = p;
        try {
          calls.clear();
          queued = [
            {'kind': 'read', 'group': 'g1', 'id': 3},
          ];
          final store = _Store();
          final n = Notifier(store);
          await n.start();
          final answer = await press({'kind': 'reply', 'group': 'g2', 'id': 5, 'text': 'hi'});
          seen[p] = [...calls.map((c) => c.method).where((m) => m != 'setBadge'), if (answer != null) 'answered', ...store.log];
          n.stop();
        } finally {
          debugDefaultTargetPlatformOverride = null;
        }
      }
      expect(seen[TargetPlatform.iOS], ['launchTarget', 'takeActions', 'actionsDone', 'answered', 'read g1', 'reply g2: hi']);
      expect(seen[TargetPlatform.android], seen[TargetPlatform.iOS]);
    });

    test('nothing queued: no actionsDone', () async {
      final n = Notifier(_Store());
      await n.start();
      expect(calls.map((c) => c.method).where((m) => m != 'setBadge'), ['launchTarget', 'takeActions']);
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
      store.guild.serverOf['g2'] = 's1';
      store
        ..why = 'Slowmode is on: wait 10s.'
        ..slow!.complete();
      await press;
      expect(store.log, ['reply g2: hi']);
      final shown = calls.where((c) => c.method == 'show').single.arguments as Map;
      expect(shown['title'], 'Couldn’t send your reply');
      expect(shown['body'], 'Slowmode is on: wait 10s.');
      expect(shown['group'], 'g2');
      expect(shown['server'], 's1', reason: 'or a tap looks for the channel under Signal; the press doesn’t say');
      expect(shown['id'], isNot(Notifier.idFor('g2')), reason: 'the chat’s next message mustn’t replace it');
      expect(shown['stack'], allOf(isNotNull, isNot('g2')), reason: 'nor cover it');
      n.stop();
    });
  });
}
