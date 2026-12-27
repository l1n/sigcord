// Enter in the message boxes (lib/enter_key.dart): the on-screen
// keyboard's starts a new line, in a new message and an edit, in a chat
// and a thread, unless "Enter key sends" is on; a hardware keyboard's
// sends, or picks from an open list, New Post's message's too. And several lines go out, and into an edit, as they are. The
// session is a fake; the lists' rules and the words are core's.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji_suggest.dart';
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/forum.dart' show showNewPost;
import 'package:signal_guilds/messages.dart' show ChannelView, MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/suggestion_box.dart';
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

import 'pump_until.dart';

const _at = 1790000000000;
const _ada = 'a0000000-0000-4000-8000-000000000001';
const _source = '  Plan for <@$_ada>:\n\n- **eggs**\n    - milk\n```\nlet x;\n```\nend';
const _boxed = '  Plan for @Ada:\n\n- **eggs**\n    - milk\n```\nlet x;\n```\nend';

final _mine = <String, dynamic>{
  'group': 'g1',
  'author': 'me',
  'author_name': 'You',
  'is_me': true,
  'sent_at': _at,
  'body': 'Plan',
  'source': _source,
  'spans': [
    {
      'segment': {'t': 'text', 'text': 'Plan for '}
    },
    {
      'segment': {'t': 'text', 'text': '@Ada'},
      'mention': _ada
    },
  ],
  'reactions': const <Json>[],
  'attachments': const <Json>[],
  'actions': const <String, dynamic>{'can_edit': true},
  'grouped': false,
};

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  bool enterSends = false;
  final _changes = StreamController<Json>.broadcast();
  @override
  Stream<Json> get changes => _changes.stream;

  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'enter_sends':
        return enterSends;
      case 'messages' || 'thread_messages':
        return [_mine];
      case 'mention_candidates':
        return [
          {'kind': 'person', 'aci': _ada, 'name': 'Ada', 'detail': '', 'color': null},
          {'kind': 'role', 'name': 'Admins', 'detail': '', 'color': null},
        ];
      case 'mention_encode':
        return (params['text'] as String).replaceAll('@Ada', '<@$_ada>');
      case 'emoji_suggestions':
        return [
          {
            'label': ':tada:',
            'insert': '🎉 ',
            'picture': {'t': 'emoji', 'text': '🎉', 'files': ['1f389.png']}
          },
        ];
      case 'follow_targets' || 'threads' || 'commands':
        return <dynamic>[];
    }
    return null;
  }

  Iterable<Json> sent(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);
}

void main() {
  final messenger = TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  setUp(() => messenger.setMockMethodCallHandler(
      SystemChannels.platform, (call) async => call.method == 'Clipboard.hasStrings' ? {'value': false} : null));
  tearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

  final field = find.byType(TextField);
  String box(WidgetTester tester) => tester.widget<TextField>(field).controller!.text;

  for (final inThread in [false, true]) {
    final where = inThread ? 'a thread' : 'a chat';
    final goes = inThread ? 'start_in_thread' : 'start_text';

    Future<_Guild> open(WidgetTester tester, {bool enterSends = false}) async {
      tester.view.physicalSize = const Size(1080, 2400);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      final g = _Guild()..enterSends = enterSends;
      final store = GuildStore(g)..me = 'me';
      if (inThread) store.serverId = 's';
      const thread = {'id': 't1', 'name': 'Owls', 'group': 'g1', 'root_author': 'me', 'root_sent_at': _at, 'archived': false, 'can_manage': false};
      if (!inThread) {
        await tester.runAsync(
            () => store.selectChannel(const {'group': 'g1', 'name': 'Ada', 'kind': 'dm', 'can_send': true, 'joined': true}));
      }
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: ListenableBuilder(
            listenable: store,
            builder: (_, __) => inThread ? ThreadScreen(store: store, thread: thread) : Scaffold(body: ChannelView(store: store))),
      ));
      await pumpUntil(tester, () => find.byType(MessageTile).evaluate().isNotEmpty, 'the messages');
      addTearDown(() => tester.pumpWidget(const SizedBox()));
      return g;
    }

    Future<void> edit(WidgetTester tester) async {
      tester.widget<MessageTile>(find.byType(MessageTile)).onEdit!(_mine);
      await tester.pump();
      expect(find.byTooltip('Save edit'), findsOneWidget);
      await tester.showKeyboard(field);
    }

    /// What the keyboard was told its Enter does.
    Object? enter(WidgetTester tester) => tester.testTextInput.setClientArgs!['inputAction'];

    testWidgets('$where: Enter starts a line, Send sends all of them', (tester) async {
      final g = await open(tester);
      await tester.showKeyboard(field);
      expect(enter(tester), 'TextInputAction.newline');
      expect((tester.testTextInput.setClientArgs!['inputType'] as Map)['name'], 'TextInputType.multiline');
      expect(tester.testTextInput.setClientArgs!['textCapitalization'], 'TextCapitalization.sentences');
      const typed = '    one\n\n  two\n- three';
      await tester.enterText(field, typed);
      await tester.testTextInput.receiveAction(TextInputAction.newline);
      await tester.pump();
      expect((box(tester), g.sent(goes).length), (typed, 0));
      await tester.tap(find.byTooltip('Send'));
      await pumpUntil(tester, () => g.sent(goes).isNotEmpty, 'it to go');
      expect(g.sent(goes).single['text'], typed);
    });

    testWidgets('$where: an edit has every line, and saves every line', (tester) async {
      final g = await open(tester);
      await edit(tester);
      expect(enter(tester), 'TextInputAction.newline');
      expect(box(tester), _boxed);
      // Saved unchanged, nothing is sent.
      await tester.tap(find.byTooltip('Save edit'));
      await tester.pumpAndSettle();
      expect(g.sent('edit'), isEmpty);

      await edit(tester);
      await tester.enterText(field, '$_boxed\n\n  and more');
      await tester.pump();
      await tester.tap(find.byTooltip('Save edit'));
      await pumpUntil(tester, () => g.sent('edit').isNotEmpty, 'the edit');
      expect(g.sent('edit').single, {'group': 'g1', 'sent_at': _at, 'text': '$_source\n\n  and more'});
      await tester.pumpAndSettle();
    });

    testWidgets('$where: with “Enter key sends”, it does, and the keyboard stays', (tester) async {
      final g = await open(tester, enterSends: true);
      await tester.showKeyboard(field);
      expect(enter(tester), 'TextInputAction.send');
      await tester.enterText(field, 'one\ntwo');
      await tester.testTextInput.receiveAction(TextInputAction.send);
      await pumpUntil(tester, () => g.sent(goes).isNotEmpty, 'it to go');
      expect(g.sent(goes).single['text'], 'one\ntwo');
      await tester.pumpAndSettle();
      expect(tester.testTextInput.isVisible, isTrue);

      await edit(tester);
      await tester.enterText(field, 'less');
      await tester.testTextInput.receiveAction(TextInputAction.send);
      await pumpUntil(tester, () => g.sent('edit').isNotEmpty, 'the edit');
      await tester.pumpAndSettle();
    });

    testWidgets('$where: a hardware keyboard’s Enter sends, not with Shift', (tester) async {
      final g = await open(tester);
      await tester.showKeyboard(field);
      await tester.enterText(field, 'one');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      expect(await tester.sendKeyEvent(LogicalKeyboardKey.enter), isFalse, reason: 'left to the box');
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.pump();
      expect(g.sent(goes), isEmpty);
      expect(await tester.sendKeyEvent(LogicalKeyboardKey.enter), isTrue);
      await pumpUntil(tester, () => g.sent(goes).isNotEmpty, 'it to go');

      await edit(tester);
      await tester.enterText(field, 'changed');
      expect(await tester.sendKeyEvent(LogicalKeyboardKey.numpadEnter), isTrue);
      await pumpUntil(tester, () => g.sent('edit').isNotEmpty, 'the edit');
      await tester.pumpAndSettle();
    });

    testWidgets('$where: the lists open and pick on a later line', (tester) async {
      await open(tester);
      await tester.enterText(field, 'one\n@Ad');
      await pumpUntil(tester, () => find.widgetWithText(ListTile, 'Ada').evaluate().isNotEmpty, 'whom to mention');
      await tester.tap(find.widgetWithText(ListTile, 'Ada'));
      await tester.pump();
      expect(box(tester), 'one\n@Ada ');

      await tester.enterText(field, 'one\n@Ada \n:ta');
      await pumpUntil(tester, () => find.byType(EmojiSuggestions).evaluate().isNotEmpty, 'the emoji');
      await tester.tap(find.text(':tada:'));
      await tester.pump();
      expect(box(tester), 'one\n@Ada \n🎉 ');

      // In the middle: only what was typed there goes.
      tester.testTextInput
          .updateEditingValue(const TextEditingValue(text: 'one\n:ta\n\nlast', selection: TextSelection.collapsed(offset: 7)));
      await pumpUntil(tester, () => find.byType(EmojiSuggestions).evaluate().isNotEmpty, 'the emoji');
      await tester.tap(find.text(':tada:'));
      await tester.pump();
      expect(box(tester), 'one\n🎉 \n\nlast');
    });

    testWidgets('$where: a hardware keyboard drives an open list', (tester) async {
      final g = await open(tester);
      final offered = find.byType(SuggestionBox);
      int? lit() => tester.widget<SuggestionBox>(offered).selected;
      Future<void> key(LogicalKeyboardKey k) async {
        expect(await tester.sendKeyEvent(k), isTrue, reason: 'the list’s');
        await tester.pump();
      }

      await tester.enterText(field, '@Ad');
      await pumpUntil(tester, () => offered.evaluate().isNotEmpty, 'whom to mention');
      expect(lit(), isNull, reason: 'nothing to move it with yet');
      await key(LogicalKeyboardKey.arrowUp);
      expect(lit(), 1, reason: 'round to the last');
      await key(LogicalKeyboardKey.arrowDown);
      expect(lit(), 0);
      await key(LogicalKeyboardKey.enter);
      expect((box(tester), offered.evaluate().length), ('@Ada ', 0));

      await tester.enterText(field, '@Ada @Ad');
      await pumpUntil(tester, () => offered.evaluate().isNotEmpty, 'whom to mention');
      await key(LogicalKeyboardKey.arrowDown);
      await key(LogicalKeyboardKey.tab);
      expect(box(tester), '@Ada @Admins ');

      await tester.enterText(field, 'hi :ta');
      await pumpUntil(tester, () => offered.evaluate().isNotEmpty, 'the emoji');
      await key(LogicalKeyboardKey.escape);
      expect((box(tester), offered.evaluate().length), ('hi :ta', 0));
      expect(g.sent(goes), isEmpty);
      await key(LogicalKeyboardKey.enter);
      await pumpUntil(tester, () => g.sent(goes).isNotEmpty, 'it to go, its list closed');
      expect(g.sent(goes).single['text'], 'hi :ta');
      await tester.pumpAndSettle();
    });
  }

  testWidgets('New Post’s message has the lists, and sends whom it mentions', (tester) async {
    final g = _Guild();
    final store = GuildStore(g)
      ..me = 'me'
      ..channel = const {'group': 'g1', 'name': 'help', 'kind': 'forum', 'can_send': true};
    await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Builder(builder: (c) => TextButton(onPressed: () => showNewPost(c, store), child: const Text('go')))));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    await tester.enterText(field.first, 'Eggs');
    await tester.enterText(field.last, '/a');
    await tester.pump();
    expect(g.sent('commands'), isEmpty, reason: 'a post starts with a message');
    await tester.enterText(field.last, 'ask @Ad');
    await pumpUntil(tester, () => find.byType(SuggestionBox).evaluate().isNotEmpty, 'whom to mention');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(tester.widget<TextField>(field.last).controller!.text, 'ask @Ada ');
    await tester.tap(find.byType(FilledButton));
    await pumpUntil(tester, () => g.sent('start_post').isNotEmpty, 'the post');
    expect(g.sent('start_post').single['body'], 'ask <@$_ada>');
    await tester.pumpAndSettle();
  });

  group('which Enter', () {
    KeyEventResult press(KeyEvent e, {bool sends = false, TextRange composing = TextRange.empty, void Function()? send}) {
      final text = TextEditingController.fromValue(TextEditingValue(text: 'にほん', composing: composing));
      final key = EnterKey((_, [__ = const {}]) async => null, () {});
      if (sends) key.setSends(true);
      return key.keys(text, send ?? () {})(FocusNode(), e);
    }

    KeyDownEvent down(PhysicalKeyboardKey at) =>
        KeyDownEvent(physicalKey: at, logicalKey: LogicalKeyboardKey.enter, timeStamp: Duration.zero);
    final real = down(PhysicalKeyboardKey.enter);
    // An Android keyboard's sendKeyChar('\n'): scan code 0, so the plane alone.
    final onScreen = down(const PhysicalKeyboardKey(0x1100000000));

    testWidgets('an on-screen keyboard’s key is the box’s, unless Enter sends', (tester) async {
      expect(press(onScreen), KeyEventResult.ignored);
      expect(press(onScreen, sends: true), KeyEventResult.handled);
      expect(press(real), KeyEventResult.handled);
    });

    testWidgets('held down, it sends once', (tester) async {
      var n = 0;
      press(real, send: () => n++);
      final held = KeyRepeatEvent(physicalKey: real.physicalKey, logicalKey: real.logicalKey, timeStamp: Duration.zero);
      expect(press(held, send: () => n++), KeyEventResult.handled);
      expect(n, 1);
    });

    testWidgets('on iOS, the one that takes an input method’s text is the input method’s', (tester) async {
      const word = TextRange(start: 0, end: 3);
      expect(press(real, composing: word), KeyEventResult.ignored);
      expect(press(real, composing: word, sends: true), KeyEventResult.ignored);
      expect(press(real), KeyEventResult.handled);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
  });

  testWidgets('Settings has the switch, off at first', (tester) async {
    final g = _Guild();
    final store = GuildStore(g);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: EnterSendsTile(store: store))));
    await tester.pump();
    expect(find.text('Enter key sends'), findsOneWidget);
    expect(tester.widget<Switch>(find.byType(Switch)).value, isFalse);
    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(find.byType(Switch)).value, isTrue);
    expect(g.sent('set_enter_sends').single, {'on': true});
    expect(store.enterKey.action, TextInputAction.send);
  });
}
