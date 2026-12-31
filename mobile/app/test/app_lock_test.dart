// App lock over the app (lib/app_lock.dart, app_lock_view.dart,
// privacy_page.dart; docs/design/app-lock.md): locked, nothing of a chat is
// painted, read out, focused, pressed or opened, whatever comes in; a call
// can be answered; and unlocked, everything is as it was, with what was asked
// for opened once. Core's rules have their own tests
// (crates/guild-core-base/src/app_lock/tests.rs): here core is the real one, on
// its demo, and the phone's native side a stand-in that answers its check.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show SemanticsNode;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/app_lock.dart';
import 'package:signal_guilds/app_lock_view.dart';
import 'package:signal_guilds/attachments.dart' show NativeFiles;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notify.dart' show NativeNotify;
import 'package:signal_guilds/privacy_page.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/shake.dart';
import 'package:signal_guilds/staging.dart' show WaitingFiles;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/trays.dart' show Trays, TraysState;
import 'package:signal_guilds/view_once.dart' show ViewOnceNative;
import 'package:signal_guilds/voice.dart' show MicButton;

import 'core_demo.dart';
import 'pump_until.dart';

/// Flutter's test binding with the app's own word on being in front.
class _Binding extends AutomatedTestWidgetsFlutterBinding with LockedLifecycle {}

/// Core's demo as the app's session, answered in place.
class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final changesOut = StreamController<Json>.broadcast(sync: true);
  final asked = <String>[];
  @override
  Stream<Json> get changes => changesOut.stream;
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    asked.add(method);
    return core.call(method, params);
  }

  @override
  Future<dynamic> callApart(String method, [Json params = const {}]) => call(method, params);
  @override
  Future<Uint8List> bytes(String method, [Json params = const {}]) async => core.bytes(method, params);
}

/// The phone's side of the channel: what it was asked, and its answer to
/// the check.
class _Phone {
  _Phone(this.binding, this.lock) {
    binding.defaultBinaryMessenger.setMockMethodCallHandler(lock.channel, (c) async {
      heard.add(c.method);
      return null;
    });
  }
  final TestWidgetsFlutterBinding binding;
  final AppLock lock;
  final heard = <String>[];

  /// Something happens on the phone: core is told, and Dart hears.
  Future<Json> tell(Json what, {int? now}) async {
    final v = Pure.appLock(what, now: now);
    await _say(v);
    return v;
  }

  /// Something happened, and core gave no answer.
  Future<void> missed() => _say(const {'missed': true});

  Future<void> _say(Json v) =>
      binding.defaultBinaryMessenger.handlePlatformMessage(lock.channel.name, lock.channel.codec.encodeMethodCall(MethodCall('view', jsonEncode(v))), (_) {});

  /// The person answers the check that's up, raising it if none is.
  Future<void> answer(String answer) async {
    var ask = lock.view['ask'] as Map?;
    ask ??= (await tell(const {'do': 'unlock'}))['ask'] as Map;
    await tell({'do': 'answer', 'id': ask['id'], 'answer': answer});
  }
}

/// Every word a screen reader could find.
List<String> spoken(WidgetTester tester) {
  final out = <String>[];
  void visit(SemanticsNode n) {
    final d = n.getSemanticsData();
    out.addAll([d.label, d.value, d.hint, d.tooltip].where((s) => s.isNotEmpty));
    n.visitChildren((c) {
      visit(c);
      return true;
    });
  }

  // ignore: deprecated_member_use (the test's one view)
  visit(tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!);
  return out;
}

/// Every word that's painted.
List<String> drawn(WidgetTester tester) => [
      for (final e in find.byType(RichText).evaluate()) (e.widget as RichText).text.toPlainText(),
      for (final e in find.byType(EditableText).evaluate()) (e.widget as EditableText).controller.text,
    ].where((s) => s.trim().isNotEmpty).toList();

void main() {
  final binding = _Binding();
  final lock = AppLock.instance;
  late Directory dir;
  late _Phone phone;

  void start({bool on = true, int after = 60, bool hide = false}) {
    File('${dir.path}/privacy.json').writeAsStringSync(jsonEncode({'on': on, 'after': after, 'hide': hide}));
    lock.start(dir.path, fresh: true, sdk: 35);
    // As the native side says before Dart's first frame.
    Pure.appLock(const {'do': 'in_sight', 'call': false});
    lock.tell(const {'do': 'look'});
  }

  setUp(() {
    dir = Directory.systemTemp.createTempSync('app-lock');
    phone = _Phone(binding, lock);
  });
  tearDown(() {
    lock.account.value = null;
    lock.start(null, fresh: true);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    dir.deleteSync(recursive: true);
  });

  /// What the lock itself says, all there may be while locked.
  List<String> lockWords([AppLock? of]) {
    final s = (of ?? lock).view['screen'] as Map;
    return [s['title'] as String, s['line'] as String, s['button'] as String];
  }

  void nothingButTheLock(WidgetTester tester, String when, {AppLock? of}) {
    // (An icon is a letter of its own font.)
    bool words(String s) => s.runes.any((r) => r < 0xE000 || r > 0xF8FF);
    expect(drawn(tester).where(words).toSet(), lockWords(of).toSet(), reason: 'drawn $when');
    expect(spoken(tester).toSet(), lockWords(of).toSet(), reason: 'read out $when');
  }

  /// A chat's words, with [of] over them.
  Future<void> chat(WidgetTester tester, AppLock of) async {
    await tester.pumpWidget(MaterialApp(
      builder: (_, child) => AppLockGate(lock: of, child: child!),
      home: const Scaffold(body: Text('Meet at the old pier at nine')),
    ));
    await tester.pump();
  }

  testWidgets('core refuses to start it: locked, saying so, and asked again at the button', (tester) async {
    final reading = tester.ensureSemantics();
    File('${dir.path}/privacy.json').writeAsStringSync(jsonEncode({'on': false, 'after': 60}));
    var (refuse, asked, opened) = (true, 0, 0);
    final refused = AppLock(opens: (dir, {required os, sdk = 0, missed = false, fresh = false}) {
      asked++;
      if (refuse) throw PureError('internal error (panic)');
      return Pure.appLockStart(dir, os: os, sdk: sdk, fresh: true);
    });
    addTearDown(() => binding.removeObserver(refused));
    refused.start(dir.path, sdk: 35);
    expect((refused.locked, refused.on, asked), (true, true, 1), reason: 'it may be on');
    await chat(tester, refused);
    nothingButTheLock(tester, 'refused', of: refused);
    refused.whenOpen(() => opened++);
    expect(refused.lockedNow(), true);

    await tester.tap(find.byKey(const ValueKey('app-unlock')));
    await tester.pump();
    expect((refused.locked, asked > 1, opened), (true, true, 0));
    nothingButTheLock(tester, 'refused again', of: refused);

    // It was off all along.
    refuse = false;
    await tester.tap(find.byKey(const ValueKey('app-unlock')));
    await tester.pump();
    expect((refused.locked, refused.on, opened), (false, false, 1));
    expect(find.text('Meet at the old pier at nine'), findsOneWidget);
    reading.dispose();
  });

  for (final on in [true, false]) {
    testWidgets('no answer from core, App lock ${on ? 'on: locked, till the phone’s own check' : 'off: all stays as it was'}', (tester) async {
      final reading = tester.ensureSemantics();
      File('${dir.path}/privacy.json').writeAsStringSync(jsonEncode({'on': on, 'after': 60}));
      // Open already, as the native side has it: asked again, it's the same one.
      Pure.appLockStart(dir.path, os: 'android', sdk: 35, fresh: true);
      Pure.appLock(const {'do': 'in_sight', 'call': false});
      var refuse = false;
      final l = AppLock(answers: (what, {now}) => refuse ? throw PureError('internal error (panic)') : Pure.appLock(what, now: now));
      addTearDown(() => binding.removeObserver(l));
      l.start(dir.path, sdk: 35);
      final open = find.text('Meet at the old pier at nine');
      Future<void> unlock() async {
        l.tell(const {'do': 'unlock'});
        expect(l.locked, true);
        l.tell({'do': 'answer', 'id': (l.view['ask'] as Map)['id'], 'answer': 'yes'});
        await tester.pump();
        expect(l.locked, false);
        expect(open, findsOneWidget);
      }

      await chat(tester, l);
      if (on) await unlock();
      expect((l.on, l.locked), (on, false));

      refuse = true;
      l.tell(const {'do': 'look'});
      await tester.pump();
      expect((l.on, l.locked), (on, on));
      if (on) nothingButTheLock(tester, 'unanswered', of: l);
      if (!on) expect(open, findsOneWidget);

      // Core never heard, and says it's open. That doesn't count.
      refuse = false;
      expect(Pure.appLock(const {'do': 'look'})['locked'], false);
      l.tell(const {'do': 'look'});
      await tester.pump();
      expect((l.on, l.locked), (on, on));
      expect(Pure.appLock(const {'do': 'look'})['locked'], on, reason: 'core knows now');
      if (on) {
        nothingButTheLock(tester, 'answered again', of: l);
        await unlock();
      }

      // The same when it's the native side that got none.
      if (on) {
        await phone.missed();
        await tester.pump();
        expect((l.locked, Pure.appLock(const {'do': 'look'})['locked']), (true, true));
        nothingButTheLock(tester, 'unanswered on the native side', of: l);
        await unlock();
      }
      reading.dispose();
    });
  }

  test('App lock off: opened late and then left without an answer, it isn’t locked', () {
    var opens = false;
    final l = AppLock(
      opens: (dir, {required os, sdk = 0, missed = false, fresh = false}) =>
          opens ? Pure.appLockStart(dir, os: os, sdk: sdk, missed: missed, fresh: true) : throw PureError('internal error (panic)'),
      answers: (what, {now}) => throw PureError('internal error (panic)'),
    );
    addTearDown(() => binding.removeObserver(l));
    l.start(null, sdk: 35);
    expect(l.locked, true);
    opens = true;
    l.tell(const {'do': 'look'});
    expect((l.on, l.locked), (false, false));
  });

  testWidgets('settings that can’t be read: locked, saying so, and the phone’s own check opens it', (tester) async {
    final reading = tester.ensureSemantics();
    File('${dir.path}/privacy.json').writeAsStringSync('{');
    lock.start(dir.path, fresh: true, sdk: 35);
    await phone.tell(const {'do': 'in_sight', 'call': false});
    await chat(tester, lock);
    nothingButTheLock(tester, 'unread');
    expect(lockWords()[1], contains('couldn’t read its App lock settings'));
    await phone.answer('yes');
    await tester.pump();
    expect(lock.locked, false);
    expect(find.text('Meet at the old pier at nine'), findsOneWidget);
    reading.dispose();
  });

  testWidgets('a chat behind the lock: not drawn, not read out, not pressed, not typed in; and there again after', (tester) async {
    final reading = tester.ensureSemantics();
    start();
    await phone.answer('yes');
    var pressed = 0;
    final typed = TextEditingController(text: 'half a thought');
    final nav = GlobalKey<NavigatorState>();
    await tester.pumpWidget(MaterialApp(
      navigatorKey: nav,
      builder: (_, child) => AppLockGate(lock: lock, child: child!),
      home: Scaffold(
        body: CallbackShortcuts(
          bindings: {const SingleActivator(LogicalKeyboardKey.keyK, control: true): () => pressed++},
          child: Column(children: [
            const Text('Meet at the old pier at nine'),
            TextButton(onPressed: () => pressed++, child: const Text('Send')),
            TextField(controller: typed, autofocus: true),
          ]),
        ),
      ),
    ));
    await tester.pump();
    unawaited(showDialog<void>(context: nav.currentContext!, builder: (_) => const AlertDialog(content: Text('Delete the message?'))));
    await tester.pumpAndSettle();
    expect(spoken(tester).join('\n'), contains('Delete the message?'));
    final spot = tester.getCenter(find.text('Send'));

    lock.tell(const {'do': 'lock'});
    await tester.pump();
    nothingButTheLock(tester, 'the frame after');
    expect(tester.testTextInput.isVisible, false, reason: 'the keyboard goes');
    await tester.tapAt(spot);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    expect(pressed, 0);
    nothingButTheLock(tester, 'after presses and keys');
    // Android's Back leaves the app; nothing moves in it.
    expect(await tester.binding.handlePopRoute(), true);
    await tester.pumpAndSettle();
    expect(phone.heard, contains('away'));
    nothingButTheLock(tester, 'after Back');

    // A cancelled check opens nothing.
    await tester.tap(find.byKey(const ValueKey('app-unlock')));
    await phone.answer('no');
    await tester.pumpAndSettle();
    nothingButTheLock(tester, 'after a cancelled check');

    await phone.answer('yes');
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('app-lock')), findsNothing);
    expect(find.text('Delete the message?'), findsOneWidget, reason: 'as it was left');
    expect(find.text('half a thought'), findsOneWidget);
    expect(phone.heard, contains('drawn'), reason: 'the native cover may go');
    expect(phone.heard.where((m) => m == 'colour'), hasLength(1), reason: 'what to paint it in, once');
    reading.dispose();
  });

  group('the app on core’s demo', () {
    late CoreDemo core;
    late _Guild guild;
    late GuildStore store;
    // The last one's, stopped even when its test fails: it would hear the
    // next one's lock.
    GuildStore? opened;
    late List<MethodCall> notified;
    dynamic launch;

    setUp(() {
      launch = null;
      core = CoreDemo.start();
      guild = _Guild(core);
      notified = [];
      binding.defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, (c) async {
        notified.add(c);
        return c.method == 'launchTarget' ? launch : null;
      });
    });
    tearDown(() {
      opened?.notifier.stop();
      opened = null;
      binding.defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, null);
      core.stop();
    });

    Future<void> open(WidgetTester tester) async {
      store = opened = GuildStore(guild, demo: true);
      final nav = GlobalKey<NavigatorState>();
      await store.init();
      await store.notifier.start();
      lock.account.value = store;
      await tester.pumpWidget(MaterialApp(
        navigatorKey: nav,
        builder: (_, child) => AppLockGate(lock: lock, child: child!),
        home: const Scaffold(body: Text('Opening')),
      ));
      lock.onceOpen(() => nav.currentState!.pushReplacement(MaterialPageRoute(builder: (_) => HomeScreen(store: store))));
      await tester.pump(const Duration(seconds: 1));
    }

    Future<void> close(WidgetTester tester) async {
      await tester.pumpWidget(const SizedBox());
      store.notifier.stop();
      store.dispose();
      await tester.pump(const Duration(minutes: 1));
    }

    testWidgets('a locked start: the account opens, and nothing of it is there', (tester) async {
      final reading = tester.ensureSemantics();
      start();
      await open(tester);
      expect(store.servers, isNotEmpty, reason: 'messages come, locked or not');
      expect(find.byType(HomeScreen, skipOffstage: false), findsNothing);
      nothingButTheLock(tester, 'at a locked start');
      expect(guild.asked, isNot(contains('mark_read')), reason: 'nobody’s told it was read');
      expect(GuildStore.inFront, false);

      await phone.answer('yes');
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(find.byType(HomeScreen), findsOneWidget);
      expect(GuildStore.inFront, true);
      reading.dispose();
      await close(tester);
    });

    Future<void> tap(Object target) => binding.defaultBinaryMessenger
        .handlePlatformMessage(NativeNotify.ch.name, NativeNotify.ch.codec.encodeMethodCall(MethodCall('opened', target)), (_) {});

    Future<void> press(Json a) => binding.defaultBinaryMessenger
        .handlePlatformMessage(NativeNotify.ch.name, NativeNotify.ch.codec.encodeMethodCall(MethodCall('action', a)), (_) {});

    testWidgets('a start by a notification, locked: its chat opens once it’s unlocked, and only then', (tester) async {
      start();
      final memes = core.channel('memes');
      launch = {'group': memes, 'server': core.server};
      await open(tester);
      nothingButTheLock(tester, 'at a start by a tap');
      expect(store.group, isNot(memes));
      await phone.answer('yes');
      await pumpUntil(tester, () => store.group == memes, 'the chat tapped');
      await close(tester);
    });

    testWidgets('taps while locked: only the newest is followed, once; a reply waits in the box', (tester) async {
      start();
      await open(tester);
      await phone.answer('yes');
      await tester.pump(const Duration(seconds: 1));
      final (memes, quiet) = (core.channel('memes'), core.channel('announcements'));
      await store.openGroup(quiet, server: core.server);
      lock.tell(const {'do': 'lock'});
      await tester.pump();
      final here = store.group;
      await tap({'group': core.channel('general'), 'server': core.server});
      await tap({'group': memes, 'server': core.server});
      await tester.pump(const Duration(seconds: 1));
      expect(store.group, here, reason: 'nothing moves behind the lock');
      await phone.answer('yes');
      await pumpUntil(tester, () => store.group == memes, 'the chat tapped');
      await store.openGroup(quiet, server: core.server);
      lock.tell(const {'do': 'lock'});
      await phone.answer('yes');
      await tester.pump(const Duration(seconds: 1));
      expect(store.group, quiet, reason: 'opened once');

      // A button on one from before it locked: not sent by whoever holds
      // the phone.
      lock.tell(const {'do': 'lock'});
      guild.asked.clear();
      // (As the phones say it: the chat, and not its server.)
      await press({'kind': 'read', 'group': memes});
      await press({'kind': 'reply', 'group': memes, 'text': 'on my way'});
      await tester.pump(const Duration(seconds: 1));
      expect(guild.asked.where((m) => m.startsWith('start_') || m.startsWith('send') || m.startsWith('mark_read')), isEmpty);
      expect(store.group, quiet);
      await phone.answer('yes');
      await pumpUntil(tester, () => store.group == memes, 'the channel it answers, in its server');
      await pumpUntil(tester, () => find.text('on my way').evaluate().isNotEmpty, 'the reply, in the box');
      expect(guild.asked.where((m) => m.startsWith('start_') || m.startsWith('send')), isEmpty, reason: 'not sent by itself');
      await close(tester);
    });

    /// The open chat's box, if it has one.
    TextEditingController? box() {
      final f = find.descendant(of: find.byKey(const ValueKey('composer-box'), skipOffstage: false), matching: find.byType(EditableText, skipOffstage: false), skipOffstage: false);
      return f.evaluate().isEmpty ? null : (f.evaluate().first.widget as EditableText).controller;
    }

    Future<void> go(WidgetTester tester, String group) async {
      await store.openGroup(group, server: core.server);
      await tester.pump(const Duration(seconds: 1));
      expect(store.group, group);
    }

    testWidgets('two replies to two chats, then a tap on a third: each waits in its own chat’s box', (tester) async {
      start();
      await open(tester);
      await phone.answer('yes');
      await tester.pump(const Duration(seconds: 1));
      final (general, memes, third) = (core.channel('general'), core.channel('memes'), core.channel('announcements'));
      await go(tester, memes);
      box()!.text = 'half';
      await go(tester, general);
      lock.tell(const {'do': 'lock'});
      await tester.pump();
      guild.asked.clear();
      await press({'kind': 'reply', 'group': general, 'text': 'on my way'});
      await press({'kind': 'reply', 'group': memes, 'text': 'count me in'});
      await press({'kind': 'reply', 'group': general, 'text': 'in ten'});
      await tap({'group': third, 'server': core.server});
      await tester.pump(const Duration(seconds: 1));
      expect(store.group, general, reason: 'nothing moves behind the lock');
      await phone.answer('yes');
      await pumpUntil(tester, () => store.group == third, 'the chat tapped, the newest');
      await tester.pump(const Duration(seconds: 1));
      expect(box()?.text ?? '', '');
      await go(tester, general);
      expect(box()!.text, 'on my way\nin ten');
      await go(tester, memes);
      expect(box()!.text, 'half\ncount me in');
      expect(guild.asked.where((m) => m.startsWith('start_') || m.startsWith('send')), isEmpty);
      await close(tester);
    });

    testWidgets('a reply from a run that ended while it was locked is in its chat’s box after', (tester) async {
      final memes = core.channel('memes');
      core.call('keep_reply', {'group': memes, 'text': 'on my way'});
      start();
      await open(tester);
      await phone.answer('yes');
      await tester.pump(const Duration(seconds: 1));
      await go(tester, memes);
      expect(box()!.text, 'on my way');
      await close(tester);
    });

    /// The finger is still on the button, and sigcord in front: locked counts
    /// as not being there, so it goes as when sigcord's left
    /// (voice_hold_test.dart).
    testWidgets('a voice message being recorded as it’s locked stops, and waits to be sent', (tester) async {
      final audio = <String>[];
      const channel = MethodChannel('signal_guilds/audio');
      final file = File('${dir.path}/voice-message.m4a')..writeAsBytesSync(ascii.encode('\x00\x00\x00\x10ftypM4A \x00\x00\x00\x00\x00\x00\x00\x08moov'));
      binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (c) async {
        audio.add(c.method);
        return switch (c.method) { 'record' => file.path, 'stopRecord' => {'path': file.path, 'ms': 4000}, _ => null };
      });
      addTearDown(() => binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null));
      start();
      await open(tester);
      await phone.answer('yes');
      await tester.pump(const Duration(seconds: 1));
      await go(tester, core.channel('general'));
      guild.asked.clear();
      // The channels are out beside the chat, which puts the button off the
      // screen.
      tester.state<TraysState>(find.byType(Trays)).closeDrawer();
      await tester.pump(const Duration(seconds: 1));
      final finger = await tester.startGesture(tester.getCenter(find.byType(MicButton)));
      await tester.pump(const Duration(seconds: 1));
      expect(audio, ['record']);
      lock.tell(const {'do': 'lock'});
      await tester.pump();
      expect(audio, ['record', 'stopRecord']);
      nothingButTheLock(tester, 'locked mid-recording');
      await finger.up();
      await tester.pump(const Duration(seconds: 1));
      expect(guild.asked.where((m) => m.startsWith('send')), isEmpty, reason: 'letting go of it behind the lock');
      await phone.answer('yes');
      await pumpUntil(tester, () => find.byType(WaitingFiles).evaluate().isNotEmpty, 'the recording, above the box');
      expect(guild.asked.where((m) => m.startsWith('send')), isEmpty, reason: 'not sent by itself');
      await tester.tap(find.byTooltip('Send'));
      await pumpUntil(tester, () => guild.asked.contains('send_voice'), 'a voice message, not a file');
      List<Map> mine() => [
            for (final m in core.call('messages', {'group': core.channel('general'), 'limit': 5}) as List)
              if (m['is_me'] == true && (m['attachments'] as List).any((a) => a['kind'] == 'voice')) m as Map,
          ];
      await pumpUntil(tester, () => mine().any((m) => m['sending'] == null), 'it has gone');
      expect(audio, ['record', 'stopRecord']);
      await close(tester);
    });

    testWidgets('a scheduled message goes while it’s locked; the sheet over the box and a folder’s name aren’t drawn', (tester) async {
      final reading = tester.ensureSemantics();
      final folder = core.call('arrange', {
        'op': {'op': 'new_folder', 'server': core.server},
      });
      core.call('arrange', {
        'op': {'op': 'style', 'folder': folder, 'name': 'Moth club'},
      });
      start();
      await open(tester);
      nothingButTheLock(tester, 'with a folder on the rail');
      await phone.answer('yes');
      await tester.pump(const Duration(seconds: 1));
      final general = core.channel('general');
      await go(tester, general);
      tester.state<TraysState>(find.byType(Trays)).openDrawer();
      // Once the opening cover has faded and the drawer slid out.
      bool read() => spoken(tester).join('\n').contains('Moth club');
      for (var i = 0; i < 5 && !read(); i++) {
        await tester.pump(const Duration(seconds: 1));
      }
      expect(read(), true, reason: 'it is there to hide');
      tester.state<TraysState>(find.byType(Trays)).closeDrawer();
      await tester.pump(const Duration(seconds: 1));
      box()!.text = 'half a thought';
      await tester.pump(const Duration(seconds: 1));
      await tester.longPress(find.byTooltip('Send'));
      await tester.pump(const Duration(seconds: 1));
      final sheet = find.byKey(const ValueKey('schedule-pick'), skipOffstage: false);
      expect(sheet, findsOneWidget);

      core.call('schedule', {'group': general, 'text': 'while it’s locked', 'due': DateTime.now().millisecondsSinceEpoch + 1000});
      lock.tell(const {'do': 'lock'});
      await tester.pump();
      nothingButTheLock(tester, 'over the schedule sheet');
      bool went() => (core.call('messages', {'group': general, 'limit': 5}) as List).any((m) => m['body'] == 'while it’s locked' && m['sending'] == null);
      await pumpUntil(tester, went, 'it goes, locked or not');
      nothingButTheLock(tester, 'as it went');
      expect('${notified.map((c) => c.arguments)}', isNot(contains('while it’s locked')));

      await phone.answer('yes');
      await tester.pump(const Duration(seconds: 1));
      expect(sheet, findsOneWidget, reason: 'as it was left');
      expect(box()!.text, 'half a thought');
      reading.dispose();
      await close(tester);
    });

    testWidgets('notifications while it’s locked say who, not what', (tester) async {
      start();
      await open(tester);
      // Not the one that's open once it's unlocked.
      final memes = core.channel('memes');
      Json note(int at, String body) => {
            'type': 'notification',
            'group': memes,
            'server': core.server,
            'title': '#memes',
            'author': 'ada',
            'author_name': 'Ada',
            'body': body,
            'sent_at': at,
            'can_send': true,
          };
      final now = DateTime.now().millisecondsSinceEpoch;
      guild.changesOut.add(note(now, 'the secret one'));
      await tester.pump(const Duration(seconds: 5));
      Iterable<Map> shown() => notified.where((c) => c.method == 'show').map((c) => c.arguments as Map);
      expect(shown(), isNotEmpty);
      expect(shown().every((s) => s['locked'] == true), true);
      expect(jsonEncode(notified.map((c) => '${c.arguments}').toList()), isNot(contains('secret')));
      notified.clear();
      await phone.answer('yes');
      await tester.pump(const Duration(seconds: 5));
      expect('${shown().last}', contains('the secret one'), reason: 'said again, now it may');
      expect((shown().last['quiet'], shown().last['locked']), (true, null));
      notified.clear();
      lock.tell(const {'do': 'lock'});
      await tester.pump(const Duration(seconds: 5));
      expect('${shown().last}', allOf(contains('Locked message'), isNot(contains('secret'))));
      await close(tester);
    });

    testWidgets('a call on the lock: who and its buttons, answered and ended there', (tester) async {
      final reading = tester.ensureSemantics();
      start();
      await open(tester);
      void say(Json e) => guild.changesOut.add({'type': 'call', ...e});
      Json phase(String p) => {'event': 'phase', 'peer': 'ada', 'call': '17008902187523795001', 'phase': p, 'video': false, 'reason': 'RemoteHangup'};
      expect(lock.view['ask'], isNotNull, reason: "the start's question is up");
      say(phase('incoming'));
      await tester.pump(const Duration(seconds: 1));
      expect(lock.view['ask'], isNull, reason: 'it went, off the call');
      expect(find.byKey(const ValueKey('app-lock-call')), findsOneWidget);
      expect(spoken(tester), containsAll(['Decline', 'Accept']));
      expect(phone.heard, contains('call'), reason: 'the check keeps off its buttons');
      // Whoever picks the phone up for it isn't asked first.
      await phone.tell(const {'do': 'out_of_sight'});
      await phone.tell(const {'do': 'in_sight', 'call': true});
      expect(lock.view['ask'], isNull);
      await tester.tap(find.byIcon(Icons.call_rounded));
      await tester.pump(const Duration(milliseconds: 100));
      expect(guild.asked, contains('call_accept'));
      expect(lock.locked, true, reason: 'answering unlocks nothing');
      expect(find.byType(HomeScreen, skipOffstage: false), findsNothing);
      say(phase('connected'));
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.byIcon(Icons.call_end_rounded));
      await tester.pump(const Duration(milliseconds: 100));
      expect(guild.asked, contains('call_hangup'));
      say(phase('ended'));
      await tester.pump(const Duration(seconds: 6));
      reading.dispose();
      await close(tester);
    });
  });

  testWidgets('its settings: turning it on or off, and a longer wait, ask first', (tester) async {
    start(on: false);
    await tester.pumpWidget(MaterialApp(home: PrivacyPage(lock: lock)));
    SwitchListTile row(String k) => tester.widget(find.byKey(ValueKey('privacy-$k')));
    expect(row('on').value, false);
    expect(find.byKey(const ValueKey('privacy-now')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('privacy-on')));
    await tester.pump();
    expect((lock.view['ask'] as Map)['reason'], 'Turn on App lock');
    expect(row('on').value, false, reason: 'not before the check');
    await phone.answer('no');
    await tester.pump();
    expect((row('on').value, lock.view['ask']), (false, null));
    await tester.tap(find.byKey(const ValueKey('privacy-on')));
    await phone.answer('yes');
    await tester.pumpAndSettle();
    expect((row('on').value, lock.locked), (true, false));
    expect((jsonDecode(File('${dir.path}/privacy.json').readAsStringSync()) as Map)['on'], true);

    // The wait: longer asks, shorter doesn't.
    Future<void> after(String label) async {
      await tester.tap(find.byKey(const ValueKey('privacy-after')));
      await tester.pumpAndSettle();
      await tester.tap(find.text(label).last);
      await tester.pumpAndSettle();
    }

    await after('At once');
    expect((lock.view['after'], lock.view['ask']), (0, null));
    await after('After 1 hour');
    expect((lock.view['after'], (lock.view['ask'] as Map)['reason']), (0, 'Wait longer before sigcord locks'));
    await phone.answer('yes');
    expect(lock.view['after'], 3600);

    // The other two need no check.
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('privacy-hide')));
    await tester.pumpAndSettle();
    expect((row('hide').value, lock.view['block_shots'], lock.view['ask']), (true, true, null));
    await tester.scrollUntilVisible(find.byKey(const ValueKey('privacy-incognito')), 100);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('privacy-incognito')));
    await tester.pumpAndSettle();
    expect((row('incognito').value, lock.view['incognito']), (true, true));
  });

  /// The smallest screen, its text twice as large, over a navigation bar.
  void small(WidgetTester tester) {
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1
      ..padding = const FakeViewPadding(top: 24, bottom: 48)
      ..viewPadding = const FakeViewPadding(top: 24, bottom: 48);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  }

  testWidgets('on a small screen with large text its last row and last choice can be reached', (tester) async {
    small(tester);
    start(after: 300);
    await phone.answer('yes');
    await tester.pumpWidget(MaterialApp(home: PrivacyPage(lock: lock)));
    // Scrolled to by hand, its end is above the navigation bar, and pressed
    // there (a row may be taller than the screen in the tests' wide font).
    Future<void> press(Finder f, Finder scroller) async {
      for (var i = 0; i < 400 && (f.evaluate().isEmpty || tester.getRect(f).bottom > 568 - 48); i++) {
        await tester.drag(scroller, const Offset(0, -60));
        await tester.pump();
      }
      await tester.pumpAndSettle();
      final r = tester.getRect(f);
      expect(r.bottom, lessThanOrEqualTo(568 - 48));
      await tester.tapAt(r.bottomCenter - const Offset(0, 12));
      await tester.pumpAndSettle();
    }

    final page = find.byType(ListView);
    await press(find.byKey(const ValueKey('privacy-after')), page);
    await press(find.text('After 1 hour'), find.byType(BottomSheet));
    expect((lock.view['ask'] as Map)['reason'], 'Wait longer before sigcord locks');
    await phone.answer('yes');
    expect(lock.view['after'], 3600);
    await tester.pumpAndSettle();
    await press(find.byKey(const ValueKey('privacy-incognito')), page);
    expect(lock.view['incognito'], true);
  });

  testWidgets('and so can the lock’s button', (tester) async {
    small(tester);
    start();
    await phone.answer('no');
    await tester.pumpWidget(MaterialApp(builder: (_, child) => AppLockGate(lock: lock, child: child!), home: const SizedBox()));
    final unlock = find.byKey(const ValueKey('app-unlock'));
    await tester.ensureVisible(unlock);
    await tester.pump();
    expect(tester.getRect(unlock).bottom, lessThanOrEqualTo(568 - 48));
    await tester.tap(unlock);
    await tester.pump();
    expect(lock.view['ask'], isNotNull);
    await phone.answer('yes');
    await tester.pumpAndSettle();
    expect(lock.locked, false);
  });

  test('every text field asks for no learning, those of its form too', () {
    const codec = JSONMethodCodec();
    MethodCall through(String method, dynamic args) => codec.decodeMethodCall(IncognitoMessenger.unlearned(codec.encodeMethodCall(MethodCall(method, args))));
    final field = {'inputType': {'name': 'TextInputType.text'}, 'enableIMEPersonalizedLearning': true};
    final set = through('TextInput.setClient', [
      7,
      {
        ...field,
        'fields': [field, field],
      },
    ]).arguments as List;
    expect(set.first, 7);
    final config = set.last as Map;
    expect([config, ...config['fields'] as List].map((c) => (c as Map)['enableIMEPersonalizedLearning']), everyElement(false));
    expect(config['inputType'], field['inputType']);
    expect((through('TextInput.updateConfig', field).arguments as Map)['enableIMEPersonalizedLearning'], false);
    expect(through('TextInput.setEditingState', {'text': 'hi'}).arguments, {'text': 'hi'});
  });

  /// Pressed before it locked, and fetched only now: another app's window,
  /// or the share sheet, would come over the lock.
  test('a file that comes while it’s locked opens after, once', () async {
    start();
    final asked = <String>[];
    for (final ch in ['signal_guilds/files', 'signal_guilds/view_once']) {
      binding.defaultBinaryMessenger.setMockMethodCallHandler(MethodChannel(ch), (c) async {
        asked.add(c.method);
        return c.method == 'open' ? true : null;
      });
      addTearDown(() => binding.defaultBinaryMessenger.setMockMethodCallHandler(MethodChannel(ch), null));
    }
    final done = [NativeFiles.open('/a.png', 'image/png'), NativeFiles.share('/a.png', 'image/png'), ViewOnceNative.playVideo('/v.mp4')];
    await phone.answer('no');
    await pumpEventQueue();
    expect(asked, isEmpty);
    await phone.answer('yes');
    await Future.wait(done);
    expect(asked..sort(), ['open', 'playVideo', 'share']);
    await NativeFiles.share('/b.png', 'image/png');
    expect(asked.length, 4, reason: 'open, at once');
  });

  test('a shake does nothing while it’s locked', () {
    start();
    expect(lock.locked, true);
    expect(ShakeToOpen.instance.whyNot(), anyOf('locked', 'off'));
  });
}
