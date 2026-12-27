// Coming to the app: by a notification's tap (at a start, from the
// background, with something open over the chat), back to a chat left open,
// and the setting that a chat is read only at its newest message
// (docs/design/notifications.md, What a tap opens; DESIGN.md, Navigation:
// When a chat is read). The rules are core's and tested there.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/arrive.dart';
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notify.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/system_bars.dart';

Json _ch(String g) => {'group': g, 'name': g, 'kind': 'text', 'joined': true, 'can_send': true};

/// Two servers of two chats, whose answers can be held up.
class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final held = <String, Completer<void>>{};
  final lines = <String, Json>{};
  bool atNewest = false;
  Json? thread;
  Map<String, List<Json>> servers = {
    's1': [_ch('a'), _ch('b')],
    's2': [_ch('c'), _ch('d')],
  };
  int rows = 1;
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  void say(Json c) => _changes.add(c);
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  Iterable<String> read() => calls.where((c) => c.$1 == 'read_open').map((c) => c.$2['group'] as String);

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    final g = params['group'];
    await held['$method $g']?.future;
    return switch (method) {
      'me' => {'aci': 'me', 'name': 'Me'},
      'capabilities' => <String, dynamic>{},
      'servers' => [
          for (final s in servers.keys) {'id': s, 'name': s}
        ],
      'rail' => const <Json>[],
      'channels' => {
          'name': params['server'],
          'categories': [
            {'name': '', 'channels': servers[params['server']] ?? const <Json>[]}
          ]
        },
      'messages' => [
          for (var i = 0; i < rows; i++)
            {
              'group': g,
              'author': 'ada',
              'author_name': 'Ada',
              'sent_at': 1000 + i,
              'body': '$g $i',
              'spans': const <Json>[],
              'reactions': const <Json>[],
              'attachments': const <Json>[],
              'actions': const <String, dynamic>{},
            }
        ],
      'open_chat' || 'back_to_chat' => lines[g],
      'notified_thread' => thread,
      'message_depth' => params['sent_at'] == 1000 ? 1 : null,
      'read_open' => () {
          if (atNewest && params['at_newest'] != true) return 'waits';
          lines.remove(g);
          return 'read';
        }(),
      'events' || 'animated_emoji' || 'follow_targets' || 'modals' || 'emoji_catalog' || 'emoji' || 'threads' => <dynamic>[],
      'members' => {'sections': const <Json>[]},
      'emoji.catalog' => {'entries': const <Json>[], 'categories': const <String>[]},
      _ => null,
    };
  }
}

Json _line(int at) => {'author': 'ada', 'sent_at': at, 'count': 1, 'more': false, 'depth': 1, 'acted': 0};

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = binding.defaultBinaryMessenger;
  Object? launch;
  setUp(() {
    launch = null;
    messenger.setMockMethodCallHandler(NativeNotify.ch, (c) async => c.method == 'launchTarget' ? launch : null);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
  });
  tearDown(() => messenger.setMockMethodCallHandler(NativeNotify.ch, null));

  Future<void> tap(Object target) => messenger.handlePlatformMessage(
      NativeNotify.ch.name, NativeNotify.ch.codec.encodeMethodCall(MethodCall('opened', target)), (_) {});

  Future<(_Guild, GuildStore)> at(String server, String group) async {
    final g = _Guild();
    final s = GuildStore(g);
    await s.openGroup(group, server: server);
    g.calls.clear();
    return (g, s);
  }

  test('a chat opens whole: what the last one still had coming never shows in it', () async {
    final (g, s) = await at('s1', 'a');
    final slow = g.held['messages a'] = Completer<void>();
    final old = s.backInFront();
    await pumpEventQueue();
    await s.openGroup('b', server: 's1');
    slow.complete();
    await old;
    expect(s.group, 'b');
    expect(s.messages.single['body'], 'b 0');
  });

  test('going to a chat in another server draws nothing between the two', () async {
    final (g, s) = await at('s1', 'a');
    final slow = g.held['messages d'] = Completer<void>();
    final seen = <String?>[];
    s.addListener(() => seen.add('${s.group}: ${s.messages.map((m) => m['body']).join()}'));
    final go = s.openGroup('d', server: 's2');
    await pumpEventQueue();
    // Something else wants a redraw meanwhile.
    s.showNotice('hello');
    expect(seen, isEmpty);
    // And something comes in the chat being opened.
    g.say({'type': 'messages', 'group': 'd'});
    slow.complete();
    await go;
    expect(seen.toSet(), {'d: d 0'});
    expect(g.read(), everyElement('d'), reason: "not the server's first chat on the way");
  });

  test("a move that takes long doesn't hold the rest up, nor mix two chats", () async {
    final (g, s) = await at('s1', 'a');
    final slow = g.held['messages d'] = Completer<void>();
    final seen = <String?>[];
    s.addListener(() => seen.add('${s.group}: ${s.messages.map((m) => m['body']).join()}'));
    final go = s.openGroup('d', server: 's2');
    await pumpEventQueue();
    s.showNotice('hello');
    expect(seen, isEmpty);
    await Future<void>.delayed(GuildStore.moveHold + const Duration(milliseconds: 100));
    expect(seen, ['a: a 0'], reason: 'the notice, over the old chat');
    s.showNotice('and again');
    expect(seen, ['a: a 0', 'a: a 0'], reason: 'at once from now on');
    slow.complete();
    await go;
    expect(seen.toSet(), {'a: a 0', 'd: d 0'});
    expect(seen.last, 'd: d 0');
    s.dispose();
  });

  test('the later of two moves wins', () async {
    final (g, s) = await at('s1', 'a');
    final slow = g.held['messages c'] = Completer<void>();
    final first = s.openGroup('c', server: 's2');
    await pumpEventQueue();
    final second = s.openGroup('b', server: 's1');
    await second;
    slow.complete();
    await first;
    expect((s.serverId, s.group, s.messages.single['body']), ('s1', 'b', 'b 0'));
  });

  test('back in front: the line for what came is taken before it is read', () async {
    final (g, s) = await at('s1', 'a');
    expect(s.unreadMarker, isNull);
    final back = s.back;
    g.lines['a'] = _line(1000);
    await s.backInFront();
    expect(g.calls.map((c) => c.$1), containsAllInOrder(['back_to_chat', 'read_open']));
    expect(s.unreadMarker?['sent_at'], 1000);
    expect(s.back, back + 1);
    // Nothing new: the line stays, and the chat where it is.
    await s.backInFront();
    expect((s.unreadMarker?['sent_at'], s.back), (1000, back + 1));
  });

  test('at a start, only the tapped chat is opened and read', () async {
    launch = {'group': 'd', 'server': 's2', 'event': null};
    final g = _Guild();
    final s = GuildStore(g);
    await s.init();
    expect((s.serverId, s.group), ('s2', 'd'));
    expect(g.read(), everyElement('d'));
    await s.notifier.start();
    expect(s.group, 'd');
    expect(g.calls.where((c) => c.$1 == 'open_chat'), hasLength(1), reason: 'followed once');
    s.notifier.stop();
  });

  test("at a start, an event's tap waits for the home screen", () async {
    launch = {'group': null, 'server': 's2', 'event': 'e1'};
    final s = GuildStore(_Guild());
    await s.init();
    await s.notifier.start();
    String? shown;
    s.notifier.onEvent = (server) => shown = server;
    expect(shown, isNull);
    s.notifier.homeReady();
    expect((shown, s.serverId), ('s2', 's2'));
    s.notifier.stop();
  });

  test("a tap from the background: the chat that was open isn't read on the way", () async {
    final (g, s) = await at('s1', 'a');
    await s.notifier.start();
    final order = <String>[];
    s.notifier.onArrive = () async => order.add('closed over');
    s.notifier.onThread = (t, at) => order.add('$t at $at, in ${s.group}');
    s.notifier.homeReady();
    binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    g.lines['a'] = _line(1000);
    g.lines['d'] = _line(1000);
    g.thread = {'thread': 't1', 'author': 'ada', 'sent_at': 1000};
    g.calls.clear();
    unawaited(tap({'group': 'd', 'server': 's2'}));
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await pumpEventQueue();
    expect(s.group, 'd');
    expect(s.unreadMarker?['sent_at'], 1000);
    expect(g.read(), isNotEmpty);
    expect(g.read(), everyElement('d'));
    expect(order, ['closed over', 't1 at ada:1000, in d']);
    // The same chat, tapped while it's open: its new line, not none.
    g.thread = null;
    binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    g.lines['d'] = _line(1001);
    final visit = s.visit;
    unawaited(tap({'group': 'd', 'server': 's2'}));
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await pumpEventQueue();
    expect((s.unreadMarker?['sent_at'], s.visit), (1001, visit + 1));
    s.notifier.stop();
  });

  test('one for reactions to our message goes to that message, or its thread', () async {
    final (g, s) = await at('s1', 'a');
    s.me = 'me';
    await s.notifier.start();
    String? thread;
    s.notifier.onThread = (t, at) => thread = '$t at $at';
    s.notifier.homeReady();
    await tap({'group': 'd', 'server': 's2', 'message': 1000});
    await pumpEventQueue();
    expect((s.group, s.jumpTarget), ('d', 'me:1000'));
    expect(g.calls.firstWhere((c) => c.$1 == 'notified_thread').$2, {'group': 'd', 'ours': 1000});
    // In the chat that's open already.
    final visit = s.visit;
    await tap({'group': 'd', 'server': 's2', 'message': 1000});
    await pumpEventQueue();
    expect((s.group, s.jumpTarget, s.visit > visit), ('d', 'me:1000', true));
    g.thread = {'thread': 't1', 'author': 'me', 'sent_at': 1000};
    await tap({'group': 'b', 'server': 's1', 'message': 1000});
    await pumpEventQueue();
    expect((s.group, thread), ('b', 't1 at me:1000'));
    await tap({'group': 'gone', 'server': 's2', 'message': 1000});
    await pumpEventQueue();
    expect((s.group, s.notice), ('b', "That chat isn't here any more."));
    s.notifier.stop();
  });

  test('a tap for a chat that is gone stays where we were, and says so', () async {
    final (_, s) = await at('s1', 'b');
    expect(await s.openNotified('gone', server: 's2'), isFalse);
    expect((s.serverId, s.group), ('s1', 'b'));
    expect(s.notice, "That chat isn't here any more.");
  });

  test('read only at the newest: opening waits, and its notification stays up', () async {
    final down = <int>[];
    messenger.setMockMethodCallHandler(NativeNotify.ch, (c) async {
      if (c.method == 'cancel') down.add((c.arguments as Map)['id'] as int);
      return null;
    });
    final (g, s) = await at('s1', 'a');
    g.atNewest = s.readAtNewest = true;
    await s.notifier.start();
    down.clear();
    await s.openGroup('b', server: 's1');
    expect(s.readWaits, isTrue);
    expect(down, isEmpty);
    await s.reachedNewest(scrolled: true);
    expect((s.readWaits, s.unreadDismissed), (false, true));
    // Behind another app nothing is reached.
    await s.openGroup('a', server: 's1');
    binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    await s.reachedNewest();
    expect(s.readWaits, isTrue);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await pumpEventQueue();
    s.notifier.stop();
  });

  testWidgets('what is open over the chat closes, but not without asking', (tester) async {
    final nav = GlobalKey<NavigatorState>();
    var asked = 0;
    await tester.pumpWidget(MaterialApp(navigatorKey: nav, home: const Text('chat')));
    unawaited(nav.currentState!.push(MaterialPageRoute<void>(builder: (_) => const Text('settings'))));
    unawaited(showDialog<void>(context: nav.currentContext!, builder: (_) => const Text('a dialog')));
    await tester.pumpAndSettle();
    unawaited(closeOver(nav.currentState!));
    await tester.pumpAndSettle();
    expect(find.text('chat'), findsOneWidget);
    expect(find.text('settings'), findsNothing);
    expect(find.text('a dialog'), findsNothing);
    unawaited(nav.currentState!.push(MaterialPageRoute<void>(
        builder: (_) => PopScope(canPop: false, onPopInvokedWithResult: (_, __) => asked++, child: const Text('unsaved')))));
    await tester.pumpAndSettle();
    unawaited(nav.currentState!.push(MaterialPageRoute<void>(builder: (_) => const Text('over it'))));
    await tester.pumpAndSettle();
    unawaited(closeOver(nav.currentState!));
    await tester.pumpAndSettle();
    expect(find.text('unsaved'), findsOneWidget);
    expect(asked, 1);
  });

  testWidgets('the list says when its newest message is in view, not while it is being placed', (tester) async {
    Json m(int i) => {'author': 'ada', 'sent_at': 1000 + i};
    final jumps = ChatJumps();
    addTearDown(jumps.dispose);
    final told = <bool>[];
    var (visit, back, n, line) = (1, 0, 60, 'ada:1010' as String?);
    late StateSetter set;
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: StatefulBuilder(builder: (_, s) {
          set = s;
          return JumpList(
            jumps: jumps,
            messages: [for (var i = 0; i < n; i++) m(i)],
            // As high as its text asks, as a real row: a fixed height
            // isn't laid out again for another message.
            row: (_, i) => ConstrainedBox(constraints: const BoxConstraints(minHeight: 60), child: Text('row $i')),
            visit: visit,
            back: back,
            newKey: line,
            place: 'chat',
            onNewest: told.add,
          );
        }),
      ),
    ));
    await tester.pumpAndSettle();
    expect(find.text('row 10'), findsOneWidget, reason: 'opens at its line');
    expect(told, isEmpty);
    // Scrolled down to it.
    await tester.fling(find.byType(JumpList), const Offset(0, -9000), 9000);
    await tester.pumpAndSettle();
    expect(find.text('row 59'), findsOneWidget);
    expect(told, contains(true));
    // Away and back with new ones, at the newest: to the new line.
    set(() => (n, back, line) = (100, 1, 'ada:1060'));
    await tester.pumpAndSettle();
    expect(find.text('row 60'), findsOneWidget);
    expect(find.text('row 99'), findsNothing);
    // Again, but scrolled up: the view stays.
    set(() => (n, back, line) = (140, 2, 'ada:1100'));
    await tester.pumpAndSettle();
    expect(find.text('row 60'), findsOneWidget);
    // A chat that fits is at its newest as it opens.
    told.clear();
    set(() => (n, visit, line) = (3, 2, 'ada:1001'));
    await tester.pumpAndSettle();
    expect(told, isNotEmpty);
    expect(told.first, isFalse);
  });

  testWidgets('a draft stays in its chat', (tester) async {
    final (_, s) = await at('s1', 'a');
    await tester.pumpWidget(MaterialApp(
      home: ListenableBuilder(listenable: s, builder: (_, __) => Scaffold(body: ChannelView(store: s))),
    ));
    await tester.pump();
    final box = find.byType(EditableText).first;
    String typed() => tester.widget<EditableText>(box).controller.text;
    await tester.enterText(box, 'for a');
    await s.openGroup('b', server: 's1');
    await tester.pump();
    expect(typed(), '');
    await tester.enterText(box, 'for b');
    await s.openGroup('d', server: 's2');
    await tester.pump();
    expect(typed(), '');
    await s.openGroup('a', server: 's1');
    await tester.pump();
    expect(typed(), 'for a');
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 3));
  });

  testWidgets('each new window is made edge to edge', (tester) async {
    final modes = <Object?>[];
    messenger.setMockMethodCallHandler(SystemChannels.platform, (c) async {
      if (c.method == 'SystemChrome.setEnabledSystemUIMode') modes.add(c.arguments);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
    edgeToEdge();
    expect(modes, hasLength(1));
    for (final s in [AppLifecycleState.paused, AppLifecycleState.resumed]) {
      binding.handleAppLifecycleStateChanged(s);
    }
    expect(modes, hasLength(1), reason: 'the same window');
    // Swiped away, staying connected; opened again.
    for (final s in [AppLifecycleState.paused, AppLifecycleState.detached, AppLifecycleState.resumed]) {
      binding.handleAppLifecycleStateChanged(s);
    }
    expect(modes, hasLength(2));
  });
}
