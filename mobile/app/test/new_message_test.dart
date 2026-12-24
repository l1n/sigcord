// New Message (dms.dart showNewMessage): whom it lists, whom a search
// finds, what a username search says and the sheet's words are core's
// (new_message_people, Pure.newMessageMatching, find_person,
// Pure.newMessageWords), so the sheet only draws them. Against a fake
// core; matching and the words run in the host build of guild-ffi, as in
// vectors_test.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/dms.dart' show NoteToSelfAvatar, showNewMessage;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';

/// Core's list: Note to Self first, then contacts A to Z, each named.
final people = <Json>[
  {'aci': 'me', 'name': 'Note to Self', 'me': true},
  {'aci': 'linus', 'name': 'Linus', 'number': '+15550101'},
  {'aci': 'mo', 'name': 'Mo'},
  {'aci': 'nameless', 'name': '+15550199', 'number': '+15550199'},
];

class _Guild extends Fake implements Guild {
  final calls = <String>[];
  final asked = <Map<String, dynamic>>[];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add(method);
    asked.add(params);
    return switch (method) {
      'new_message_people' => people,
      // Core's answer for someone no one has (Client::find_person).
      'find_person' => params['query'] == 'linus.42'
          ? {'aci': 'linus', 'notice': null}
          : {'aci': null, 'notice': 'No one on Signal has the username ${params['query']}.'},
      _ => null,
    };
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'home';
  }
  final opened = <String>[];
  @override
  Future<void> openDm(String aci, {bool jump = false}) async => opened.add(aci);
}

void main() {
  testWidgets('core’s people in core’s order; a search by name or number; a pick opens the chat', (tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => showNewMessage(ctx, store), child: const Text('open'))))),
    ));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(g.calls, contains('new_message_people'));
    expect(g.calls, isNot(contains('contacts')), reason: 'the list is core’s, not the store’s contacts');
    final rows = tester.widgetList<ListTile>(find.byType(ListTile)).map((t) => (t.key as ValueKey<String>).value).toList();
    expect(rows, ['new-message-me', 'new-message-linus', 'new-message-mo', 'new-message-nameless']);
    // Note to Self: its note, as everywhere it shows.
    expect(find.descendant(of: find.byKey(const ValueKey('new-message-me')), matching: find.byType(NoteToSelfAvatar)), findsOneWidget);
    expect(find.byType(NoteToSelfAvatar), findsOneWidget);

    // Core's words, the computer's dialog's.
    expect(find.text('Select a Friend'), findsOneWidget);
    expect(find.textContaining('Finding someone doesn'), findsOneWidget, reason: 'what to type, until a search says something');
    // By number, as on the computer.
    await tester.enterText(find.widgetWithText(TextField, 'Type the name of a friend'), '0101');
    await tester.pumpAndSettle();
    expect(find.text('Linus'), findsOneWidget);
    expect(find.text('Mo'), findsNothing);
    // Nobody: says so.
    await tester.enterText(find.widgetWithText(TextField, '0101'), 'zz');
    await tester.pumpAndSettle();
    expect(find.text('No one by that name in your Signal contacts.'), findsOneWidget);
    // Note to Self is found by its name, and opens our own chat.
    await tester.enterText(find.widgetWithText(TextField, 'zz'), 'note');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Note to Self'));
    await tester.pumpAndSettle();
    expect(store.opened, ['me']);
  });

  testWidgets('a username search: what core says when no one has it; found, the chat opens', (tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => showNewMessage(ctx, store), child: const Text('open'))))),
    ));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'name.42 or a signal.me link'), 'nobody.11');
    await tester.tap(find.byTooltip('Find'));
    await tester.pumpAndSettle();
    expect(g.asked.last, {'query': 'nobody.11'});
    expect(find.text('No one on Signal has the username nobody.11.'), findsOneWidget);
    expect(store.opened, isEmpty);
    await tester.enterText(find.widgetWithText(TextField, 'nobody.11'), 'linus.42');
    await tester.tap(find.byTooltip('Find'));
    await tester.pumpAndSettle();
    expect(store.opened, ['linus']);
  });
}
