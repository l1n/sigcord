// Slowmode in a thread's composer (threads.dart), as in the channel's
// (slowmode_files_test.dart): it holds the send, not what's typed or the
// file waiting above the box (guild_core::paste::upload_refusal;
// docs/design/sending-files.md, Pasting pictures). The thread's Send
// cleared both before core refused, and both were lost. Now Send and the
// keyboard's send key wait out the channel's countdown, shown on the box,
// and a refusal core makes anyway (a wait we hadn't counted) keeps the
// text, the file and the reply, with core's words on the composer's line.
// The store and the session are fakes; the refusal is as guild-ffi's
// refusal.rs hands core's over.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PendingAttachment;
import 'package:signal_guilds/drafts.dart' show ChatDrafts;
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/paste.dart' show ClipboardPictures;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

const _at = 1765800000000;
final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

/// Core's words for a 25 s wait (ClientError::user_text).
const _words = 'Slowmode is on: you can send another message in 25s.';

class _Guild extends Fake implements Guild {
  /// What core took.
  final calls = <(String, Json)>[];
  List<Json> thread = [];

  /// Core refuses a send in the thread: slowmode, 25 s left.
  bool refusing = false;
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
    if (refusing && method.endsWith('_in_thread')) {
      throw NativeError('slowmode: wait 25 s', code: 'slowmode', wait: 25, text: _words);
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
  final drafts = ChatDrafts();
  @override
  late final enterKey = EnterKey((_, [__ = const {}]) async => false, () {});
  @override
  final _Guild guild = _Guild();
  @override
  Json? channel = {'group': 'g', 'kind': 'text', 'name': 'general', 'can_send': true, 'can_react': true, 'joined': true, 'slowmode': 30};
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
  @override
  List<Json> get allChannels => [channel!];
  @override
  DateTime? timedOutUntil;
  @override
  Json? tree;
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

  /// The open channel's slowmode wait, as the store keeps it.
  @override
  DateTime? slowUntil;

  /// The store's own notice, a SnackBar over the box.
  @override
  String? notice;

  /// The channel list again, after a send: core's wait now is the whole
  /// slowmode, ours having just gone.
  int reloads = 0;
  @override
  Future<void> reload() async {
    reloads++;
    slowUntil = DateTime.now().add(const Duration(seconds: 30));
  }

  /// As the store's: a refusal in core's words, and slowmode's wait.
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    try {
      await f();
    } on NativeError catch (e) {
      notice = e.text ?? e.message;
      if (e.code == 'slowmode') slowUntil = DateTime.now().add(Duration(seconds: e.wait ?? 0));
    }
  }
}

Json _msg(String text, {String author = 'ada', int at = _at}) => {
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
      'actions': {'can_edit': false, 'can_reply': true},
      'grouped': false,
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late Directory dir;
  late File owl;
  late _Store store;

  setUpAll(() {
    dir = Directory.systemTemp.createTempSync('sg-thread-slowmode-');
    owl = File('${dir.path}/owl.png')..writeAsBytesSync(_png);
  });
  tearDownAll(() => dir.deleteSync(recursive: true));

  setUp(() {
    store = _Store();
    store.guild.thread = [_msg('the root'), _msg('which owl?', at: _at + 1000)];
    ClipboardPictures.available.value = false;
    messenger.setMockMethodCallHandler(files, (call) async => switch (call.method) {
          'tempDir' => dir.path,
          // The +'s pick chooses several (the native side's answer for it).
          'pick' => {
              'files': [
                {'path': owl.path, 'name': 'owl.png', 'size': _png.length, 'mime': 'image/png'}
              ]
            },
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

  Future<void> open(WidgetTester tester) async {
    // Wide enough for the test font's message headers (message_view_test's).
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final thread = {'id': 't1', 'name': 'Owls', 'group': 'g', 'root_author': 'ada', 'root_sent_at': _at, 'archived': false, 'can_manage': false};
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: thread)));
    for (var i = 0; i < 3; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Finder field() => find.descendant(of: find.byType(ThreadScreen), matching: find.byType(TextField));
  String box(WidgetTester tester) => tester.widget<TextField>(field()).controller!.text;
  IconButton send(WidgetTester tester) => tester.widget<IconButton>(find.widgetWithIcon(IconButton, Icons.send_rounded));
  String? notice(WidgetTester tester) => find.byKey(const ValueKey('composer-notice')).evaluate().isEmpty
      ? null
      : tester.widget<Text>(find.descendant(of: find.byKey(const ValueKey('composer-notice')), matching: find.byType(Text))).data;

  Future<void> attachPhoto(WidgetTester tester) async {
    await tester.tap(find.byIcon(Icons.add_circle_rounded));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photo'));
    await tester.pump();
    expect(find.byType(PendingAttachment), findsOneWidget);
  }

  Future<void> replyToTheReply(WidgetTester tester) async {
    await tester.longPress(find.textContaining('which owl?', findRichText: true));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reply'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Replying to '), findsOneWidget);
  }

  testWidgets('timed out: core’s gate in place of the thread’s box, naming the server, as the channel’s', (tester) async {
    store.timedOutUntil = DateTime.now().add(const Duration(hours: 1));
    store.tree = {'name': 'Night Owls'};
    await open(tester);
    expect(find.byKey(const ValueKey('timeout-gate')), findsOneWidget);
    expect(find.text(Pure.timeoutGate(store.timedOutUntil!.millisecondsSinceEpoch, 'Night Owls')['body'] as String), findsOneWidget);
    expect(field(), findsNothing, reason: 'no box while timed out');
    expect(find.byKey(const ValueKey('slowmode-note')), findsNothing, reason: 'the gate says more than slowmode');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('rules not agreed: core’s gate in place of the thread’s box, and Read Rules opens them, as on the computer', (tester) async {
    store.tree = {
      'name': 'Night Owls',
      'must_agree': true,
      'rules': ['Be kind']
    };
    await open(tester);
    // The phone let a reply be typed that core then refused.
    expect(find.byKey(const ValueKey('thread-gate')), findsOneWidget);
    expect(find.text("Agree to the server's rules to reply."), findsOneWidget);
    expect(field(), findsNothing);
    await tester.tap(find.text('Read Rules'));
    await tester.pumpAndSettle();
    final w = Pure.rulesWords('Night Owls');
    expect(find.text('Night Owls Rules', findRichText: true), findsOneWidget);
    expect(find.text(w['must'] as String), findsOneWidget);
    expect(find.text('Not Now'), findsOneWidget);
    expect(find.text("I've Read and Agree"), findsOneWidget);
    await tester.tap(find.text('Not Now'));
    await tester.pumpAndSettle();
    expect(find.text('Not Now'), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('in slowmode a thread’s Send and the keyboard’s send key wait, and the text and file wait with them', (tester) async {
    store.slowUntil = DateTime.now().add(const Duration(seconds: 25));
    await open(tester);
    // Core's note and hint (composer_note), as in the channel. The clock
    // is real: a slow run may have ticked a second or two off.
    expect(find.descendant(of: find.byKey(const ValueKey('slowmode-note')), matching: find.textContaining(RegExp(r'^2\ds$'))), findsOneWidget,
        reason: 'the wait is shown, as in the channel');
    expect(find.textContaining(RegExp(r'^Wait 2\ds$')), findsOneWidget);
    expect(tester.widget<TextField>(field()).enabled, isTrue, reason: 'text and files can wait for Send');

    await attachPhoto(tester);
    await tester.enterText(field(), 'this one');
    await tester.pump();
    expect(send(tester).onPressed, isNull);
    await tester.testTextInput.receiveAction(TextInputAction.send);
    await tester.pump();
    expect(store.guild.calls.where((c) => c.$1.endsWith('_in_thread')), isEmpty);
    expect(box(tester), 'this one', reason: 'still there, not lost');
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(store.notice, isNull);

    // The wait over (the channel's countdown ends it at the next tick): Send takes both.
    store.slowUntil = DateTime.now();
    await tester.pump(const Duration(seconds: 1));
    expect(find.textContaining(RegExp(r'^Wait ')), findsNothing);
    expect(find.text('Slowmode is enabled'), findsOneWidget, reason: 'on, but not holding us now');
    expect(send(tester).onPressed, isNotNull);
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    await tester.pump();
    expect(store.guild.sent('start_attachment_in_thread').single, {'server': 's', 'id': 't1', 'path': owl.path, 'caption': 'this one'});
    expect(box(tester), isEmpty);
    expect(find.byType(PendingAttachment), findsNothing);

    // Its wait starts again, from core's channel list, as the channel's
    // composer's does after a send.
    expect(store.reloads, 1);
    expect(find.textContaining(RegExp(r'^Wait (30|2\d)s$')), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a slowmode refusal from core keeps the text, the file and the reply, in core’s words on the composer’s line', (tester) async {
    // A wait we hadn't counted (our other device's post, say): Send was on.
    store.guild.refusing = true;
    await open(tester);
    expect(find.textContaining(RegExp(r'^Wait ')), findsNothing);
    expect(find.text('Message Owls'), findsOneWidget);
    expect(find.text('Slowmode is enabled'), findsOneWidget, reason: 'core’s note says it’s on');

    await replyToTheReply(tester);
    await attachPhoto(tester);
    await tester.enterText(field(), 'this one');
    await tester.pump();
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    await tester.pump();
    expect(store.guild.calls.where((c) => c.$1.endsWith('_in_thread')), isEmpty);
    expect(notice(tester), _words, reason: 'core’s words, as the desktop’s');
    expect(store.notice, isNull, reason: 'on the composer’s line, not a SnackBar over the box');
    expect(box(tester), 'this one');
    expect(find.byType(PendingAttachment), findsOneWidget);
    expect(find.textContaining('Replying to '), findsOneWidget);
    // Now the wait is known: it counts down on the box, and Send waits.
    expect(find.textContaining(RegExp(r'^Wait \d+s$')), findsOneWidget);
    expect(send(tester).onPressed, isNull);

    // Over: all of it goes, as it was.
    store.guild.refusing = false;
    store.slowUntil = DateTime.now();
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    await tester.pump();
    expect(store.guild.sent('start_attachment_in_thread').single, {
      'server': 's',
      'id': 't1',
      'path': owl.path,
      'caption': 'this one',
      'group': 'g',
      'reply_to': {'author': 'ada', 'sent_at': _at + 1000},
    });
    expect(box(tester), isEmpty);
    expect(find.byType(PendingAttachment), findsNothing);
    expect(find.textContaining('Replying to '), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a text alone, sent with the keyboard’s send key and refused, stays in the box', (tester) async {
    store.guild.refusing = true;
    await open(tester);
    await tester.enterText(field(), 'hoo');
    await tester.testTextInput.receiveAction(TextInputAction.send);
    await tester.pump();
    expect(store.guild.sent('start_in_thread'), isEmpty);
    expect(notice(tester), _words);
    expect(store.notice, isNull);
    expect(box(tester), 'hoo');
    await tester.pumpWidget(const SizedBox());
  });
}
