// A share from iOS's Share extension reaching Dart (share_in.dart;
// DESIGN.md, Sharing in from other apps). ShareIn.swift answers the files
// channel's takeShare with what it took from the app group's inbox, in the
// shape Android's MainActivity uses: text, files already copied into the
// app's cache, and how many couldn't come. Coming to the front with one
// waiting, it calls shareReady. Here the channel is a stand-in sending
// exactly that, and the store and its session are fakes (the search is
// core's, through the host library): the share must land in the same picker as
// Android's, and the picked chat's composer gets it; closing the picker
// deletes the copies.
import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/share_in.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/updates.dart' show UpdateWatcher;

class _Guild extends Fake implements Guild {
  /// share_targets as core lists them: Signal's own chats first, then
  /// each server's that take a plain message (no voice channels, none
  /// we're not in: core leaves those out, in its share.rs).
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method != 'share_targets') return null;
    Json t(String group, String name, String kind, {String? server, String serverName = 'Signal', bool note = false}) =>
        {'group': group, 'name': name, 'kind': kind, 'server': server, 'server_name': serverName, 'note_to_self': note};
    return [
      t('g-ada', 'Ada', 'dm'),
      t('g-me', 'Note to Self', 'dm', note: true),
      t('g-general', 'general', 'text', server: 's1', serverName: 'Book club'),
    ];
  }
}

class _Store extends Fake implements GuildStore {
  @override
  final Guild guild = _Guild();
  @override
  late final UpdateWatcher updates = UpdateWatcher(call: guild.call, callApart: guild.call, changes: const Stream.empty());
  @override
  List<Json> servers = [
    {'id': 's1', 'name': 'Book club'},
    {'id': 'home', 'name': 'Home'},
  ];
  @override
  ShareDraft? shareDraft;
  final notices = <String>[];
  final opened = <String>[];

  @override
  void showNotice(String text) => notices.add(text);
  @override
  Future<void> openGroup(String group, {String? server}) async => opened.add('$group in ${server ?? 'Signal'}');
}

/// What the home screen does with a share (home.dart's _takeShare).
class _Home extends StatefulWidget {
  const _Home({required this.store});
  final GuildStore store;
  @override
  State<_Home> createState() => _HomeState();
}

class _HomeState extends State<_Home> {
  @override
  void initState() {
    super.initState();
    NativeFiles.shareReady.addListener(_take);
  }

  @override
  void dispose() {
    NativeFiles.shareReady.removeListener(_take);
    super.dispose();
  }

  void _take() {
    NativeFiles.takeShare().then((s) {
      if (s != null && mounted) showSharePicker(context, widget.store, s);
    });
  }

  @override
  Widget build(BuildContext context) => const Scaffold(body: Text('chat'));
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late Directory dir;
  late List<Map<String, Object?>?> waiting;
  late int asked;

  /// A file in the app's outgoing cache, where ShareIn.swift moves the inbox's.
  File cached(String name, int size) {
    final f = File('${dir.path}/outgoing/$name')..createSync(recursive: true);
    f.writeAsBytesSync(List.filled(size, 7));
    return f;
  }

  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-share-in-');
    waiting = [];
    asked = 0;
    NativeFiles.listen();
    messenger.setMockMethodCallHandler(files, (call) async {
      if (call.method != 'takeShare') return null;
      asked++;
      // Taken once: the inbox is emptied as it's handed over.
      return waiting.isEmpty ? null : waiting.removeAt(0);
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    dir.deleteSync(recursive: true);
  });

  /// The app came to the front with a share waiting (ShareInChannel.active).
  Future<void> shareReady(WidgetTester tester) async {
    await messenger.handlePlatformMessage(
        'signal_guilds/files', const StandardMethodCodec().encodeMethodCall(const MethodCall('shareReady')), (_) {});
    await tester.pumpAndSettle();
  }

  /// Settle real I/O (deleting files) and then the frames it brings.
  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 5; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pumpAndSettle();
    }
  }

  Future<_Store> open(WidgetTester tester) async {
    final store = _Store();
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: _Home(store: store)));
    return store;
  }

  testWidgets('a share from the iOS extension opens the picker, and the chat picked gets it', (tester) async {
    final photo = cached('IMG_0001.jpeg', 1200);
    final pdf = cached('Report', 300);
    // ShareTaken.channelValue: a photo, a file whose type the sharing app
    // didn't say, the text and link (joined), and one past the limit.
    waiting.add({
      'text': 'Look at this\nhttps://example.org/page',
      'files': [
        {'path': photo.path, 'name': 'IMG_0001.jpeg', 'size': 1200, 'mime': 'image/jpeg'},
        {'path': pdf.path, 'name': 'Report.pdf', 'size': 300, 'mime': ''},
      ],
      'failed': 1,
    });
    final store = await open(tester);
    await shareReady(tester);

    expect(asked, 1);
    expect(find.text('Share to…'), findsOneWidget);
    expect(find.text('2 files · Look at this\nhttps://example.org/page'), findsOneWidget);
    expect(store.notices, ['One file couldn’t be read (files over 100 MB can’t be sent).']);
    // Core's chats, as it orders them: Signal's first, then each server's.
    expect(find.text('Ada'), findsOneWidget);
    // Note to Self with its note (core's note_to_self), not a person.
    expect(find.descendant(of: find.widgetWithText(ListTile, 'Note to Self'), matching: find.byIcon(Icons.note_alt_outlined)), findsOneWidget);
    expect(find.descendant(of: find.widgetWithText(ListTile, 'Ada'), matching: find.byIcon(Icons.person_rounded)), findsOneWidget);
    expect(find.text('general'), findsOneWidget);
    expect(find.text('Book club'), findsOneWidget, reason: 'a server’s channel says which server');
    expect(find.text('Signal'), findsNothing, reason: 'Signal’s own chats don’t');
    expect(tester.getTopLeft(find.text('Ada')).dy, lessThan(tester.getTopLeft(find.text('general')).dy), reason: 'in core’s order');

    await tester.tap(find.text('general'));
    await tester.pumpAndSettle();
    expect(find.text('Share to…'), findsNothing);
    expect(store.opened, ['g-general in s1']);
    final d = store.shareDraft!;
    expect(d.group, 'g-general');
    expect(d.text, 'Look at this\nhttps://example.org/page');
    expect([for (final f in d.files) f.name], ['IMG_0001.jpeg', 'Report.pdf']);
    expect([for (final f in d.files) f.mime], ['image/jpeg', 'application/pdf'], reason: 'a missing type comes from the name');
    expect([for (final f in d.files) f.size], [1200, 300]);
    expect(d.files.first.isImage, isTrue);
    expect([for (final f in d.files) File(f.path).existsSync()], [true, true], reason: 'staged files stay for sending');
  });

  testWidgets('the search finds a chat by its name or its server’s, as core matches', (tester) async {
    waiting.add({'text': 'just words', 'files': <Object>[], 'failed': 0});
    await open(tester);
    await shareReady(tester);
    await tester.enterText(find.byType(TextField), ' BOOK');
    await tester.pumpAndSettle();
    expect((find.text('general').evaluate().length, find.text('Ada').evaluate().length), (1, 0), reason: 'its server’s name');
    await tester.enterText(find.byType(TextField), 'signal');
    await tester.pumpAndSettle();
    expect((find.text('Ada').evaluate().length, find.text('Note to Self').evaluate().length, find.text('general').evaluate().length), (1, 1, 0));
    await tester.enterText(find.byType(TextField), 'zz');
    await tester.pumpAndSettle();
    expect(find.text('No chats match'), findsOneWidget);
  });

  testWidgets('a share to a 1:1 opens it under Signal', (tester) async {
    waiting.add({'text': 'just words', 'files': <Object>[], 'failed': 0});
    final store = await open(tester);
    await shareReady(tester);
    expect(find.text('just words'), findsOneWidget);
    await tester.tap(find.text('Ada'));
    await tester.pumpAndSettle();
    expect(store.opened, ['g-ada in Signal']);
    expect(store.shareDraft!.text, 'just words');
    expect(store.shareDraft!.files, isEmpty);
    expect(store.notices, isEmpty);
  });

  testWidgets('closing the picker deletes the share’s copies', (tester) async {
    final a = cached('a.jpg', 10);
    final b = cached('b.mov', 20);
    waiting.add({
      'text': '',
      'files': [
        {'path': a.path, 'name': 'a.jpg', 'size': 10, 'mime': 'image/jpeg'},
        {'path': b.path, 'name': 'b.mov', 'size': 20, 'mime': 'video/quicktime'},
      ],
      'failed': 0,
    });
    final store = await open(tester);
    await shareReady(tester);
    expect(find.text('2 files'), findsOneWidget);
    await tester.tap(find.byType(BackButton));
    await settle(tester);
    expect(find.text('Share to…'), findsNothing);
    expect(store.shareDraft, isNull);
    expect(store.opened, isEmpty);
    expect(a.existsSync(), isFalse);
    expect(b.existsSync(), isFalse);
  });

  testWidgets('a shareReady with nothing left to take shows nothing', (tester) async {
    final store = await open(tester);
    await shareReady(tester);
    expect(asked, 1);
    expect(find.text('Share to…'), findsNothing);
    expect(store.notices, isEmpty);
  });

  testWidgets('only failures: the notice, and no picker', (tester) async {
    waiting.add({'text': '', 'files': <Object>[], 'failed': 3});
    final store = await open(tester);
    await shareReady(tester);
    expect(store.notices, ['3 files couldn’t be read or were past the first ten.']);
    expect(find.text('Share to…'), findsNothing);
  });
}
