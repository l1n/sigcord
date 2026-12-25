// Files in a thread's composer (threads.dart), as in the channel's: the +
// picks a photo or file, Paste image, a hardware keyboard's paste and a
// keyboard's picture stage one, and Send puts it in the thread with what's
// typed as its caption (start_attachment_in_thread). Pasted into an edit
// there, it waits to go as a new message, the edit stays, and core's words
// say so on the composer's own line, not in a SnackBar over the box. An
// archived thread takes none, and says why. Whether files may wait is
// core's (Pure.uploadRefusal, Pure.editPaste, from the host library); the
// store and the session are fakes.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PendingAttachment;
import 'package:signal_guilds/composer_notice.dart';
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notice_lift.dart' show NoticeClear;
import 'package:signal_guilds/paste.dart' show ClipboardPictures;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

import 'pump_until.dart';

const _at = 1765800000000;
final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  List<Json> thread = [];
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'threads':
        return const <Json>[];
      case 'thread_messages':
        return thread;
    }
    calls.add((method, params));
    return null;
  }

  Iterable<Json> sent(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);
}

/// No showNotice here: a Fake throws for it, so a notice that went to the
/// SnackBar instead of the composer's line fails the test.
class _Store extends Fake implements GuildStore {
  @override
  late final enterKey = EnterKey((_, [__ = const {}]) async => false, () {});
  @override
  final _Guild guild = _Guild();
  @override
  Json? channel = {'group': 'g', 'kind': 'text', 'name': 'general', 'can_send': true, 'can_react': true, 'joined': true};
  @override
  String? get group => 'g';
  @override
  String? serverId = 's';
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => false;
  // No rules to agree to (the thread's gate asks).
  @override
  Json? get tree => null;
  @override
  List<Json> get allChannels => [channel!];
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> attachmentsOf(Json msg) => ((msg['attachments'] as List?) ?? const []).cast<Json>();
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  Future<Uint8List?> attachmentBytes(Json a) async => null;
  @override
  bool can(String p) => false;
  @override
  Future<List<Json>> threads({String? group}) async => const [];
  @override
  Future<List<Json>> menuCommands(String kind) async => const [];
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }
}

Json _msg(String text, {String author = 'ada', int at = _at, bool canEdit = false}) => {
      'group': 'g',
      'author': author,
      'author_name': author == 'me' ? 'You' : 'Ada',
      'author_color': null,
      'is_me': author == 'me',
      'sent_at': at,
      'body': text,
      'source': text,
      'spans': [
        {
          'segment': {'t': 'text', 'text': text}
        }
      ],
      'reactions': const <Json>[],
      'attachments': const <Json>[],
      'actions': {'can_edit': canEdit, 'can_reply': true},
      'grouped': false,
    };

const _waits = 'Edits can only change text. The picture is waiting below to send as a new message.';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late Directory dir;
  late File owl;
  late _Store store;
  late bool clipboardText;
  // How often the clipboard's picture was read: Android says so each time.
  late int pictureReads;

  setUpAll(() {
    dir = Directory.systemTemp.createTempSync('sg-thread-files-');
    owl = File('${dir.path}/owl.png')..writeAsBytesSync(_png);
  });
  tearDownAll(() => dir.deleteSync(recursive: true));

  setUp(() {
    store = _Store();
    store.guild.thread = [_msg('the root'), _msg('which owl?', author: 'me', at: _at + 1000, canEdit: true)];
    clipboardText = false;
    pictureReads = 0;
    ClipboardPictures.available.value = false;
    messenger.setMockMethodCallHandler(files, (call) async {
      if (call.method == 'clipboardImage') pictureReads++;
      return switch (call.method) {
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
      };
    });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.hasStrings') return {'value': clipboardText};
      if (call.method == 'Clipboard.getData') return clipboardText ? {'text': ' maybe'} : null;
      return null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
  });

  Future<void> open(WidgetTester tester, {bool archived = false}) async {
    // Wide enough for the test font's message headers (message_view_test's).
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final thread = {'id': 't1', 'name': 'Owls', 'group': 'g', 'root_author': 'ada', 'root_sent_at': _at, 'archived': archived, 'can_manage': false};
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: thread)));
    for (var i = 0; i < 3; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Finder field() => find.descendant(of: find.byType(ThreadScreen), matching: find.byType(TextField));
  String box(WidgetTester tester) => tester.widget<TextField>(field()).controller!.text;
  String? notice(WidgetTester tester) => find.byKey(const ValueKey('composer-notice')).evaluate().isEmpty
      ? null
      : tester.widget<Text>(find.descendant(of: find.byKey(const ValueKey('composer-notice')), matching: find.byType(Text))).data;
  bool pictureWaits() => find.byType(PendingAttachment).evaluate().isNotEmpty;

  Future<void> edit(WidgetTester tester) async {
    await tester.longPress(find.textContaining('which owl?', findRichText: true));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit Message'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('thread-editing')), findsOneWidget);
    expect(box(tester), 'which owl?');
    expect(tester.widget<TextField>(field()).focusNode!.hasFocus, isTrue);
    expect(tester.testTextInput.isVisible, isTrue, reason: 'ready to type, with no tap on the box');
  }

  /// Paste image from the field's menu, then wait [until] what it brings.
  Future<void> pasteImageFromMenu(WidgetTester tester, {required bool Function() until, required String what}) async {
    await tester.longPress(field());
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

  testWidgets('the thread’s + picks a photo, which waits above the box and goes in the thread with its caption', (tester) async {
    await open(tester);
    await tester.tap(find.byTooltip('Attach a file'));
    await tester.pumpAndSettle();
    expect(find.text('Photo'), findsOneWidget);
    expect(find.text('Create Poll'), findsNothing, reason: 'polls go in a channel');
    await tester.tap(find.text('Photo'));
    await tester.pump();
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(find.text('owl.png'), findsOneWidget);
    expect(find.text('Add a caption'), findsOneWidget);

    // Replying to the reply: the file carries it, as in the channel.
    await tester.longPress(find.textContaining('which owl?', findRichText: true));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reply'));
    await tester.pumpAndSettle();
    await tester.enterText(field(), 'this one');
    await tester.tap(find.byTooltip('Send'));
    await tester.pump();
    final sent = store.guild.sent('start_attachment_in_thread').single;
    expect(sent, {
      'server': 's',
      'id': 't1',
      'path': owl.path,
      'caption': 'this one',
      'group': 'g',
      'reply_to': {'author': 'me', 'sent_at': _at + 1000},
    });
    expect(store.guild.sent('start_in_thread'), isEmpty);
    expect(find.byType(PendingAttachment), findsNothing);
    expect(box(tester), isEmpty);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('Paste image, a hardware keyboard’s paste and a keyboard’s picture each wait in a thread', (tester) async {
    await open(tester);
    await pasteImageFromMenu(tester, until: pictureWaits, what: 'the pasted picture to wait');
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(pictureReads, 1);
    expect(find.textContaining(RegExp(r'^pasted-\d{8}-\d{6}-\d{3}\.png$')), findsOneWidget);
    expect(notice(tester), isNull, reason: 'nothing to say: it waits where it was pasted');

    await tester.tap(find.byTooltip('Remove Attachment'));
    await tester.pump();
    expect(find.byType(PendingAttachment), findsNothing);
    await tester.tap(field());
    await tester.pump();
    await ctrlV(tester, until: pictureWaits, what: 'Ctrl+V’s picture to wait');
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(box(tester), isEmpty);

    await tester.tap(find.byTooltip('Remove Attachment'));
    await tester.pump();
    await tester.tap(field());
    await tester.pump();
    // What the engine sends when Gboard commits a picture.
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
    await pumpUntil(tester, pictureWaits, 'the keyboard’s picture to wait');
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(box(tester), isEmpty);

    // Sent with no caption.
    await tester.tap(find.byTooltip('Send'));
    await tester.pump();
    final sent = store.guild.sent('start_attachment_in_thread').single;
    expect(sent['id'], 't1');
    expect(sent['caption'], '');
    expect(sent['path'], matches(RegExp(r'pasted-.*\.png$')));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('pasted into an edit in a thread: the picture waits, the edit stays, and core’s words are on the composer’s line', (tester) async {
    await open(tester);
    await edit(tester);
    expect(find.byTooltip('Attach a file'), findsNothing, reason: 'an edit is text, as in the channel');

    await pasteImageFromMenu(tester, until: pictureWaits, what: 'the pasted picture to wait');
    expect(notice(tester), _waits, reason: 'core’s words, as the desktop’s');
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(find.textContaining('add a caption'), findsNothing);
    expect(box(tester), 'which owl?', reason: 'its text as it was');
    expect(find.byKey(const ValueKey('thread-editing')), findsOneWidget, reason: 'the edit stays open');
    // A line above the rest of the composer, never over the box.
    final line = tester.getRect(find.byKey(const ValueKey('composer-notice')));
    expect(line.bottom, lessThanOrEqualTo(tester.getTopLeft(find.byType(PendingAttachment)).dy));
    expect(line.overlaps(tester.getRect(field())), isFalse);
    expect(find.byType(SnackBar), findsNothing);

    // With text on the clipboard, Ctrl+V is the edit's own paste.
    clipboardText = true;
    await tester.tap(field());
    await tester.pump();
    await ctrlV(tester, until: () => box(tester) != 'which owl?', what: 'Ctrl+V’s text in the edit');
    expect(box(tester), contains('maybe'));

    // Saved: the edit goes, the picture still waits for Send.
    await tester.tap(find.byTooltip('Save edit'));
    await tester.pump();
    expect(store.guild.sent('edit').single['text'], contains('maybe'));
    expect(find.byKey(const ValueKey('thread-editing')), findsNothing);
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(find.textContaining('add a caption below, or just send'), findsOneWidget);

    // The line goes by itself, as the desktop's notice does.
    await tester.pump(ComposerNotice.lasts);
    expect(notice(tester), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('an archived thread takes no files: + is off, and a picture pasted into an edit there says why', (tester) async {
    await open(tester, archived: true);
    // Core's gate in the composer's place: no box, no +.
    expect(find.byKey(const ValueKey('thread-gate')), findsOneWidget);
    expect(field(), findsNothing);
    expect(find.widgetWithIcon(IconButton, Icons.add_circle_rounded), findsNothing);
    // An edit begun before it was archived.
    await edit(tester);
    await pasteImageFromMenu(tester, until: () => notice(tester) != null, what: 'core’s words on the composer’s line');
    expect(notice(tester), 'Edits can only change text. This thread is archived.');
    // Core refuses it whatever the picture is, so it's asked first: the
    // clipboard is never read, and Android never says it was.
    expect(pictureReads, 0, reason: 'refused before the picture was read');
    expect(find.byType(PendingAttachment), findsNothing);
    expect(box(tester), 'which owl?');
    await tester.tap(find.byTooltip('Dismiss'));
    await tester.pump();
    expect(notice(tester), isNull);

    // A hardware keyboard's paste and a keyboard's picture: the same.
    await tester.tap(field());
    await tester.pump();
    await ctrlV(tester, until: () => notice(tester) != null, what: 'core’s words on the composer’s line');
    expect(notice(tester), 'Edits can only change text. This thread is archived.');
    expect(pictureReads, 0);
    await tester.tap(find.byTooltip('Dismiss'));
    await tester.pump();
    final saved = dir.listSync().length;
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
    await pumpUntil(tester, () => notice(tester) != null, 'core’s words on the composer’s line');
    expect(notice(tester), 'Edits can only change text. This thread is archived.');
    expect(find.byType(PendingAttachment), findsNothing);
    expect(dir.listSync().length, saved, reason: 'nothing saved for it either');
    expect(box(tester), 'which owl?');
    await tester.pumpWidget(const SizedBox());
  });

  // As in the channel (notice_rest_test): a SnackBar here rests just above
  // the thread's composer, not over it, and follows it up as a picture
  // waits over the box (notice_lift.dart; core's present::notice_bottom).
  testWidgets('a notice in a thread rests just above its composer, and follows it up', (tester) async {
    await open(tester);
    final screen = find.byType(ThreadScreen);
    ScaffoldMessenger.of(tester.element(field())).showSnackBar(const SnackBar(content: Text('Link copied'), duration: Duration(minutes: 1)));
    await tester.pumpAndSettle();
    Rect notice() => tester.getRect(find.descendant(of: find.byType(SnackBar), matching: find.byType(Material)).first);
    final under = tester.getRect(find.descendant(of: screen, matching: find.byType(NoticeClear))).top;
    expect(notice().bottom, closeTo(under - 8, 0.5), reason: '8 px above the composer');
    expect(notice().bottom, lessThan(tester.getRect(field()).top), reason: 'never over the box');

    await tester.tap(find.byTooltip('Attach a file'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photo'));
    await tester.pumpAndSettle();
    expect(find.byType(PendingAttachment), findsOneWidget);
    final higher = tester.getRect(find.descendant(of: screen, matching: find.byType(NoticeClear))).top;
    expect(higher, lessThan(under - 20), reason: 'the waiting picture sits over the box');
    expect(notice().bottom, closeTo(higher - 8, 0.5), reason: 'still just above it');
    ScaffoldMessenger.of(tester.element(field())).clearSnackBars();
    await tester.pumpWidget(const SizedBox());
  });
}
