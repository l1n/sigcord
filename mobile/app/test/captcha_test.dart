// Verify, for a text held up by Signal's spam check (captcha.dart; DESIGN.md,
// Spam checks): the failed line offers Verify, then Retry; Verify says
// why, shows the check (here a fake page in place of the native web view),
// and sends the signalcaptcha:// link it opened to the core, saying how it
// went, in core's words (guild_core::challenge, through sg_pure: the
// desktop's too). The demo's challenge comes with a page of its own, never
// a URL. The store and the session's core are fakes.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/captcha.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/sending.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'sending_words.dart';

class _Guild extends Fake implements Guild {
  final calls = <String>[];
  Json? challenge = {
    'token': 'the-token',
    'options': ['captcha'],
    'html': '<a href="signalcaptcha://demo">I’m human</a>',
  };
  Object? answer = 1;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add(method == 'answer_challenge' ? '$method ${params['token']} ${params['captcha']}' : method);
    return switch (method) {
      'challenge' => challenge,
      'answer_challenge' => answer is Exception ? throw answer! : answer,
      _ => null,
    };
  }
}

class _Store extends Fake implements GuildStore {
  @override
  final Guild guild = _Guild();
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }
}

const _at = 1765800000000;

Json _failed({bool verify = true}) => {
      'group': 'g',
      'author': 'me',
      'is_me': true,
      'sent_at': _at,
      'view_once': false,
      'attachments': const <Json>[],
      'sending': withWords({
        'stage': 'failed',
        'total': 0,
        'can_cancel': false,
        'error': verify ? 'Signal wants to check you\'re human' : 'couldn\'t reach Signal: connection lost',
        if (verify) 'verify': true,
      }),
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Store store;
  late List<Map<String, String?>> pages;
  String? opens;

  setUp(() {
    store = _Store();
    pages = [];
    opens = 'signalcaptcha://signal-hcaptcha.site.challenge.answer';
    Uploads.clear();
    // The fake page: what it was asked to show, and the link it "opens".
    Captcha.open = ({String? url, String? html}) async {
      pages.add({'url': url, 'html': html});
      return opens;
    };
  });

  _Guild guild() => store.guild as _Guild;

  Future<void> show(WidgetTester tester, Json msg) async {
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListView(children: [SendingLine(msg: msg, actions: store.sendingActions(msg))])),
    ));
    await tester.pump();
  }

  Future<void> verify(WidgetTester tester) async {
    await tester.tap(find.byKey(const ValueKey('send-verify')));
    await tester.pumpAndSettle();
    expect(find.text('Verify you’re human'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('verify-continue')));
    await tester.pumpAndSettle();
  }

  testWidgets('held up by the check: Verify, then Retry and Delete', (tester) async {
    await show(tester, _failed());
    expect(find.text('Couldn\'t send'), findsOneWidget);
    final verify = tester.getTopLeft(find.byKey(const ValueKey('send-verify'))).dx;
    final retry = tester.getTopLeft(find.byKey(const ValueKey('send-retry'))).dx;
    final delete = tester.getTopLeft(find.byKey(const ValueKey('send-delete'))).dx;
    expect(verify < retry && retry < delete, isTrue, reason: 'Verify · Retry · Delete');

    // Retry stays, in case Signal keeps turning answers down: it sends
    // again under the same timestamp, and may just meet a new check.
    await tester.tap(find.byKey(const ValueKey('send-retry')));
    await tester.pump();
    expect(guild().calls, ['retry_send']);
    expect(pages, isEmpty);
  });

  testWidgets('on a phone the three fit', (tester) async {
    tester.view.physicalSize = const Size(360 * 3, 640 * 3);
    tester.view.devicePixelRatio = 3;
    addTearDown(tester.view.reset);
    await show(tester, _failed());
    expect(tester.takeException(), isNull, reason: 'nothing overflows');
    for (final k in ['send-verify', 'send-retry', 'send-delete']) {
      expect(tester.getRect(find.byKey(ValueKey(k))).right, lessThanOrEqualTo(360), reason: k);
    }
  });

  testWidgets('any other failure keeps Retry', (tester) async {
    await show(tester, _failed(verify: false));
    expect(find.byKey(const ValueKey('send-retry')), findsOneWidget);
    expect(find.byKey(const ValueKey('send-verify')), findsNothing);
  });

  testWidgets('Verify shows the demo’s own page and sends its answer', (tester) async {
    await show(tester, _failed());
    await tester.tap(find.byKey(const ValueKey('send-verify')));
    await tester.pumpAndSettle();
    expect(find.textContaining('This is the demo'), findsOneWidget, reason: 'the dialog says the check is made up');
    await tester.tap(find.byKey(const ValueKey('verify-continue')));
    await tester.pumpAndSettle();
    expect(pages, [
      {'url': null, 'html': '<a href="signalcaptcha://demo">I’m human</a>'}
    ], reason: 'the demo never opens Signal’s page');
    expect(guild().calls, ['challenge', 'answer_challenge the-token signalcaptcha://signal-hcaptcha.site.challenge.answer']);
    expect(store.notices, ['Done. Your message is going again.']);
  });

  testWidgets('on real Signal it shows Signal’s page', (tester) async {
    guild().challenge = {
      'token': 'the-token',
      'options': ['captcha'],
      'url': 'https://signalcaptchas.org/challenge/generate.html',
    };
    guild().answer = 3;
    await show(tester, _failed());
    await tester.tap(find.byKey(const ValueKey('send-verify')));
    await tester.pumpAndSettle();
    expect(find.textContaining('This is the demo'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('verify-continue')));
    await tester.pumpAndSettle();
    expect(pages.single['url'], 'https://signalcaptchas.org/challenge/generate.html');
    expect(store.notices, ['Done. Your 3 messages are going again.']);
  });

  testWidgets('an answer Signal turns down says so, to verify again', (tester) async {
    guild().answer = NativeError('Signal didn\'t accept the check (it may have expired). Try it again.');
    await show(tester, _failed());
    await verify(tester);
    expect(store.notices.single, "Couldn't verify: Signal didn't accept the check (it may have expired). Try it again.");
  });

  testWidgets('closing the page, or Not now, sends nothing', (tester) async {
    opens = null;
    await show(tester, _failed());
    await verify(tester);
    expect(guild().calls, ['challenge'], reason: 'closed: no answer');
    expect(store.notices, isEmpty);

    await tester.tap(find.byKey(const ValueKey('send-verify')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Not now'));
    await tester.pumpAndSettle();
    expect(pages, hasLength(1), reason: 'Not now shows no page');
  });

  testWidgets('nothing asked any more: Retry instead', (tester) async {
    guild().challenge = null;
    await show(tester, _failed());
    await tester.tap(find.byKey(const ValueKey('send-verify')));
    await tester.pumpAndSettle();
    expect(find.text('Verify you’re human'), findsNothing);
    expect(pages, isEmpty);
    expect(store.notices.single, contains('Retry the message'));
  });
}
