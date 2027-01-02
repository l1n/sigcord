// +:emoji: and s/old/new typed in a composer, and the emoji suggestions a
// ":" opens: the app hands core the text and what was newest on screen,
// and draws its list. Which text and which message are core's (its
// tests/it/typed_shortcut.rs). The session is a fake.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/emoji_suggest.dart';
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

import 'core_demo.dart';
import 'pump_until.dart';

// A minute ago, whatever day it is: another year's date has the year in it,
// and doesn't fit over a message in the tests' wide letters.
final _at = DateTime.now().millisecondsSinceEpoch - 60000;

Json _msg(String text, {String author = 'ada', int? at}) => {
      'group': 'g1',
      'author': author,
      'author_name': 'Ada',
      'is_me': false,
      'sent_at': at ?? _at,
      'body': text,
      'source': text,
      'spans': [
        {
          'segment': {'t': 'text', 'text': text}
        }
      ],
      'reactions': const <Json>[],
      'attachments': const <Json>[],
      'actions': const <String, dynamic>{},
      'grouped': false,
    };

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  NativeError? refuse;
  /// Core's demo, if what `:query` offers is to be core's own answer.
  CoreDemo? core;
  @override
  Future<Uint8List> bytes(String method, [Map<String, dynamic> params = const {}]) async => core!.bytes(method, params);
  List<Json> shown = [_msg('first'), _msg('second', at: _at + 1000)];
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'messages' || 'thread_messages':
        return shown;
      case 'run_command':
        if (refuse != null) throw refuse!;
        return {'kind': 'acted'};
      case 'mention_candidates':
        return [
          {'kind': 'person', 'aci': 'a0000000-0000-4000-8000-000000000001', 'name': 'Ada', 'detail': '', 'color': null}
        ];
      case 'mention_encode':
        return (params['text'] as String).replaceAll('@Ada', '<@a0000000-0000-4000-8000-000000000001>');
      case 'commands':
        return [
          {'name': 'shrug', 'description': 'A shrug', 'usage': '', 'bot_name': 'Built-in', 'kind': 'chat', 'builtin': true, 'app': ''}
        ];
      case 'emoji_suggestions':
        final c = core;
        if (c != null) return c.call(method, {...params, 'group': c.channel('general')});
        return [
          {
            'label': ':tada:',
            'insert': '🎉 ',
            'picture': {'t': 'emoji', 'text': '🎉', 'files': ['1f389.png']}
          },
        ];
      case 'follow_targets' || 'threads':
        return <dynamic>[];
    }
    return null;
  }

  Iterable<Map<String, dynamic>> sent(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  setUp(() => messenger.setMockMethodCallHandler(
      SystemChannels.platform, (call) async => call.method == 'Clipboard.hasStrings' ? {'value': false} : null));
  tearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
  }

  Future<(_Guild, GuildStore)> open(WidgetTester tester) async {
    tall(tester);
    final g = _Guild();
    final store = GuildStore(g);
    await tester.runAsync(
        () => store.selectChannel(const {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true}));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
    return (g, store);
  }

  String box(WidgetTester tester) => tester.widget<TextField>(find.byType(TextField)).controller!.text;

  testWidgets('+:ta offers what core does; picked and sent, it runs on the newest message seen', (tester) async {
    final (g, _) = await open(tester);
    await tester.enterText(find.byType(TextField), '+:ta');
    await pumpUntil(tester, () => find.byType(EmojiSuggestions).evaluate().isNotEmpty, 'the suggestions');
    expect(g.sent('emoji_suggestions').single, {'group': 'g1', 'query': 'ta'});
    expect(find.text('EMOJI MATCHING :TA'), findsOneWidget);
    await tester.tap(find.text(':tada:'));
    await tester.pump();
    expect(box(tester), '+🎉 ');
    expect(find.byType(EmojiSuggestions), findsNothing);

    await tester.tap(find.byTooltip('Send'));
    await pumpUntil(tester, () => g.sent('run_command').isNotEmpty, 'core to be asked');
    expect(g.sent('run_command').single, {
      'group': 'g1',
      'text': '+🎉 ',
      'confirmed': false,
      'seen': {'author': 'ada', 'sent_at': _at + 1000, 'deleted': false},
    });
    expect(g.sent('start_text'), isEmpty);
    expect(box(tester), isEmpty);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('refused, the text comes back with core’s words; ordinary text and replies go as messages', (tester) async {
    final (g, store) = await open(tester);
    g.refuse = NativeError('no', text: 'Not in it.');
    await tester.enterText(find.byType(TextField), 's/teh/the');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await pumpUntil(tester, () => store.notice != null && box(tester).isNotEmpty, 'the text to come back');
    expect((box(tester), store.notice), ('s/teh/the', 'Not in it.'));

    Future<void> goes(String text) async {
      final before = g.sent('start_text').length;
      await tester.enterText(find.byType(TextField), text);
      await tester.pump();
      await tester.tap(find.byTooltip('Send'));
      await pumpUntil(tester, () => g.sent('start_text').length > before, 'it to go');
      expect(g.sent('start_text').last['text'], text);
    }

    await goes('s/foo');
    store.setReply(g.shown.first);
    await goes('+:tada:');
    expect(g.sent('start_text').last['reply_to'], {'group': 'g1', 'author': 'ada', 'sent_at': _at});
    expect(g.sent('run_command'), hasLength(1));
    await tester.pumpWidget(const SizedBox());
  });

  Future<_Guild> openThread(WidgetTester tester) async {
    tall(tester);
    final g = _Guild();
    final store = GuildStore(g)..serverId = 's';
    final thread = {'id': 't1', 'name': 'Owls', 'group': 'g1', 'root_author': 'ada', 'root_sent_at': _at, 'archived': false, 'can_manage': false};
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: thread)));
    await pumpUntil(tester, () => find.textContaining('second', findRichText: true).evaluate().isNotEmpty, 'the thread');
    return g;
  }

  testWidgets('a thread’s composer says which thread, and what was newest in it', (tester) async {
    final g = await openThread(tester);
    await tester.enterText(find.byType(TextField), 's/a/b ');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await pumpUntil(tester, () => g.sent('run_command').isNotEmpty, 'core to be asked');
    expect(g.sent('run_command').single, {
      'group': 'g1',
      'thread': {'server': 's', 'id': 't1'},
      'text': 's/a/b ',
      'confirmed': false,
      'seen': {'author': 'ada', 'sent_at': _at + 1000, 'deleted': false},
    });
    expect(g.sent('start_in_thread'), isEmpty);
    await tester.pumpWidget(const SizedBox());
  });

  // Ordinary words that happen to have the shape: refused, nothing is lost.
  for (final inThread in [false, true]) {
    testWidgets('s/he/they refused in a ${inThread ? 'thread' : 'channel'} leaves what was typed', (tester) async {
      final g = inThread ? await openThread(tester) : (await open(tester)).$1;
      g.refuse = NativeError('no', text: 'Not in it.');
      await tester.enterText(find.byType(TextField), 's/he/they, whichever');
      await tester.pump();
      await tester.tap(find.byTooltip('Send'));
      await pumpUntil(tester, () => g.sent('run_command').isNotEmpty && box(tester).isNotEmpty, 'the refusal');
      await tester.pump();
      expect(box(tester), 's/he/they, whichever');
      expect([...g.sent('start_text'), ...g.sent('start_in_thread')], isEmpty);
      await tester.pumpWidget(const SizedBox());
    });
  }

  testWidgets('a thread’s composer has the lists the channel’s has', (tester) async {
    final g = await openThread(tester);
    final field = find.byType(TextField);
    await tester.enterText(field, '+:ta');
    await pumpUntil(tester, () => find.byType(EmojiSuggestions).evaluate().isNotEmpty, 'the emoji');
    await tester.tap(find.text(':tada:'));
    await tester.pump();
    expect(box(tester), '+\u{1F389} ');

    await tester.enterText(field, '/shr');
    await pumpUntil(tester, () => find.text('/shrug').evaluate().isNotEmpty, 'the commands');
    expect(g.sent('commands').last, containsPair('in_thread', true));
    await tester.tap(find.text('/shrug'));
    await tester.pump();
    expect(box(tester), '/shrug ');

    await tester.enterText(field, 'hi @Ad');
    await pumpUntil(tester, () => find.byType(ListTile).evaluate().isNotEmpty, 'whom to mention');
    await tester.tap(find.byType(ListTile));
    await tester.pump();
    expect(box(tester), 'hi @Ada ');
    await tester.tap(find.byTooltip('Send'));
    await pumpUntil(tester, () => g.sent('start_in_thread').isNotEmpty, 'it to go');
    expect(g.sent('start_in_thread').single['text'], 'hi <@a0000000-0000-4000-8000-000000000001> ', reason: 'core drops what trails');
    await tester.pumpWidget(const SizedBox());
  });

  // The list at rest above the box with the keyboard up, on a small phone,
  // in a channel and a thread. SG_PICTURES=folder (SG_PICTURES_FONT=a font
  // file, for real letters) saves what's drawn, to look at.
  setUpAll(() async {
    final font = Platform.environment['SG_PICTURES_FONT'];
    if (font == null) return;
    await (FontLoader('Roboto')..addFont(Future.value(ByteData.sublistView(File(font).readAsBytesSync())))).load();
  });

  // Night Owls, with an owl that moves beside its own.
  late CoreDemo core;
  setUpAll(() async {
    core = CoreDemo.start();
    final frames = <Uint8List>[];
    for (final y in [20.0, 44.0]) {
      final rec = ui.PictureRecorder();
      Canvas(rec).drawCircle(Offset(32, y), 18, Paint()..color = const Color(0xFFB57EDC));
      final png = await (await rec.endRecording().toImage(64, 64)).toByteData(format: ui.ImageByteFormat.png);
      frames.add(png!.buffer.asUint8List());
    }
    core.call('upload_emoji', {
      'server': core.server,
      'emoji': [
        {'name': 'owl_dance', 'image': base64Encode(apng(frames)), 'fallback': '\u{1F989}'}
      ]
    });
  });
  tearDownAll(() => core.stop());

  for (final theme in ['ash', 'light']) {
    for (final inThread in [false, true]) {
      for (final typed in [':fi', '+:owl']) {
        final where = inThread ? 'thread' : 'channel';
        testWidgets('$theme, $where, $typed: the list fits between the messages and the box', (tester) async {
          Appearance.instance.choose(theme);
          addTearDown(() => Appearance.instance.load(null));
          tester.view.physicalSize = const Size(720, 1280);
          tester.view.devicePixelRatio = 2;
          tester.view.viewInsets = const FakeViewPadding(bottom: 560);
          addTearDown(tester.view.reset);
          final g = _Guild()..core = core;
          final store = GuildStore(g)..serverId = inThread ? 's' : null;
          if (!inThread) {
            await tester.runAsync(
                () => store.selectChannel(const {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true}));
          }
          final thread = {'id': 't1', 'name': 'Owls', 'group': 'g1', 'root_author': 'ada', 'root_sent_at': _at, 'archived': false, 'can_manage': false};
          await tester.pumpWidget(MaterialApp(
            debugShowCheckedModeBanner: false,
            theme: buildTheme(theme == 'light' ? lightPalette : ashPalette),
            home: RepaintBoundary(
              key: const ValueKey('picture'),
              child: inThread
                  ? ThreadScreen(store: store, thread: thread)
                  : Scaffold(
                      appBar: AppBar(title: const Text('general')),
                      body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
            ),
          ));
          await pumpUntil(tester, () => find.textContaining('second', findRichText: true).evaluate().isNotEmpty, 'the messages');
          await tester.enterText(find.byType(TextField), typed);
          await pumpUntil(tester, () => find.byType(EmojiSuggestions).evaluate().isNotEmpty, 'the list');
          await tester.pump();
          expect(tester.takeException(), isNull);
          final (list, field) = (tester.getRect(find.byType(EmojiSuggestions)), tester.getRect(find.byType(TextField)));
          expect(list.bottom, lessThanOrEqualTo(field.top));
          expect(field.bottom, lessThanOrEqualTo(640 - 280), reason: 'above the keyboard');
          expect(list.top, greaterThan(56 + 60), reason: 'the newest message is still in view');
          // Core's own list, in core's order, and what it starts with.
          final offered = [
            for (final e in core.call('emoji_suggestions', {'group': core.channel('general'), 'query': typed.split(':').last}) as List) e['label']
          ];
          final drawn = [
            for (final e in find.descendant(of: find.byType(ListTile), matching: find.byType(Text)).evaluate()) (e.widget as Text).data
          ];
          expect(drawn, isNotEmpty);
          expect(drawn, offered.take(drawn.length));
          expect(find.text(offered.first as String).hitTestable(), findsOneWidget);
          if (typed == ':fi') {
            expect(offered, contains(':fire:'));
            expect(offered, everyElement(startsWith(':fi')));
          } else {
            expect(offered.take(3), [':owl_eyes:', ':owl_dance:', ':owl:']);
          }

          // Every row's picture is drawn, the moving one's too: its first frame
          // comes with a pump, so waiting for it in runAsync alone never ends.
          bool pictured(Element tile) => find
              .descendant(of: find.byWidget(tile.widget), matching: find.byType(RawImage))
              .evaluate()
              .any((e) => (e.widget as RawImage).image != null);
          await pumpUntil(tester, () => find.byType(ListTile).evaluate().every(pictured), "the emoji's pictures");

          final dir = Platform.environment['SG_PICTURES'];
          if (dir != null) {
            await tester.runAsync(() async {
              final b = tester.renderObject<RenderRepaintBoundary>(find.byKey(const ValueKey('picture')));
              final png = await (await b.toImage(pixelRatio: 2)).toByteData(format: ui.ImageByteFormat.png);
              File('$dir/emoji-list-$where-${typed.replaceAll(RegExp('[^a-z]'), '')}-$theme.png').writeAsBytesSync(png!.buffer.asUint8List());
            });
          }
          await tester.pumpWidget(const SizedBox());
        });
      }
    }
  }
}
