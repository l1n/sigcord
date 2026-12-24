// The menus' words and rules from core, as the computer's menus draw them
// (guild_core::menu_words, report_words, server_pages): Leave Server where
// the tree's can_leave says, a category's rows in Discord's order and
// casing, a member's app and timeout in core's words, the nickname form
// holding the nickname alone, and the crown's "Server Owner". Words that
// come through sg_pure are core's for real, from the host library.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showCategorySheet, showMemberSheet, showServerMenu;
import 'package:signal_guilds/members.dart' show MemberPanel;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart';

import 'person_rows.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  Json actions = const {};
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'member_actions':
        return withRows(actions);
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};
      case 'profile':
        return {'name': 'Linus', 'profile_name': '', 'about': '', 'about_emoji': ''};
      case 'blocked':
        return <dynamic>[];
      case 'members':
        return {'sections': <dynamic>[]};
    }
    return null;
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g, {Json tree = const {}}) {
    me = 'me';
    serverId = 'srv';
    this.tree = {'name': 'Night Owls', 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}, ...tree};
  }
}

Widget host(void Function(BuildContext) open) => MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
    );

Future<void> openFresh(WidgetTester tester, void Function(BuildContext) open) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpAndSettle();
  await tester.pumpWidget(host(open));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

void tall(WidgetTester tester) {
  tester.view.physicalSize = const Size(1080, 2400);
  tester.view.devicePixelRatio = 2.5;
  addTearDown(tester.view.reset);
}

void main() {
  testWidgets('Leave Server is in the server menu where core’s can_leave says', (tester) async {
    tall(tester);
    Future<void> open(Json tree) async {
      await openFresh(tester, (ctx) => showServerMenu(ctx, _Store(_Guild(), tree: tree)));
      await tester.scrollUntilVisible(find.text('Edit Server Profile'), 200, scrollable: find.byType(Scrollable).last);
    }

    await open({'is_owner': false, 'can_leave': true});
    await tester.scrollUntilVisible(find.text('Leave Server'), 200, scrollable: find.byType(Scrollable).last);
    expect(find.text('Leave Server'), findsOneWidget);
    // Not ours, but core says no (it used to be offered by `!owner`).
    await open({'is_owner': false, 'can_leave': false});
    expect(find.text('Leave Server'), findsNothing);
    // The owner hands it on instead, in core's words.
    await open({'is_owner': true, 'can_leave': false});
    await tester.scrollUntilVisible(find.text('Transfer Ownership'), 200, scrollable: find.byType(Scrollable).last);
    expect(find.text('Leave Server'), findsNothing);
  });

  testWidgets('a category’s rows: Discord’s order and words, as the computer’s menu', (tester) async {
    tall(tester);
    final store = _Store(_Guild(), tree: {
      'can': {'manage_channels': true}
    });
    await openFresh(tester, (ctx) => showCategorySheet(ctx, store, {'id': 'cat1', 'name': 'Text Channels', 'channels': <dynamic>[]}));
    final rows = tester.widgetList<ListTile>(find.byType(ListTile)).map((t) => (t.title as Text).data).take(5).toList();
    // Core's mute and notification rows first (notify_menu.dart), then the
    // managers'.
    expect(rows, ['Mute Category', 'Notification Settings', 'Edit Category', 'Create Channel', 'Delete Category']);
    await tester.tap(find.text('Edit Category'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AlertDialog, 'Edit Category'), findsOneWidget);
    expect(find.text('Category Name'), findsOneWidget);
  });

  testWidgets('a member’s app and timeout in core’s words; the nickname form holds the nickname alone', (tester) async {
    tall(tester);
    final g = _Guild()
      ..actions = {
        'aci': 'linus',
        'me': false,
        'nickname': true,
        'roles': const [],
        'labels': {'nickname': 'Change Nickname'},
        'nickname_form': {
          'title': 'Change Nickname',
          'body': 'How Linus Torvalds appears to everyone in Night Owls.',
          'label': 'Nickname',
          'hint': 'Leave it empty to show the Signal name, Linus Torvalds.',
          'current': '',
          'placeholder': 'Linus Torvalds',
        },
      };
    final store = _Store(g);
    final until = DateTime.now().add(const Duration(hours: 2)).millisecondsSinceEpoch;
    final member = {'aci': 'linus', 'name': 'Linus Torvalds', 'roles': <dynamic>[], 'client_line': 'Hasn’t started sigcord yet', 'timed_out_until': until};
    await openFresh(tester, (ctx) => showMemberSheet(ctx, store, member));
    expect(find.textContaining('Hasn’t started sigcord yet'), findsOneWidget);
    expect(find.text(Pure.timedOutLine(until)!), findsOneWidget);
    await tester.tap(find.text('Change Nickname'));
    await tester.pumpAndSettle();
    expect(find.text('How Linus Torvalds appears to everyone in Night Owls.'), findsOneWidget);
    // Empty: their name as shown isn't a nickname to save.
    final field = tester.widget<TextField>(find.byKey(const ValueKey('nickname-field')));
    expect((field.controller!.text, field.decoration!.hintText), ('', 'Linus Torvalds'));
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'set_member_nickname'), isEmpty, reason: 'nothing changed');
    // A nickname typed goes as theirs.
    await openFresh(tester, (ctx) => showMemberSheet(ctx, store, member));
    await tester.tap(find.text('Change Nickname'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const ValueKey('nickname-field')), ' Penguin ');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'set_member_nickname').$2, {'server': 'srv', 'member': 'linus', 'nickname': 'Penguin'});
  });

  testWidgets('the member list’s crown and timeout say core’s words', (tester) async {
    final until = DateTime.now().add(const Duration(hours: 1)).millisecondsSinceEpoch;
    final store = _Store(_Guild())
      ..members = {
        'sections': [
          {
            'title': 'Members',
            'members': [
              {'aci': 'ada', 'name': 'Ada', 'presence': '', 'is_owner': true, 'sub_line': 'sigcord'},
              {'aci': 'bo', 'name': 'Bo', 'presence': '', 'timed_out_until': until, 'sub_line': 'sigcord'},
              {'aci': 'cy', 'name': 'Cy', 'presence': '', 'timed_out_until': 1, 'sub_line': 'sigcord'},
            ],
          },
        ],
        'roles': const [],
      };
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: MemberPanel(store: store))));
    await tester.pump();
    expect(find.byTooltip('Server Owner'), findsOneWidget);
    expect(find.byTooltip(Pure.timedOutLine(until)!), findsOneWidget);
    final timeouts = tester.widgetList<Tooltip>(find.byType(Tooltip)).where((t) => (t.message ?? '').startsWith('Timed out'));
    expect(timeouts.length, 1, reason: 'Cy’s is over');
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 5));
  });
}
