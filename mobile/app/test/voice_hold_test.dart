// Holding the mic button (lib/voice.dart): nothing records without a finger
// on it. However it goes (let go, slid away, taken by the system, sigcord
// left) the recorder stops, once; and what was cut short waits above its
// chat's box instead of going, or going on. So does one that core refused as
// it was let go of. The recorder and the session are fakes; the composer is
// the app's.
import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/staging.dart' show WaitingFiles;
import 'package:signal_guilds/store.dart' show GuildStore;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/voice.dart' show MicButton;

class _Guild extends Fake implements Guild {
  final sent = <String>[];

  /// What the last voice message replied to.
  Object? replied;

  /// What core says to a voice message, while it refuses them.
  NativeError Function()? refuse;
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'send_voice' && refuse != null) throw refuse!();
    if (method == 'send_voice') replied = params['reply_to'];
    if (method.startsWith('send_') || method.startsWith('start_')) sent.add('$method ${params['group']} ${params['path'] ?? ''}'.trim());
    return const {'messages', 'follow_targets'}.contains(method) ? <dynamic>[] : null;
  }
}

Map<String, dynamic> _chat(String group) =>
    {'group': group, 'name': 'chat-$group', 'kind': 'text', 'can_send': true, 'can_attach': true, 'joined': true};

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  late _Guild guild;
  late GuildStore store;
  late Directory dir;
  late File file;

  /// What the recorder was told.
  late List<String> audio;

  /// Holds record() (stopRecord()) until completed.
  Completer<void>? slowStart, slowStop;
  const channel = MethodChannel('signal_guilds/audio');

  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-voice');
    file = File('${dir.path}/voice-message.m4a')..writeAsBytesSync(List.filled(5000, 0));
    audio = [];
    slowStart = slowStop = null;
    binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (c) async {
      audio.add(c.method);
      if (c.method == 'record') await slowStart?.future;
      if (c.method == 'stopRecord') await slowStop?.future;
      return switch (c.method) { 'record' => file.path, 'stopRecord' => {'path': file.path, 'ms': 4000}, _ => null };
    });
  });
  tearDown(() {
    binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null);
    dir.deleteSync(recursive: true);
  });

  Future<void> open(WidgetTester tester) async {
    guild = _Guild();
    store = GuildStore(guild);
    await tester.runAsync(() => store.selectChannel(_chat('g1')));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
  }

  Future<TestGesture> hold(WidgetTester tester) async {
    final finger = await tester.startGesture(tester.getCenter(find.byType(MicButton)));
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record']);
    return finger;
  }

  /// Home, or back.
  Future<void> leave(WidgetTester tester) async {
    for (final s in [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]) {
      binding.handleAppLifecycleStateChanged(s);
      await tester.pump();
    }
  }

  Future<void> back(WidgetTester tester) async {
    for (final s in [AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]) {
      binding.handleAppLifecycleStateChanged(s);
      await tester.pump();
    }
    await tester.pump(const Duration(seconds: 1));
  }

  /// Nothing records, nothing went, and it waits above the box; sent from
  /// there it's a voice message.
  Future<void> waits(WidgetTester tester) async {
    expect(audio, ['record', 'stopRecord']);
    expect(guild.sent, isEmpty, reason: 'nobody sent it');
    expect(find.byType(WaitingFiles), findsOneWidget);
    await tester.tap(find.byTooltip('Send'));
    await tester.pump(const Duration(seconds: 1));
    expect(guild.sent, ['send_voice g1 ${file.path}'], reason: 'not as a file');
    expect(find.byType(WaitingFiles), findsNothing);
    expect(audio, ['record', 'stopRecord']);
  }

  testWidgets('let go: it’s sent, once', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record', 'stopRecord']);
    expect(guild.sent, ['send_voice g1 ${file.path}']);
    await leave(tester);
    await back(tester);
    expect(audio, ['record', 'stopRecord']);
    expect(guild.sent, hasLength(1));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('slid away: it’s deleted', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    await finger.moveBy(const Offset(-120, 0));
    await tester.pump(const Duration(milliseconds: 300));
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record', 'cancelRecord']);
    expect(guild.sent, isEmpty);
    expect(find.byType(WaitingFiles), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('sigcord left mid-hold: it stops, and waits to be sent', (tester) async {
    await open(tester);
    await hold(tester);
    // Nobody says the finger's gone.
    await leave(tester);
    expect(audio, ['record', 'stopRecord']);
    await back(tester);
    await waits(tester);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('the finger taken away by the system: the same, sigcord in front', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    await finger.cancel();
    await tester.pump(const Duration(seconds: 1));
    await waits(tester);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('under the switcher or the shade, the finger still on it: it stops, and lifting sends nothing', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    await tester.pump();
    expect(audio, ['record', 'stopRecord']);
    await finger.up();
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pump(const Duration(seconds: 1));
    await waits(tester);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('taken away as sigcord’s left: it stops once', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    slowStop = Completer();
    await finger.cancel();
    await leave(tester);
    slowStop!.complete();
    await back(tester);
    await waits(tester);
    await tester.pumpWidget(const SizedBox());
  });

  for (final (how, go) in <(String, Future<void> Function(WidgetTester, TestGesture))>[
    ('let go', (_, f) => f.up()),
    ('taken away', (_, f) => f.cancel()),
    ('sigcord left', (t, _) => leave(t)),
  ]) {
    testWidgets('$how while the recorder starts: it’s deleted once it has', (tester) async {
      await open(tester);
      slowStart = Completer();
      final finger = await hold(tester);
      await go(tester, finger);
      await tester.pump(const Duration(seconds: 1));
      slowStart!.complete();
      await tester.pump(const Duration(seconds: 1));
      expect(audio, ['record', 'cancelRecord']);
      await back(tester);
      expect(audio, ['record', 'cancelRecord']);
      expect(guild.sent, isEmpty);
      expect(find.byType(WaitingFiles), findsNothing);
      // The next hold is a new one.
      if (how == 'sigcord left') await finger.cancel();
      slowStart = null;
      audio.clear();
      final again = await hold(tester);
      await again.up();
      await tester.pump(const Duration(seconds: 1));
      expect(guild.sent, hasLength(1));
      await tester.pumpWidget(const SizedBox());
    });
  }

  testWidgets('the chat closed while the recorder starts: it’s deleted once it has', (tester) async {
    await open(tester);
    slowStart = Completer();
    await hold(tester);
    await tester.pumpWidget(const SizedBox());
    slowStart!.complete();
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record', 'cancelRecord']);
  });

  testWidgets('not allowed to send any more mid-hold: letting go still ends it', (tester) async {
    await open(tester);
    final finger = await hold(tester);
    store.channel!['can_send'] = false;
    store.showNotice('no');
    await tester.pump();
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(audio.skip(1), anyOf(equals(['stopRecord']), equals(['cancelRecord'])));
    await tester.pumpWidget(const SizedBox());
  });

  for (final (how, go) in <(String, Future<void> Function(WidgetTester, TestGesture))>[
    ('sigcord left', (t, _) => leave(t)),
    ('let go', (_, f) => f.up()),
  ]) {
    testWidgets('$how, another chat open by the time it has stopped: it waits in its own', (tester) async {
      await open(tester);
      final finger = await hold(tester);
      slowStop = Completer();
      await go(tester, finger);
      await tester.runAsync(() => store.selectChannel(_chat('g2')));
      slowStop!.complete();
      if (how == 'sigcord left') await back(tester);
      await tester.pump(const Duration(seconds: 1));
      expect(guild.sent, isEmpty, reason: 'it isn’t for this chat');
      expect(find.byType(WaitingFiles), findsNothing);
      await tester.runAsync(() => store.selectChannel(_chat('g1')));
      await tester.pump(const Duration(seconds: 1));
      await waits(tester);
      await tester.pumpWidget(const SizedBox());
    });
  }

  testWidgets('refused as it’s let go: it says why, and waits, the reply with it', (tester) async {
    await open(tester);
    store.setReply({'author': 'ada', 'author_name': 'Ada', 'sent_at': 1});
    guild.refuse = () => NativeError('slowmode', code: 'slowmode', wait: 0, text: 'Slowmode is on. Wait a moment.');
    final finger = await hold(tester);
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(store.notice, 'Slowmode is on. Wait a moment.');
    expect(store.replyTo, isNotNull);
    guild.refuse = null;
    await waits(tester);
    expect(guild.replied, {'author': 'ada', 'sent_at': 1});
    expect(store.replyTo, isNull);
    await tester.pumpWidget(const SizedBox());
  });

  /// Slowmode holds the send, not the recording, as on the computer.
  testWidgets('while slowmode counts down: it’s recorded, and Send waits', (tester) async {
    await open(tester);
    store.channel!['slowmode'] = 30;
    store.slowUntil = DateTime.now().add(const Duration(seconds: 30));
    store.clearNotice();
    await tester.pump();
    guild.refuse = () => NativeError('slowmode', code: 'slowmode', wait: 25, text: 'Slowmode is on: you can send another message in 25s.');
    final finger = await hold(tester);
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record', 'stopRecord']);
    expect(find.byType(WaitingFiles), findsOneWidget);
    expect(store.notice, 'Slowmode is on: you can send another message in 25s.');
    await tester.tap(find.byTooltip('Send'));
    await tester.pump(const Duration(seconds: 1));
    expect(guild.sent, isEmpty);
    expect(find.byType(WaitingFiles), findsOneWidget);
    // It's over.
    guild.refuse = null;
    store.slowUntil = null;
    store.clearNotice();
    await tester.pump();
    await waits(tester);
    await tester.pumpWidget(const SizedBox());
  });

  /// The chat takes no files by then, which stops a picked one from waiting:
  /// not the only copy of what was said.
  testWidgets('timed out mid-hold: it waits until that’s over', (tester) async {
    await open(tester);
    guild.refuse = () {
      // What the refusal has the store read again.
      store.channel!.addAll({'can_send': false, 'can_attach': false});
      return NativeError('timed out', code: 'timed_out', text: 'You’re timed out.');
    };
    final finger = await hold(tester);
    await finger.up();
    await tester.pump(const Duration(seconds: 1));
    expect(audio, ['record', 'stopRecord']);
    expect(store.notice, 'You’re timed out.');
    guild.refuse = null;
    store.channel!.addAll({'can_send': true, 'can_attach': true});
    store.clearNotice();
    await tester.pump();
    await waits(tester);
    await tester.pumpWidget(const SizedBox());
  });
}
