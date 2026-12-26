// Settings' choice of where reactions to your messages notify
// (reaction_notify.dart): core's words, and what's picked goes to core.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/reaction_notify.dart';
import 'package:signal_guilds/store.dart' show GuildStore;

class _Guild extends Fake implements Guild {
  String on = 'plain';
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'set_reaction_notify') {
      on = params['to'] as String;
      return null;
    }
    expect(method, 'reaction_notify');
    return {
      'title': 'Reactions to your messages',
      'note': 'Muted chats stay quiet.',
      'choices': [
        for (final (id, label) in [('everywhere', 'Everywhere'), ('plain', 'Direct messages and groups'), ('never', 'Never')]) {'id': id, 'label': label, 'on': id == on}
      ],
    };
  }
}

class _Store extends Fake implements GuildStore {
  @override
  final _Guild guild = _Guild();
}

void main() {
  testWidgets('says where, and a pick changes it', (tester) async {
    final store = _Store();
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ReactionNotifyTile(store: store))));
    await tester.pump();
    expect(find.text('Reactions to your messages'), findsOneWidget);
    expect(find.text('Direct messages and groups'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('reaction-notify')));
    await tester.pumpAndSettle();
    expect(find.text('Muted chats stay quiet.'), findsOneWidget);
    await tester.tap(find.text('Everywhere'));
    await tester.pumpAndSettle();
    expect(store.guild.on, 'everywhere');
    expect(find.text('Everywhere'), findsOneWidget);
    expect(find.text('Muted chats stay quiet.'), findsNothing);
  });
}
