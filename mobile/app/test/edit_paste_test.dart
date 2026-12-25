// A picture pasted while editing a message (messages.dart's composer is the
// edit box then). An edit carries text only, so the picture waits in the
// composer to go as a new message, core says so (Pure.editPaste, the
// desktop's words too), and the edit stays open with its text. Before, the
// menu's Paste image and a hardware keyboard's paste just weren't there
// while editing. Where the chat can't take files, nothing waits and core
// says why. Core's words go on the composer's own line (composer_notice.dart),
// above it: a SnackBar covered the edit being typed. The session is a fake;
// core's words come from the host library.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PendingAttachment;
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/paste.dart' show ClipboardPictures;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'pump_until.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async =>
      const {'messages', 'follow_targets'}.contains(method) ? <dynamic>[] : null;
}

const _waits = 'Edits can only change text. The picture is waiting below to send as a new message.';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late Directory dir;
  late bool clipboardText;
  // How often the clipboard's picture was read: Android says so each time.
  late int pictureReads;

  setUpAll(() => dir = Directory.systemTemp.createTempSync('sg-edit-paste-'));
  tearDownAll(() => dir.deleteSync(recursive: true));

  setUp(() {
    clipboardText = false;
    pictureReads = 0;
    ClipboardPictures.available.value = false;
    messenger.setMockMethodCallHandler(files, (call) async {
      if (call.method == 'clipboardImage') pictureReads++;
      return switch (call.method) {
        'tempDir' => dir.path,
        'clipboardHasImage' => true,
        'clipboardImage' => {'mime': 'image/png', 'data': _png},
        _ => null,
      };
    });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.hasStrings') return {'value': clipboardText};
      if (call.method == 'Clipboard.getData') return clipboardText ? {'text': ' tomorrow'} : null;
      return null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
  });

  const Json ours = {'group': 'g1', 'sent_at': 7, 'source': 'on it', 'body': 'on it', 'is_me': true};

  /// The chat open on [channel], our message [ours] being edited.
  Future<GuildStore> editing(WidgetTester tester, Json channel) async {
    final store = GuildStore(_Guild());
    await tester.runAsync(() => store.selectChannel(channel));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    store.setEditing(ours);
    await tester.pump();
    return store;
  }

  String box(WidgetTester tester) => tester.widget<TextField>(find.byType(TextField)).controller!.text;

  /// The composer's notice line, if it's showing.
  String? notice(WidgetTester tester) => find.byKey(const ValueKey('composer-notice')).evaluate().isEmpty
      ? null
      : tester.widget<Text>(find.descendant(of: find.byKey(const ValueKey('composer-notice')), matching: find.byType(Text))).data;

  bool pictureWaits() => find.byType(PendingAttachment).evaluate().isNotEmpty;

  /// Paste image from the field's menu, then wait [until] what it brings.
  Future<void> pasteImageFromMenu(WidgetTester tester, {required bool Function() until, required String what}) async {
    await tester.longPress(find.byType(TextField));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Paste image'));
    await pumpUntil(tester, until, what);
  }

  /// A hardware keyboard's Ctrl+V, then wait [until] what it brings.
  Future<void> ctrlV(WidgetTester tester, {required bool Function() until, required String what}) async {
    await tester.runAsync(() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    });
    await pumpUntil(tester, until, what);
  }

  testWidgets('editing brings up the keyboard, and keeps it when the edit ends', (tester) async {
    await editing(tester, {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true});
    await tester.pumpAndSettle();
    bool focused() => tester.widget<TextField>(find.byType(TextField)).focusNode!.hasFocus;
    expect((focused(), tester.testTextInput.isVisible), (true, true));
    await tester.tap(find.byTooltip('Cancel edit'));
    await tester.pumpAndSettle();
    expect((focused(), tester.testTextInput.isVisible), (true, true));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('Paste image while editing: the picture waits above the edit, which stays as it was', (tester) async {
    final store = await editing(tester, {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true});
    expect(find.text('Editing message'), findsOneWidget);
    expect(box(tester), 'on it');

    await pasteImageFromMenu(tester, until: pictureWaits, what: 'the pasted picture to wait');
    expect(notice(tester), _waits, reason: 'core’s words, as the desktop’s');
    expect(store.notice, isNull, reason: 'not a SnackBar, which sat over the edit');
    // On a line at the top of the composer, over none of it.
    final line = tester.getRect(find.byKey(const ValueKey('composer-notice')));
    expect(line.bottom, lessThanOrEqualTo(tester.getTopLeft(find.byType(PendingAttachment)).dy));
    expect(line.overlaps(tester.getRect(find.byType(TextField))), isFalse);
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(find.textContaining(RegExp(r'^pasted-\d{8}-\d{6}-\d{3}\.png$')), findsOneWidget);
    expect(store.editing, ours, reason: 'the edit stays open');
    expect(box(tester), 'on it', reason: 'its text as it was');
    // Above the edit, apart from it; no caption hint and no view-once
    // switch while the box below holds the edit.
    expect(tester.getBottomLeft(find.byType(PendingAttachment)).dy, lessThanOrEqualTo(tester.getTopLeft(find.text('Editing message')).dy));
    expect(find.textContaining('add a caption'), findsNothing);
    expect(find.byTooltip('View once: off'), findsNothing);

    // The edit ends (cancelled here): the picture is still waiting, now
    // for a caption and Send.
    await tester.tap(find.byTooltip('Cancel edit'));
    await tester.pump();
    expect(store.editing, isNull);
    expect(box(tester), isEmpty);
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(find.textContaining('add a caption below, or just send'), findsOneWidget);
    expect(find.byTooltip('View once: off'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a hardware keyboard’s paste while editing: the picture waits; text goes in the edit', (tester) async {
    final store = await editing(tester, {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true});
    await tester.tap(find.byType(TextField));
    await tester.pump();
    await ctrlV(tester, until: pictureWaits, what: 'Ctrl+V’s picture to wait');
    expect(notice(tester), _waits);
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(box(tester), 'on it');

    // With text on the clipboard, Ctrl+V is the edit's own paste.
    clipboardText = true;
    await tester.tap(find.byTooltip('Dismiss'));
    await tester.pump();
    await tester.tap(find.byType(TextField));
    await tester.pump();
    await ctrlV(tester, until: () => box(tester) != 'on it', what: 'Ctrl+V’s text in the edit');
    expect(box(tester), contains('tomorrow'));
    expect(notice(tester), isNull);
    expect(store.editing, ours);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('where files can’t go, Paste image while editing says why and nothing waits', (tester) async {
    // An announcement channel we may no longer post in; our old message
    // there can still be edited.
    final store = await editing(tester, {'group': 'g1', 'name': 'news', 'kind': 'announcement', 'can_send': false, 'joined': true});
    await pasteImageFromMenu(tester, until: () => notice(tester) != null, what: 'core’s words on the composer’s line');
    expect(notice(tester), "Edits can only change text. You don't have permission to send files here.");
    // Core refuses it whatever the picture is, so it's asked first: the
    // clipboard is never read, and Android never says it was.
    expect(pictureReads, 0, reason: 'refused before the picture was read');
    expect(find.byType(PendingAttachment), findsNothing);
    expect(store.editing, ours);
    expect(box(tester), 'on it');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('where files can go, Paste image reads the picture once', (tester) async {
    await editing(tester, {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true});
    await pasteImageFromMenu(tester, until: pictureWaits, what: 'the pasted picture to wait');
    expect(pictureReads, 1);
    expect(find.byType(PendingAttachment), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });
}
