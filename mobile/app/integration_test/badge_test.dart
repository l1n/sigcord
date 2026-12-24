// On the device, on the demo (./dev itest; see itest.dart): the number the
// app hands the icon (app_badge.dart's AppBadge.shown, set through
// Notify.swift's setBadge on iOS) is core's count (FFI app_badge) as it
// changes: at the start, after a chat is read, after one is marked unread.
// PhoneUITests (./dev itest ios phone) reads the icon on the home screen.

import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/store.dart';

import 'itest.dart';

Future<int> coreCount(GuildStore store) async => (((await store.guild.call('app_badge')) as Map)['count'] as num).toInt();

/// Until the icon's number is core's, and stays so for a moment.
Future<int> settled(WidgetTester tester, GuildStore store, String what) async {
  final end = DateTime.now().add(const Duration(seconds: 20));
  var same = 0;
  late int n;
  while (true) {
    n = await coreCount(store);
    final shown = store.notifier.badge.shown;
    // ignore: avoid_print (what the log shows of a failure)
    print('SGBADGE $what: core $n, icon $shown');
    same = shown == n ? same + 1 : 0;
    if (same >= 3) return n;
    if (DateTime.now().isAfter(end)) throw TestFailure('the icon says $shown, core $n ($what)');
    await pumpFor(tester, const Duration(milliseconds: 500));
  }
}

void main() {
  initBinding();

  testWidgets('the icon’s number is core’s as chats are read and marked unread', (tester) async {
    final store = await openDemo(tester);
    final start = await settled(tester, store, 'at the start');
    expect(start, greaterThan(0), reason: 'the demo has unread chats');

    // Family read: its unread off the count.
    await store.selectServer('home');
    await pumpFor(tester, const Duration(milliseconds: 600));
    final family = store.allChannels.firstWhere((c) => c['name'] == 'Family');
    final unread = (family['unread'] as int?) ?? 0;
    expect(unread, greaterThan(0));
    await store.selectChannel(family);
    await store.markReadIn(family['group'] as String);
    final read = await settled(tester, store, 'Family read');
    expect(read, start - unread);

    // Marked unread: a chat marked so has no count (Signal's way), so the
    // number stays as it is.
    await store.markChatUnread(family['group'] as String);
    expect(await settled(tester, store, 'Family marked unread'), read);
    await shot(tester, 'badge-family');
  });
}
