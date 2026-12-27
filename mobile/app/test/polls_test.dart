// A poll's card (polls.dart) shows core's share for each option
// (PollOptionView.percent): of the people who voted, so with several
// choices the shares add up to more than 100, as on the desktop. Core
// works them out (its tests check them); this checks the card shows them.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/polls.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;

class _Store extends Fake implements GuildStore {
  @override
  List<Json>? segmentsOf(String text) => null;
  final ended = <Json>[];
  @override
  Future<void> endPoll(Json msg) async => ended.add(msg);
  final votes = <List<int>>[];
  @override
  Future<void> vote(Json msg, List<int> options) async => votes.add(options);
}

Json _option(String text, int votes, int percent, {List<int> vote = const [], String tip = 'No votes yet'}) =>
    {'text': text, 'votes': votes, 'percent': percent, 'me': false, 'voters': const [], 'vote': vote, 'tip': tip};

/// A poll's words, as core's view has them (poll_words.rs).
Json _words(String hint, String tally, [String? closed]) => {'hint': hint, 'tally': tally, 'closed': closed};

void main() {
  testWidgets('a poll with several choices shows core’s shares of the voters', (tester) async {
    // Ada picked Fri and Sat, Bo picked Fri.
    final msg = {
      'is_me': false,
      'poll': {
        'question': 'Which nights?',
        'allow_multiple': true,
        'ended': false,
        'voters': 2,
        'words': _words('Select one or more answers', '2 votes'),
        'options': [_option('Fri', 2, 100), _option('Sat', 1, 50), _option('Sun', 0, 0)],
      },
    };
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: PollCard(store: _Store(), msg: msg))));
    expect(find.text('  100%'), findsOneWidget);
    expect(find.text('  50%'), findsOneWidget);
    expect(find.text('  0%'), findsOneWidget);
    expect(find.text('2 votes'), findsOneWidget);
  });

  testWidgets('no shares before anyone votes', (tester) async {
    final msg = {
      'is_me': true,
      'poll': {
        'question': 'Lunch?',
        'allow_multiple': false,
        'ended': false,
        'voters': 0,
        'words': _words('Select one answer', '0 votes'),
        'options': [_option('Tacos', 0, 0), _option('Ramen', 0, 0)],
      },
    };
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: PollCard(store: _Store(), msg: msg))));
    expect(find.textContaining('%'), findsNothing);
    expect(find.text('0 votes'), findsOneWidget);
  });

  testWidgets('End poll asks the question from core, not red (the results stay); Cancel ends nothing', (tester) async {
    final store = _Store();
    final msg = {
      'is_me': true,
      'poll': {'question': 'Lunch?', 'allow_multiple': false, 'ended': false, 'voters': 0, 'options': [_option('Tacos', 0, 0)]},
    };
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: PollCard(store: store, msg: msg))));
    final ask = Pure.endPollConfirm();
    Future<void> open() async {
      await tester.tap(find.widgetWithText(TextButton, 'End Poll'));
      await tester.pumpAndSettle();
    }

    await open();
    // Its title and its button both say End Poll (and so does the card's).
    expect(find.descendant(of: find.byType(AlertDialog), matching: find.text(ask['title'] as String)), findsNWidgets(2));
    expect(find.text(ask['body'] as String), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byKey(const ValueKey('confirm-action'))).style, isNull);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(store.ended, isEmpty);
    await open();
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(store.ended, [msg]);
  });

  testWidgets('the card draws core’s words, and a tap sends core’s vote', (tester) async {
    final store = _Store();
    final msg = {
      'is_me': false,
      'poll': {
        'question': 'Lunch?',
        'allow_multiple': false,
        'ended': false,
        'voters': 1,
        'words': _words('Select one answer', '1 vote'),
        // Ours is Ramen: tapping it again withdraws it (core's next_vote).
        'options': [_option('Tacos', 0, 0, vote: [0]), {..._option('Ramen', 1, 100, tip: 'You'), 'me': true, 'vote': <int>[]}],
      },
    };
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: PollCard(store: store, msg: msg))));
    expect(find.text('Select one answer'), findsOneWidget);
    expect(find.text('1 vote'), findsOneWidget);
    await tester.tap(find.text('Ramen'));
    await tester.tap(find.text('Tacos'));
    expect(store.votes, [<int>[], [0]]);
  });

  testWidgets('an ended poll says so in core’s words', (tester) async {
    final msg = {
      'is_me': true,
      'poll': {
        'question': 'Lunch?',
        'allow_multiple': false,
        'ended': true,
        'voters': 3,
        'words': _words('Voting has ended', '3 votes', 'Poll closed'),
        'options': [_option('Tacos', 3, 100)],
      },
    };
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: PollCard(store: _Store(), msg: msg))));
    expect(find.text('Voting has ended'), findsOneWidget);
    expect(find.text('3 votes · Poll closed'), findsOneWidget);
    expect(find.text('End Poll'), findsNothing);
  });

  testWidgets('Create Poll draws core’s form and stops at Signal’s lengths', (tester) async {
    final store = _FormStore();
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(body: Builder(builder: (context) => TextButton(onPressed: () => showCreatePoll(context, store), child: const Text('go'))))));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    final w = Pure.pollForm(2, ch: store.channel);
    expect(find.text(w['title'] as String), findsOneWidget);
    expect(w['title'], 'Create a Poll in #general');
    expect(find.text('2 of 10 answers'), findsOneWidget);
    expect(find.text('Add another answer'), findsOneWidget);
    final boxes = tester.widgetList<TextField>(find.byType(TextField)).toList();
    expect(boxes.map((b) => b.maxLength), [100, 100, 100]);
    expect(find.text('Post'), findsOneWidget);
    expect(find.byKey(const ValueKey('no-reply')), findsNothing);
  });

  testWidgets('Create Poll while replying says the poll goes without the reply', (tester) async {
    final store = _FormStore()..replying = {'author': 'ada', 'author_name': 'Ada', 'sent_at': 1};
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(body: Builder(builder: (context) => TextButton(onPressed: () => showCreatePoll(context, store), child: const Text('go'))))));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Your reply to Ada waits for your next message.', findRichText: true), findsOneWidget);
  });
}

class _FormStore extends _Store {
  Json? replying;
  @override
  Json? get replyTo => replying;
  @override
  Json? get channel => {'kind': 'text', 'name': 'general'};
}
