// On the device, on the demo (./dev itest; see itest.dart): the ways through
// a chat's history (jump.dart; DESIGN.md, Navigation) and the panels the
// chat slides aside for (trays.dart). The panels follow a sideways drag in
// the chat (the channels on the left, the members on the right) and slide
// home for a tap on the chat's edge, Back, or a channel picked; a server
// picked on the rail keeps the channel list out; a vertical drag only
// scrolls. The NEW line goes above the first unread message, the chat opens
// there, and the bar says how many with core's words; a tap on the bar goes
// back to the line, and Mark As Read puts the bar away but not the line.
// Jump to present shows a screen up, counts what came in below without
// moving the view, and goes to the newest; our own message takes us down.
// A reply's quote goes to its original and flashes it, says when it was
// deleted, and loads older messages for one further back than a page.
// A notice (a SnackBar) floats just above Jump to present while it shows,
// never over it (notice_lift.dart), and goes back once it's gone: to just
// above the composer, as the desktop's toasts rest, not over it.
// A chat of over four pages is scrolled to its first message and back: what's
// far from the reader is let go (held_messages.dart), and none is missing,
// there twice or skipped on the way.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/notice_lift.dart' show NoticeClear, NoticeUnder;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart' show Palette;
import 'package:signal_guilds/trays.dart';

import 'itest.dart';

/// The open chat's message list.
Finder get chatList => find.descendant(of: find.byType(JumpList), matching: find.byType(Scrollable)).first;

ChatJumps jumpsOf(WidgetTester tester) => tester.widget<JumpList>(find.byType(JumpList)).jumps;

Finder tileOf(Json m) => find.byWidgetPredicate((w) => w is MessageTile && w.msg['sent_at'] == m['sent_at'] && w.msg['author'] == m['author']);

String keyOf(Json m) => '${m['author']}:${m['sent_at']}';

/// Whether some of [f] shows inside the chat's list.
bool inView(WidgetTester tester, Finder f) {
  final found = f.evaluate();
  if (found.isEmpty) return false;
  final box = found.first.renderObject;
  if (box is! RenderBox || !box.attached || !box.hasSize || box.size.height == 0) return false;
  final r = tester.getRect(f.first), v = tester.getRect(chatList);
  return r.bottom > v.top + 1 && r.top < v.bottom - 1;
}

List<Json> othersIn(GuildStore store) =>
    store.messages.where((m) => m['is_me'] != true && m['deleted'] != true && (m['body'] as String? ?? '').isNotEmpty && m['sending'] == null).toList();

/// Open [name] once (a second open of the same chat is a new visit, which
/// takes the NEW line away once it's read) and wait for [ready].
Future<void> openOnce(WidgetTester tester, GuildStore store, String name,
    {bool Function()? ready, String what = 'the messages', Duration timeout = const Duration(seconds: 30)}) async {
  await store.selectChannel(channel(store, name));
  await pumpUntil(tester, () => store.channel?['name'] == name && store.messages.isNotEmpty && (ready?.call() ?? true), '$what in #$name', timeout: timeout);
  await pumpFor(tester, const Duration(milliseconds: 800));
}

/// Wait for a scroll the test started ([f]), pumping frames meanwhile: the
/// test binding draws only the frames the test pumps, so an animation
/// awaited without pumping never ends.
Future<void> scrolling(WidgetTester tester, Future<void> f) async {
  var done = false;
  Object? failed;
  f.then((_) => done = true, onError: (Object e) {
    failed = e;
    done = true;
  });
  await pumpUntil(tester, () => done, 'the scroll to end');
  if (failed != null) throw failed!;
}

/// A tap on the part of the chat still in view beside an open panel.
Future<void> tapChatEdge(WidgetTester tester) async {
  final chat = tester.getRect(find.byKey(const ValueKey('tray-shut')));
  final screen = tester.getRect(find.byKey(const ValueKey('tray-chat')));
  await tester.tapAt(chat.intersect(screen).center);
}

/// [n] messages of ours in [group], one after another: the demo's chats
/// start short, and its bots post one every few seconds.
Future<void> fill(GuildStore store, String group, int n, String words) async {
  for (var i = 1; i <= n; i++) {
    await store.guild.call('send_text', {'group': group, 'text': '$words $i'});
  }
}

/// The notice on screen: its SnackBar's own box, without its margin.
Finder get noticeBox => find.descendant(of: find.byType(SnackBar), matching: find.byType(Material)).first;

/// Until the notice has stopped moving (it slides or fades in, and moves
/// when Jump to present comes or goes), then its box.
Future<Rect> noticeStill(WidgetTester tester) async {
  await showsUp(tester, find.byType(SnackBar));
  Rect? was;
  await pumpUntil(tester, () {
    final now = tester.getRect(noticeBox);
    final still = now == was;
    was = now;
    return still;
  }, 'the notice to stop moving');
  return was!;
}

/// Until the notice, still, rests just above where the composer starts
/// now (NoticeClear.composerTop): the demo's typing line, or a reply's
/// bar, moves that up and the notice with it.
Future<void> restsAboveComposer(WidgetTester tester, String what) async {
  await showsUp(tester, find.byType(SnackBar));
  final composer = find.byWidgetPredicate((w) => w is NoticeClear && w.under == NoticeUnder.composer);
  final gap = Pure.noticeBottom(0, 0, null);
  Rect? was;
  await pumpUntil(tester, () {
    final now = tester.getRect(noticeBox);
    final still = now == was;
    was = now;
    return still && (now.bottom - (tester.getRect(composer).top - gap)).abs() < 1;
  }, what);
}

/// Scroll up through older messages until Jump to present shows.
Future<void> scrollUpAScreen(WidgetTester tester) async {
  final jumps = jumpsOf(tester);
  for (var i = 0; i < 20 && jumps.presentLabel == null; i++) {
    await tester.drag(chatList, const Offset(0, 300));
    await pumpFor(tester, const Duration(milliseconds: 300));
  }
  expect(jumps.presentLabel, isNotNull, reason: 'more than a screen up');
}

void main() {
  initBinding();

  testWidgets('panels: swiped aside for the channels and the members, and home again', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general', ready: () => othersIn(store).length >= 3);
    final trays = tester.state<TraysState>(find.byType(Trays));
    expect(trays.value, 0);
    // The chat as it's drawn, slid aside (tray-chat is its unmoved slot).
    final chat = find.byKey(const ValueKey('tray-shut'));
    final width = tester.getSize(find.byKey(const ValueKey('tray-chat'))).width;

    // A drag right from the middle of the chat: the servers and channels.
    await tester.timedDrag(chatList, const Offset(260, 0), const Duration(milliseconds: 350));
    await pumpUntil(tester, () => trays.value == 1, 'the channel list out');
    expect(find.descendant(of: find.byKey(const ValueKey('tray-left')), matching: find.text('general')).hitTestable(), findsWidgets);
    expect(tester.getRect(chat).left, greaterThan(width / 2), reason: 'the chat slid right');
    await shot(tester, 'panels-channels');

    // A tap on the chat's edge: home.
    await tapChatEdge(tester);
    await pumpUntil(tester, () => trays.value == 0, 'the chat home after a tap on its edge');

    // A drag left on a message is its swipe to reply (Discord's): the
    // members stay in.
    final someone = othersIn(store).last;
    await tester.timedDrag(tileOf(someone), const Offset(-160, 0), const Duration(milliseconds: 350));
    await pumpUntil(tester, () => store.replyTo != null, 'a reply from a swipe on a message');
    expect(trays.value, 0, reason: 'the message took the swipe');
    store.setReply(null);
    FocusManager.instance.primaryFocus?.unfocus();
    await pumpFor(tester, const Duration(milliseconds: 600));

    // A drag left off the messages (the header): the members.
    final header = find.descendant(of: find.byKey(const ValueKey('tray-chat')), matching: find.byType(AppBar)).first;
    await tester.timedDrag(header, const Offset(-260, 0), const Duration(milliseconds: 350));
    await pumpUntil(tester, () => trays.value == -1, 'the member list out');
    expect(find.byKey(const ValueKey('tray-right')).hitTestable(), findsOneWidget);
    expect(tester.getRect(chat).right, lessThan(width / 2), reason: 'the chat slid left');
    await shot(tester, 'panels-members');

    // Back: home (Android's back; on iOS the same pop, from the edge swipe).
    await tester.binding.handlePopRoute();
    await pumpUntil(tester, () => trays.value == 0, 'the chat home after Back');

    // A short slow drag settles back by how far it got.
    await tester.timedDrag(chatList, const Offset(60, 0), const Duration(milliseconds: 800));
    await pumpUntil(tester, () => trays.value == 0, 'a short drag settling home');

    // A fling, even short, goes all the way.
    await tester.fling(chatList, const Offset(90, 0), 1500);
    await pumpUntil(tester, () => trays.value == 1, 'a fling opening the channel list');
    await tapChatEdge(tester);
    await pumpUntil(tester, () => trays.value == 0, 'home again');

    // Up and down: the chat scrolls, the panels stay.
    final before = jumpsOf(tester).controller.offset;
    await tester.drag(chatList, const Offset(12, 320));
    await pumpFor(tester, const Duration(milliseconds: 600));
    expect(trays.value, 0, reason: 'a vertical drag only scrolls');
    expect(jumpsOf(tester).controller.offset, isNot(before), reason: 'it scrolled');

    // A channel picked in the list: the chat slides home, with it open.
    await tester.timedDrag(chatList, const Offset(260, 0), const Duration(milliseconds: 350));
    await pumpUntil(tester, () => trays.value == 1, 'the channel list out again');
    final ann = find.descendant(of: find.byKey(const ValueKey('tray-left')), matching: find.text('announcements'));
    await tapStill(tester, ann.hitTestable());
    await pumpUntil(tester, () => trays.value == 0 && store.channel?['name'] == 'announcements', '#announcements open, the chat home');
    await shot(tester, 'panels-picked');

    // A server picked on the rail: its first channel opens, and the list
    // stays out to pick from.
    await tester.timedDrag(chatList, const Offset(260, 0), const Duration(milliseconds: 350));
    await pumpUntil(tester, () => trays.value == 1, 'the channel list out once more');
    final server = store.serverId;
    String nameOf(String? id) => store.servers.firstWhere((s) => s['id'] == id)['name'] as String;
    await tester.tap(find.byTooltip(nameOf('home')).hitTestable().first);
    await pumpUntil(tester, () => store.serverId == 'home', 'Home picked on the rail');
    await pumpFor(tester, const Duration(seconds: 1));
    expect(trays.value, 1, reason: 'the channel list stays out');
    await shot(tester, 'panels-rail');
    await tester.tap(find.byTooltip(nameOf(server)).hitTestable().first);
    await pumpUntil(tester, () => store.serverId == server, 'back in Night Owls');
    await tapChatEdge(tester);
    await pumpUntil(tester, () => trays.value == 0, 'home at the end');
  });

  testWidgets('the NEW line and the unread bar', (tester) async {
    final store = await openDemo(tester);

    // #memes, all unread since the demo started: the line above its first
    // unread message, and the bar in core's words.
    expect((channel(store, 'memes')['unread'] as int?) ?? 0, greaterThan(0), reason: 'the demo’s #memes starts unread');
    await openOnce(tester, store, 'memes', ready: () => store.unreadMarker != null, what: 'the NEW line');
    var marker = store.unreadMarker!;
    final first = store.messages.firstWhere((m) => m['author'] == marker['author'] && m['sent_at'] == marker['sent_at']);
    final bar = find.byKey(const ValueKey('unread-bar'));
    await showsUp(tester, bar);
    final words = Pure.unreadBar(marker['count'] as int, marker['more'] == true, marker['sent_at'] as int);
    expect(find.descendant(of: bar, matching: find.text(words)), findsOneWidget, reason: words);
    expect(words, startsWith('${marker['count']} new message'));
    await showsUp(tester, find.byType(NewDivider));
    expect(inView(tester, find.byType(NewDivider)), isTrue, reason: 'it opened at the line');
    expect(tester.getRect(find.byType(NewDivider)).bottom, lessThanOrEqualTo(tester.getRect(tileOf(first)).top + 1), reason: 'the line above the first unread');
    await shot(tester, 'unread-memes');

    // Mark As Read: the bar goes, the line stays.
    await tester.tap(find.byKey(const ValueKey('unread-mark-read')));
    await goesAway(tester, bar);
    expect(find.byType(NewDivider), findsOneWidget);
    await pumpUntil(tester, () => ((channel(store, 'memes')['unread'] as int?) ?? 0) == 0, '#memes read');
    await shot(tester, 'unread-memes-read');

    // #general, read, then unread from a message well back (ours after
    // it): the chat opens at it, with read messages above, and the bar
    // counts from it.
    await openOnce(tester, store, 'general', ready: () => othersIn(store).isNotEmpty, what: 'a message of someone else');
    final from = othersIn(store).last;
    // Well over a screen of ours after it, so at the newest the line is out
    // of view whatever the demo sends meanwhile (16 were under a screen:
    // whether it left hung on how many of the demo's own came after).
    await fill(store, store.group!, 40, 'catching up');
    await store.markReadIn(store.group!);
    await store.markUnread(from);
    await openOnce(tester, store, 'announcements');
    await openOnce(tester, store, 'general', ready: () => store.unreadMarker != null, what: 'the NEW line');
    marker = store.unreadMarker!;
    expect(keyOf(marker), keyOf(from), reason: 'the line at the message marked');
    expect(marker['count'] as int, greaterThanOrEqualTo(1));
    await showsUp(tester, find.byType(NewDivider));
    await pumpUntil(tester, () => inView(tester, find.byType(NewDivider)), 'the chat opened at the line');
    final list = tester.getRect(chatList);
    final line = tester.getRect(find.byType(NewDivider));
    expect(line.top, lessThan(list.top + list.height / 3), reason: 'the line near the top, the unread below it');
    expect(find.descendant(of: bar, matching: find.text(Pure.unreadBar(marker['count'] as int, marker['more'] == true, marker['sent_at'] as int))),
        findsOneWidget);
    await shot(tester, 'unread-general');

    // Down to the newest, then a tap on the bar: back to the line.
    await scrolling(tester, jumpsOf(tester).toNewest());
    await pumpUntil(tester, () => !inView(tester, find.byType(NewDivider)), 'the line out of view at the newest');
    await tester.tap(find.descendant(of: bar, matching: find.textContaining('new message')));
    await pumpUntil(tester, () => inView(tester, find.byType(NewDivider)), 'the line back in view after a tap on the bar');
    await shot(tester, 'unread-general-bar-tapped');

    // Left and opened again: read, so neither. The demo goes on posting
    // in #general: a post that came while we were away is new, and only
    // that may bring them back.
    final seen = store.messages.fold<int>(0, (t, m) => math.max(t, m['sent_at'] as int));
    await openOnce(tester, store, 'announcements');
    await openOnce(tester, store, 'general');
    await pumpFor(tester, const Duration(seconds: 1));
    final again = store.unreadMarker;
    if (again != null) {
      expect(again['sent_at'] as int, greaterThan(seen), reason: 'only a post that came while we were away is new: $again');
    } else {
      expect(find.byType(NewDivider), findsNothing);
      expect(bar, findsNothing);
    }
  });

  testWidgets('Jump to present', (tester) async {
    final store = await openDemo(tester);
    await openOnce(tester, store, 'general', ready: () => othersIn(store).isNotEmpty, what: 'a message of someone else');
    // Enough to be a screen up in.
    if (store.messages.length < 30) await fill(store, store.group!, 30 - store.messages.length, 'more history');
    final jumps = jumpsOf(tester);
    final button = find.byKey(const ValueKey('jump-to-present'));
    // A chat opens where it was left this run: from the newest here.
    await scrolling(tester, jumps.toNewest());
    await goesAway(tester, button);

    // More than a screen up: "You're viewing older messages".
    await scrollUpAScreen(tester);
    await showsUp(tester, button);
    final older = jumps.presentLabel!;
    expect(find.descendant(of: button, matching: find.text(older)), findsOneWidget);
    expect(find.descendant(of: button, matching: find.text(Pure.appWords['jump_to_present'] as String)), findsOneWidget);
    await shot(tester, 'present-older');

    // A notice while the bar is up (store.notice, a SnackBar): above the
    // bar, never over its words, as the desktop's toasts.
    store.showNotice('Couldn’t reach Signal just now. What you sent waits, and goes when you’re back online.');
    var notice = await noticeStill(tester);
    var bar = tester.getRect(button);
    expect(notice.bottom, inInclusiveRange(bar.top - 16, bar.top), reason: 'the notice $notice just above Jump to present $bar');
    await shot(tester, 'present-notice');
    ScaffoldMessenger.of(tester.element(button)).removeCurrentSnackBar();
    await goesAway(tester, find.byType(SnackBar));

    // Someone else's message comes in below: counted, and the view stays
    // exactly where it was.
    final shown = othersIn(store).where((m) => inView(tester, tileOf(m))).toList();
    expect(shown, isNotEmpty);
    final anchor = shown[shown.length ~/ 2];
    final at = tester.getRect(tileOf(anchor)).top;
    final had = store.messages.map(keyOf).toSet();
    // One may have come in already while we scrolled: wait for another.
    final below = jumps.newBelow;
    await pumpUntil(tester, () => jumps.newBelow > below, 'a message from someone else below', timeout: const Duration(seconds: 45));
    await pumpFor(tester, const Duration(milliseconds: 800));
    // (A voice message or a picture counts too: not only text.)
    expect(store.messages.where((m) => m['is_me'] != true && !had.contains(keyOf(m))), isNotEmpty, reason: 'someone else’s new message');
    expect(tester.getRect(tileOf(anchor)).top, closeTo(at, 1), reason: 'the view stayed put');
    expect(jumps.presentLabel, isNot(older));
    expect(jumps.presentLabel, contains('new message'));
    expect(find.descendant(of: button, matching: find.text(jumps.presentLabel!)), findsOneWidget);
    await shot(tester, 'present-new-below');

    // Jump to present: the newest, and the bar gone.
    await tester.tap(button);
    await goesAway(tester, button);
    await pumpUntil(tester, () => inView(tester, tileOf(othersIn(store).last)), 'the newest message in view');
    expect(jumps.newBelow, 0);
    await shot(tester, 'present-jumped');

    // A notice up before the bar: it moves above the bar when the bar
    // comes, and back where it was when the bar goes.
    final messenger = ScaffoldMessenger.of(tester.element(chatList));
    messenger.showSnackBar(SnackBar(content: const Text('Saved to Downloads'), backgroundColor: Palette.input, duration: const Duration(minutes: 1)));
    // With no bar it rests just above the composer, never over it.
    await restsAboveComposer(tester, 'the notice just above the composer');
    await shot(tester, 'present-notice-rest');

    // Up again, then our own message: it takes us down to it.
    await scrollUpAScreen(tester);
    await showsUp(tester, button);
    notice = await noticeStill(tester);
    bar = tester.getRect(button);
    expect(notice.bottom, inInclusiveRange(bar.top - 16, bar.top), reason: 'the notice $notice moved just above Jump to present $bar');
    await shot(tester, 'present-notice-moved');
    final at2 = await store.guild.call('start_text', {'group': store.group, 'text': 'back at the bottom'}) as int;
    await pumpUntil(tester, () => store.messages.any((m) => m['is_me'] == true && m['sent_at'] == at2), 'our message in the chat');
    final mine = store.messages.firstWhere((m) => m['is_me'] == true && m['sent_at'] == at2);
    await pumpUntil(tester, () => inView(tester, tileOf(mine)) && jumps.presentLabel == null, 'down to our own message');
    await restsAboveComposer(tester, 'the notice back above the composer, the bar gone');
    await shot(tester, 'present-own');
    messenger.removeCurrentSnackBar();
    await goesAway(tester, find.byType(SnackBar));
  });

  testWidgets('a reply’s quote goes to its original', (tester) async {
    final store = await openDemo(tester);
    await openOnce(tester, store, 'general', ready: () => othersIn(store).isNotEmpty, what: 'a message of someone else');
    final g = store.group!;
    final jumps = jumpsOf(tester);
    Future<Json> reply(String text, Json to) async {
      final at = await store.guild.call('start_text', {
        'group': g,
        'text': text,
        'reply_to': {'author': to['author'], 'sent_at': to['sent_at']}
      }) as int;
      await pumpUntil(tester, () => store.messages.any((m) => m['is_me'] == true && m['sent_at'] == at && m['sending'] == null), 'our reply sent');
      final r = store.messages.firstWhere((m) => m['is_me'] == true && m['sent_at'] == at);
      await pumpUntil(tester, () => inView(tester, tileOf(r)), 'our reply at the bottom');
      await pumpFor(tester, const Duration(milliseconds: 600));
      return r;
    }

    Future<void> tapQuote(Json r) async {
      final quote = find.descendant(of: tileOf(r), matching: find.byKey(const ValueKey('quote')));
      await tapStill(tester, quote);
    }

    // An original out of view: scrolled to and flashed.
    final original = othersIn(store).last;
    // More than a screen of ours after it (short lines, grouped).
    await fill(store, g, 30, 'and then');
    final r = await reply('this one ↑', original);
    expect(inView(tester, tileOf(original)), isFalse, reason: 'the original starts out of view');
    await tapQuote(r);
    await pumpUntil(tester, () => jumps.flashing == keyOf(original), 'the original flashing');
    await pumpUntil(tester, () => inView(tester, tileOf(original)), 'the original in view');
    await shot(tester, 'reply-original');

    // Its original deleted: the note says so.
    final gone = await store.guild.call('send_text', {'group': g, 'text': 'about to vanish'}) as int;
    await pumpUntil(tester, () => store.messages.any((m) => m['is_me'] == true && m['sent_at'] == gone), 'our message');
    final r2 = await reply('replying before it goes', store.messages.firstWhere((m) => m['is_me'] == true && m['sent_at'] == gone));
    await store.guild.call('delete', {'group': g, 'sent_at': gone});
    await pumpUntil(tester, () => store.messages.where((m) => m['sent_at'] == gone).every((m) => m['deleted'] == true), 'our message deleted');
    await tapQuote(r2);
    final note = find.byType(JumpNote);
    await showsUp(tester, note);
    expect(find.descendant(of: note, matching: find.text('Original message was deleted')), findsOneWidget);
    await shot(tester, 'reply-deleted');
    await goesAway(tester, note, timeout: const Duration(seconds: 10));

    // Further back than a page: a channel of our own with the original,
    // a page and more after it, and a reply to it at the end.
    final page = Pure.limits['message_page'] as int;
    await store.guild.call('create_channel', {'server': store.serverId, 'name': 'way-back'});
    await store.reload();
    await pumpUntil(tester, () => store.allChannels.any((c) => c['name'] == 'way-back' && c['group'] != null), '#way-back');
    final wb = channel(store, 'way-back')['group'] as String;
    final first = await store.guild.call('send_text', {'group': wb, 'text': 'the very first'}) as int;
    for (var i = 1; i <= page + 5; i++) {
      await store.guild.call('send_text', {'group': wb, 'text': 'filler $i'});
    }
    final far = {'author': store.me, 'sent_at': first};
    final at3 = await store.guild.call('send_text', {'group': wb, 'text': 'remember the first?', 'reply_to': far}) as int;
    await openOnce(tester, store, 'way-back',
        ready: () => store.messages.any((m) => m['sent_at'] == at3), what: 'our reply, after a page and more', timeout: const Duration(seconds: 90));
    expect(store.messages.any((m) => m['sent_at'] == first), isFalse, reason: 'the first is past the page shown');
    final r3 = store.messages.firstWhere((m) => m['sent_at'] == at3);
    await pumpUntil(tester, () => inView(tester, tileOf(r3)), 'our reply at the bottom');
    await tapQuote(r3);
    await pumpUntil(tester, () => jumps.flashing == keyOf(far), 'the first message flashing', timeout: const Duration(seconds: 30));
    await pumpUntil(tester, () => inView(tester, tileOf(far)), 'the first message in view');
    expect(store.messages.length, greaterThan(page));
    expect(find.descendant(of: tileOf(far), matching: find.text('the very first')), findsOneWidget);
    await shot(tester, 'reply-paged-back');
  });

  testWidgets('a long chat, to its first message and back', (tester) async {
    final store = await openDemo(tester);
    final page = Pure.limits['message_page'] as int;
    final n = page * 4 + 50;
    await store.guild.call('create_channel', {'server': store.serverId, 'name': 'long-chat'});
    await store.reload();
    await pumpUntil(tester, () => store.allChannels.any((c) => c['name'] == 'long-chat' && c['group'] != null), '#long-chat');
    await fill(store, channel(store, 'long-chat')['group'] as String, n, 'line');
    int numberOf(Json m) => int.tryParse((m['body'] as String? ?? '').split(' ').last) ?? 0;
    await openOnce(tester, store, 'long-chat',
        ready: () => numberOf(store.messages.last) == n, what: 'the last line', timeout: const Duration(seconds: 120));
    final jumps = jumpsOf(tester);

    /// The lines in view, by their numbers.
    List<int> seen() {
      final v = tester.getRect(chatList);
      return [
        for (final e in find.byType(MessageTile).evaluate())
          if (e.renderObject case final RenderBox b when b.attached && b.hasSize && b.size.height > 0)
            if (b.localToGlobal(Offset.zero) & b.size case final r when r.bottom > v.top + 1 && r.top < v.bottom - 1)
              numberOf((e.widget as MessageTile).msg),
      ].where((i) => i > 0).toList()
        ..sort();
    }

    /// A drag by [dy] (down: to older ones), and that it went on from
    /// what was in view.
    var most = 0;
    Future<void> dragBy(double dy) async {
      final was = seen();
      await tester.drag(chatList, Offset(0, dy));
      await pumpFor(tester, const Duration(milliseconds: 400));
      final held = store.messages.map(numberOf).where((i) => i > 0).toList();
      expect(held, [for (var i = held.first; i <= held.last; i++) i], reason: 'each line held once, in order');
      most = math.max(most, held.length);
      final now = seen();
      // A line is over 15 px high: a drag can't pass more than these.
      expect((now.first - was.first).abs(), lessThan(dy.abs() / 15), reason: 'from $was to $now');
    }

    for (var i = 0; i < 200 && seen().first > 1; i++) {
      await dragBy(900);
    }
    expect(seen().first, 1, reason: 'the first line in view');
    expect(most, inInclusiveRange(page * 2, page * 3), reason: 'a page either side, and room to the next');
    expect(store.moreBelow, isNotNull, reason: 'the newest were let go');
    expect(jumps.presentLabel, isNotNull);
    await shot(tester, 'long-chat-first');

    for (var i = 0; i < 200 && !jumps.atNewest; i++) {
      await dragBy(-900);
    }
    expect(seen().last, n, reason: 'the last line in view');
    expect(store.moreBelow, isNull);
    expect(most, lessThanOrEqualTo(page * 3));
    await shot(tester, 'long-chat-last');

    // Far up again, and Jump to present is one tap.
    for (var i = 0; i < 200 && store.moreBelow == null; i++) {
      await dragBy(900);
    }
    expect(store.moreBelow, isNotNull);
    final button = find.byKey(const ValueKey('jump-to-present'));
    await showsUp(tester, button);
    await tester.tap(find.descendant(of: button, matching: find.text(Pure.appWords['jump_to_present'] as String)));
    await pumpUntil(tester, () => jumps.atNewest && seen().isNotEmpty && seen().last == n, 'the last line again');
    expect(store.messages.length, lessThanOrEqualTo(page + 1));
  }, timeout: const Timeout(Duration(minutes: 8)));
}
