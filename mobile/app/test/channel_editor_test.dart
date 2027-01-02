// Editing a channel (admin.dart showChannelEditor) whose slowmode isn't
// one of the listed choices (45 s, set by a bot, a template or the
// desktop): it shows as it is, and saving another change keeps it. The
// phone used to save 0, turning slowmode off. The choices are core's
// (choices::slowmode_choices, through sg_pure, which keeps the 45 s in
// its place); the store and the session's core are fakes.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showChannelEditor;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;

class _Guild extends Fake implements Guild {
  _Guild(this.slowmode);
  final int slowmode;
  final edits = <Json>[];

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'channel_settings':
        return {
          'name': 'general',
          'topic': '',
          'category': null,
          'kind': 'text',
          'roles': const [],
          'opt_in': false,
          'slowmode': slowmode,
          'forum': false,
          'media': false,
          'age_restricted': false,
          'directory': false,
        };
      case 'edit_channel':
        edits.add(params);
    }
    return null;
  }
}

class _Store extends Fake implements GuildStore {
  _Store(this.guild);
  @override
  final _Guild guild;
  @override
  Json? tree = {'categories': const []};
  @override
  Json? members = {'roles': const []};
  @override
  String? serverId = 's';
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }

  @override
  Future<String?> tried(Future<dynamic> Function() f) async {
    await f();
    return null;
  }
}

Future<_Guild> _renameAndSave(WidgetTester tester, int slowmode, {String shows = ''}) async {
  final guild = _Guild(slowmode);
  final store = _Store(guild);
  await tester.pumpWidget(MaterialApp(
    home: Scaffold(
      body: Builder(builder: (ctx) => TextButton(onPressed: () => showChannelEditor(ctx, store, channel: {'id': 'c1'}), child: const Text('edit'))),
    ),
  ));
  await tester.tap(find.text('edit'));
  await tester.pumpAndSettle();
  expect(find.text(shows), findsOneWidget);
  await tester.enterText(find.widgetWithText(TextField, 'general'), 'lounge');
  await tester.tap(find.text('Save'));
  await tester.pumpAndSettle();
  return guild;
}

void main() {
  testWidgets('a slowmode the phone has no choice for stays as it was', (tester) async {
    final guild = await _renameAndSave(tester, 45, shows: '45s');
    expect(guild.edits.single['name'], 'lounge');
    expect(guild.edits.single['slowmode'], 45);
  });

  testWidgets('one of its choices stays too', (tester) async {
    final guild = await _renameAndSave(tester, 120, shows: '2m');
    expect(guild.edits.single['slowmode'], 120);
  });
}
