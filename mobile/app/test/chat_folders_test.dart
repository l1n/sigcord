// Home's Signal folders, archive and the "hide plain chats" setting. The
// native library isn't loaded under `flutter test`: core's `home` command
// is faked with the JSON it returns (guild-ffi tests the real thing).
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/chat_folders.dart';

Map<String, dynamic> chat(String name, {bool pinned = false}) =>
    {'group': name, 'name': name, 'kind': 'dm', 'joined': true, 'pinned': pinned, 'unread': 0, 'mentions': 0};

void main() {
  test('the store asks core for the picked folder and falls back to All', () async {
    final calls = <(String, Map<String, dynamic>)>[];
    var changed = 0;
    Map<String, dynamic> reply = {
      'folders': [
        {'id': '', 'name': 'All', 'unread': 0},
        {'id': 'f1', 'name': 'People', 'unread': 2},
      ],
      'folder': 'f1',
      'chats': [chat('Bo', pinned: true), chat('Cy')],
      'archived': [chat('Old')],
      'archived_unread': 0,
      'hide_plain': false,
      'hidden': false,
      'hidden_count': 0,
    };
    final home = HomeChats((m, [p = const <String, dynamic>{}]) async {
      calls.add((m, p));
      if (m == 'hide_plain_chats') return true;
      return m == 'home' ? reply : null;
    }, () => changed++, () => 'Bo');

    await home.pick('f1');
    expect(calls.last.$1, 'home');
    expect(calls.last.$2, {'folder': 'f1', 'reveal': false, 'open': 'Bo'});
    expect(home.chats.map((c) => c['name']), ['Bo', 'Cy']);
    expect(changed, 1);

    home.openArchive(true);
    expect(home.chats.map((c) => c['name']), ['Old']);

    // The folder went on the phone: core answers with All, and so do we.
    reply = {...reply, 'folder': '', 'archived': []};
    await home.load();
    expect(home.folder, '');
    expect(home.archive, isFalse, reason: 'nothing left in the archive');

    // Hidden: nothing to list; Show them asks again with reveal.
    reply = {...reply, 'hidden': true, 'hide_plain': true, 'hidden_count': 3};
    await home.load();
    expect(home.chats, isEmpty);
    await home.setReveal(true);
    expect(calls.last.$2['reveal'], isTrue);

    expect(await home.hidePlain(), isTrue);
    await home.setHidePlain(false);
    expect(calls.last.$1, 'set_hide_plain_chats');
    expect(calls.last.$2, {'on': false});
    expect(home.reveal, isFalse);
  });

  testWidgets('folder chips, the archive entry, and the hidden line', (tester) async {
    final picked = <String>[];
    final revealed = <bool>[];
    var opened = 0;
    Future<void> show(Map<String, dynamic> view, {bool archive = false}) => tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: Column(children: [
          HomeFolderBar(view: view, archive: archive, onFolder: picked.add, onReveal: revealed.add, onArchive: (_) {}),
          ArchivedEntry(view: view, archive: archive, onOpen: () => opened++),
        ]))));

    final view = {
      'folders': [
        {'id': '', 'name': 'All', 'unread': 0},
        {'id': 'f1', 'name': 'People', 'unread': 2},
      ],
      'folder': '',
      'chats': [chat('Bo')],
      'archived': [chat('Old'), chat('Older')],
      'archived_label': 'Archived chats (2)',
      'archived_unread': 4,
      'hide_plain': false,
      'hidden': false,
      'hidden_count': 0,
    };
    await show(view);
    expect(find.text('All'), findsOneWidget);
    expect(find.text('People  2'), findsOneWidget);
    expect(tester.widget<ChoiceChip>(find.widgetWithText(ChoiceChip, 'All')).selected, isTrue);
    await tester.tap(find.text('People  2'));
    expect(picked, ['f1']);
    expect(find.text('Archived chats (2)'), findsOneWidget);
    expect(find.text('4'), findsOneWidget);
    await tester.tap(find.text('Archived chats (2)'));
    expect(opened, 1);

    // In the archive: its header, no entry.
    await show(view, archive: true);
    expect(find.text('Archived chats'), findsOneWidget);
    expect(find.text('Archived chats (2)'), findsNothing);

    // Hidden by the setting: core's line and its button, nothing else.
    await show({...view, 'hidden': true, 'hide_plain': true, 'hidden_count': 3, 'hidden_line': '3 plain Signal chats are hidden and muted.'});
    expect(find.text('3 plain Signal chats are hidden and muted.'), findsOneWidget);
    expect(find.text('All'), findsNothing);
    expect(find.textContaining('Archived chats'), findsNothing);
    await tester.tap(find.text('Show them'));
    expect(revealed, [true]);

    // Shown on request: a way to hide them again.
    await show({...view, 'hide_plain': true});
    await tester.tap(find.text('Hide'));
    expect(revealed, [true, false]);
  });

  testWidgets('the settings switch', (tester) async {
    final set = <bool>[];
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: HidePlainSwitch(value: false, onChanged: set.add))));
    expect(find.text('Hide and mute plain Signal chats'), findsOneWidget);
    await tester.tap(find.byType(Switch));
    expect(set, [true]);
    // Until core answers, it can't be flipped.
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: HidePlainSwitch(value: null, onChanged: set.add))));
    await tester.tap(find.byType(Switch));
    expect(set, [true]);
  });
}
