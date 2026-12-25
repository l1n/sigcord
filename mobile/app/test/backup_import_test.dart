// Importing Signal's own backup (lib/backup_import.dart): the folder, the
// key when core asks for one, and what core says is wrong. The words are
// core's and tested there.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/backup_import.dart';

const words = {
  'title': 'Import it',
  'about': 'About it',
  'how': 'How it works',
  'choose': 'Choose',
  'choose_again': 'Another',
  'key_label': 'The key',
  'import': 'Go',
  'cancel': 'Cancel',
  'checking': 'Looking',
};

void main() {
  late List<(String, Map<String, dynamic>)> calls;
  late Future<dynamic> Function(Map<String, dynamic> args) answer;
  bool? started;

  Future<dynamic> call(String method, [Map<String, dynamic> args = const {}]) async {
    if (method == 'backup_import_words') return words;
    calls.add((method, args));
    return method == 'import_backup' ? answer(args) : null;
  }

  Future<void> open(WidgetTester t, {String? folder = '/a', double text = 1}) async {
    calls = [];
    started = null;
    t.view.physicalSize = const Size(360, 640);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    await t.pumpWidget(MaterialApp(
      builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(textScaler: TextScaler.linear(text)), child: child!),
      home: Builder(
        builder: (c) => TextButton(
          onPressed: () async => started = await Navigator.of(c).push(MaterialPageRoute<bool>(builder: (_) => BackupImportScreen(call: call, pick: () async => folder))),
          child: const Text('Home'),
        ),
      ),
    ));
    await t.tap(find.text('Home'));
    await t.pumpAndSettle();
  }

  testWidgets('asks for the key only when core does, hidden, then closes', (t) async {
    answer = (a) async => a['key'] == 'right' ? null : {'title': 'Needs a key', 'detail': 'Which one', 'needs_key': true};
    await open(t, text: 2);
    expect(find.byType(TextField), findsNothing);
    await t.tap(find.text('Choose'));
    await t.pumpAndSettle();
    expect(calls.single.$2, {'folder': '/a'});
    expect(find.text('Needs a key'), findsOneWidget);
    final f = t.widget<TextField>(find.byType(TextField));
    expect((f.obscureText, f.autocorrect, f.enableSuggestions, f.enableIMEPersonalizedLearning), (true, false, false, false));
    await t.enterText(find.byType(TextField), 'right');
    await t.pump();
    await t.ensureVisible(find.text('Go'));
    await t.tap(find.text('Go'));
    await t.pumpAndSettle();
    expect(calls.last.$2, {'folder': '/a', 'key': 'right'});
    expect(find.text('Home'), findsOneWidget);
    expect(started, true);
  });

  testWidgets('says what is wrong with the folder; none chosen changes nothing', (t) async {
    answer = (_) async => {'title': 'Not one', 'detail': 'Why', 'needs_key': false};
    await open(t);
    await t.tap(find.text('Choose'));
    await t.pumpAndSettle();
    expect(find.text('Not one'), findsOneWidget);
    expect(find.text('Why'), findsOneWidget);
    expect(find.byType(TextField), findsNothing);
    expect(find.text('Another'), findsOneWidget);
    await t.pumpWidget(const SizedBox());
    await open(t, folder: null);
    await t.tap(find.text('Choose'));
    await t.pumpAndSettle();
    expect(calls, isEmpty);
  });

  testWidgets('leaving while it is looked at stops it', (t) async {
    final never = Completer<dynamic>();
    answer = (_) => never.future;
    await open(t);
    await t.tap(find.text('Choose'));
    await t.pump();
    expect(find.text('Looking'), findsOneWidget);
    await t.tap(find.text('Cancel'));
    expect(calls.last.$1, 'stop_import');
    calls.clear();
    await t.tap(find.byType(BackButton));
    // The spinner never settles.
    await t.pump();
    await t.pump(const Duration(seconds: 1));
    expect(calls.map((c) => c.$1), ['stop_import']);
    expect(started, isNull);
  });
}
