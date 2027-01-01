// Discord's ways through a chat's history (jump.dart): the NEW line and
// opening at it, the unread bar, Jump to present, and a reply's quote
// taking you to its original (paging back for it, or saying it's gone).
// The channel and thread screens draw their messages with [JumpList]; here
// it draws plain rows of a known height, so positions can be checked.
// guild-core and guild-ffi test the marker and depths themselves.
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/held_rows.dart';
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show Json;
import 'package:signal_guilds/theme.dart';

const rowHeight = 60.0;

/// Messages [from] to [to] (exclusive), oldest first, from three people;
/// [quotes] maps a message to the one it replies to.
List<Json> messages(int from, int to, {Map<int, int> quotes = const {}, Set<int> deleted = const {}, int base = 1000}) => [
      for (var i = from; i < to; i++)
        {
          'author': 'a${i % 3}',
          'sent_at': base + i,
          'body': 'message $i',
          if (quotes[i] != null) 'quote': {'author': 'a${quotes[i]! % 3}', 'sent_at': 1000 + quotes[i]!, 'text': 'message ${quotes[i]}'},
          if (deleted.contains(i)) 'deleted': true,
        }
    ];

String keyOf(int i) => 'a${i % 3}:${1000 + i}';

class _Chat extends StatefulWidget {
  const _Chat({super.key, required this.initial, this.newAt, this.reverse = true, this.all, this.base = 1000, this.waits = false});
  final List<Json> initial;
  final int base;
  final int? newAt;
  final bool reverse;

  /// The chat waits for its newest message to be read (store.readWaits).
  final bool waits;

  /// Everything, for paging back (null: nothing more).
  final List<Json>? all;
  @override
  State<_Chat> createState() => _ChatState();
}

class _ChatState extends State<_Chat> {
  late ChatJumps jumps = ChatJumps(reverse: widget.reverse);
  late List<Json> msgs = widget.initial;
  late String? newKey = widget.newAt == null ? null : 'a${widget.newAt! % 3}:${widget.base + widget.newAt!}';

  /// Which chat is open, and where chats were left (as the store keeps).
  String place = 'general';
  final spots = ScrollSpots();

  /// Away on a screen without the list (a forum, say): the list is gone,
  /// and comes back with a new [ChatJumps], as the channel screen does.
  bool away = false;
  final _old = <ChatJumps>[];
  late Json? unread = widget.newAt == null
      ? null
      : {
          'count': widget.initial.where((m) => (m['sent_at'] as int) >= widget.base + widget.newAt!).length,
          'more': false,
          'sent_at': widget.base + widget.newAt!
        };
  Object visit = 1;
  int marked = 0;

  /// Times the list said its newest message is in view.
  int told = 0;
  final asked = <String>[];

  Future<bool> reachBack(String author, int at) async {
    asked.add('$author:$at');
    final all = widget.all;
    if (all == null || !all.any((m) => m['author'] == author && m['sent_at'] == at)) return false;
    setState(() => msgs = all);
    return true;
  }

  void add(Json m) => setState(() => msgs = [...msgs, m]);

  /// Someone is typing: a line under the list, as the channel has.
  bool typing = false;
  void setTyping(bool on) => setState(() => typing = on);

  /// Several messages in one frame, as the typing line goes.
  void burst(List<Json> ms) => setState(() {
        typing = false;
        msgs = [...msgs, ...ms];
      });

  /// Message [i]'s row grows, as when its image loads.
  void grow(int i) => setState(() => msgs = [
        for (final m in msgs) m['body'] == 'message $i' ? {...m, 'tall': true} : m
      ]);

  /// Another chat is opened.
  void open(List<Json> m) => setState(() {
        msgs = m;
        visit = 2;
      });

  /// Chat [to] is opened, showing [m]; [newAt]: its first unread message.
  void go(String to, List<Json> m, {int? newAt}) => setState(() {
        place = to;
        msgs = m;
        newKey = newAt == null ? null : messageKey(m.firstWhere((x) => x['body'] == 'message $newAt'));
        unread = newAt == null ? null : {'count': 1, 'more': false, 'sent_at': widget.base + newAt};
        visit = (visit as int) + 1;
      });

  /// We acted in the chat (the store saw `acted_in` pass the marker's):
  /// its marker goes, and with it the line and the bar.
  void acted({Json? mine}) => setState(() {
        if (mine != null) msgs = [...msgs, mine];
        newKey = null;
        unread = null;
      });

  void leaveList() => setState(() => away = true);
  void backToList(String to, List<Json> m) => setState(() {
        away = false;
        _old.add(jumps);
        jumps = ChatJumps(reverse: widget.reverse);
        place = to;
        msgs = m;
        visit = (visit as int) + 1;
      });

  @override
  void dispose() {
    jumps.dispose();
    for (final j in _old) {
      j.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: buildTheme(),
        home: Scaffold(
          body: Column(children: [
            Expanded(
              child: away
                  ? const Text('a forum')
                  : JumpList(
                      key: const ValueKey('list'),
                      jumps: jumps,
                      messages: msgs,
                      place: place,
                      spots: spots,
                      reachBack: widget.all == null ? null : reachBack,
                      visit: widget.reverse ? visit : null,
                      newKey: newKey,
                      unread: unread,
                      present: widget.reverse,
                      onNewest: widget.waits ? (_) => told++ : null,
                      onMarkRead: () => setState(() {
                        marked++;
                        unread = null;
                      }),
                      end: const SizedBox(height: 40, child: Text('Welcome to #general!')),
                      row: (context, i) {
                        final m = msgs[i];
                        final q = m['quote'] as Json?;
                        return SizedBox(
                          height: m['tall'] == true ? 260 : rowHeight,
                          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                            if (q != null)
                              GestureDetector(
                                key: ValueKey('quote ${m['body']}'),
                                onTap: () => jumps.toOriginal(q, reachBack: widget.all == null ? null : reachBack),
                                child: Text('↱ ${q['text']}'),
                              ),
                            Text(m['body'] as String),
                          ]),
                        );
                      },
                    ),
            ),
            if (typing) const SizedBox(height: 50, child: Text('Grace is typing…')),
            const SizedBox(height: 48, child: Placeholder()),
          ]),
        ),
      );
}

Future<_ChatState> _pump(WidgetTester tester, _Chat chat) async {
  await tester.pumpWidget(chat);
  await tester.pumpAndSettle();
  return tester.state<_ChatState>(find.byType(_Chat));
}

/// The list's box on screen.
Rect listRect(WidgetTester tester) => tester.getRect(find.byType(HeldRows));

/// [text]'s row is built and inside the list's box.
bool onScreen(WidgetTester tester, String text) {
  final f = find.text(text);
  if (f.evaluate().isEmpty) return false;
  final r = tester.getRect(f);
  final l = listRect(tester);
  return r.top >= l.top - 1 && r.bottom <= l.bottom + 1;
}

/// Let flashes and notes run out, so no timer is left at the end.
Future<void> settleTimers(WidgetTester tester) async {
  await tester.pump(ChatJumps.flashFor);
  await tester.pump(ChatJumps.noteFor);
  await tester.pumpAndSettle();
}

void main() {
  test('the bar says how many since when, on the phone’s own clock and zone (core’s words)', () {
    final now = DateTime(2026, 12, 15, 23, 0);
    int at(DateTime d) => d.millisecondsSinceEpoch;
    // flutter_test's 12-hour clock; the times are this machine's local ones.
    expect(Pure.unreadBar(4, false, at(DateTime(2026, 12, 15, 22, 15)), now: now), '4 new messages since 10:15 PM');
    expect(Pure.unreadBar(1, false, at(DateTime(2026, 12, 15, 9, 5)), now: now), '1 new message since 9:05 AM');
    expect(Pure.unreadBar(2000, true, at(DateTime(2026, 12, 14, 22, 15)), now: now), '2000+ new messages since yesterday at 10:15 PM');
    expect(Pure.sinceLabel(at(DateTime(2026, 12, 13, 8, 0)), now: now), 'Dec 13 at 8:00 AM');
    expect(Pure.sinceLabel(at(DateTime(2025, 12, 13, 8, 0)), now: now), 'Dec 13, 2025 at 8:00 AM');
  });

  testWidgets('the NEW line sits right above the first unread message, and the chat opens there', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 40));
    expect(find.byType(NewDivider), findsOneWidget);
    final line = tester.getRect(find.byType(NewDivider));
    final first = tester.getRect(find.text('message 40'));
    final before = tester.getRect(find.text('message 39'));
    expect(first.top - line.bottom, inInclusiveRange(0, 2), reason: 'right above the first unread');
    expect(before.bottom, lessThanOrEqualTo(line.top + 1), reason: 'the last read message is above it');
    // Opened at the line, near the top of the list (under the bar), not at
    // the newest message.
    expect(line.top - listRect(tester).top, inInclusiveRange(0, 24));
    expect(onScreen(tester, 'message 59'), isFalse);
    // Twenty unread messages are more than a screen: Jump to present offers the rest.
    expect(find.text('Jump To Present'), findsOneWidget);
    expect(chat.jumps.presentLabel, "You're viewing older messages");
  });

  testWidgets('with nothing unread it opens at the newest message, and so does the next chat', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60)));
    expect(find.byType(NewDivider), findsNothing);
    expect(find.byKey(const ValueKey('unread-bar')), findsNothing);
    expect(onScreen(tester, 'message 59'), isTrue);
    expect(find.text('Jump To Present'), findsNothing);

    // Scrolled up, then another chat opens: at its newest.
    await tester.drag(find.byType(HeldRows), const Offset(0, 900));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 59'), isFalse);
    chat.open(messages(100, 160));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 159'), isTrue);
  });

  testWidgets('the unread bar: how many since when; a tap goes back to the line; Mark as read puts it away, the line stays',
      (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 40));
    expect(find.textContaining('20 new messages since '), findsOneWidget);
    expect(find.text('Mark As Read'), findsOneWidget);

    // Read down to the newest: the line goes out of view above, the bar stays.
    await tester.tap(find.text('Jump To Present'));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 59'), isTrue);
    expect(onScreen(tester, 'message 40'), isFalse);
    expect(find.byKey(const ValueKey('unread-bar')), findsOneWidget);

    // A tap on the bar: back at the line.
    await tester.tap(find.byKey(const ValueKey('unread-bar')));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 40'), isTrue);
    expect(tester.getRect(find.byType(NewDivider)).top - listRect(tester).top, inInclusiveRange(0, 24));

    await tester.tap(find.text('Mark As Read'));
    await tester.pumpAndSettle();
    expect(chat.marked, 1);
    expect(find.byKey(const ValueKey('unread-bar')), findsNothing);
    expect(find.byType(NewDivider), findsOneWidget, reason: 'the line stays until the chat is left');
  });

  test('acting since the marker was taken: guild-core’s acted_in has passed its acted', () {
    expect(actedSince({'acted': 3}, 4), isTrue);
    expect(actedSince({'acted': 3}, 3), isFalse, reason: 'nothing since it opened');
    expect(actedSince({'count': 1}, 1), isTrue, reason: 'none before it opened');
    expect(actedSince(null, 4), isFalse, reason: 'no marker to put away');
    expect(actedSince({'acted': 3}, null), isFalse, reason: 'couldn’t ask');
  });

  testWidgets('acting in the chat puts the line and the bar away; where you are stays', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 30), newAt: 25));
    expect(find.byType(NewDivider), findsOneWidget);
    expect(find.byKey(const ValueKey('unread-bar')), findsOneWidget);
    expect(onScreen(tester, 'message 29'), isTrue);
    chat.acted(mine: {'author': 'me', 'sent_at': 2000, 'body': 'on it'});
    await tester.pumpAndSettle();
    expect(find.byType(NewDivider), findsNothing);
    expect(find.byKey(const ValueKey('unread-bar')), findsNothing);
    expect(onScreen(tester, 'on it'), isTrue);
    expect(onScreen(tester, 'message 25'), isTrue);
  });

  testWidgets('a chat opened at its NEW line stays there as a picture below it loads, near the newest too', (tester) async {
    double under() => tester.getRect(find.byType(NewDivider)).top - listRect(tester).top;
    // Two unread messages: all of it fits, the newest at the bottom.
    var chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 58));
    expect(chat.jumps.atNewest, isTrue);
    expect(under(), greaterThan(200));
    // There's room above: the line goes up, the newest stays in view.
    chat.grow(59);
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 59'), isTrue);
    expect(under(), greaterThan(8));
    // Then not under the bar: 8 px from the top, however much more comes.
    chat.grow(58);
    await tester.pumpAndSettle();
    expect(under(), closeTo(8, 0.1));
    expect(onScreen(tester, 'message 58'), isTrue);

    // One that opened a little up from the newest already.
    await tester.pumpWidget(const SizedBox());
    chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 52));
    final up = chat.jumps.controller.position;
    expect(up.pixels, inInclusiveRange(1, ChatJumps.keepPlaceFrom), reason: 'the case this is about');
    expect(under(), closeTo(8, 0.1));
    chat.grow(59);
    await tester.pumpAndSettle();
    expect(under(), closeTo(8, 0.1));
    // Someone types: a line under the list.
    chat.setTyping(true);
    await tester.pumpAndSettle();
    expect(under(), closeTo(8, 0.1));
    chat.setTyping(false);
    await tester.pumpAndSettle();
    expect(under(), closeTo(8, 0.1));
  });

  testWidgets('the NEW line is let go once the reader scrolls, writes, or a message comes in at the newest', (tester) async {
    // Scrolled: at the newest, that one stays in view again.
    var chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 52));
    await tester.drag(find.byType(HeldRows), const Offset(0, -200));
    await tester.pumpAndSettle();
    expect(chat.jumps.controller.position.pixels, 0);
    chat.grow(59);
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 59'), isTrue);
    expect(chat.jumps.controller.position.pixels, 0);

    // A message comes in: followed, as anywhere at the newest.
    await tester.pumpWidget(const SizedBox());
    chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 54));
    expect(chat.jumps.controller.position.pixels, 0);
    for (var i = 60; i < 64; i++) {
      chat.add(messages(i, i + 1).single);
      await tester.pumpAndSettle();
    }
    expect(onScreen(tester, 'message 63'), isTrue);
    expect(chat.jumps.controller.position.pixels, 0);

    // The keyboard: what's being answered stays over it.
    await tester.pumpWidget(const SizedBox());
    chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 54));
    tester.view.viewInsets = FakeViewPadding(bottom: 250 * tester.view.devicePixelRatio);
    addTearDown(tester.view.resetViewInsets);
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 59'), isTrue);
  });

  testWidgets('"read only at the newest": the first unread message is never pushed out of sight and taken for read', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 52, waits: true));
    chat.told = 0;
    chat.grow(59);
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 52'), isTrue);
    expect(chat.told, 0, reason: 'the newest is out of view now: nothing says it was seen');
    await tester.drag(find.byType(HeldRows), const Offset(0, -400));
    await tester.pumpAndSettle();
    expect(chat.told, greaterThan(0));
  });

  testWidgets('Jump to present: a screen up, or when newer messages come in below', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60)));
    // Less than a screen up: nothing yet.
    await tester.drag(find.byType(HeldRows), const Offset(0, 200));
    await tester.pumpAndSettle();
    expect(find.text('Jump To Present'), findsNothing);
    // Sending takes us down to what we sent, as in Discord.
    chat.add({'author': 'me', 'sent_at': 2000, 'body': 'mine', 'is_me': true});
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'mine'), isTrue);
    expect(find.text('Jump To Present'), findsNothing);
    // Someone else's below, while scrolled up: Jump to present says so.
    await tester.drag(find.byType(HeldRows), const Offset(0, 200));
    await tester.pumpAndSettle();
    expect(find.text('Jump To Present'), findsNothing);
    chat.add({'author': 'a1', 'sent_at': 2001, 'body': 'theirs'});
    await tester.pumpAndSettle();
    expect(find.text('1 new message'), findsOneWidget);
    expect(find.text('Jump To Present'), findsOneWidget);
    await tester.tap(find.text('Jump To Present'));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'theirs'), isTrue);
    expect(find.text('Jump To Present'), findsNothing);
    expect(chat.jumps.newBelow, 0);

    // More than a screen up.
    await tester.drag(find.byType(HeldRows), const Offset(0, 1000));
    await tester.pumpAndSettle();
    expect(find.text("You're viewing older messages"), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('jump-to-present')));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'theirs'), isTrue);
    // At the newest, new messages just show.
    chat.add({'author': 'a2', 'sent_at': 2002, 'body': 'another'});
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'another'), isTrue);
    expect(find.text('Jump To Present'), findsNothing);
  });

  testWidgets('scrolled up, a message coming in leaves the view where it is', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 40));
    // The bar's tap puts the NEW line at the top; then someone posts.
    await tester.tap(find.text('Jump To Present'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('unread-bar')));
    await tester.pumpAndSettle();
    final line = tester.getRect(find.byType(NewDivider));
    final row = tester.getRect(find.text('message 45'));
    chat.add({'author': 'a1', 'sent_at': 2001, 'body': 'theirs'});
    await tester.pump();
    // In the very frame it arrives, not a frame later.
    expect(tester.getRect(find.byType(NewDivider)).top, moreOrLessEquals(line.top, epsilon: 1));
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byType(NewDivider)).top, moreOrLessEquals(line.top, epsilon: 1));
    expect(tester.getRect(find.text('message 45')).top, moreOrLessEquals(row.top, epsilon: 1));
    // Several at once, of different heights, and a drag afterwards goes
    // the way the finger does.
    chat.add({'author': 'a2', 'sent_at': 2002, 'body': 'more'});
    chat.add({'author': 'a0', 'sent_at': 2003, 'body': 'and more', 'quote': {'author': 'a1', 'sent_at': 2001, 'text': 'theirs'}});
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byType(NewDivider)).top, moreOrLessEquals(line.top, epsilon: 1));
    expect(find.text('3 new messages'), findsOneWidget);
    await tester.timedDrag(find.byType(HeldRows), const Offset(0, 100), const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byType(NewDivider)).top, moreOrLessEquals(line.top + 100, epsilon: 1));
    // At the newest, they show at the bottom as before.
    await tester.tap(find.text('Jump To Present'));
    await tester.pumpAndSettle();
    chat.add({'author': 'a1', 'sent_at': 2004, 'body': 'newest'});
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'newest'), isTrue);
    expect(find.text('Jump To Present'), findsNothing);
  });

  testWidgets('scrolled up, the place holds whatever changes below: an image loading, the typing line, a burst',
      (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 40));
    final line = tester.getRect(find.byType(NewDivider)).top;
    double now() => tester.getRect(find.byType(NewDivider)).top;
    expect(onScreen(tester, 'message 45'), isTrue);
    // An image loads in a row below the line, in view.
    chat.grow(45);
    await tester.pump();
    expect(now(), moreOrLessEquals(line, epsilon: 1), reason: 'a row in view grew');
    // And in one built just out of view below.
    chat.grow(50);
    await tester.pump();
    expect(now(), moreOrLessEquals(line, epsilon: 1), reason: 'a row out of view grew');
    // The typing line takes room under the list, then gives it back.
    chat.setTyping(true);
    await tester.pump();
    expect(now(), moreOrLessEquals(line, epsilon: 1), reason: 'the view got shorter');
    chat.setTyping(false);
    await tester.pump();
    expect(now(), moreOrLessEquals(line, epsilon: 1), reason: 'the view got taller');
    // Five messages in one frame, one of them tall, with the typing line
    // going in the same frame.
    chat.setTyping(true);
    await tester.pump();
    chat.burst([
      for (var i = 0; i < 5; i++) {'author': 'a${i % 3}', 'sent_at': 2001 + i, 'body': 'burst $i', if (i == 2) 'tall': true},
    ]);
    await tester.pump();
    expect(now(), moreOrLessEquals(line, epsilon: 1), reason: 'a burst');
    await tester.pumpAndSettle();
    expect(now(), moreOrLessEquals(line, epsilon: 1));
    expect(find.text('5 new messages'), findsOneWidget);
  });

  // The app in the background draws nothing: what came meanwhile is all
  // there in the first frame back.
  testWidgets('scrolled up, the place holds however many came in at once', (tester) async {
    for (final n in [20, 60, 200]) {
      final chat = await _pump(tester, _Chat(initial: messages(0, 60), newAt: 40));
      final line = tester.getRect(find.byType(NewDivider)).top;
      chat.burst([
        for (var i = 0; i < n; i++) {'author': 'a${i % 3}', 'sent_at': 2001 + i, 'body': 'burst $i', if (i % 3 == 2) 'tall': true},
      ]);
      await tester.pump();
      expect(find.byType(NewDivider), findsOneWidget, reason: '$n');
      expect(tester.getRect(find.byType(NewDivider)).top, moreOrLessEquals(line, epsilon: 1), reason: '$n');
      await tester.pumpAndSettle();
      expect(tester.getRect(find.byType(NewDivider)).top, moreOrLessEquals(line, epsilon: 1), reason: '$n');
      expect(find.text('$n new messages'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('a drag or fling still goes where it’s taken, and the place holds after it', (tester) async {
    // The same fling twice, the second with a message coming in while it
    // moves: it goes on just as far.
    Future<double> fling({required bool arrive}) async {
      final chat = await _pump(tester, _Chat(key: UniqueKey(), initial: messages(0, 60), newAt: 40));
      final start = tester.getRect(find.byType(NewDivider)).top;
      await tester.fling(find.byType(HeldRows), const Offset(0, 60), 600);
      await tester.pump(const Duration(milliseconds: 50));
      final moving = tester.getRect(find.byType(NewDivider)).top;
      expect(moving, greaterThan(start + 20), reason: 'it follows the finger');
      if (arrive) {
        chat.add({'author': 'a1', 'sent_at': 2001, 'body': 'theirs', 'tall': true});
        await tester.pump();
        expect(tester.getRect(find.byType(NewDivider)).top, greaterThanOrEqualTo(moving - 1), reason: 'not knocked back');
      }
      await tester.pumpAndSettle();
      return tester.getRect(find.byType(NewDivider)).top - start;
    }

    final plain = await fling(arrive: false);
    final busy = await fling(arrive: true);
    expect(plain, greaterThan(100));
    expect(busy, moreOrLessEquals(plain, epsilon: 4));
    // Wherever it stopped, the place holds.
    final chat = tester.state<_ChatState>(find.byType(_Chat));
    final stopped = tester.getRect(find.byType(NewDivider)).top;
    chat.add({'author': 'a2', 'sent_at': 2002, 'body': 'more'});
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byType(NewDivider)).top, moreOrLessEquals(stopped, epsilon: 1));
  });

  testWidgets('a message coming in during a jump: it still lands on its message', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60, quotes: {59: 30})));
    await tester.tap(find.byKey(const ValueKey('quote message 59')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    chat.add({'author': 'a1', 'sent_at': 2001, 'body': 'theirs'});
    await tester.pumpAndSettle();
    expect(chat.jumps.flashing, keyOf(30));
    final list = listRect(tester);
    final row = tester.getRect(find.ancestor(of: find.text('message 30'), matching: find.byType(SizedBox)).first);
    expect(row.center.dy, moreOrLessEquals(list.center.dy, epsilon: 1), reason: 'in the middle, as a jump leaves it');
    await settleTimers(tester);
  });

  testWidgets('in a thread, replies coming in leave the view where it is', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 40), reverse: false));
    await tester.drag(find.byType(HeldRows), const Offset(0, -900));
    await tester.pumpAndSettle();
    final row = tester.getRect(find.text('message 20'));
    chat.add({'author': 'a1', 'sent_at': 2001, 'body': 'a reply'});
    await tester.pumpAndSettle();
    expect(tester.getRect(find.text('message 20')).top, moreOrLessEquals(row.top, epsilon: 1));
  });

  testWidgets('a reply’s quote goes to its original and flashes it', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60, quotes: {59: 12})));
    expect(onScreen(tester, 'message 12'), isFalse);
    await tester.tap(find.byKey(const ValueKey('quote message 59')));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 12'), isTrue);
    expect(chat.jumps.flashing, keyOf(12));
    // The flash is the accent's tint behind the row.
    final box = tester.widget<AnimatedContainer>(find.ancestor(of: find.text('message 12'), matching: find.byType(AnimatedContainer)).first);
    expect((box.decoration as BoxDecoration?)?.color ?? Colors.transparent, Palette.accent.withAlpha(0x33));
    await settleTimers(tester);
    expect(chat.jumps.flashing, isNull);
  });

  testWidgets('an original further back than what’s shown: it pages back for it', (tester) async {
    final all = messages(0, 300, quotes: {299: 4});
    final chat = await _pump(tester, _Chat(initial: all.sublist(250), all: all));
    expect(find.text('message 4'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('quote message 299')));
    await tester.pumpAndSettle();
    expect(chat.asked, [keyOf(4)]);
    expect(chat.msgs.length, 300);
    expect(onScreen(tester, 'message 4'), isTrue);
    expect(chat.jumps.flashing, keyOf(4));
    await settleTimers(tester);
  });

  testWidgets('a deleted or missing original says so', (tester) async {
    final all = messages(0, 60, quotes: {59: 30, 58: 3}, deleted: {30});
    final chat = await _pump(tester, _Chat(initial: all.sublist(10), all: all.sublist(10)));
    // Shown as "This message was deleted.": nothing to go to.
    await tester.tap(find.byKey(const ValueKey('quote message 59')));
    await tester.pumpAndSettle();
    expect(find.text('Original message was deleted'), findsOneWidget);
    expect(chat.jumps.flashing, isNull);
    await settleTimers(tester);
    expect(find.text('Original message was deleted'), findsNothing);
    // Gone from the chat: paging back can't find it.
    await tester.tap(find.byKey(const ValueKey('quote message 58')));
    await tester.pumpAndSettle();
    expect(chat.asked, [keyOf(3)]);
    expect(find.text('Original message was deleted'), findsOneWidget);
    expect(onScreen(tester, 'message 59'), isTrue, reason: 'it stays where it was');
    await settleTimers(tester);
  });

  testWidgets('in a thread (oldest first) a quote goes to its original too', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 40, quotes: {39: 1}), reverse: false));
    expect(onScreen(tester, 'message 0'), isTrue, reason: 'a thread opens at its root');
    await tester.drag(find.byType(HeldRows), const Offset(0, -3000));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 1'), isFalse);
    await tester.tap(find.byKey(const ValueKey('quote message 39')));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 1'), isTrue);
    expect(chat.jumps.flashing, keyOf(1));
    expect(find.text('Jump To Present'), findsNothing, reason: 'threads leave it out');
    await settleTimers(tester);
  });

  test('where chats were left: kept per chat, forgotten at the newest', () {
    final spots = ScrollSpots();
    spots.leave('general', (key: 'a1:1040', below: 12));
    spots.leave('random', (key: 'a2:1100', below: 0));
    spots.leave(null, (key: 'a0:1', below: 0));
    expect(spots.of('general'), (key: 'a1:1040', below: 12.0));
    spots.leave('general', null);
    expect(spots.of('general'), isNull, reason: 'left at the newest message');
    expect(spots.of('random')?.key, 'a2:1100');
    expect(spots.of(null), isNull);
  });

  testWidgets('each chat opens where it was left; one left at the newest opens there', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60)));
    await tester.drag(find.byType(HeldRows), const Offset(0, 900));
    await tester.pumpAndSettle();
    final was = tester.getRect(find.text('message 40'));
    expect(onScreen(tester, 'message 59'), isFalse);
    expect(chat.jumps.spot, isNotNull);

    // Another chat opens at its newest, as before.
    chat.go('random', messages(100, 160));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 159'), isTrue);

    // Back: the same rows where they were, to the pixel.
    chat.go('general', messages(0, 60));
    await tester.pumpAndSettle();
    expect(tester.getRect(find.text('message 40')).top, moreOrLessEquals(was.top, epsilon: 1));
    expect(onScreen(tester, 'message 59'), isFalse);
    expect(find.text("You're viewing older messages"), findsOneWidget, reason: 'Jump to present still offers the way down');

    // Read down to the newest and leave: it opens at the newest again.
    await tester.tap(find.text('Jump To Present'));
    await tester.pumpAndSettle();
    chat.go('random', messages(100, 160));
    await tester.pumpAndSettle();
    chat.go('general', messages(0, 60));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 59'), isTrue);
    expect(find.text('Jump To Present'), findsNothing);

    // And through a screen without the list (a forum): still kept.
    await tester.drag(find.byType(HeldRows), const Offset(0, 900));
    await tester.pumpAndSettle();
    final again = tester.getRect(find.text('message 40'));
    chat.leaveList();
    await tester.pumpAndSettle();
    chat.backToList('general', messages(0, 60));
    await tester.pumpAndSettle();
    expect(tester.getRect(find.text('message 40')).top, moreOrLessEquals(again.top, epsilon: 1));
  });

  testWidgets('a NEW line wins over where the chat was left', (tester) async {
    final chat = await _pump(tester, _Chat(initial: messages(0, 60)));
    await tester.drag(find.byType(HeldRows), const Offset(0, 2000));
    await tester.pumpAndSettle();
    expect(onScreen(tester, 'message 50'), isFalse);
    chat.go('random', messages(100, 160));
    await tester.pumpAndSettle();
    // Messages came in while away: it opens at the first unread one.
    chat.go('general', messages(0, 70), newAt: 60);
    await tester.pumpAndSettle();
    expect(find.byType(NewDivider), findsOneWidget);
    expect(tester.getRect(find.byType(NewDivider)).top - listRect(tester).top, inInclusiveRange(0, 24));
  });

  testWidgets('a place further back than what the chat shows now pages back for it', (tester) async {
    final all = messages(0, 300);
    // We'd paged back through all of it; it shows the newest 100 on opening.
    final chat = await _pump(tester, _Chat(initial: all, all: all));
    chat.jumps.controller.jumpTo(15000);
    await tester.pumpAndSettle();
    final shown = [for (var i = 0; i < 300; i++) if (onScreen(tester, 'message $i')) i];
    expect(shown.first, lessThan(200));
    final row = shown[shown.length ~/ 2];
    final was = tester.getRect(find.text('message $row'));
    chat.go('random', messages(1000, 1060));
    await tester.pumpAndSettle();
    chat.go('general', all.sublist(200));
    await tester.pumpAndSettle();
    expect(chat.asked, hasLength(1), reason: 'asked once for the row at the top');
    expect(chat.msgs.length, 300);
    expect(tester.getRect(find.text('message $row')).top, moreOrLessEquals(was.top, epsilon: 1));
  });

  test('the line and the bars read in every theme', () {
    double lum(Color c) {
      double ch(int v) => v / 255 <= 0.03928 ? v / 255 / 12.92 : math.pow((v / 255 + 0.055) / 1.055, 2.4).toDouble();
      return 0.2126 * ch((c.r * 255).round()) + 0.7152 * ch((c.g * 255).round()) + 0.0722 * ch((c.b * 255).round());
    }

    double contrast(Color a, Color b) => (math.max(lum(a), lum(b)) + 0.05) / (math.min(lum(a), lum(b)) + 0.05);
    for (final p in palettes) {
      // A hairline that carries meaning: 3:1 (WCAG's non-text contrast).
      expect(contrast(p.dangerText, p.chat), greaterThanOrEqualTo(3), reason: '${p.id}: the NEW line');
      expect(contrast(Colors.white, p.danger), greaterThanOrEqualTo(4.5), reason: '${p.id}: NEW on its tag');
      expect(contrast(p.onAccent, p.accent), greaterThanOrEqualTo(4.5), reason: '${p.id}: the bars’ text');
      expect(contrast(p.text, p.sidebar), greaterThanOrEqualTo(4.5), reason: '${p.id}: a jump’s note');
    }
  });

  // Pictures of the line and both bars in each theme, to look at:
  // SG_JUMP_SHOTS=<dir> flutter test test/jump_test.dart
  final shots = Platform.environment['SG_JUMP_SHOTS'];
  testWidgets('pictures of the line and bars in every theme', skip: shots == null, (tester) async {
    final flutter = Platform.environment['FLUTTER_ROOT'] ?? '';
    for (final (family, file) in [('Roboto', 'Roboto-Regular.ttf'), ('Roboto', 'Roboto-Bold.ttf'), ('MaterialIcons', 'MaterialIcons-Regular.otf')]) {
      final bytes = File('$flutter/bin/cache/artifacts/material_fonts/$file').readAsBytesSync();
      await (FontLoader(family)..addFont(Future.value(ByteData.sublistView(bytes)))).load();
    }
    await tester.binding.setSurfaceSize(const Size(420, 520));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    for (final p in palettes) {
      Palette.current = p;
      // An hour ago, so the bar reads as it would.
      final base = DateTime.now().millisecondsSinceEpoch - 3600 * 1000;
      final chat = _Chat(initial: messages(0, 30, base: base), newAt: 15, base: base);
      await tester.pumpWidget(RepaintBoundary(key: ValueKey(p.id), child: chat));
      await tester.pumpAndSettle();
      final state = tester.state<_ChatState>(find.byType(_Chat));
      state.jumps.showNote('Original message was deleted');
      await tester.pump();
      final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(ValueKey(p.id)));
      final image = await tester.runAsync(() => boundary.toImage());
      final png = await tester.runAsync(() => image!.toByteData(format: ui.ImageByteFormat.png));
      File('$shots/jump-${p.id}.png').writeAsBytesSync(png!.buffer.asUint8List());
      await settleTimers(tester);
    }
    Palette.current = defaultPalette;
  });
}
