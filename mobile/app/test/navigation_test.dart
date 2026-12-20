// Discord's phone navigation: the trays the chat slides aside to show, swipe
// to reply, and the quick switcher. The trays share the screen with vertical
// scrolling, horizontal scrollers, the composer and Android's back gesture,
// so these drive real drags and flings through the gesture arena. The
// switcher's `quick_switch` and `note_visit` are faked (guild-core and
// guild-ffi test the ranking and the recents); its words are core's (Pure).
import 'dart:async';

import 'package:flutter/gestures.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore;
import 'package:signal_guilds/swipe_reply.dart';
import 'package:signal_guilds/switcher.dart';
import 'package:signal_guilds/trays.dart';

/// What the switcher's recents tell core.
class _Guild extends Fake implements Guild {
  final calls = <String>[];
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add('$method ${params['key']}');
  }
}

/// A store whose open chat changes.
class _Store extends Fake with ChangeNotifier implements GuildStore {
  @override
  final _Guild guild = _Guild();
  @override
  String? group = 'g0';
}

/// A chat like home's: a header, a horizontal emoji bar, a long message
/// list (each message swipeable), and a composer.
class _Chat extends StatefulWidget {
  const _Chat({required this.resetKey, this.members = true, this.edges = EdgeInsets.zero});
  final Object resetKey;
  final bool members;
  final EdgeInsets edges;
  @override
  State<_Chat> createState() => _ChatState();
}

class _ChatState extends State<_Chat> {
  final trays = GlobalKey<TraysState>();
  final list = ScrollController();
  final emoji = ScrollController();
  final replies = <int>[];

  /// The chat opened from inside the trays.
  String? group;
  void open(String g) => setState(() => group = g);

  @override
  Widget build(BuildContext context) => MediaQuery(
        data: MediaQuery.of(context).copyWith(systemGestureInsets: widget.edges),
        child: Trays(
          key: trays,
          resetKey: group ?? widget.resetKey,
          left: Builder(
            builder: (context) => ListView(children: [
              // A server on the rail: it opens that server's first channel.
              TextButton(
                onPressed: () => keepTrayOpen(context, () async {
                  await Future<void>.delayed(const Duration(milliseconds: 10));
                  setState(() => group = 'first channel');
                }),
                child: const Text('another server'),
              ),
              for (var i = 0; i < 40; i++) ListTile(title: Text('channel $i')),
            ]),
          ),
          right: widget.members ? ListView(children: const [ListTile(title: Text('a member'))]) : null,
          child: Scaffold(
            appBar: AppBar(title: const Text('general', key: ValueKey('header'))),
            body: Column(children: [
              SizedBox(
                height: 48,
                child: ListView(
                  key: const ValueKey('emoji-bar'),
                  controller: emoji,
                  scrollDirection: Axis.horizontal,
                  children: [for (var i = 0; i < 40; i++) const SizedBox(width: 48, child: Center(child: Text('🙂')))],
                ),
              ),
              Expanded(
                child: ListView.builder(
                  key: const ValueKey('messages'),
                  controller: list,
                  itemCount: 60,
                  itemBuilder: (_, i) => SwipeToReply(
                    enabled: i != 5,
                    onReply: () => setState(() => replies.add(i)),
                    child: SizedBox(height: 56, child: Align(alignment: Alignment.centerLeft, child: Text('message $i'))),
                  ),
                ),
              ),
              // Multi-line like the real one: its drags only win past the pan slop.
              const TextField(key: ValueKey('composer'), minLines: 1, maxLines: 5, decoration: InputDecoration(hintText: 'Message #general')),
            ]),
          ),
        ),
      );
}

Future<_ChatState> _pump(WidgetTester tester, {Object resetKey = 'general', bool members = true, EdgeInsets edges = EdgeInsets.zero}) async {
  await tester.pumpWidget(MaterialApp(home: _Chat(resetKey: resetKey, members: members, edges: edges)));
  return tester.state<_ChatState>(find.byType(_Chat));
}

void main() {
  group('trays', () {
    testWidgets('a drag from mid-chat opens the channels; one back closes them', (tester) async {
      final chat = await _pump(tester);
      final trays = chat.trays.currentState!;
      // The middle of the screen, over a message.
      await tester.dragFrom(tester.getCenter(find.byKey(const ValueKey('messages'))), const Offset(300, 0));
      await tester.pumpAndSettle();
      expect(trays.isDrawerOpen, isTrue);
      expect(trays.value, 1);
      expect(find.text('channel 0'), findsOneWidget);
      expect(chat.replies, isEmpty, reason: 'rightward is never a reply');

      // The chat slid over by the tray's width, as in Discord.
      expect(tester.getTopLeft(find.byKey(const ValueKey('header'))).dx, greaterThan(Trays.leftWidth(800) - 1));

      // A swipe back on what's left of the chat closes it.
      await tester.dragFrom(const Offset(700, 300), const Offset(-300, 0));
      await tester.pumpAndSettle();
      expect(trays.value, 0);
      expect(find.text('channel 0'), findsNothing, reason: 'a closed tray is not built');
    });

    testWidgets('it follows the finger and settles by how far and how fast', (tester) async {
      final chat = await _pump(tester);
      final trays = chat.trays.currentState!;
      final mid = tester.getCenter(find.byKey(const ValueKey('messages')));

      // Mid-drag, the chat is where the finger has it.
      final g = await tester.startGesture(mid);
      await g.moveBy(const Offset(30, 0));
      await g.moveBy(const Offset(70, 0));
      await tester.pump();
      expect(trays.value, closeTo(100 / Trays.leftWidth(800), 0.001));
      // Slowly, not halfway: back it goes.
      await tester.pump(const Duration(seconds: 1));
      await g.up();
      await tester.pumpAndSettle();
      expect(trays.value, 0);

      // A short flick opens it.
      await tester.flingFrom(mid, const Offset(80, 0), 1200);
      await tester.pumpAndSettle();
      expect(trays.isDrawerOpen, isTrue);

      // Slowly past halfway opens it too.
      trays.closeDrawer();
      await tester.pumpAndSettle();
      await tester.timedDragFrom(mid, const Offset(260, 0), const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(trays.isDrawerOpen, isTrue);

      // A flick back closes it even from most of the way open.
      await tester.flingFrom(const Offset(700, 300), const Offset(-60, 0), 1200);
      await tester.pumpAndSettle();
      expect(trays.value, 0);
    });

    testWidgets('a leftward drag off the messages opens the members; none at Home', (tester) async {
      var chat = await _pump(tester);
      // Nothing scrolls there, so the direction lock alone decides: 45° is
      // not sideways enough, however far across it goes.
      await tester.drag(find.byKey(const ValueKey('header')), const Offset(250, 250));
      await tester.pumpAndSettle();
      expect(chat.trays.currentState!.value, 0);
      // Alone in the arena there: it still waits to see a sideways drag.
      await tester.drag(find.byKey(const ValueKey('header')), const Offset(-250, 0));
      await tester.pumpAndSettle();
      expect(chat.trays.currentState!.isEndDrawerOpen, isTrue);
      expect(find.text('a member'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('tray-shut')));
      await tester.pumpAndSettle();
      expect(chat.trays.currentState!.value, 0);

      await tester.pumpWidget(const SizedBox());
      chat = await _pump(tester, members: false);
      await tester.drag(find.byKey(const ValueKey('header')), const Offset(-250, 0));
      await tester.pumpAndSettle();
      expect(chat.trays.currentState!.value, 0);
    });

    testWidgets('vertical scrolling still scrolls, diagonally too', (tester) async {
      final chat = await _pump(tester);
      await tester.drag(find.byKey(const ValueKey('messages')), const Offset(0, -300));
      await tester.pumpAndSettle();
      expect(chat.list.offset, greaterThan(200));
      final was = chat.list.offset;
      // Mostly down with some sideways wobble: still a scroll.
      await tester.drag(find.byKey(const ValueKey('messages')), const Offset(40, 200));
      await tester.pumpAndSettle();
      expect(chat.list.offset, lessThan(was - 100));
      expect(chat.trays.currentState!.value, 0);
      expect(chat.replies, isEmpty);
    });

    testWidgets('the horizontal emoji bar still scrolls, both ways', (tester) async {
      final chat = await _pump(tester);
      await tester.drag(find.byKey(const ValueKey('emoji-bar')), const Offset(-300, 0));
      await tester.pumpAndSettle();
      expect(chat.emoji.offset, greaterThan(200));
      expect(chat.trays.currentState!.value, 0, reason: 'not the members');
      await tester.drag(find.byKey(const ValueKey('emoji-bar')), const Offset(150, 0));
      await tester.pumpAndSettle();
      expect(chat.emoji.offset, lessThan(200));
      expect(chat.trays.currentState!.value, 0, reason: 'not the channels');
    });

    testWidgets('the composer keeps its drags', (tester) async {
      final chat = await _pump(tester);
      await tester.enterText(find.byKey(const ValueKey('composer')), 'a few words to drag the cursor through');
      await tester.drag(find.byKey(const ValueKey('composer')), const Offset(300, 0));
      await tester.pumpAndSettle();
      expect(chat.trays.currentState!.value, 0);
    });

    testWidgets("Android's back-gesture edges and a mouse are left alone", (tester) async {
      final chat = await _pump(tester, edges: const EdgeInsets.symmetric(horizontal: 24));
      await tester.dragFrom(const Offset(10, 300), const Offset(300, 0));
      await tester.pumpAndSettle();
      expect(chat.trays.currentState!.value, 0, reason: 'from the edge: the system back gesture');
      await tester.dragFrom(const Offset(100, 300), const Offset(300, 0), kind: PointerDeviceKind.mouse);
      await tester.pumpAndSettle();
      expect(chat.trays.currentState!.value, 0, reason: 'a mouse selects and scrolls');
      await tester.dragFrom(const Offset(100, 300), const Offset(300, 0));
      await tester.pumpAndSettle();
      expect(chat.trays.currentState!.isDrawerOpen, isTrue);
    });

    testWidgets('back closes an open tray, not the page; a new chat slides home', (tester) async {
      final chat = await _pump(tester);
      final trays = chat.trays.currentState!;
      trays.openDrawer();
      await tester.pumpAndSettle();
      expect(trays.isDrawerOpen, isTrue);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(trays.value, 0);
      expect(find.byKey(const ValueKey('header')), findsOneWidget);

      trays.openEndDrawer();
      await tester.pumpAndSettle();
      expect(trays.isEndDrawerOpen, isTrue);
      await tester.pumpWidget(const MaterialApp(home: _Chat(resetKey: 'random')));
      await tester.pumpAndSettle();
      expect(trays.value, 0);

      // Picking a server on the rail opens its first channel, but the
      // channel list stays out to pick from.
      trays.openDrawer();
      await tester.pumpAndSettle();
      await tester.tap(find.text('another server'));
      await tester.pumpAndSettle();
      expect(chat.group, 'first channel');
      expect(trays.isDrawerOpen, isTrue);
      // Anything else that opens a chat still slides it home.
      chat.open('a DM');
      await tester.pumpAndSettle();
      expect(trays.value, 0);
    });
  });

  group("iOS's edge swipe", () {
    /// A chat over its trays on [platform]; while [pending], there's a chat
    /// a jump came from to go back to (the store's backTo).
    Future<(TraysState, List<String>)> pump(WidgetTester tester, {TargetPlatform platform = TargetPlatform.iOS, bool pending = true}) async {
      final trays = GlobalKey<TraysState>();
      final went = <String>[];
      var back = pending;
      await tester.pumpWidget(MaterialApp(
        theme: ThemeData(platform: platform),
        home: Trays(
          key: trays,
          left: ListView(children: [for (var i = 0; i < 40; i++) ListTile(title: Text('channel $i'))]),
          right: const Text('members'),
          canEdgeBack: () => back,
          onEdgeBack: () {
            back = false;
            went.add('previous chat');
          },
          child: Scaffold(
            body: ListView.builder(
              itemCount: 60,
              itemBuilder: (_, i) => SwipeToReply(onReply: () {}, child: SizedBox(height: 56, child: Text('message $i'))),
            ),
          ),
        ),
      ));
      return (trays.currentState!, went);
    }

    testWidgets('from the edge after a jump: back to the chat before, once, without the channel list', (tester) async {
      final (trays, went) = await pump(tester);
      final gesture = await tester.startGesture(const Offset(4, 300));
      for (var i = 0; i < 10; i++) {
        await gesture.moveBy(const Offset(40, 0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      // The chat follows the finger, with nothing under it.
      expect(trays.value, greaterThan(0.5));
      expect(find.byKey(const ValueKey('tray-left')), findsNothing);
      await gesture.up();
      await tester.pumpAndSettle();
      expect(went, ['previous chat']);
      expect(trays.value, 0, reason: 'the chat slides home');

      // Nowhere left to go back to: the same swipe opens the channel list.
      await tester.dragFrom(const Offset(4, 300), const Offset(400, 0));
      await tester.pumpAndSettle();
      expect(went, ['previous chat']);
      expect(trays.isDrawerOpen, isTrue);
      expect(find.text('channel 0'), findsOneWidget);
    });

    testWidgets('a short slow pull from the edge goes nowhere; a quick flick goes back', (tester) async {
      final (trays, went) = await pump(tester);
      final gesture = await tester.startGesture(const Offset(4, 300));
      for (var i = 0; i < 10; i++) {
        await gesture.moveBy(const Offset(10, 0));
        await tester.pump(const Duration(milliseconds: 100));
      }
      await tester.pump(const Duration(milliseconds: 300));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(went, isEmpty);
      expect(trays.value, 0);
      expect(trays.isDrawerOpen, isFalse);

      await tester.flingFrom(const Offset(4, 300), const Offset(120, 0), 1500);
      await tester.pumpAndSettle();
      expect(went, ['previous chat']);
      expect(trays.value, 0);
    });

    testWidgets('only from the edge, and only on iOS', (tester) async {
      // Mid-chat: the channel list, as ever.
      var (trays, went) = await pump(tester);
      await tester.dragFrom(const Offset(200, 300), const Offset(400, 0));
      await tester.pumpAndSettle();
      expect(went, isEmpty);
      expect(trays.isDrawerOpen, isTrue);

      // Android has its own back for this (chatBack): the edge opens the list.
      (trays, went) = await pump(tester, platform: TargetPlatform.android);
      trays.closeDrawer();
      await tester.pumpAndSettle();
      await tester.dragFrom(const Offset(4, 300), const Offset(400, 0));
      await tester.pumpAndSettle();
      expect(went, isEmpty);
      expect(trays.isDrawerOpen, isTrue);
    });

    testWidgets('a tray that is out still slides as before', (tester) async {
      final (trays, went) = await pump(tester);
      trays.openEndDrawer();
      await tester.pumpAndSettle();
      // The chat's sliver at the left edge: a rightward swipe closes the members.
      await tester.dragFrom(const Offset(4, 300), const Offset(500, 0));
      await tester.pumpAndSettle();
      expect(trays.value, 0);
      expect(went, isEmpty);
    });
  });

  group('swipe to reply', () {
    testWidgets('pulling a message left past the mark replies, with the arrow showing', (tester) async {
      final chat = await _pump(tester);
      final msg = tester.getCenter(find.text('message 2'));
      final g = await tester.startGesture(msg);
      await g.moveBy(const Offset(-30, 0));
      await g.moveBy(const Offset(-20, 0));
      await tester.pump();
      expect(find.byKey(const ValueKey('swipe-reply-icon')), findsOneWidget);
      // It moved with the finger.
      expect(tester.getCenter(find.text('message 2')).dx, lessThan(msg.dx - 40));
      await g.moveBy(const Offset(-40, 0));
      await tester.pump();
      await g.up();
      await tester.pumpAndSettle();
      expect(chat.replies, [2]);
      expect(chat.trays.currentState!.value, 0, reason: 'the message took the swipe, not the members');
      expect(find.byKey(const ValueKey('swipe-reply-icon')), findsNothing, reason: 'and slid back');
    });

    testWidgets('a short pull, or one where replying is off, does not reply', (tester) async {
      final chat = await _pump(tester);
      await tester.drag(find.text('message 3'), const Offset(-40, 0));
      await tester.pumpAndSettle();
      expect(chat.replies, isEmpty);
      // Message 5 can't be replied to: the swipe goes on to the members.
      await tester.drag(find.text('message 5'), const Offset(-200, 0));
      await tester.pumpAndSettle();
      expect(chat.replies, isEmpty);
      expect(chat.trays.currentState!.isEndDrawerOpen, isTrue);
    });

    testWidgets('the message keeps its width and its state, on or off', (tester) async {
      Widget page(bool on) => MaterialApp(
            home: Scaffold(
              body: ListView(children: [
                SwipeToReply(enabled: on, onReply: () {}, child: const _Counter(key: ValueKey('tile'))),
              ]),
            ),
          );
      await tester.pumpWidget(page(true));
      expect(tester.getSize(find.byKey(const ValueKey('tile'))).width, 800, reason: 'laid out as without the swipe');
      await tester.tap(find.byKey(const ValueKey('tile')));
      await tester.pump();
      expect(find.text('tapped 1'), findsOneWidget);
      // Slowmode turns posting off and on: the message isn't rebuilt from scratch.
      await tester.pumpWidget(page(false));
      await tester.pumpWidget(page(true));
      expect(find.text('tapped 1'), findsOneWidget);
    });

    testWidgets('a long press is still a long press', (tester) async {
      var pressed = 0;
      await tester.pumpWidget(MaterialApp(
        home: Scaffold(
          body: SwipeToReply(
            onReply: () {},
            child: InkWell(onLongPress: () => pressed++, child: const SizedBox(height: 56, width: 400, child: Text('hold me'))),
          ),
        ),
      ));
      await tester.longPress(find.text('hold me'));
      expect(pressed, 1);
    });
  });

  group('quick switcher', () {
    test('each chat opened is noted with core, once a change, from the first ask', () {
      final store = _Store();
      noteVisits(store);
      noteVisits(store);
      store
        ..group = 'g1'
        ..notifyListeners()
        ..notifyListeners()
        ..group = null
        ..notifyListeners()
        ..group = 'g0'
        ..notifyListeners();
      expect(store.guild.calls, ['note_visit g0', 'note_visit g1', 'note_visit g0'], reason: 'listening once; nothing open is no visit');
    });

    Map<String, dynamic> item(String kind, String id, String name, {String? context, int unread = 0, int mentions = 0, String? group}) =>
        {'kind': kind, 'id': id, 'name': name, 'context': context, 'unread': unread, 'mentions': mentions, 'muted': false, 'group': group ?? id};

    testWidgets('asks core, leaving out what is open, lists what it ranks, and picks', (tester) async {
      final asked = <Map<String, dynamic>>[];
      final picked = <String>[];
      Future<dynamic> call(String method, [Map<String, dynamic> p = const {}]) async {
        expect(method, 'quick_switch');
        asked.add(p);
        final q = p['query'] as String;
        if (q.isEmpty) return [item('channel', 'g1', 'general', context: 'Night Owls', unread: 3)];
        if (q.startsWith('@')) return [item('person', 'ada', 'Ada', mentions: 2, group: 'dm1')];
        return [item('channel', 'g2', 'gen-art', context: 'Night Owls'), item('voice', 'v1', 'Lounge')];
      }

      await tester.pumpWidget(MaterialApp(
        home: QuickSwitcher(call: call, open: const ['g0'], onPick: (it) => picked.add(it['name'] as String)),
      ));
      await tester.pumpAndSettle();
      expect(
          asked.single,
          {
            'query': '',
            'open': ['g0']
          },
          reason: 'as many as core shows, as the desktop');
      expect(find.text('RECENT AND UNREAD'), findsOneWidget);
      expect(find.text('general'), findsOneWidget);
      expect(find.text('Night Owls'), findsOneWidget);

      // A prefix chip: people only.
      await tester.tap(find.text('@ People'));
      await tester.pumpAndSettle();
      expect(asked.last['query'], '@');
      expect(find.text('Ada'), findsOneWidget);
      expect(find.text('2'), findsOneWidget, reason: 'mentions badge');
      expect(find.text('RECENT AND UNREAD'), findsNothing);

      // Another chip swaps the prefix, keeping what was typed.
      await tester.enterText(find.byKey(const ValueKey('switcher-box')), '@gen');
      await tester.tap(find.text('# Channels'));
      await tester.pumpAndSettle();
      expect(asked.last['query'], '#gen');

      // Enter goes to the top result; a tap to any.
      await tester.testTextInput.receiveAction(TextInputAction.go);
      expect(picked, ['gen-art']);
      await tester.tap(find.text('Lounge'));
      expect(picked, ['gen-art', 'Lounge']);
    });

    testWidgets('only the newest query’s answer is shown', (tester) async {
      final slow = Completer<dynamic>();
      Future<dynamic> call(String method, [Map<String, dynamic> p = const {}]) {
        final q = p['query'] as String;
        if (q == 'a') return slow.future;
        if (q == 'ab') return Future.value([item('channel', 'g2', 'abacus')]);
        return Future.value(<dynamic>[]);
      }

      await tester.pumpWidget(MaterialApp(home: QuickSwitcher(call: call, onPick: (_) {})));
      await tester.pumpAndSettle();
      expect(find.textContaining('Nothing recent'), findsOneWidget);
      await tester.enterText(find.byKey(const ValueKey('switcher-box')), 'zz');
      await tester.pumpAndSettle();
      expect(find.textContaining('Nothing by that name'), findsOneWidget, reason: 'core’s words, as the desktop’s');
      await tester.enterText(find.byKey(const ValueKey('switcher-box')), 'a');
      await tester.enterText(find.byKey(const ValueKey('switcher-box')), 'ab');
      await tester.pumpAndSettle();
      expect(find.text('abacus'), findsOneWidget);
      slow.complete([item('channel', 'g9', 'aardvark')]);
      await tester.pumpAndSettle();
      expect(find.text('aardvark'), findsNothing);
      expect(find.text('abacus'), findsOneWidget);
    });
  });
}

/// A message with some state of its own.
class _Counter extends StatefulWidget {
  const _Counter({super.key});
  @override
  State<_Counter> createState() => _CounterState();
}

class _CounterState extends State<_Counter> {
  int taps = 0;
  @override
  Widget build(BuildContext context) => GestureDetector(
        onTap: () => setState(() => taps++),
        child: Container(height: 56, color: Colors.transparent, child: Text('tapped $taps')),
      );
}
