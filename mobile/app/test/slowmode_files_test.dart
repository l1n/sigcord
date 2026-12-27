// Slowmode holds the send, not the files (guild_core::paste::upload_refusal;
// docs/design/sending-files.md, Pasting pictures). The phone shut its box for
// the whole wait, so nothing could be pasted or attached; the desktop let
// files wait. Now the box stays open: Paste image and the + stage a file,
// Send (and the keyboard's send key) wait, and once the wait is over Send
// takes it. A poll, which goes at once, isn't offered during the wait. The
// session is a fake; whether files may wait is core's (the host library).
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
import 'package:signal_guilds/store.dart' show GuildStore;
import 'package:signal_guilds/theme.dart';

import 'pump_until.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return const {'messages', 'follow_targets'}.contains(method) ? <dynamic>[] : null;
  }

  Iterable<Map<String, dynamic>> sent(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late Directory dir;
  late File owl;

  setUpAll(() {
    dir = Directory.systemTemp.createTempSync('sg-slowmode-files-');
    owl = File('${dir.path}/owl.png')..writeAsBytesSync(_png);
  });
  tearDownAll(() => dir.deleteSync(recursive: true));

  setUp(() {
    ClipboardPictures.available.value = false;
    messenger.setMockMethodCallHandler(files, (call) async => switch (call.method) {
          'tempDir' => dir.path,
          // The +'s pick chooses several (the native side's answer for it).
          'pick' => {
              'files': [
                {'path': owl.path, 'name': 'owl.png', 'size': _png.length, 'mime': 'image/png'}
              ]
            },
          'clipboardHasImage' => true,
          'clipboardImage' => {'mime': 'image/png', 'data': _png},
          _ => null,
        });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.hasStrings') return {'value': false};
      return null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
  });

  /// #general with slowmode on, our last post 25 s ago... of 30.
  Future<GuildStore> slowed(WidgetTester tester) async {
    final store = GuildStore(_Guild());
    await tester.runAsync(() => store.selectChannel(
        {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true, 'slowmode': 30, 'slowmode_wait': 25}));
    expect(store.slowUntil, isNotNull);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
    return store;
  }

  IconButton send(WidgetTester tester) => tester.widget<IconButton>(find.widgetWithIcon(IconButton, Icons.send_rounded));

  testWidgets('in slowmode a pasted picture waits above the open box, and Send waits for the slowmode', (tester) async {
    final store = await slowed(tester);
    final guild = store.guild as _Guild;
    expect(find.textContaining(RegExp(r'^Wait \d+s$')), findsOneWidget, reason: 'the wait is shown, in core’s words');
    expect(find.byKey(const ValueKey('slowmode-note')), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField)).enabled, isTrue, reason: 'files and text can wait for Send');

    await tester.longPress(find.byType(TextField));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Paste image'));
    await pumpUntil(tester, () => find.byType(PendingAttachment).evaluate().isNotEmpty, 'the pasted picture to wait');
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(store.notice, isNull);

    // Send waits, the button and the keyboard's send key alike.
    expect(send(tester).onPressed, isNull);
    await tester.showKeyboard(find.byType(TextField));
    await tester.testTextInput.receiveAction(TextInputAction.send);
    await tester.pump();
    expect(guild.sent('send_attachment'), isEmpty);
    expect(find.byType(PendingAttachment), findsOneWidget, reason: 'still waiting, not lost');

    // The wait over: Send takes it.
    // Its countdown ends it at the next tick.
    store.slowUntil = DateTime.now();
    await tester.pump(const Duration(seconds: 1));
    expect(send(tester).onPressed, isNotNull);
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    await tester.pump();
    expect(guild.sent('send_attachment').single['path'], matches(RegExp(r'pasted-.*\.png$')));
    expect(find.byType(PendingAttachment), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('in slowmode the + picks a file to wait, and offers no poll, which would go at once', (tester) async {
    final store = await slowed(tester);
    await tester.tap(find.byTooltip('Upload a File'));
    await tester.pumpAndSettle();
    expect(find.text('Photo'), findsOneWidget);
    expect(find.text('Upload a File'), findsOneWidget);
    expect(find.text('Create Poll'), findsNothing);
    await tester.tap(find.text('Upload a File'));
    await tester.pump();
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(find.text('owl.png'), findsOneWidget);
    expect(send(tester).onPressed, isNull);

    // Out of slowmode the + offers a poll again.
    await tester.tap(find.byTooltip('Remove Attachment'));
    // Its countdown ends it at the next tick.
    store.slowUntil = DateTime.now();
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.byTooltip('Upload a File, Create a Poll or Send a Contact'));
    await tester.pumpAndSettle();
    expect(find.text('Create Poll'), findsOneWidget);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('where files can’t go at all, the + is off and the box shut, as before', (tester) async {
    final store = GuildStore(_Guild());
    await tester.runAsync(() => store.selectChannel({'group': 'g1', 'name': 'news', 'kind': 'announcement', 'can_send': false, 'joined': true}));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
    expect(tester.widget<IconButton>(find.widgetWithIcon(IconButton, Icons.add_circle_rounded)).onPressed, isNull);
    expect(tester.widget<TextField>(find.byType(TextField)).enabled, isFalse);
    await tester.pumpWidget(const SizedBox());
  });
}
