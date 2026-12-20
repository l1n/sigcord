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
}

Json _option(String text, int votes, int percent) => {'text': text, 'votes': votes, 'percent': percent, 'me': false, 'voters': const []};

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
      await tester.tap(find.widgetWithText(TextButton, 'End poll'));
      await tester.pumpAndSettle();
    }

    await open();
    // Its title and its button both say End Poll.
    expect(find.text(ask['title'] as String), findsNWidgets(2));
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
}
