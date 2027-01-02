// A chat read on another device while its notification is up here, on the
// demo (SG_OPEN=notify-away in debug and profile builds; run by
// scripts/notify-itest.sh, `./dev itest ios|android notify`). Round after
// round, so a test that looks at the system's own list sees each step
// however slow the machine: Linus writes twice in Family, and the demo's
// phone reads his first, then the other. Beside it, a notification for Book
// Club as the app's last run would have left it, which only the system
// knows of; the phone reads that chat too. See docs/design/notifications.md,
// Read somewhere else.
//
// Not translated: the demo's own chats and messages, and a test's.

import 'package:flutter/widgets.dart';

import 'notify.dart';
import 'store.dart';

/// How long each step stays to be looked at.
const _hold = Duration(seconds: 12);

/// None of ours up. What earlier tests left would fill the system's list,
/// and what comes be scrolled out of an iOS test's sight.
Future<void> clearLeft() async {
  for (final n in await NativeNotify.up()) {
    await NativeNotify.cancel(n['id'] as int);
  }
}

/// A quiet channel open, so the others notify; and Home's chats by name.
Future<String Function(String)> _quiet(GuildStore store) async {
  await clearLeft();
  final quiet = store.allChannels.where((c) => c['name'] == 'announcements').firstOrNull;
  if (quiet != null) await store.selectChannel(quiet);
  final home = await store.guild.call('channels', {'server': 'home'}) as Json;
  final chats = [for (final c in (home['categories'] as List).cast<Json>()) ...(c['channels'] as List).cast<Json>()];
  return (name) => chats.firstWhere((c) => c['name'] == name)['group'] as String;
}

/// What the system has up for [group].
Future<String?> _up(String group) async =>
    (await NativeNotify.up()).where((n) => n['id'] == Notifier.idFor(group)).firstOrNull?['body'] as String?;

/// SG_OPEN=notify-wait: with the demo's phone in use, Linus writes in Family,
/// round after round: "quick", which the phone reads within the five seconds
/// a message waits, so it may never be up; and "slow", which it doesn't, so
/// it must come, and not sooner. What goes wrong stops the rounds and is
/// said in a notification, as an iOS test sees nothing else of us.
Future<void> notifyWaitDemo(GuildStore store) async {
  final family = (await _quiet(store))('Family');
  Future<void> read() => store.guild.call('demo_read_elsewhere', {'group': family});
  Future<void> linus(String text) => store.guild.call('demo_post', {'group': family, 'text': text});
  Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));
  Future<void> wrong(String what) async {
    debugPrint('SGWAIT FAILED: $what');
    await NativeNotify.show(id: 1, title: 'SGWAIT FAILED', body: what);
  }

  // In the background, all of it.
  while (WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
    await wait(100);
  }
  for (var round = 1;; round++) {
    await read();
    while (await _up(family) != null) {
      await wait(200);
    }
    debugPrint('SGWAIT quick $round sent (${Notifier.idFor(family)})');
    final t = Stopwatch()..start();
    await linus('quick $round');
    await wait(2000);
    await read();
    // Starved of time, the read may have come too late to say anything.
    final intime = t.elapsedMilliseconds < 4000;
    String? seen;
    while (t.elapsedMilliseconds < 8000) {
      seen ??= await _up(family);
      await wait(100);
    }
    debugPrint('SGWAIT quick $round over${intime ? '' : ' (read too late to count)'}');
    if (intime && seen != null) return wrong('quick $round was up');

    debugPrint('SGWAIT slow $round sent');
    t.reset();
    await linus('slow $round');
    while (!(await _up(family) ?? '').contains('slow $round')) {
      await wait(100);
    }
    final ms = t.elapsedMilliseconds;
    debugPrint('SGWAIT slow $round up after $ms ms');
    if (ms < 5000) return wrong('slow $round was up after $ms ms');
    await wait(6000);
  }
}

/// SG_OPEN=notify-thread: once the app has left the screen, Grace replies in
/// a thread on #general's poll. A tap on its notification opens the thread.
Future<void> notifyThreadDemo(GuildStore store) async {
  final poll = store.messages.lastWhere((m) => m['poll'] != null);
  await store.guild.call('create_thread', {'group': poll['group'], 'author': poll['author'], 'sent_at': poll['sent_at'], 'name': 'snack logistics'});
  final thread = (await store.threads()).first['id'] as String;
  await _quiet(store);
  Future<void> wait() => Future<void>.delayed(const Duration(milliseconds: 100));
  while (WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
    await wait();
  }
  while (true) {
    try {
      await store.guild.call('demo_post', {'group': poll['group'], 'text': 'coffee is on me', 'thread': thread});
      return;
    } catch (_) {
      await wait(); // Her app hasn't heard of the thread yet.
    }
  }
}

/// SG_OPEN=notify-profile: in the background, round after round: with a
/// notification profile on that lets only Book Club through, Linus writes in
/// Family, which must never come up, then in Book Club, which must; and with
/// it off again, in Family, which comes then, that message alone.
Future<void> notifyProfileDemo(GuildStore store) async {
  final named = await _quiet(store);
  final family = named('Family'), books = named('Book Club');
  Future<dynamic> change(Object? op) => store.guild.call('change_notify_profile', {'op': op});
  Future<void> linus(String group, String text) => store.guild.call('demo_post', {'group': group, 'text': text});
  Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));
  final id = await change({'op': 'look', 'name': 'Work', 'emoji': '💪'}) as String;
  final places = await store.guild.call('notify_profile_places', {'id': id, 'query': 'Book Club'}) as List;
  await change((places.first as Json)['op']);
  Future<void> turn() async {
    final rows = ((await store.guild.call('notify_profiles') as Json)['rows'] as List).cast<Json>();
    await change(rows.firstWhere((r) => r['id'] == id)['toggle']);
  }

  while (WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
    await wait(100);
  }
  for (var round = 1;; round++) {
    for (final g in [family, books]) {
      await store.guild.call('demo_read_elsewhere', {'group': g});
      while (await _up(g) != null) {
        await wait(200);
      }
    }
    await turn();
    debugPrint('SGPROFILE $round on (family ${Notifier.idFor(family)}, books ${Notifier.idFor(books)})');
    await linus(family, 'quiet $round');
    await linus(books, 'loud $round');
    while (!(await _up(books) ?? '').contains('loud $round')) {
      await wait(200);
    }
    // Long enough for Family's to have come, had it been going to.
    await wait(6000);
    if (await _up(family) != null) debugPrint('SGPROFILE $round FAILED: Family notified');
    await turn();
    debugPrint('SGPROFILE $round off');
    await linus(family, 'after $round');
    String? says;
    while (says == null) {
      await wait(200);
      says = await _up(family);
    }
    if (says.contains('quiet')) debugPrint('SGPROFILE $round FAILED: what was held back came after all');
    debugPrint('SGPROFILE $round over');
    await wait(4000);
  }
}

/// SG_OPEN=notify-reactions: we write in Book Club, then, round after round
/// (in front or not), Ada and Linus react to it, Ada takes hers back, and the
/// demo's phone reads the chat. One notification says it all, and a tap on
/// it opens Book Club at the message, with a screen of others under it.
Future<void> notifyReactionsDemo(GuildStore store) async {
  final books = (await _quiet(store))('Book Club');
  final at = await store.guild.call('demo_ours', {'group': books}) as int;
  final id = Notifier.idFor('reactions:$books:$at');
  Future<void> react(String who, String emoji, bool add) async {
    while (true) {
      try {
        await store.guild.call('demo_react', {'group': books, 'sent_at': at, 'who': who, 'emoji': emoji, 'add': add});
        break;
      } catch (_) {
        await Future<void>.delayed(const Duration(milliseconds: 200)); // Ada's app hasn't the message yet.
      }
    }
    debugPrint('SGREACT $who ${add ? 'added' : 'took back'} $emoji');
    await Future<void>.delayed(_hold);
    debugPrint('SGREACT up: ${(await NativeNotify.up()).where((n) => n['id'] == id).firstOrNull?['body']}');
  }

  while (true) {
    await store.guild.call('demo_read_elsewhere', {'group': books});
    await react('ada', '👍', true);
    await react('linus', '❤️', true);
    await react('ada', '👍', false);
    await react('linus', '❤️', false);
    await react('ada', '🎉', true);
    await store.guild.call('demo_read_elsewhere', {'group': books});
    await Future<void>.delayed(_hold);
    debugPrint('SGREACT read, up: ${(await NativeNotify.up()).where((n) => n['id'] == id).firstOrNull?['body']}');
    await react('ada', '🎉', false);
  }
}

Future<void> notifyAwayDemo(GuildStore store) async {
  final named = await _quiet(store);
  final family = named('Family'), books = named('Book Club');

  Future<void> until(String what, String group, bool Function(String? says) ok) async {
    while (!ok(await _up(group))) {
      await Future<void>.delayed(const Duration(milliseconds: 500));
    }
    debugPrint('SGAWAY $what');
    await Future<void>.delayed(_hold);
  }

  for (var round = 1;; round++) {
    Future<Object?> linus(String text) => store.guild.call('demo_post', {'group': family, 'text': '$text $round'});
    await NativeNotify.show(id: Notifier.idFor(books), title: 'Book Club', body: 'left from before $round', group: books);
    final first = await linus('dinner?');
    await linus('or lunch');
    // Android's lists both messages, iOS's counts the first.
    bool both(String? says) => says != null && (says.contains('dinner? $round') || says.contains('(+1 more)'));
    await until('round $round: both up', family, both);
    await store.guild.call('demo_read_elsewhere', {'group': family, 'sent_at': first});
    await until('round $round: one left', family, (says) => says != null && !both(says));
    await store.guild.call('demo_read_elsewhere', {'group': family});
    await store.guild.call('demo_read_elsewhere', {'group': books});
    await until('round $round: gone', family, (says) => says == null);
    await until('round $round: the last run’s gone', books, (says) => says == null);
  }
}
