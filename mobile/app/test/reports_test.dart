// Reporting (reports.dart; DESIGN.md, Reporting): the report form and who
// it says will see it, the moderators' Reports and their actions, and
// Signal's Report spam, against a fake core.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showMemberSheet, showServerMenu;
import 'package:signal_guilds/dms.dart' show RequestBar, showChatMenu;
import 'package:signal_guilds/emoji.dart' show EmojiText, TwemojiImage;
import 'package:signal_guilds/mod_reason.dart' show confirmAsk;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/reports.dart';
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart' show Palette;

import 'person_rows.dart';

const minorSafety = 'If a child is in danger right now, call your local emergency number. Report child sexual abuse material to '
    'NCMEC’s CyberTipline (report.cybertip.org) or a hotline listed at inhope.org.';

Json audience({bool canSend = true, String quote = 'buy coins now'}) => {
      'moderators': canSend ? ['Ada'] : <String>[],
      'official_only': 0,
      'text': canSend
          ? 'Goes to Night Owls’ moderators: Ada. They’ll see the message, your reason and note, and that you sent it.'
          : 'None of Night Owls’ moderators uses sigcord, so a report would reach no one.',
      'can_send': canSend,
      'reasons': [
        {'id': 'spam', 'label': 'Spam or scam'},
        {'id': 'harassment', 'label': 'Harassment or bullying'},
        {'id': 'minor_safety', 'label': 'Sexual content involving a minor'},
        {'id': 'self_harm', 'label': 'Self-harm or suicide'},
        {'id': 'other', 'label': 'Something else'},
      ],
      'minor_safety': minorSafety,
      'self_harm': 'In the US you can call or text 988.',
      'member_name': 'Linus',
      'quote': quote,
      // Core's title for the form (report_words::title).
      'title': quote.isEmpty ? 'Report Linus' : 'Report Message',
    };

/// Core's actions on an open report, as report_view gives them: each with
/// its label and, but for Dismiss, its question (Reason box and all).
List<Json> actions() => [
      {
        'id': 'deleted',
        'label': 'Delete message',
        'confirm': {'title': 'Delete this message?', 'body': 'Linus’s message is deleted for everyone in #general.', 'action': 'Delete', 'danger': true},
      },
      {
        'id': 'timed_out',
        'label': 'Time out 1 hour',
        'confirm': {
          'title': 'Time out Linus for 1 hour?',
          'body': 'They can still read, but our apps won’t let them post or react until it ends.',
          'action': 'Time Out',
          'danger': false,
          'reason': {'label': 'Reason', 'placeholder': 'Optional', 'hint': 'Shown in the audit log.', 'max': 512},
        },
      },
      {
        'id': 'kicked',
        'label': 'Kick',
        'confirm': {
          'title': 'Kick Linus?',
          'body': 'Linus is removed from Night Owls.',
          'action': 'Kick',
          'danger': true,
          'reason': {'label': 'Reason', 'placeholder': 'Optional', 'hint': 'Shown in the audit log.', 'max': 512},
        },
      },
      {
        'id': 'banned',
        'label': 'Ban',
        'confirm': {
          'title': 'Ban Linus?',
          'body': 'Linus is removed from Night Owls and can’t come back.',
          'action': 'Ban',
          'danger': true,
          'reason': {'label': 'Reason', 'placeholder': 'Optional', 'hint': 'Shown in the audit log.', 'max': 512},
        },
      },
      {'id': 'dismissed', 'label': 'Dismiss'},
    ];

Json report(String id, {String? status, bool message = true}) => {
      'id': id,
      'server': 'srv',
      'reason': 'spam',
      'reason_label': 'Spam or scam',
      'note': 'every night',
      'reporter': 'grace',
      'reporter_name': 'Grace',
      'member': 'linus',
      'member_name': 'Linus',
      'channel': message ? '#general' : null,
      'group': message ? 'g-general' : null,
      'sent_at': message ? 42 : null,
      'quote': message ? 'buy coins now' : '',
      'files': 0,
      'message_here': message,
      'at': 1700000000000,
      'status': status,
      'actions': status == null ? actions() : <Json>[],
      'help': '',
    };

class _Guild extends Fake implements Guild {
  _Guild({this.moderator = true, this.target});
  final bool moderator;
  final Json? target;
  final calls = <(String, Map<String, dynamic>)>[];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  var reports = [report('r1'), report('r2', message: false)];
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'report_message_audience':
      case 'report_member_audience':
        if (params['author'] == 'me' || params['member'] == 'me') throw NativeError('You can’t report yourself');
        return audience(quote: method == 'report_message_audience' ? 'buy coins now' : '');
      case 'report_message':
      case 'report_member':
        return {'moderators': 1, 'text': 'Sent to 1 of Night Owls’ moderators.'};
      case 'reports':
        return {
          'moderator': moderator,
          'open': reports.where((r) => r['status'] == null).length,
          'reports': moderator ? reports : <Json>[],
        };
      case 'act_on_report':
        reports = [
          for (final r in reports) r['id'] == params['id'] ? report(r['id'] as String, status: 'Dismissed by You') : r,
        ];
        return null;
      case 'spam_target':
        return target;
      case 'report_spam':
        return {'reported': 2, 'blocked': params['block'], 'text': params['block'] == true ? 'Reported as spam and blocked' : 'Reported as spam'};
      case 'member_actions':
        return withRows({'aci': params['member'], 'me': params['member'] == 'me'}, inServer: params['server'] != 'home');
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};
      case 'profile':
        return {'name': 'Linus', 'profile_name': '', 'about': '', 'about_emoji': ''};
      case 'blocked':
        return <dynamic>[];
    }
    return null;
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'srv';
    tree = {'name': 'Night Owls', 'permissions': <dynamic>[]};
  }
  final jumps = <(String, String, int, String?)>[];
  @override
  Future<void> jumpToMessage(String group, String author, int sentAt, {String? server}) async => jumps.add((group, author, sentAt, server));
}

/// A store whose emoji segmenting is done: 🦉 is a Twemoji.
class _OwlStore extends _Store {
  _OwlStore(super.g);
  @override
  List<Json>? segmentsOf(String text) {
    final parts = text.split('🦉');
    return [
      for (var i = 0; i < parts.length; i++) ...[
        if (i > 0) {'t': 'emoji', 'text': '🦉', 'files': ['1f989.png']},
        if (parts[i].isNotEmpty) {'t': 'text', 'text': parts[i]},
      ],
    ];
  }
}

Widget host(void Function(BuildContext) open) => MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
    );

void tall(WidgetTester tester) {
  tester.view.physicalSize = const Size(1080, 2400);
  tester.view.devicePixelRatio = 2.5;
  addTearDown(tester.view.reset);
}

void main() {
  testWidgets('Report spam shows where core’s can_report_spam says, and nowhere else', (tester) async {
    tall(tester);
    final store = _Store(_Guild())..serverId = 'home';
    Future<void> menu(Json ch) async {
      await tester.pumpWidget(const SizedBox()); // the last menu goes with its app
      await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, ch)));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    }

    await menu({'kind': 'group', 'name': 'Family', 'group': 'g-family', 'can_report_spam': true});
    expect(find.byKey(const ValueKey('report-spam')), findsOneWidget);
    // Note to Self: a dm, but core says no.
    await menu({'kind': 'dm', 'peer': 'me', 'name': 'Note to Self', 'group': 'g-self', 'can_report_spam': false});
    expect(find.text('Note to Self'), findsOneWidget, reason: 'its menu is open');
    expect(find.byKey(const ValueKey('report-spam')), findsNothing);
  });

  testWidgets('a chat’s menu offers Block, the safety number, Delete and the timer where core says', (tester) async {
    tall(tester);
    final store = _Store(_Guild())..serverId = 'home';
    Future<void> menu(Json ch) async {
      await tester.pumpWidget(const SizedBox());
      store.channel = ch; // open, so its timer could be set here
      await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, ch)));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    }

    // Note to Self: a 1:1 chat with ourselves, so no safety number and
    // nobody to block; Delete stays, as in Signal.
    await menu({'kind': 'dm', 'peer': 'me', 'name': 'Note to Self', 'group': 'g-self', 'can_delete_chat': true, 'can_set_timer': true});
    expect(find.text('Note to Self'), findsOneWidget, reason: 'its menu is open');
    expect(find.text('View safety number'), findsNothing);
    expect(find.text('Block'), findsNothing);
    expect(find.text('Delete Chat'), findsOneWidget);
    expect(find.text('Disappearing messages'), findsOneWidget);
    // Someone else: all of it.
    await menu({'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada', 'can_block': true, 'has_safety_number': true, 'can_delete_chat': true, 'can_set_timer': true});
    // Core's words (dm_words), the computer's menu's: no name on Block.
    expect(find.text('View safety number'), findsOneWidget);
    expect(find.text('Block'), findsOneWidget);
    expect(find.text('Delete Chat'), findsOneWidget);
    expect(find.text('Disappearing messages'), findsOneWidget);
    // Someone blocked: Unblock, but no timer (setting it would message them).
    await menu({'kind': 'dm', 'peer': 'bo', 'name': 'Bo', 'group': 'g-bo', 'blocked': true, 'can_block': true, 'has_safety_number': true, 'can_delete_chat': true});
    expect(find.text('Unblock'), findsOneWidget);
    expect(find.text('Disappearing messages'), findsNothing);
    // A plain group: none of these.
    await menu({'kind': 'group', 'name': 'Family', 'group': 'g-family'});
    expect(find.text('View safety number'), findsNothing);
    expect(find.textContaining('Block'), findsNothing);
    expect(find.text('Delete Chat'), findsNothing);
    expect(find.text('Disappearing messages'), findsNothing);
  });

  testWidgets('a message report: a reason first, the safety text for a child, who sees it, then it goes', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    final msg = {'group': 'g-general', 'author': 'linus', 'sent_at': 42, 'author_name': 'Linus'};
    await tester.pumpWidget(host((ctx) => showReportMessage(ctx, store, msg)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Report Message'), findsOneWidget);
    // Core's words, Discord's casing (the computer's form's too).
    expect(find.text('WHY ARE YOU REPORTING THIS?'), findsOneWidget);
    expect(find.text('Send Report'), findsOneWidget);
    expect(find.text('buy coins now'), findsOneWidget, reason: 'the quote');
    expect(find.textContaining('Goes to Night Owls’ moderators: Ada'), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byKey(const ValueKey('report-send'))).onPressed, isNull, reason: 'no reason yet');
    expect(find.textContaining('report.cybertip.org'), findsNothing);
    await tester.tap(find.text('Sexual content involving a minor'));
    await tester.pump();
    expect(find.textContaining('report.cybertip.org'), findsOneWidget);
    expect(find.textContaining('inhope.org'), findsOneWidget);
    await tester.tap(find.text('Spam or scam'));
    await tester.pump();
    expect(find.byKey(const ValueKey('report-help')), findsNothing);
    await tester.enterText(find.byKey(const ValueKey('report-note')), '  every night  ');
    await tester.tap(find.byKey(const ValueKey('report-send')));
    await tester.pumpAndSettle();
    final sent = g.calls.firstWhere((c) => c.$1 == 'report_message').$2;
    expect(sent, {'group': 'g-general', 'author': 'linus', 'sent_at': 42, 'reason': 'spam', 'note': 'every night'});
    expect(store.notice, 'Sent to 1 of Night Owls’ moderators.');
  });

  testWidgets('a report that would reach no one can’t be sent, and says so', (tester) async {
    tall(tester);
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(body: ReportForm(store: _Store(_Guild()), audience: audience(canSend: false), reason: 'spam'))));
    expect(find.textContaining('reach no one'), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byKey(const ValueKey('report-send'))).onPressed, isNull);
  });

  testWidgets('Report in a member’s sheet, and none for ourselves', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'linus', 'name': 'Linus', 'roles': <dynamic>[]})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.byKey(const ValueKey('report-member')), 200, scrollable: find.byType(Scrollable).last);
    // Core's Report, as Block (the computer's menu's too); the form names them.
    expect(find.descendant(of: find.byKey(const ValueKey('report-member')), matching: find.text('Report')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('report-member')));
    await tester.pumpAndSettle();
    expect(find.text('Report Linus'), findsOneWidget);
    await tester.tap(find.text('Harassment or bullying'));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('report-send')));
    await tester.pumpAndSettle();
    expect(g.calls.firstWhere((c) => c.$1 == 'report_member').$2, {'server': 'srv', 'member': 'linus', 'reason': 'harassment', 'note': ''});

    await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'me', 'name': 'You', 'roles': <dynamic>[]})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('report-member')), findsNothing);
  });

  testWidgets('Reports: moderators see them in the server menu, act on them, and the list follows changes', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showServerMenu(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('menu-reports')), findsOneWidget);
    expect(find.text('2'), findsOneWidget, reason: 'two open');
    await tester.tap(find.byKey(const ValueKey('menu-reports')));
    await tester.pumpAndSettle();
    expect(find.text('Message by Linus in #general'), findsOneWidget);
    expect(find.text('About Linus'), findsOneWidget);
    expect(find.text('Reported by Grace'), findsNWidgets(2));
    expect(find.text('“every night”'), findsNWidgets(2));
    // Core's labels on the buttons.
    expect(find.text('Time out 1 hour'), findsNWidgets(2));
    // Kick asks first, core's question with its Reason box; Cancel does nothing.
    await tester.tap(find.byKey(const ValueKey('kicked-r1')));
    await tester.pumpAndSettle();
    expect(find.text('Kick Linus?'), findsOneWidget);
    expect(find.byKey(const ValueKey('reason')), findsOneWidget);
    // Its button is red, as core's danger says.
    FilledButton action() => tester.widget<FilledButton>(find.byKey(const ValueKey('confirm-action')));
    expect(action().style?.backgroundColor?.resolve({}), Palette.dangerFill);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'act_on_report'), isEmpty);
    // Delete asks, with no Reason box: nothing would carry one.
    await tester.tap(find.byKey(const ValueKey('deleted-r1')));
    await tester.pumpAndSettle();
    expect(find.text('Delete this message?'), findsOneWidget);
    expect(find.byKey(const ValueKey('reason')), findsNothing);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    // Time out asks too, and its reason goes with it.
    await tester.ensureVisible(find.byKey(const ValueKey('timed_out-r2')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timed_out-r2')));
    await tester.pumpAndSettle();
    expect(find.text('Time out Linus for 1 hour?'), findsOneWidget);
    expect(action().style, isNull, reason: 'Time Out’s isn’t red (core’s danger), as Discord’s isn’t');
    await tester.enterText(find.byKey(const ValueKey('reason')), 'keeps DMing');
    await tester.tap(find.text('Time Out'));
    await tester.pumpAndSettle();
    expect(g.calls.firstWhere((c) => c.$1 == 'act_on_report').$2, {'server': 'srv', 'id': 'r2', 'action': 'timed_out', 'reason': 'keeps DMing'});
    g.calls.clear();
    // Dismiss goes straight away.
    await tester.ensureVisible(find.byKey(const ValueKey('dismissed-r1')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('dismissed-r1')));
    await tester.pumpAndSettle();
    expect(g.calls.firstWhere((c) => c.$1 == 'act_on_report').$2, {'server': 'srv', 'id': 'r1', 'action': 'dismissed'});
    expect(find.text('Dismissed by You'), findsNWidgets(2), reason: 'the fake marks both so');
    // Another moderator acts: the change reloads the list.
    g.reports = [report('r1', status: 'Dismissed by You'), report('r2', message: false, status: 'Kicked by Ada')];
    g.changesOut.add({'type': 'reports', 'server': 'srv'});
    await tester.pumpAndSettle();
    expect(find.text('Kicked by Ada'), findsOneWidget);
    // The store's own refresh after a change.
    await tester.pump(const Duration(milliseconds: 200));
  });

  testWidgets('when a report came goes beside what it is for, and under it in large text', (tester) async {
    tall(tester);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    // The test font is twice as wide as the app's.
    for (final (scale, beside) in [(0.5, true), (2.0, false)]) {
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host((ctx) => showReports(ctx, _Store(_Guild()))));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      final reason = tester.getRect(find.text('Spam or scam').first);
      final when = tester.getRect(find.text(Pure.whenLabel(1700000000000)).first);
      expect(when.top < reason.bottom, beside, reason: '$when beside $reason');
      expect(reason.width, greaterThan(reason.height), reason: 'a line, not a column of letters');
    }
  });

  testWidgets('Jump closes Reports and opens the message', (tester) async {
    tall(tester);
    final store = _Store(_Guild());
    await tester.pumpWidget(host((ctx) => showReports(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('jump-r1')));
    await tester.pumpAndSettle();
    expect(store.jumps, [('g-general', 'linus', 42, 'srv')]);
    expect(find.text('Reports'), findsNothing);
  });

  testWidgets('no Reports for someone who isn’t a moderator', (tester) async {
    tall(tester);
    final g = _Guild(moderator: false);
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showServerMenu(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('menu-reports')), findsNothing);
    await tester.pumpWidget(MaterialApp(home: ReportsScreen(store: store, server: 'srv')));
    await tester.pumpAndSettle();
    expect(find.text('Only Night Owls’ moderators see its reports.'), findsOneWidget);
    expect(find.text('Message by Linus in #general'), findsNothing);
  });

  testWidgets('Report spam from a request: the question from core on what Signal gets, Cancel sends nothing, then report and block', (tester) async {
    tall(tester);
    const target = {
      'who': 'linus',
      'name': 'Linus',
      'messages': 2,
      'group': false,
      'text': 'Signal will be told that Linus may be sending spam. Signal gets their account and the IDs Signal gave their last 2 messages, never what was said.',
    };
    final g = _Guild(target: target);
    final store = _Store(g)..serverId = 'home';
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: Column(children: [
      const Spacer(),
      RequestBar(store: store, ch: const {'kind': 'dm', 'peer': 'linus', 'name': 'Linus', 'group': 'dm-linus', 'request': true, 'can_report_spam': true}),
    ]))));
    Future<void> open() async {
      await tester.tap(find.byKey(const ValueKey('request-spam')));
      await tester.pumpAndSettle();
    }

    await open();
    final ask = Pure.reportSpamConfirm(target);
    expect(find.text('Report Linus as spam?'), findsOneWidget);
    expect(find.text(ask['body'] as String), findsOneWidget);
    expect((ask['body'] as String).startsWith(target['text'] as String), isTrue);
    expect(find.descendant(of: find.byKey(const ValueKey('spam-report')), matching: find.text('Report Spam')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const ValueKey('spam-block')), matching: find.text('Report Spam and Block')), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byKey(const ValueKey('spam-block'))).style?.backgroundColor?.resolve({}), Palette.dangerFill);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'report_spam'), isEmpty);

    await open();
    await tester.tap(find.byKey(const ValueKey('spam-block')));
    await tester.pumpAndSettle();
    expect(g.calls.firstWhere((c) => c.$1 == 'report_spam').$2, {'group': 'dm-linus', 'block': true});
    expect(store.notice, 'Reported as spam and blocked');
  });

  testWidgets('a request’s words are core’s; Block, Delete and Block & Delete ask core’s question first, red; Accept goes ahead', (tester) async {
    tall(tester);
    final g = _Guild();
    const ch = {'kind': 'dm', 'peer': 'linus', 'name': 'Linus', 'group': 'dm-linus', 'request': true};
    final store = _Store(g)
      ..serverId = 'home'
      ..channel = ch;
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: Column(children: [
      const Spacer(),
      RequestBar(store: store, ch: ch),
    ]))));
    Iterable<Object?> answers() => g.calls.where((c) => c.$1 == 'answer_request').map((c) => c.$2['answer']);
    // The bar's words from core (request_gate), the computer's too.
    expect(find.text('Message request from Linus'), findsOneWidget);
    expect(find.textContaining('Let Linus message you'), findsOneWidget);
    for (final (answer, label) in [('block', 'Block'), ('delete', 'Delete'), ('block_and_delete', 'Block & Delete'), ('accept', 'Accept')]) {
      expect(find.descendant(of: find.byKey(ValueKey('request-$answer')), matching: find.text(label)), findsOneWidget);
    }
    FilledButton action() => tester.widget<FilledButton>(find.byKey(const ValueKey('confirm-action')));
    // Each asks with core's words (request_confirm, the computer's too);
    // Cancel answers nothing.
    for (final (answer, title, button) in [
      ('block', 'Block Linus?', 'Block'),
      ('delete', 'Delete the request from Linus?', 'Delete'),
      ('block_and_delete', 'Block and delete Linus?', 'Block & Delete'),
    ]) {
      expect(tester.widget<OutlinedButton>(find.byKey(ValueKey('request-$answer'))).style?.foregroundColor?.resolve({}), Palette.danger);
      await tester.tap(find.byKey(ValueKey('request-$answer')));
      await tester.pumpAndSettle();
      expect(find.text(title), findsOneWidget);
      expect(find.descendant(of: find.byKey(const ValueKey('confirm-action')), matching: find.text(button)), findsOneWidget);
      expect(action().style?.backgroundColor?.resolve({}), Palette.dangerFill);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
    }
    expect(answers(), isEmpty);
    // Accept asks nothing.
    await tester.tap(find.byKey(const ValueKey('request-accept')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('confirm-action')), findsNothing);
    expect(answers(), ['accept']);
    // Delete, said yes to, goes.
    await tester.tap(find.byKey(const ValueKey('request-delete')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(answers(), ['accept', 'delete']);
    expect(g.calls.lastWhere((c) => c.$1 == 'answer_request').$2, {'group': 'dm-linus', 'answer': 'delete'});
  });

  testWidgets('a question’s names draw as Twemoji, title and body, never the system font', (tester) async {
    tall(tester);
    final store = _OwlStore(_Guild());
    final ask = Pure.leaveServerConfirm('🦉 Night Owls');
    var asked = false;
    await tester.pumpWidget(host((ctx) async => asked = await confirmAsk(ctx, store, ask)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    final dialog = find.byType(AlertDialog);
    expect(find.descendant(of: dialog, matching: find.byType(EmojiText)), findsNWidgets(2));
    expect(find.descendant(of: dialog, matching: find.byType(TwemojiImage)), findsNWidgets(2), reason: 'one in the title, one in the body');
    final plain = tester.widgetList<Text>(find.descendant(of: dialog, matching: find.byType(Text))).where((t) => (t.data ?? '').contains('🦉'));
    expect(plain, isEmpty);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(asked, isFalse);
  });

  testWidgets('Block asks first, in a chat’s menu and a member’s sheet; Unblock doesn’t; Delete chat asks core’s question', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g)..serverId = 'home';
    Iterable<Map<String, dynamic>> blocks() => g.calls.where((c) => c.$1 == 'set_blocked').map((c) => c.$2);
    Future<void> menu(Json ch) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, ch)));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    }

    const ada = {'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada', 'can_block': true, 'can_delete_chat': true};
    await menu(ada);
    // Red, as core's question is (danger).
    expect(tester.widget<Icon>(find.descendant(of: find.byKey(const ValueKey('block')), matching: find.byType(Icon))).color, Palette.danger);
    await tester.tap(find.byKey(const ValueKey('block')));
    await tester.pumpAndSettle();
    expect(find.text('Block Ada?'), findsOneWidget);
    expect(find.textContaining("won't be able to message or call you"), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byKey(const ValueKey('confirm-action'))).style?.backgroundColor?.resolve({}), Palette.dangerFill);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(blocks(), isEmpty, reason: 'Cancel blocks no one');
    await menu(ada);
    await tester.tap(find.byKey(const ValueKey('block')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(blocks(), [
      {'member': 'ada', 'blocked': true}
    ]);

    // Unblock goes straight ahead, on both apps.
    await menu({'kind': 'dm', 'peer': 'bo', 'name': 'Bo', 'group': 'g-bo', 'blocked': true, 'can_block': true});
    await tester.tap(find.byKey(const ValueKey('block')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('confirm-action')), findsNothing);
    expect(blocks().last, {'member': 'bo', 'blocked': false});

    // Delete chat: core's question; Cancel deletes nothing, yes deletes it.
    await menu(ada);
    await tester.tap(find.byKey(const ValueKey('chat-delete')));
    await tester.pumpAndSettle();
    expect(find.text('Delete this chat?'), findsOneWidget);
    expect(find.textContaining('Your other devices keep theirs'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'delete_chat'), isEmpty);
    await menu(ada);
    await tester.tap(find.byKey(const ValueKey('chat-delete')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'delete_chat').single.$2, {'group': 'g-ada'});

    // A member's sheet asks the same question.
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'linus', 'name': 'Linus', 'roles': <dynamic>[]})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.byKey(const ValueKey('block')), 200, scrollable: find.byType(Scrollable).last);
    await tester.tap(find.byKey(const ValueKey('block')));
    await tester.pumpAndSettle();
    expect(find.text('Block Linus?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(blocks().where((b) => b['member'] == 'linus'), isEmpty);
  });

  testWidgets('Report spam in a group’s menu with no one to report says so, and sends nothing', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g)..serverId = 'home';
    await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, {'kind': 'group', 'name': 'Family', 'group': 'g-family', 'can_report_spam': true})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('report-spam')));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'spam_target').single.$2, {'group': 'g-family'});
    expect(g.calls.where((c) => c.$1 == 'report_spam'), isEmpty);
    expect(store.notice, contains('no one to report'));
  });
}
