// Our message with a file on its way (sending.dart; DESIGN.md, Sending
// files), on a real message tile: it shows at once, faded, "Preparing…"
// with ✕ while its file is copied; the core's 'upload' changes move the
// ring; a failure offers Retry and
// Delete; and when it's sent the tile is the same height and its picture
// doesn't blink out while the sent copy loads. A text alone is faded with
// no strip, and gets the failure's line only if it fails. The native
// library isn't loaded under `flutter test`, so the store and the core are
// fakes.
import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show Uint8List;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show AttachmentView;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/rich.dart' show MessageText;
import 'package:signal_guilds/sending.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'sending_words.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  final calls = <String>[];
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add('$method ${params['group']} ${params['sent_at']}');
    return null;
  }
}

/// The core as a notification's reply sees it: start_text, then
/// send_outcome (apart).
class _ReplyGuild extends Fake implements Guild {
  _ReplyGuild({this.refuse, this.fail});
  final NativeError? refuse;
  final NativeError? fail;
  final log = <String>[];
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    log.add('$method ${params['group']} ${params['text']}');
    if (refuse != null) throw refuse!;
    return 42;
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) async {
    log.add('$method ${params['group']} ${params['sent_at']} apart');
    if (fail != null) throw fail!;
    return 'sent';
  }
}

class _Store extends Fake implements GuildStore {
  /// Bytes by attachment id; an id not here never finishes loading.
  final bytes = <String, Uint8List>{};
  final _loads = <String, Future<Uint8List?>>{};

  @override
  final Guild guild = _Guild();
  @override
  Json? channel = {'group': 'g', 'kind': 'dm', 'can_react': true, 'can_send': true};
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => true;
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> attachmentsOf(Json msg) => ((msg['attachments'] as List?) ?? const []).cast<Json>();
  @override
  Future<Uint8List?> attachmentBytes(Json a) => _loads.putIfAbsent(a['id'] as String, () {
        // Made here, in the test's zone, as the real store caches them.
        final b = bytes[a['id']];
        return b == null ? Completer<Uint8List?>().future : Future.value(b);
      });
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  bool can(String p) => false;
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }
}

const _at = 1765800000000;

Json _picture(String id) => {'id': id, 'content_type': 'image/png', 'file_name': 'sky.png', 'size': 5000, 'width': 600, 'height': 300, 'kind': 'picture'};

Json _file(String id) => {'id': id, 'content_type': 'application/pdf', 'file_name': 'the-garden-plan-for-spring.pdf', 'size': 5000, 'kind': 'file'};

Json _state(String stage, {int done = 0, bool measured = true, bool cancel = true, String? error}) => withWords({
      'stage': stage,
      'done': done,
      'total': 5000,
      'measured': measured,
      'can_cancel': cancel,
      if (error != null) 'error': error,
    });

Json _msg({Json? sending, List<Json>? attachments, bool viewOnce = false, String? text}) => {
      'group': 'g',
      'author': 'me',
      'author_name': 'Me',
      'author_color': null,
      'is_me': true,
      'sent_at': _at,
      'spans': [
        if (text != null)
          {
            'segment': {'t': 'text', 'text': text}
          }
      ],
      'reactions': const <Json>[],
      'view_once': viewOnce,
      'attachments': attachments ?? [_file('sending:$_at:0')],
      if (sending != null) 'sending': sending,
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Store store;

  setUp(() {
    store = _Store();
    store.bytes['sending:$_at:0'] = _png;
    Uploads.clear();
  });

  Future<void> show(WidgetTester tester, Json msg) async {
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg, grouped: false)])),
    ));
    await tester.pump();
  }

  CircularProgressIndicator ring(WidgetTester tester) => tester.widget(find.byKey(const ValueKey('send-progress')));
  List<String> calls() => (store.guild as _Guild).calls;
  double faded(WidgetTester tester) =>
      tester.widget<Opacity>(find.ancestor(of: find.byType(AttachmentView), matching: find.byType(Opacity)).first).opacity;

  testWidgets('it shows at once, faded, Preparing… with a spinner and ✕, and holds still', (tester) async {
    // Its file still being copied into the outbox (or read and encrypted).
    await show(tester, _msg(sending: _state('preparing')));
    expect(find.text('Preparing…'), findsOneWidget);
    expect(ring(tester).value, isNull, reason: 'nothing to count yet: a spinner');
    expect(find.byKey(const ValueKey('send-cancel')), findsOneWidget);
    expect(faded(tester), 0.6);
    // No actions sheet or double-tap reaction for what isn't sent yet.
    final tile = tester.widget<InkWell>(find.descendant(of: find.byType(MessageTile), matching: find.byType(InkWell)).first);
    expect(tile.onLongPress, isNull);
  });

  testWidgets('upload changes move the ring, and ✕ cancels', (tester) async {
    await show(tester, _msg(sending: _state('preparing')));
    for (final done in [1000, 2100]) {
      Uploads.apply({'type': 'upload', 'group': 'g', 'sent_at': _at, 'sending': _state('uploading', done: done)});
      await tester.pump();
    }
    // Core's words and sizes (SendingView's JSON).
    expect(find.text('Sending… 42% · 2.1 KB of 5 KB'), findsOneWidget);
    expect(ring(tester).value, closeTo(0.42, 0.001));

    // A backend that can't count bytes: a spinner and no figure.
    Uploads.apply({'type': 'upload', 'group': 'g', 'sent_at': _at, 'sending': _state('uploading', done: 1, measured: false)});
    await tester.pump();
    expect(find.text('Sending…'), findsOneWidget);
    expect(ring(tester).value, isNull);

    await tester.tap(find.byKey(const ValueKey('send-cancel')));
    await tester.pump();
    expect(calls(), ['cancel_send g $_at']);

    // Past the point of no return: no ✕.
    Uploads.apply({'type': 'upload', 'group': 'g', 'sent_at': _at, 'sending': _state('sending', done: 5000, cancel: false)});
    await tester.pump();
    expect(find.byKey(const ValueKey('send-cancel')), findsNothing);
  });

  testWidgets('a failure offers Retry and Delete', (tester) async {
    await show(tester, _msg(sending: _state('uploading', done: 2100)));
    Uploads.apply({
      'type': 'upload',
      'group': 'g',
      'sent_at': _at,
      'sending': _state('failed', done: 2100, cancel: false, error: 'the upload stopped: connection lost'),
    });
    await tester.pump();
    expect(find.text('Couldn\'t send'), findsOneWidget);
    expect(find.byKey(const ValueKey('send-progress')), findsNothing);
    expect(find.byKey(const ValueKey('send-cancel')), findsNothing);
    expect(find.byTooltip('Couldn\'t send: the upload stopped: connection lost'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await tester.tap(find.text('Delete'));
    await tester.pump();
    expect(calls(), ['retry_send g $_at', 'discard_send g $_at']);
  });

  testWidgets('over a small file the buttons are icons, and nothing overflows', (tester) async {
    Future<void> strip(Json s, double width) => tester.pumpWidget(MaterialApp(
          theme: buildTheme(),
          home: Scaffold(body: Center(child: SizedBox(width: width, child: SendingStrip(s: s, actions: const SendingActions())))),
        ));
    await strip(_state('failed', cancel: false, error: 'no network'), 128);
    expect(find.byTooltip('Retry'), findsOneWidget);
    expect(find.byTooltip('Delete'), findsOneWidget);
    expect(find.text('Couldn\'t send'), findsNothing, reason: 'the icon says it, its tooltip why');
    expect(find.byTooltip('Couldn\'t send: no network'), findsOneWidget);
    await strip(_state('uploading', done: 2100), 128);
    expect(find.text('42%'), findsOneWidget, reason: 'the ring says it’s sending; no room for more');
    await strip(_state('preparing'), 128);
    expect(find.text('Preparing…'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('view-once has no file to cover: a line instead', (tester) async {
    await show(tester, _msg(viewOnce: true, attachments: const [], sending: _state('preparing')));
    expect(find.text('Preparing…'), findsOneWidget);
    expect(find.byKey(const ValueKey('send-cancel')), findsOneWidget);
  });

  testWidgets('sent: the strip goes, the size stays, and the picture never blinks', (tester) async {
    await show(tester, _msg(attachments: [_picture('sending:$_at:0')], sending: _state('uploading', done: 4000)));
    final before = tester.getSize(find.byType(MessageTile));
    expect(find.byType(Image), findsOneWidget);

    // The sent copy has the real id; its bytes are still on their way.
    await show(tester, _msg(attachments: [_picture('real-1')]));
    expect(find.textContaining('Sending'), findsNothing);
    expect(find.byKey(const ValueKey('send-cancel')), findsNothing);
    expect(faded(tester), 1.0);
    expect(find.byType(Image), findsOneWidget, reason: 'the picture we had stays until the sent copy loads');
    expect(find.byType(CircularProgressIndicator), findsNothing, reason: 'no loading placeholder in between');
    expect(tester.getSize(find.byType(MessageTile)), before);
  });

  double textFade(WidgetTester tester) =>
      tester.widget<Opacity>(find.ancestor(of: find.byType(MessageText), matching: find.byType(Opacity)).first).opacity;
  Json text({Json? sending}) => _msg(text: 'on my way, five minutes', attachments: const [], sending: sending);

  testWidgets('a text on its way: faded, with no strip, and the same height once sent', (tester) async {
    await show(tester, text(sending: _state('preparing')));
    expect(find.textContaining('on my way', findRichText: true), findsOneWidget);
    expect(textFade(tester), 0.5);
    expect(find.textContaining('Sending'), findsNothing, reason: 'a strip on every message would flash');
    expect(find.byKey(const ValueKey('send-progress')), findsNothing);
    expect(find.byKey(const ValueKey('send-cancel')), findsNothing);
    expect(find.text('Retry'), findsNothing);
    // No actions sheet (edit, react, reply) for what isn't sent yet.
    final tile = tester.widget<InkWell>(find.descendant(of: find.byType(MessageTile), matching: find.byType(InkWell)).first);
    expect(tile.onLongPress, isNull);
    final before = tester.getSize(find.byType(MessageTile));

    // Past the point of no return: still only the fade.
    Uploads.apply({'type': 'upload', 'group': 'g', 'sent_at': _at, 'sending': _state('sending', cancel: false)});
    await tester.pump();
    expect(find.textContaining('Sending'), findsNothing);
    expect(tester.getSize(find.byType(MessageTile)), before);

    await show(tester, text());
    expect(textFade(tester), 1.0);
    expect(tester.getSize(find.byType(MessageTile)), before, reason: 'the chat doesn’t move when it’s sent');
    final sent = tester.widget<InkWell>(find.descendant(of: find.byType(MessageTile), matching: find.byType(InkWell)).first);
    expect(sent.onLongPress, isNotNull, reason: 'sent, its actions are back');
  });

  testWidgets('a text that fails: Couldn’t send, why, Retry and Delete', (tester) async {
    await show(tester, text(sending: _state('preparing')));
    Uploads.apply({
      'type': 'upload',
      'group': 'g',
      'sent_at': _at,
      'sending': _state('failed', cancel: false, error: 'couldn’t reach Signal: connection lost'),
    });
    await tester.pump();
    expect(find.text('Couldn\'t send'), findsOneWidget);
    expect(find.byTooltip('Couldn\'t send: couldn’t reach Signal: connection lost'), findsOneWidget);
    expect(find.byKey(const ValueKey('send-progress')), findsNothing);
    expect(textFade(tester), 0.5, reason: 'nobody has it');
    await tester.tap(find.text('Retry'));
    await tester.tap(find.text('Delete'));
    await tester.pump();
    expect(calls(), ['retry_send g $_at', 'discard_send g $_at']);

    // A failure the view already had (the chat reopened) shows the same.
    Uploads.clear();
    await show(tester, text(sending: _state('failed', cancel: false, error: 'no network')));
    expect(find.text('Couldn\'t send'), findsOneWidget);
    expect(find.byTooltip('Couldn\'t send: no network'), findsOneWidget);
  });

  testWidgets('the strip is over the file, not under it: sent, the row is the same height', (tester) async {
    await show(tester, _msg(sending: _state('uploading', done: 2100)));
    expect(find.byKey(const ValueKey('send-progress')), findsOneWidget);
    final before = tester.getSize(find.byType(MessageTile));
    await show(tester, _msg(attachments: [_file('real-1')]));
    expect(find.byKey(const ValueKey('send-progress')), findsNothing);
    expect(tester.getSize(find.byType(MessageTile)), before);
  });

  testWidgets('its file gone before it was copied: Delete only', (tester) async {
    // The app closed mid-copy and the picked file has gone since.
    await show(tester, _msg(sending: withWords({..._state('failed', cancel: false, error: 'The file is no longer available'), 'file_gone': true})));
    expect(find.text('Couldn\'t send'), findsOneWidget);
    expect(find.byTooltip('Couldn\'t send: The file is no longer available'), findsOneWidget);
    expect(find.text('Retry'), findsNothing, reason: 'it could only fail again');
    await tester.tap(find.text('Delete'));
    await tester.pump();
    expect(calls(), ['discard_send g $_at']);
  });

  testWidgets('one kept from before a restart shows failed, with Retry', (tester) async {
    await show(tester, text(sending: _state('failed', cancel: false, error: 'Not sent before the app closed')));
    expect(find.text('Couldn\'t send'), findsOneWidget);
    expect(find.byTooltip('Couldn\'t send: Not sent before the app closed'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await tester.pump();
    expect(calls(), ['retry_send g $_at']);
  });

  testWidgets('a GIF’s badge moves to the top while the strip covers its foot', (tester) async {
    // A small one, as GIFs often are: shown 128 across.
    Json gif(String id) => {..._picture(id), 'gif': true, 'width': 32, 'height': 32};
    final strip = find.byType(SendingStrip);
    final badge = find.text('GIF');
    await show(tester, _msg(attachments: [gif('sending:$_at:0')], sending: _state('uploading', done: 2100)));
    expect(strip, findsOneWidget);
    expect(badge, findsOneWidget);
    expect(tester.getRect(badge).bottom, lessThan(tester.getRect(strip).top), reason: 'not under the ring');
    final failed = _msg(attachments: [gif('sending:$_at:0')], sending: _state('failed', cancel: false, error: 'no network'));
    await show(tester, failed);
    expect(tester.getRect(badge).bottom, lessThan(tester.getRect(strip).top), reason: 'nor under Retry');

    // Sent: back in its corner at the foot.
    store.bytes['real-1'] = _png;
    await show(tester, _msg(attachments: [gif('real-1')]));
    await tester.pump();
    expect(strip, findsNothing);
    final image = tester.getRect(find.byType(Image));
    expect(tester.getRect(badge).bottom, greaterThan(image.center.dy), reason: 'bottom left, as Signal shows it');
  });

  testWidgets('a GIF too low or too narrow for its badge has none (core’s rule, the computer’s too)', (tester) async {
    for (final (w, h, there) in [(300, 24, false), (300, 200, true), (20, 300, false)]) {
      store.bytes['g$w-$h'] = _png;
      await show(tester, _msg(attachments: [{..._picture('g$w-$h'), 'gif': true, 'width': w, 'height': h}]));
      await tester.pump();
      expect(find.byType(Image), findsOneWidget);
      expect(find.text('GIF'), there ? findsOneWidget : findsNothing, reason: '$w by $h');
    }
  });

  group('a reply typed in a notification', () {
    test('goes through the outbox, shows, then waits for the end', () async {
      final g = _ReplyGuild();
      var shown = 0;
      final why = await replyThrough(g, 'g1', 'on my way', shown: () async => shown++);
      expect(why, isNull);
      expect(shown, 1, reason: 'in the chat once it’s queued');
      expect(g.log, ['start_text g1 on my way', 'send_outcome g1 42 apart']);
    });

    test('refused outright: why, and nothing to wait for', () async {
      final g = _ReplyGuild(
          refuse: NativeError('slowmode: wait 30 s', code: 'slowmode', wait: 30, text: 'Slowmode is on: you can send another message in 30s.'));
      var shown = 0;
      final why = await replyThrough(g, 'g1', 'too soon', shown: () async => shown++);
      expect(why, 'Slowmode is on: you can send another message in 30s.', reason: 'core’s words, as the FFI gives them');
      expect(shown, 0);
      expect(g.log, ['start_text g1 too soon']);
    });

    test('failed on its way: why (it stays in the chat, failed, with Retry)', () async {
      final g = _ReplyGuild(fail: NativeError('the upload stopped: connection lost'));
      var shown = 0;
      final why = await replyThrough(g, 'g1', 'lost', shown: () async => shown++);
      expect(why, 'the upload stopped: connection lost');
      expect(shown, 1);
    });
  });
}
