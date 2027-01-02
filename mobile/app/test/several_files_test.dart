// Several files waiting above a composer (staging.dart; DESIGN.md, Sending
// files: Several files at once). The computer staged several and the
// phone one, which the next replaced; now each composer takes them from
// the + (a pick of several), Paste image, a keyboard's picture and a share
// from another app, as many as core lets (Pure.stageFiles, the host
// library: none twice, none over 100 MB, ten at most), and sends them as
// the computer does, a message each, the caption and the reply on the
// first (send_attachments, start_attachments_in_thread). The session is a
// fake that records what's sent.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PendingAttachment, PickedFile;
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/paste.dart' show ClipboardPictures;
import 'package:signal_guilds/share_in.dart' show ShareDraft;
import 'package:signal_guilds/staging.dart' show WaitingFiles;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

import 'pump_until.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  final _changes = StreamController<Json>.broadcast();

  /// Refuse the next send of files, as core does (a timeout, say).
  bool refuse = false;

  @override
  Stream<Json> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    if (refuse && (method == 'send_attachments' || method == 'send_attachment')) {
      refuse = false;
      throw NativeError('You’re timed out.', code: 'timed_out', until: 1);
    }
    return switch (method) {
      'messages' || 'follow_targets' || 'threads' || 'thread_messages' => <dynamic>[],
      _ => null,
    };
  }

  Iterable<Json> sent(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late Directory dir;
  late List<Json> picks;
  late List<Object?> pickArgs;

  /// A picture in the cache, as a pick or a share copies one there.
  Json picture(String name) {
    final f = File('${dir.path}/$name')..writeAsBytesSync(_png);
    return {'path': f.path, 'name': name, 'size': _png.length, 'mime': 'image/png'};
  }

  setUpAll(() => dir = Directory.systemTemp.createTempSync('sg-several-files-'));
  tearDownAll(() => dir.deleteSync(recursive: true));

  setUp(() {
    ClipboardPictures.available.value = false;
    picks = [picture('owl.png'), picture('moon.png'), picture('fox.png')];
    pickArgs = [];
    messenger.setMockMethodCallHandler(files, (call) async {
      switch (call.method) {
        case 'tempDir':
          return dir.path;
        case 'pick':
          pickArgs.add(call.arguments);
          return {'files': picks, 'failed': 0};
        case 'clipboardHasImage':
          return true;
        case 'clipboardImage':
          return {'mime': 'image/png', 'data': _png};
      }
      return null;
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

  /// #general, open in the channel's composer.
  Future<GuildStore> general(WidgetTester tester, {ShareDraft? share}) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final store = GuildStore(_Guild());
    await tester.runAsync(() => store.selectChannel({'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true}));
    store.shareDraft = share;
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
    return store;
  }

  Future<void> attach(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Upload a File, Create a Poll or Send a Contact'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photo'));
    await tester.pump();
  }

  String? notice(WidgetTester tester) => find.byKey(const ValueKey('composer-notice')).evaluate().isEmpty
      ? null
      : tester.widget<Text>(find.descendant(of: find.byKey(const ValueKey('composer-notice')), matching: find.byType(Text))).data;

  testWidgets('the + picks several, they wait together, and go a message each with the caption on the first', (tester) async {
    final store = await general(tester);
    final guild = store.guild as _Guild;
    await attach(tester);
    expect((pickArgs.single as Map)['multiple'], isTrue);
    expect((pickArgs.single as Map)['max'], 10, reason: 'as many as may wait (core’s room)');
    expect(find.byType(WaitingFiles), findsOneWidget);
    expect(find.byKey(const ValueKey('waiting-files')), findsOneWidget, reason: 'several: the row, not one file’s line');
    for (var i = 0; i < 3; i++) {
      expect(find.byKey(ValueKey('waiting-file-$i')), findsOneWidget);
    }
    expect(find.textContaining('3 files'), findsOneWidget);
    expect(find.byTooltip('View once: off'), findsNothing, reason: 'view-once goes alone (core’s view_once_ok)');

    // Paste image adds to them; it used to replace the one waiting.
    await tester.longPress(find.byType(TextField));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Paste image'));
    await pumpUntil(tester, () => find.byKey(const ValueKey('waiting-file-3')).evaluate().isNotEmpty, 'the pasted picture to wait after the three');
    expect(find.byKey(const ValueKey('waiting-file-3')), findsOneWidget);

    // The same files picked again aren't added twice, said nothing of.
    await attach(tester);
    expect(find.byKey(const ValueKey('waiting-file-4')), findsNothing);
    expect(notice(tester), isNull);
    expect((pickArgs.last as Map)['max'], 6);

    // ✕ on one takes it alone away.
    await tester.tap(find.descendant(of: find.byKey(const ValueKey('waiting-file-1')), matching: find.byIcon(Icons.close)));
    await tester.pump();
    expect(find.byKey(const ValueKey('waiting-file-3')), findsNothing);

    await tester.enterText(find.byType(TextField), 'from the roof');
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    await tester.pump();
    final sent = guild.sent('send_attachments').single;
    expect(sent['group'], 'g1');
    expect(sent['caption'], 'from the roof');
    final paths = (sent['paths'] as List).cast<String>();
    expect(paths.length, 3);
    expect(paths.take(2), [picks[0]['path'], picks[2]['path']], reason: 'in the order they wait, moon taken away');
    expect(paths.last, matches(RegExp(r'pasted-.*\.png$')));
    expect(guild.sent('send_attachment'), isEmpty);
    expect(find.byType(WaitingFiles), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('ten at most: core says why the rest weren’t added; one left has its view-once switch', (tester) async {
    picks = [for (var i = 0; i < 12; i++) picture('p$i.png')];
    await general(tester);
    await attach(tester);
    expect(find.textContaining('10 files · '), findsOneWidget);
    expect(notice(tester), "Up to 10 files can wait to send: 2 more weren't added.");
    // The row scrolls; the first's ✕, nine times.
    for (var i = 9; i > 0; i--) {
      await tester.tap(find.descendant(of: find.byKey(const ValueKey('waiting-file-0')), matching: find.byIcon(Icons.close)));
      await tester.pump();
    }
    expect(find.text('p9.png'), findsOneWidget);
    expect(find.byType(PendingAttachment), findsOneWidget, reason: 'one file shows as it always did');
    expect(find.byTooltip('View once: off'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('view once while replying: it says it goes without the reply, which stays', (tester) async {
    picks = [picture('owl.png')];
    final store = await general(tester);
    final guild = store.guild as _Guild;
    store.setReply({'author': 'ada', 'author_name': 'Ada', 'sent_at': 1});
    await attach(tester);
    expect(find.textContaining('Replying to '), findsOneWidget);
    await tester.tap(find.byTooltip('View once: off'));
    await tester.pump();
    expect(find.textContaining('Replying to '), findsNothing);
    expect(find.textContaining('Your reply to Ada waits for your next message.', findRichText: true), findsOneWidget);
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    await tester.pump(const Duration(seconds: 1));
    expect(guild.sent('send_view_once').single.containsKey('reply_to'), isFalse);
    expect(store.replyTo, isNotNull);
    expect(find.textContaining('Replying to '), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a refusal queues none, and they all come back with the text', (tester) async {
    final store = await general(tester);
    final guild = store.guild as _Guild;
    await attach(tester);
    await tester.enterText(find.byType(TextField), 'three owls');
    guild.refuse = true;
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    await tester.pump();
    expect(guild.sent('send_attachments').length, 1);
    expect(find.byKey(const ValueKey('waiting-files')), findsOneWidget);
    expect(find.textContaining('3 files'), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, 'three owls');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a share’s files wait all at once (they followed one by one)', (tester) async {
    PickedFile picked(Json j) => PickedFile(path: j['path'] as String, name: j['name'] as String, size: j['size'] as int, mime: j['mime'] as String);
    final store = await general(tester, share: ShareDraft(group: 'g1', text: 'look', files: [for (final p in picks) picked(p)]));
    expect(find.byKey(const ValueKey('waiting-files')), findsOneWidget);
    expect(find.byKey(const ValueKey('waiting-file-2')), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, 'look');
    expect(store.notice, isNull, reason: 'no "each is ready to send after the last"');
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    await tester.pump();
    expect(((store.guild as _Guild).sent('send_attachments').single['paths'] as List).length, 3);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a thread’s composer takes several too, and sends each in the thread', (tester) async {
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final store = GuildStore(_Guild());
    final ch = {'group': 'g', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true};
    store
      ..serverId = 's'
      ..tree = {
        'categories': [
          {
            'channels': [ch]
          }
        ]
      };
    final thread = {'id': 't1', 'name': 'Owls', 'group': 'g', 'root_author': 'ada', 'root_sent_at': 1, 'archived': false, 'can_manage': false};
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: thread)));
    await tester.pump();
    await tester.tap(find.byTooltip('Upload a File or Send a Contact'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photo'));
    await tester.pump();
    expect(find.byKey(const ValueKey('waiting-files')), findsOneWidget);
    final field = find.descendant(of: find.byType(ThreadScreen), matching: find.byType(TextField));
    // A keyboard's picture (Gboard's clipboard, a sticker) joins them.
    await tester.tap(field);
    await tester.pump();
    final client = tester.testTextInput.log.lastWhere((c) => c.method == 'TextInput.setClient').arguments[0] as int;
    await tester.runAsync(() async {
      await messenger.handlePlatformMessage(
          'flutter/textinput',
          SystemChannels.textInput.codec.encodeMethodCall(MethodCall('TextInputClient.performAction', [
            client,
            'TextInputAction.commitContent',
            {'mimeType': 'image/png', 'uri': 'content://keyboard/1', 'data': _png.toList()},
          ])),
          (_) {});
    });
    await pumpUntil(tester, () => find.byKey(const ValueKey('waiting-file-3')).evaluate().isNotEmpty, 'the keyboard’s picture to wait after the three');
    expect(find.byKey(const ValueKey('waiting-file-3')), findsOneWidget);
    await tester.enterText(field, 'the hill');
    await tester.tap(find.byTooltip('Send'));
    await tester.pump();
    final sent = (store.guild as _Guild).sent('start_attachments_in_thread').single;
    expect((sent['server'], sent['id'], sent['caption']), ('s', 't1', 'the hill'));
    final paths = (sent['paths'] as List).cast<String>();
    expect(paths.take(3), [for (final p in picks) p['path']]);
    expect(paths.last, matches(RegExp(r'pasted-.*\.png$')));
    expect(find.byKey(const ValueKey('waiting-files')), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });
}
