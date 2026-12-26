// The keyboard's Done (and a hardware keyboard's Enter) in a dialog with
// one one-line box presses its main button, as Enter does on the computer
// (apps/desktop's forms::Submit): not a red one, not one that's off, not
// in a form of several boxes.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showCategorySheet, showMemberSheet, showServerMenu;
import 'package:signal_guilds/delete_server.dart' show typeToConfirm;
import 'package:signal_guilds/forms.dart' show BotFormSheet;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/stickers.dart' show StickerPacksSection;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen, startThread;
import 'package:signal_guilds/webhooks.dart' show WebhooksScreen;

import 'person_rows.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  List<Json> threads = const [];
  final changesOut = StreamController<Json>.broadcast();
  @override
  Stream<Json> get changes => changesOut.stream;

  Iterable<Json> asked(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);

  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    calls.add((method, params));
    return switch (method) {
      'member_actions' => withRows({
          'aci': 'linus',
          'me': false,
          'nickname': true,
          'roles': const [],
          'labels': {'nickname': 'Change Nickname'},
          'nickname_form': {'title': 'Change Nickname', 'body': '', 'label': 'Nickname', 'hint': '', 'current': '', 'placeholder': 'Linus'},
        }),
      'groups_in_common' => {'servers': [], 'groups': [], 'summary': ''},
      'profile' => {'name': 'Linus', 'profile_name': '', 'about': '', 'about_emoji': ''},
      'sticker_pack' => {'title': 'Night Birds', 'author': 'Grace', 'stickers': <dynamic>[]},
      'webhook_hosts' => [
          {'aci': 'me', 'name': 'You', 'base_url': 'https://hooks.example'},
        ],
      'members' => {'sections': <dynamic>[]},
      'create_thread' => 'thread1',
      'threads' => threads,
      'blocked' || 'webhooks' || 'thread_messages' || 'events' => <dynamic>[],
      _ => null,
    };
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'srv';
    tree = {
      'name': 'Night Owls',
      'can': {'manage_channels': true, 'manage_emoji': true},
      'caps': {'group_admin': true},
      'categories': [
        {
          'id': null,
          'name': '',
          'channels': [
            {'id': 'gen', 'name': 'general', 'kind': 'text', 'group': 'g'},
          ],
        },
      ],
    };
  }
}

Future<void> _open(WidgetTester tester, void Function(BuildContext) open) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpWidget(MaterialApp(
    home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
  ));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

/// Type into the only box there is, and press the keyboard's Done.
Future<void> _typeAndDone(WidgetTester tester, String text, {Finder? box}) async {
  await tester.enterText(box ?? find.byType(TextField), text);
  await tester.pump();
  await tester.testTextInput.receiveAction(TextInputAction.done);
  await tester.pumpAndSettle();
}

void main() {
  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
  }

  testWidgets('a category’s name, new and changed', (tester) async {
    tall(tester);
    final g = _Guild();
    await _open(tester, (ctx) => showServerMenu(ctx, _Store(g)));
    final create = find.text(Pure.menuWords['create_category'] as String);
    await tester.scrollUntilVisible(create, 200, scrollable: find.byType(Scrollable).last);
    await tester.tap(create);
    await tester.pumpAndSettle();
    await _typeAndDone(tester, 'Stargazing');
    expect(g.asked('create_category').single['name'], 'Stargazing');

    await _open(tester, (ctx) => showCategorySheet(ctx, _Store(g), {'id': 'cat1', 'name': 'Stargazing', 'channels': <dynamic>[]}));
    await tester.tap(find.text(Pure.menuWords['edit_category'] as String));
    await tester.pumpAndSettle();
    await _typeAndDone(tester, 'Stargazing club');
    expect(g.asked('rename_category').single['name'], 'Stargazing club');
  });

  testWidgets('a nickname', (tester) async {
    tall(tester);
    final g = _Guild();
    await _open(tester, (ctx) => showMemberSheet(ctx, _Store(g), {'aci': 'linus', 'name': 'Linus', 'roles': <dynamic>[]}));
    await tester.tap(find.text('Change Nickname'));
    await tester.pumpAndSettle();
    await _typeAndDone(tester, 'Penguin');
    expect(g.asked('set_member_nickname').single['nickname'], 'Penguin');
  });

  testWidgets('a thread’s name, and nothing while its button is off', (tester) async {
    final g = _Guild();
    await _open(tester, (ctx) => startThread(ctx, _Store(g), {'group': 'g', 'author': 'ada', 'sent_at': 1, 'body': ''}));
    await _typeAndDone(tester, '  ');
    expect(find.byType(AlertDialog), findsOneWidget, reason: 'it needs a name');
    await _typeAndDone(tester, 'Roof tonight');
    expect(find.byType(AlertDialog), findsNothing);
    expect(g.asked('create_thread').single['name'], 'Roof tonight');
  });

  testWidgets('a thread’s new name, and nothing while Save is off', (tester) async {
    tall(tester);
    const thread = {'id': 't1', 'name': 'Picnic', 'group': 'g', 'root_author': 'ada', 'root_sent_at': 1, 'archived': false, 'can_manage': true};
    final g = _Guild()..threads = [thread];
    await _open(tester, (ctx) => Navigator.of(ctx).push(MaterialPageRoute<void>(builder: (_) => ThreadScreen(store: _Store(g), thread: thread))));
    await tester.tap(find.byTooltip(Pure.threadWords['options'] as String));
    await tester.pumpAndSettle();
    await tester.tap(find.text(Pure.threadWords['rename'] as String));
    await tester.pumpAndSettle();
    final box = find.descendant(of: find.byType(AlertDialog), matching: find.byType(TextField));
    await _typeAndDone(tester, '  ', box: box);
    expect(find.byType(AlertDialog), findsOneWidget, reason: 'it needs a name');
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed, isNull);
    await _typeAndDone(tester, 'Roof tonight', box: box);
    expect(find.byType(AlertDialog), findsNothing);
    expect(g.asked('edit_thread').single, {'server': 'srv', 'id': 't1', 'name': 'Roof tonight'});
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a webhook’s name, and nothing while its button is off', (tester) async {
    final g = _Guild();
    await tester.pumpWidget(MaterialApp(home: WebhooksScreen(store: _Store(g), server: 'srv')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('New webhook'));
    await tester.pumpAndSettle();
    await _typeAndDone(tester, ' ');
    expect(g.asked('create_webhook'), isEmpty);
    await _typeAndDone(tester, 'Build Bot');
    expect(g.asked('create_webhook').single['name'], 'Build Bot');
  });

  testWidgets('a bot’s form of one short box, not of two', (tester) async {
    for (final (ids, sent) in [(['a'], 1), (['a', 'b'], 0)]) {
      final g = _Guild();
      final form = {
        'id': 'f',
        'title': 'Feedback',
        'bot_name': 'Bot',
        'server_name': 'Night Owls',
        'fields': [for (final id in ids) {'id': id, 'label': id}],
      };
      await _open(tester, (ctx) => showModalBottomSheet<void>(context: ctx, isScrollControlled: true, builder: (_) => BotFormSheet(store: _Store(g), form: form)));
      await tester.enterText(find.byType(TextField).first, 'fine');
      await tester.testTextInput.receiveAction(ids.length == 1 ? TextInputAction.send : TextInputAction.next);
      await tester.pumpAndSettle();
      expect(g.asked('submit_modal').length, sent, reason: '$ids');
    }
  });

  testWidgets('a sticker pack’s link, then its name', (tester) async {
    tall(tester);
    final g = _Guild();
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: StickerPacksSection(store: _Store(g)))));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(ListTile).last);
    await tester.pumpAndSettle();
    await _typeAndDone(tester, 'https://signal.art/addstickers/#pack_id=${'ab' * 16}&pack_key=${'cd' * 32}');
    expect(g.asked('sticker_pack'), hasLength(1));
    expect(find.text('Add this pack to Night Owls?'), findsOneWidget);
    final before = g.calls.length;
    await _typeAndDone(tester, 'Birds');
    expect(find.byType(AlertDialog), findsNothing);
    expect(g.calls.skip(before).any((c) => c.$2['title'] == 'Birds'), isTrue, reason: '${g.calls}');
  });

  testWidgets('never a red button: Delete Server wants its own', (tester) async {
    final ask = Pure.deleteServerConfirm('Night Owls');
    bool? said;
    await _open(tester, (ctx) async => said = await typeToConfirm(ctx, _Store(_Guild()), ask));
    await _typeAndDone(tester, 'Night Owls');
    expect(find.byType(AlertDialog), findsOneWidget);
    expect(said, isNull);
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(said, isTrue);
  });
}
