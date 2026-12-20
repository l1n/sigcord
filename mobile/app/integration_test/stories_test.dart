// On the device, on the demo (./dev itest; see itest.dart): Stories
// (lib/stories/; DESIGN.md, Stories). The rail's Stories button is ringed
// (the demo has stories not yet viewed); the list has ours and Grace's,
// Ada's and Family's rows; Ada's opens at her text story, which is then
// viewed; a reply goes to her chat as a story reply that links back, and
// her row then starts past it.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/stories/stories_model.dart';
import 'package:signal_guilds/stories/stories_screen.dart' show StoriesScreen;
import 'package:signal_guilds/stories/story_viewer.dart' show StoryViewer;

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('stories: view a demo story, then reply to it', (tester) async {
    final store = await openDemo(tester);
    final model = StoriesModel.of(store);
    await pumpUntil(tester, () => model.loaded && model.unviewed > 0, 'the demo’s stories');

    // The rail is in the left tray, under the servers.
    final button = find.byKey(const ValueKey('open-stories'));
    if (button.hitTestable().evaluate().isEmpty) {
      await tester.tap(find.byIcon(Icons.menu).first);
      await pumpFor(tester, const Duration(milliseconds: 600));
    }
    await showsUp(tester, button);
    await tester.ensureVisible(button);
    await pumpFor(tester, const Duration(milliseconds: 300));
    expect(find.byKey(const ValueKey('stories-unviewed')), findsOneWidget);
    await shot(tester, 'stories-rail');
    await tester.tap(button);
    final list = find.byType(StoriesScreen);
    Finder inList(String name) => find.descendant(of: list, matching: find.text(name));
    await showsUp(tester, list);
    await showsUp(tester, inList('Ada'));
    expect(inList('Grace'), findsOneWidget);
    expect(inList('Family'), findsOneWidget);
    await pumpFor(tester, const Duration(milliseconds: 600));
    await shot(tester, 'stories-list');

    // Ada's row starts at her oldest story not yet viewed: the text one.
    final ada = model.rows.firstWhere((r) => r['name'] == 'Ada');
    final first = stories(ada)[(ada['start'] as int?) ?? 0];
    await tester.tap(inList('Ada'));
    await showsUp(tester, find.byType(StoryViewer));
    await showsUp(tester, find.byKey(ValueKey('story-${storyKey(first)}')));
    await pumpFor(tester, const Duration(milliseconds: 700));
    await shot(tester, 'stories-viewer');
    await pumpUntil(tester, () => model.find(first['author'] as String, first['sent_at'] as int)?['viewed'] == true, 'Ada’s story to be viewed');

    // A reply (the story waits while it's typed).
    final field = find.byKey(const ValueKey('story-reply-field'));
    await showsUp(tester, field);
    await tester.tap(field);
    await pumpFor(tester, const Duration(milliseconds: 500));
    await tester.enterText(field, 'count me in');
    await pumpFor(tester, const Duration(milliseconds: 300));
    await shot(tester, 'stories-reply');
    await tester.tap(find.byKey(const ValueKey('story-reply-send')));
    await showsUp(tester, find.text('Reply sent'));

    // It's in Ada's chat, as a story reply naming her story.
    final dm = ((await store.guild.call('messages', {'group': ada['chat']})) as List?)?.cast<Map>() ?? const [];
    final sent = dm.where((m) => m['body'] == 'count me in').toList();
    expect(sent, isNotEmpty);
    final special = (sent.last['special'] as Map?)?.cast<String, dynamic>();
    expect(special?['kind'], 'story_reply');
    expect((special?['story'] as Map?)?['sent_at'], first['sent_at']);

    // Back on the list, Ada's row now starts past the story we viewed.
    await tester.tap(find.byKey(const ValueKey('story-close')));
    await goesAway(tester, find.byType(StoryViewer));
    bool moved() {
      final now = model.rows.where((r) => r['chat'] == ada['chat']).firstOrNull;
      return now != null && (now['unviewed'] != true || ((now['start'] as int?) ?? 0) > ((ada['start'] as int?) ?? 0));
    }

    await pumpUntil(tester, moved, 'Ada’s row to move past her text story');
    await shot(tester, 'stories-after');
    expect(tester.takeException(), isNull);
  });
}
