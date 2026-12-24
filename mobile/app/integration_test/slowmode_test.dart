// On the device, on the demo (./dev itest; see itest.dart): slowmode as a
// member meets it, in a channel's composer and in its thread's (messages.dart,
// threads.dart): the countdown on the box after a send, files picked and
// text typed during it kept, and Send taking them once it's over (core's
// upload_refusal holds the send, not the files). We own the demo's server,
// where slowmode never holds us, so this joins Grace's Owl Watchers and
// has her slow its channel (guild-ffi's demo_slowmode). The pick is the +'s
// own (pickAttachments, takeFiles) with the system picker's answer made
// here: PhoneUITests (./dev itest ios phone) drives the real pickers.

import 'package:flutter/services.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen, openThread;

import 'itest.dart';

const slow = 12;

/// The box's hint during the wait, core's "Wait 9s" (composer_note).
final waiting = find.textContaining(RegExp(r'^Wait \d'));

/// The +'s pick answers [files], as the system picker would.
void answerPicks(List<PickedFile> files) {
  TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/files'),
      (call) async {
    if (call.method != 'pick') return null;
    return {
      'files': [for (final f in files) {'path': f.path, 'name': f.name, 'size': f.size, 'mime': f.mime}],
      'failed': 0,
    };
  });
}

void pickerBack() =>
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/files'), null);

/// The composer's field under [root] (the channel's or a thread's).
Finder field(Finder root) => find.descendant(of: root, matching: find.byType(TextField)).last;

Future<void> pickTwo(WidgetTester tester, Finder root, List<PickedFile> files) async {
  answerPicks(files);
  try {
    // "Attach a file", or "… or start a poll" where a poll may be sent.
    final plus = find.byWidgetPredicate((w) => w is Tooltip && (w.message ?? '').startsWith('Attach a file'));
    await tester.tap(find.descendant(of: root, matching: plus).last);
    await showsUp(tester, find.text('Photo'));
    await pumpFor(tester, const Duration(milliseconds: 500));
    await tester.tap(find.text('Photo'));
    await showsUp(tester, find.byKey(const ValueKey('waiting-files')));
  } finally {
    pickerBack();
  }
}

/// Into the composer under [root], once the system's keyboard has come
/// back after the picker's sheet: it hands the field its own state when it
/// does, which would undo text put there before.
Future<void> typeInto(WidgetTester tester, Finder root, String words) async {
  await tester.tap(field(root));
  await pumpFor(tester, const Duration(seconds: 1));
  await tester.enterText(field(root), words);
  await pumpFor(tester, const Duration(milliseconds: 300));
  expect(typed(tester, root), words);
}

String typed(WidgetTester tester, Finder root) => tester.widget<TextField>(field(root)).controller?.text ?? '';

bool ours(Json m, String name) => m['is_me'] == true && ((m['attachments'] as List?) ?? const []).any((a) => (a as Map)['file_name'] == name);

void main() {
  initBinding();

  testWidgets('slowmode: the countdown, and files kept, in a channel and its thread', (tester) async {
    final store = await openDemo(tester);
    final a = await testPicture('slow-moon.png', '1f319');
    final b = await testPicture('slow-star.png', '2b50');
    final c = await testPicture('slow-owl.png', '1f989');
    final d = await testPicture('slow-leaf.png', '1f343');

    // Into Owl Watchers, Grace's, as a member.
    final night = store.serverId!;
    await store.guild.call('set_invites', {'server': night, 'mode': 'approval'});
    for (var i = 0; i < 40 && store.tree?['invite_link'] == null; i++) {
      await store.reload();
      await pumpFor(tester, const Duration(milliseconds: 150));
    }
    final invites = await store.guild.call('demo.invites') as Json;
    await store.guild.call('join_by_link', {'url': invites['link']});
    final owls = await store.guild.call('demo.welcome') as String;
    await pumpUntil(tester, () => store.servers.any((s) => s['id'] == owls), 'Owl Watchers on the rail', timeout: const Duration(seconds: 30));
    final slowed = await store.guild.call('demo_slowmode', {'seconds': slow}) as Json;
    await store.selectServer(owls);
    await store.reload();
    final ch = store.allChannels.firstWhere((c) => c['group'] == slowed['group']);
    final name = ch['name'] as String;
    await store.selectChannel(ch);
    await pumpUntil(tester, () => store.channel?['slowmode'] == slow, 'slowmode on #$name');
    await showsUp(tester, find.text('Slowmode is enabled'));
    await shot(tester, 'slowmode-channel-hint');

    // A text: then the countdown on the box.
    final home = find.byType(HomeScreen);
    await tester.enterText(field(home), 'hoo from the fence');
    await pumpFor(tester, const Duration(milliseconds: 300));
    await tester.tap(find.byTooltip('Send').last);
    await showsUp(tester, waiting);
    await shot(tester, 'slowmode-channel-countdown');

    // Files and text during it: they wait, and Send waits too.
    await pickTwo(tester, home, [a, b]);
    await typeInto(tester, home, 'two from the roof');
    expect(find.textContaining('2 files'), findsOneWidget);
    await shot(tester, 'slowmode-channel-files-kept');
    // Once the wait's over, Send takes them.
    await goesAway(tester, waiting, timeout: const Duration(seconds: slow + 10));
    await tester.tap(find.byTooltip('Send').last);
    await goesAway(tester, find.byKey(const ValueKey('waiting-files')));
    await pumpUntil(tester, () => store.messages.any((m) => ours(m, a.name)) && store.messages.any((m) => ours(m, b.name)), 'both pictures in #$name',
        timeout: const Duration(seconds: 30));
    expect(store.messages.where((m) => ours(m, a.name)).single['body'], 'two from the roof', reason: 'the caption with the first');
    await showsUp(tester, waiting);
    await pumpFor(tester, const Duration(seconds: 3));
    await shot(tester, 'slowmode-channel-sent');
    await goesAway(tester, waiting, timeout: const Duration(seconds: slow + 10));

    // Its thread: the channel's slowmode holds it as well.
    final first = store.messages.lastWhere((m) => m['is_me'] != true && m['deleted'] != true);
    await store.guild.call('create_thread', {'group': first['group'], 'author': first['author'], 'sent_at': first['sent_at'], 'name': 'owl log'});
    final t = (await store.threads()).firstWhere((t) => t['name'] == 'owl log');
    final ctx = tester.element(home);
    // ignore: use_build_context_synchronously (the home screen stays up)
    openThread(ctx, store, t);
    final thread = find.byType(ThreadScreen);
    await showsUp(tester, thread);
    await showsUp(tester, find.descendant(of: thread, matching: find.text('Slowmode is enabled')));
    await tester.enterText(field(thread), 'first sighting');
    await pumpFor(tester, const Duration(milliseconds: 300));
    await tester.tap(find.descendant(of: thread, matching: find.byTooltip('Send')).last);
    await showsUp(tester, find.descendant(of: thread, matching: waiting));
    await shot(tester, 'slowmode-thread-countdown');
    await pickTwo(tester, thread, [c, d]);
    await typeInto(tester, thread, 'two more for the log');
    expect(find.descendant(of: thread, matching: find.textContaining('2 files')), findsOneWidget);
    // Send now waits out the countdown, keeping both, and the text.
    await tester.tap(find.descendant(of: thread, matching: find.byTooltip('Send')).last);
    await pumpFor(tester, const Duration(seconds: 1));
    expect(find.descendant(of: thread, matching: find.byKey(const ValueKey('waiting-files'))), findsOneWidget, reason: 'kept during the wait');
    expect(typed(tester, thread), 'two more for the log', reason: 'the text kept during the wait');
    await shot(tester, 'slowmode-thread-files-kept');
    await goesAway(tester, find.descendant(of: thread, matching: waiting), timeout: const Duration(seconds: slow + 10));
    final send = find.descendant(of: thread, matching: find.byTooltip('Send'));
    if (find.descendant(of: thread, matching: find.byKey(const ValueKey('waiting-files'))).evaluate().isNotEmpty) await tester.tap(send.last);
    await goesAway(tester, find.descendant(of: thread, matching: find.byKey(const ValueKey('waiting-files'))), timeout: const Duration(seconds: 15));
    final sent = await pumpThread(tester, store, t, [c.name, d.name]);
    expect(sent, isNotNull, reason: 'both pictures in the thread');
    expect(sent!.where((m) => ours(m, c.name)).single['body'], 'two more for the log', reason: 'the caption with the first');
    await pumpFor(tester, const Duration(seconds: 3));
    await shot(tester, 'slowmode-thread-sent');
  });
}

/// The thread's messages once it has our pictures named [names] (null:
/// not within 30 s).
Future<List<Json>?> pumpThread(WidgetTester tester, GuildStore store, Json t, List<String> names) async {
  final end = DateTime.now().add(const Duration(seconds: 30));
  while (DateTime.now().isBefore(end)) {
    final msgs = ((await store.guild.call('thread_messages', {'server': t['server'] ?? store.serverId, 'id': t['id']})) as List).cast<Json>();
    if (names.every((n) => msgs.any((m) => ours(m, n)))) return msgs;
    await pumpFor(tester, const Duration(milliseconds: 500));
  }
  return null;
}
