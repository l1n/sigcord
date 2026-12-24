// A chat's words core decides and the phone only draws (DESIGN.md, Shared
// logic; guild_core::chat_words, gif_words, search): search's box, help,
// empty results and a hit's preview line, a reaction's tooltip and the
// attach menu's numbers. Core's tests check the words; these check the
// screens show core's, through the host library (pure.dart), so the
// phone and the desktop can't drift apart.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show ReactionChip;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/search.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  List<Json> hits = [];
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'search':
        return hits;
    }
    return null;
  }
}

Widget _app(Widget home) => MaterialApp(debugShowCheckedModeBanner: false, theme: buildTheme(), home: home);

String? _hint(WidgetTester tester) => tester.widget<TextField>(find.byType(TextField)).decoration?.hintText;

void main() {
  testWidgets('search: core’s placeholder, where it looks, and nothing found', (tester) async {
    tester.view.physicalSize = const Size(1200, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final g = _Guild();
    final store = GuildStore(g);
    await tester.pumpWidget(_app(SearchScreen(store: store)));
    await tester.pumpAndSettle();
    expect(_hint(tester), 'Search Signal', reason: 'from Home, as the computer’s');
    expect(find.text(Pure.searchScopeNote(null)), findsOneWidget);

    await tester.pumpWidget(_app(SearchScreen(key: const ValueKey('s1'), store: store, scope: 's1', scopeName: 'Night Owls')));
    await tester.pumpAndSettle();
    expect(_hint(tester), 'Search Night Owls');
    expect(find.text('Searches Night Owls.'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'owls');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    final w = Pure.chatWords;
    expect(find.text(w['no_results'] as String), findsOneWidget);
    expect(find.text(w['no_results_note'] as String), findsOneWidget);
  });

  testWidgets('a search hit: its text, then core’s preview line', (tester) async {
    final store = GuildStore(_Guild());
    final hit = {
      'message': {'group': 'g', 'author': 'a', 'sent_at': 1, 'author_name': 'Ada', 'body': '', 'attachments': [{}, {}]},
      'title': '#general · Night Owls',
      'server': 's1',
      'preview': '2 attachments',
    };
    await tester.pumpWidget(_app(Scaffold(body: SearchHitRow(store: store, hit: hit))));
    await tester.pump();
    expect(find.text('2 attachments'), findsOneWidget);
    expect(find.text('Attachment'), findsNothing, reason: 'the phone’s own word');
  });

  testWidgets('a reaction’s tooltip is core’s', (tester) async {
    final store = GuildStore(_Guild());
    final r = {
      'emoji': {'t': 'unicode', 'v': '🔥'},
      'label': '🔥',
      'fallback': '🔥',
      'count': 3,
      'me': false,
      'users': ['Ada', 'Bo'],
      'burst_count': 1,
      'me_burst': false,
      'burst_users': ['Cy'],
    };
    await tester.pumpWidget(_app(Scaffold(body: ReactionChip(store: store, msg: const {'group': 'g', 'author': 'a', 'sent_at': 1}, r: r))));
    await tester.pump();
    final tip = tester.widget<Tooltip>(find.byType(Tooltip)).message;
    expect(tip, Pure.reactionTip(r));
    expect(tip, '✨ Cy super reacted with 🔥\nAda and Bo reacted with 🔥');
    // The emoji's segments, asked as it drew, notify a frame later.
    await tester.pump(const Duration(milliseconds: 50));
  });

  test('the attach menu’s numbers are core’s', () {
    final w = Pure.chatWords;
    expect(w['upload_note'], 'Any files, up to 100 MB each');
    expect(w['poll_note'], 'Ask a question with ${Pure.limits['poll_min_options']} to ${Pure.limits['poll_max_options']} answers');
  });
}
