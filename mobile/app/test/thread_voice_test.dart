// The microphone in a thread's composer (threads.dart), as in a chat's
// (voice_hold_test.dart): a recording goes in the thread, as a reply there
// where one's being written, and one that's cut short waits above its box,
// the thread closed or not. The recorder and the session are fakes.
import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/scheduled.dart' show SendButton;
import 'package:signal_guilds/staging.dart' show WaitingFiles;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;
import 'package:signal_guilds/voice.dart' show MicButton, RecordingBar;

const _thread = {'id': 't1', 'name': 'Owls', 'group': 'g1', 'root_author': 'ada', 'root_sent_at': 1, 'archived': false, 'can_manage': false};

class _Guild extends Fake implements Guild {
  /// What was sent, each its method and what it was given.
  final sent = <(String, Json)>[];
  NativeError Function()? refuse;
  final _changes = StreamController<Json>.broadcast();
  @override
  Stream<Json> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method.startsWith('send_') || method.startsWith('start_')) {
      if (refuse != null) throw refuse!();
      sent.add((method, params));
    }
    return switch (method) {
      'thread_messages' => [
          {
            'group': 'g1',
            'author': 'ada',
            'author_name': 'Ada',
            'is_me': false,
            'sent_at': 1,
            'body': 'the root',
            'source': 'the root',
            'spans': [
              {
                'segment': {'t': 'text', 'text': 'the root'}
              }
            ],
            'reactions': const <Json>[],
            'attachments': const <Json>[],
            'actions': {'can_reply': true},
            'grouped': false,
          }
        ],
      'messages' || 'follow_targets' || 'threads' => <dynamic>[],
      _ => null,
    };
  }
}

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  late _Guild guild;
  late GuildStore store;
  late Directory dir;
  late File file;
  late List<String> audio;
  const channel = MethodChannel('signal_guilds/audio');

  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-thread-voice');
    file = File('${dir.path}/voice-message.m4a')..writeAsBytesSync(List.filled(5000, 0));
    audio = [];
    binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (c) async {
      audio.add(c.method);
      return switch (c.method) { 'record' => file.path, 'stopRecord' => {'path': file.path, 'ms': 4000}, _ => null };
    });
  });
  tearDown(() {
    binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null);
    dir.deleteSync(recursive: true);
  });

  Future<void> show(WidgetTester tester) async {
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: _thread)));
    await tester.pump(const Duration(milliseconds: 300));
  }

  Future<void> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    guild = _Guild();
    final channel = <String, dynamic>{'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true};
    store = GuildStore(guild)
      ..serverId = 's'
      ..channel = channel
      ..tree = {
        'categories': [
          {
            'channels': [channel]
          }
        ]
      };
    await show(tester);
  }

  Future<TestGesture> hold(WidgetTester tester) async {
    final finger = await tester.startGesture(tester.getCenter(find.byType(MicButton)));
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record']);
    expect(find.byType(RecordingBar), findsOneWidget);
    return finger;
  }

  Json voice([Json more = const {}]) => {'server': 's', 'group': 'g1', 'thread': 't1', 'path': file.path, ...more};

  /// It waits above the box, and goes from there as what it is.
  Future<void> waits(WidgetTester tester) async {
    expect(audio, ['record', 'stopRecord']);
    expect(guild.sent, isEmpty, reason: 'nobody sent it');
    expect(find.byType(RecordingBar), findsNothing);
    expect(find.byType(WaitingFiles), findsOneWidget);
    expect(tester.widget<SendButton>(find.byType(SendButton)).onSchedule, isNull, reason: 'a voice message goes now');
    await tester.tap(find.byTooltip('Send'));
    await tester.pump(const Duration(seconds: 1));
    expect(guild.sent.map((s) => s.$1), ['send_voice'], reason: 'not as a file');
    expect(guild.sent.single.$2, voice());
    expect(find.byType(WaitingFiles), findsNothing);
  }

  testWidgets('let go: it goes in the thread', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record', 'stopRecord']);
    expect(guild.sent.single.$1, 'send_voice');
    expect(guild.sent.single.$2, voice());
    expect(find.byType(RecordingBar), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('while replying: as that reply, which is done then; refused, both stay', (tester) async {
    await open(tester);
    await tester.longPress(find.textContaining('the root', findRichText: true));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reply'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Replying to '), findsOneWidget);
    guild.refuse = () => NativeError('slowmode', code: 'slowmode', wait: 0, text: 'Slowmode is on. Wait a moment.');
    final finger = await hold(tester);
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Slowmode is on. Wait a moment.'), findsOneWidget, reason: 'on the composer’s own line');
    expect(find.textContaining('Replying to '), findsOneWidget);
    expect(find.byType(WaitingFiles), findsOneWidget);
    guild.refuse = null;
    await tester.tap(find.byTooltip('Send'));
    await tester.pump(const Duration(seconds: 1));
    expect(guild.sent.single.$1, 'send_voice');
    expect(guild.sent.single.$2, voice({'reply_to': {'author': 'ada', 'sent_at': 1}}));
    expect(find.textContaining('Replying to '), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  /// Slowmode holds the send, not the recording, as on the computer.
  testWidgets('while slowmode counts down: it’s recorded, and waits there', (tester) async {
    await open(tester);
    store.channel!['slowmode'] = 30;
    store.slowUntil = DateTime.now().add(const Duration(seconds: 30));
    await show(tester);
    guild.refuse = () => NativeError('slowmode', code: 'slowmode', wait: 25, text: 'Slowmode is on: you can send another message in 25s.');
    final finger = await hold(tester);
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(WaitingFiles), findsOneWidget);
    expect(find.text('Slowmode is on: you can send another message in 25s.'), findsOneWidget);
    guild.refuse = null;
    store.slowUntil = null;
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.byTooltip('Send'));
    await tester.pump(const Duration(seconds: 1));
    expect(guild.sent.single.$1, 'send_voice');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('slid away: it’s deleted', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    await finger.moveBy(const Offset(-120, 0));
    await tester.pump(const Duration(milliseconds: 300));
    expect(tester.widget<RecordingBar>(find.byType(RecordingBar)).cancelling, isTrue);
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record', 'cancelRecord']);
    expect(guild.sent, isEmpty);
    expect(find.byType(WaitingFiles), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('taken away by the system: it stops, and waits to be sent', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    await finger.cancel();
    await tester.pump(const Duration(seconds: 1));
    await waits(tester);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('the thread closed mid-hold, by a notification say: it waits there', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 1));
    // The finger lifts from where the button was.
    await finger.up();
    await show(tester);
    await waits(tester);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('something typed: Send in its place, as in a chat', (tester) async {
    await open(tester);
    expect(find.byType(SendButton), findsNothing);
    await tester.enterText(find.byType(TextField), 'hoot');
    await tester.pump();
    expect(find.byType(MicButton), findsNothing);
    expect(find.byType(SendButton), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });
}
