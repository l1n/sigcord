// Secrets on the clipboard (docs/design/navigation.md; copied.dart, core's
// copied.rs): the recovery key's Copy Key and a new webhook's Copy go
// through the platform's copySecret (Android marks the clip sensitive, iOS
// keeps it local and lets it expire), with core's minute to clear it; a
// link goes through Flutter's clipboard as before. Neither secret is
// selectable, so the selection menu can't copy it unmarked.

import 'dart:async';

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/backups.dart' show RecoveryKeyDialog, RestoreScreen;
import 'package:signal_guilds/copied.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/webhooks.dart' show WebhooksScreen;

const _key = 'ABCD EFGH IJKL MNOP 1234 5678';
const _hook = 'https://hooks.example.org/w/1/not-a-real-token';

class _Guild extends Fake implements Guild {
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => switch (method) {
        'webhooks' => <dynamic>[],
        'webhook_hosts' => [
            {'aci': 'ada', 'name': 'Ada', 'base_url': 'https://hooks.example.org'}
          ],
        'create_webhook' => {'id': 'w1', 'name': params['name'], 'url': _hook},
        _ => null,
      };
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'srv';
    tree = {
      'name': 'Night Owls',
      'can': {'manage_webhooks': true},
      'caps': <String, dynamic>{},
      'categories': [
        {
          'name': 'Text',
          'channels': [
            {'id': 'general', 'name': 'general', 'kind': 'text', 'locked': false}
          ]
        }
      ],
    };
  }
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late List<Map<Object?, Object?>> secrets;
  late List<String?> plain;

  setUp(() {
    secrets = [];
    plain = [];
    setAndroidApiForTest(0);
    messenger.setMockMethodCallHandler(files, (call) async {
      if (call.method == 'copySecret') secrets.add(call.arguments as Map<Object?, Object?>);
      return null;
    });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') plain.add((call.arguments as Map)['text'] as String?);
      return null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
  });

  Future<_Store> keyDialog(WidgetTester tester) async {
    final store = _Store(_Guild());
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: RecoveryKeyDialog(recoveryKey: _key, path: '/tmp/b.sgbackup', store: store))));
    return store;
  }

  for (final (platform, api) in [(TargetPlatform.android, 34), (TargetPlatform.android, 32), (TargetPlatform.iOS, 0)]) {
    testWidgets('the recovery key goes as a secret on ${platform.name}${api > 0 ? ' $api' : ''}', (tester) async {
      debugDefaultTargetPlatformOverride = platform;
      setAndroidApiForTest(api);
      try {
        final store = await keyDialog(tester);
        expect(find.byType(SelectableText), findsNothing, reason: 'its Copy Key alone copies it');
        expect(find.text(_key), findsOneWidget);
        await tester.tap(find.text('Copy Key'));
        await tester.pump();
        expect(secrets, [
          {'text': _key, 'clearAfterSecs': 60}
        ], reason: 'marked, and off after core’s minute');
        expect(plain, isEmpty, reason: 'never through Flutter’s unmarked clipboard');
        // One "copied": Android 13 and later shows its own.
        expect(store.notices, api >= 33 ? isEmpty : ['Recovery key copied.']);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });
  }

  // The restore screen's field shows the key: what's copied from it again is
  // as secret as what was pasted in.
  for (final platform in [TargetPlatform.android, TargetPlatform.iOS]) {
    testWidgets('the key copied or cut from the restore screen goes as a secret on ${platform.name}', (tester) async {
      debugDefaultTargetPlatformOverride = platform;
      try {
        await tester.pumpWidget(MaterialApp(home: RestoreScreen(guild: _Guild(), preview: true)));
        await tester.pumpAndSettle();
        final field = find.widgetWithText(TextField, 'Recovery key');
        final restore = find.widgetWithText(FilledButton, 'Restore and continue');
        expect(restore, findsOneWidget);
        final state = tester.state<EditableTextState>(find.descendant(of: field, matching: find.byType(EditableText)));
        Future<void> all() async {
          state.userUpdateTextEditingValue(state.textEditingValue.copyWith(selection: const TextSelection(baseOffset: 0, extentOffset: _key.length)), SelectionChangedCause.keyboard);
          await tester.pumpAndSettle();
        }

        await tester.enterText(field, _key);
        await all();
        for (final cut in [false, true]) {
          // The menu's.
          state.showToolbar();
          await tester.pumpAndSettle();
          await tester.tap(find.text(cut ? 'Cut' : 'Copy'));
          await tester.pumpAndSettle();
          expect(state.textEditingValue.text, cut ? '' : _key);
          // A keyboard's.
          await tester.enterText(field, _key);
          await all();
          final key = platform == TargetPlatform.iOS ? LogicalKeyboardKey.meta : LogicalKeyboardKey.control;
          await tester.sendKeyDownEvent(key);
          await tester.sendKeyEvent(cut ? LogicalKeyboardKey.keyX : LogicalKeyboardKey.keyC);
          await tester.sendKeyUpEvent(key);
          await tester.pumpAndSettle();
          expect(state.textEditingValue.text, cut ? '' : _key);
        }
        expect(secrets, List.filled(4, {'text': _key, 'clearAfterSecs': 60}));
        expect(plain, isEmpty);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });
  }

  testWidgets('a new webhook’s address goes as a secret', (tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final store = _Store(_Guild());
    await tester.pumpWidget(MaterialApp(home: WebhooksScreen(store: store, server: 'srv')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('New Webhook'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'Name'), 'Builds');
    await tester.pump();
    await tester.tap(find.text('Create Webhook'));
    await tester.pumpAndSettle();
    expect(find.text(_hook), findsOneWidget);
    expect(find.byType(SelectableText), findsNothing, reason: 'its Copy alone copies it');
    await tester.tap(find.widgetWithText(TextButton, 'Copy'));
    await tester.pump();
    expect(secrets, [
      {'text': _hook, 'clearAfterSecs': 60}
    ]);
    expect(plain, isEmpty);
  });

  test('links and text go plainly, through Flutter’s clipboard', () async {
    await copyOnly('https://signal.group/#owls', Copying.link);
    await copyOnly('1234', Copying.text);
    expect(plain, ['https://signal.group/#owls', '1234']);
    expect(secrets, isEmpty);
  });

  test('a secret on a system with no copySecret (the computers run GPUI) goes plainly', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    try {
      await copyOnly(_key, Copying.recoveryKey);
      expect(plain, [_key]);
      expect(secrets, isEmpty);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  test('a test’s shorter wait reaches the platform', () async {
    setSecretClearForTest(2);
    try {
      await copyOnly(_key, Copying.recoveryKey);
      expect(secrets.single['clearAfterSecs'], 2);
    } finally {
      setSecretClearForTest(null);
    }
  });
}
