// Posts from Discord, in its markdown, on a phone
// (docs/design/bridges-markdown.md): the same as in the computer's pictures
// (apps/desktop/src/shots/markdown.rs). Nobody wrote them.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('posts from Discord', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'memes');
    await store.guild.call('demo_discord_posts', {'group': store.group});
    await openChannel(tester, store, 'memes', ready: () => store.messages.any((m) => '${m['body']}'.startsWith('Roof rota')));
    await pumpFor(tester, const Duration(seconds: 2));
    await shot(tester, 'markdown-end');
    final list = find.ancestor(of: find.byType(MessageTile).first, matching: find.byType(Scrollable)).first;
    for (final name in ['markdown-middle', 'markdown-start']) {
      await tester.drag(list, const Offset(0, 480));
      await shot(tester, name);
    }
  });
}
