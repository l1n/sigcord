// From the choice of another screen to linked (lib/entry/link_flow.dart):
// what each button does, what Signal's answers lead to, and what goes to
// the other screen. The steps and words themselves are core's
// (guild_core::entry), drawn in entry_view_test.dart.

import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show debugDefaultTargetPlatformOverride;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:signal_guilds/debug_log.dart' show NativeLog;
import 'package:signal_guilds/entry/link_flow.dart';
import 'package:signal_guilds/entry/view.dart';
import 'package:signal_guilds/link_native.dart';
import 'package:signal_guilds/slow_wait.dart';

const _life = 90 * 1000;
int get _now => DateTime.now().millisecondsSinceEpoch;

class _Phone {
  _Phone(this.t);
  final WidgetTester t;
  final changes = StreamController<Map<String, dynamic>>.broadcast(sync: true);
  final calls = <String>[];

  /// What reached the phone's own side: signal, open, share, hold.
  final native = <MethodCall>[];
  bool tooLate = false, signal = true, opens = true, shares = true;

  /// Why sharing or opening fails (null: it doesn't).
  Object? broken;
  LinkEnd? end;
  int _n = 0;

  Future<void> open({String at = 'which', bool demo = false}) async {
    final messenger = t.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(LinkNative.ch, (c) async {
      native.add(c);
      if (broken != null && (c.method == 'share' || c.method == 'open')) throw broken!;
      return switch (c.method) { 'signal' => signal, 'open' => opens, 'share' => shares, _ => true };
    });
    const background = MethodChannel('signal_guilds/background');
    messenger.setMockMethodCallHandler(background, (c) async {
      if (c.method == 'linking') native.add(MethodCall('hold', c.arguments));
      return null;
    });
    addTearDown(() => messenger
      ..setMockMethodCallHandler(LinkNative.ch, null)
      ..setMockMethodCallHandler(background, null));
    await t.pumpWidget(MaterialApp(
      home: Builder(
        builder: (c) => TextButton(
          onPressed: () async => end = await Navigator.of(c).push<LinkEnd>(MaterialPageRoute(
            builder: (_) => LinkFlow(
              call: (m, [args = const {}]) async {
                calls.add(m);
                return m == 'link_cancel' ? {'linked': tooLate} : null;
              },
              changes: changes.stream,
              demo: demo,
              at: at,
            ),
          )),
          child: const Text('go'),
        ),
      ),
    ));
    await t.tap(find.text('go'));
    await settle();
  }

  /// Never pumpAndSettle: a picture that moves never settles.
  Future<void> settle() async {
    await t.pump();
    await t.pump(const Duration(seconds: 1));
  }

  Future<void> press(String label) async {
    await t.ensureVisible(find.text(label));
    await t.pump();
    await t.tap(find.text(label));
    await settle();
  }

  Future<void> say(Map<String, dynamic> change) async {
    changes.add(change);
    await settle();
  }

  /// A new code, good for [left] more ms.
  Future<String> code({int left = _life}) async {
    final url = 'sgnl://linkdevice?uuid=made-up-${_n++}&pub_key=none';
    await say({'type': 'link_url', 'url': url, 'until': _now + left, 'text': 'Scan'});
    return url;
  }

  Future<void> back() async {
    await t.binding.handlePopRoute();
    await settle();
  }

  bool shows(String text) => find.textContaining(text, findRichText: true).evaluate().isNotEmpty;
  Iterable<MethodCall> did(String method) => native.where((c) => c.method == method);
}

void main() {
  Future<_Phone> atCode(WidgetTester t) async {
    final p = _Phone(t);
    await p.open();
    expect(p.calls, isEmpty, reason: 'no code is asked for while choosing');
    await p.press('My Signal is on another phone');
    expect(p.calls, ['link']);
    await p.code();
    expect(find.byType(QrImageView), findsOneWidget);
    return p;
  }

  testWidgets('once the phone says yes: hello, by name, and in by a tap', (t) async {
    final p = await atCode(t);
    await p.say({'type': 'link_registered', 'text': 'Linked. Setting up…', 'history': true});
    expect(find.byType(QrImageView), findsNothing);
    expect(p.shows('You’re in!') && p.shows('Linked. Setting up…') && p.shows('old messages are on their way'), true);
    expect(p.shows('Take me in'), false, reason: 'not open yet');
    await p.back();
    expect(p.shows('Setting up…'), true, reason: 'there is no way back from linked');
    expect(p.calls, ['link']);
    await p.say({'type': 'link_name', 'name': 'Robin'});
    expect(p.shows('Hello, Robin!'), true);
    await p.say({'type': 'linked'});
    expect(p.end, null);
    await p.press('Take me in');
    expect(p.end, LinkEnd.linked);
  });

  testWidgets('leaving stops the codes, asking before the session goes', (t) async {
    final p = await atCode(t);
    await p.back();
    expect(p.shows('Which other screen'), true);
    expect(p.calls, ['link'], reason: 'another way uses the same linking');
    await p.back();
    expect(p.calls, ['link', 'link_cancel']);
    expect(p.end, LinkEnd.left);
    // The page is gone once it has slid away.
    await p.settle();
    expect(p.did('hold').last.arguments, {'on': false});
  });

  testWidgets('leaving just as the phone says yes keeps the link', (t) async {
    final p = await atCode(t);
    p.tooLate = true;
    await p.back();
    await p.back();
    expect(p.end, null);
    await p.say({'type': 'link_registered', 'text': 'Linked. Setting up…'});
    await p.say({'type': 'linked'});
    await p.press('Take me in');
    expect(p.end, LinkEnd.linked);
  });

  testWidgets('the code stays alive behind Signal for as long as it’s shown', (t) async {
    final p = await atCode(t);
    expect(p.did('hold').map((c) => (c.arguments as Map)['on']), [true]);
    await p.say({'type': 'error', 'trouble': 'ran_out'});
    expect(p.did('hold').last.arguments, {'on': false});
  });

  for (final (name, platform) in [('Android', TargetPlatform.android), ('an iPhone', TargetPlatform.iOS)]) {
    testWidgets('a code sent to the computer is brand new, and says until when; on $name', (t) async {
      debugDefaultTargetPlatformOverride = platform;
      try {
        final p = _Phone(t);
        await p.open();
        await p.press('A computer with sigcord');
        final old = await p.code(left: 40 * 1000);
        await p.press('Send it to Note to Self');
        expect(p.calls, ['link', 'link_fresh']);
        expect(p.did('share'), isEmpty);
        expect(p.shows('Getting a new code…'), true);
        final until = _now + 86 * 1000;
        p.changes.add({'type': 'link_url', 'url': 'sgnl://linkdevice?uuid=new&pub_key=none', 'until': until, 'text': ''});
        // The picture is drawn and written for real, off the test's clock,
        // and what waits for it goes on with the test's.
        for (var i = 0; i < 200 && p.did('share').isEmpty; i++) {
          await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
          await t.pump();
        }
        await p.settle();
        final sent = p.did('share').single.arguments as Map;
        expect(sent['text'], allOf(contains('uuid=new'), endsWith('&until=$until'), isNot(contains(old))));
        expect(sent['signal'], true);
        if (platform == TargetPlatform.android) {
          final png = File(sent['picture'] as String).readAsBytesSync();
          expect(png.sublist(1, 4), 'PNG'.codeUnits);
        } else {
          expect(sent.containsKey('picture'), false, reason: 'the share sheet gives Signal one thing');
        }
        // On to pointing Signal at it, with that code's own time.
        expect(p.shows('Now show it to Signal'), true);
        expect(p.shows('1:2'), true);
        await p.press('Open Signal');
        expect((p.did('open').single.arguments as Map)['url'], startsWith('sgnl://linkdevice?'));
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });
  }

  testWidgets('not sent after all: still here, to send again', (t) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    try {
      final p = _Phone(t)..shares = false;
      await p.open();
      await p.press('A computer with sigcord');
      await p.code();
      await p.press('Send it to Note to Self');
      await p.code();
      expect(p.did('share'), hasLength(1));
      expect(p.shows('Send yourself the code') && p.shows('Send it to Note to Self'), true);
      expect(p.shows('Getting a new code…'), false);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('Signal isn’t installed: said so, with where to go from there', (t) async {
    final p = _Phone(t)..opens = false;
    await p.open();
    await p.press('Any other phone or screen');
    await p.code();
    await p.press('I have the photo');
    await p.press('Open Signal');
    expect(p.shows('Signal isn’t on this phone'), true);
    expect(p.shows('Get Signal'), true);
    await p.press('It’s on another phone');
    expect(find.byType(QrImageView), findsOneWidget);
  });

  testWidgets('without Signal here, the other phone comes first', (t) async {
    final p = _Phone(t)..signal = false;
    await p.open();
    expect(p.shows('A computer with sigcord'), false);
    expect(p.shows('My Signal is on another phone') && p.shows('I don’t have Signal yet'), true);
  });

  testWidgets('the photo’s own code counts, not the one shown after it', (t) async {
    final p = _Phone(t);
    await p.open();
    await p.press('Any other phone or screen');
    await p.code(left: 3 * 1000);
    await p.code();
    // It only just changed: they had the one before.
    await p.press('I have the photo');
    // Two seconds of pumps went by on the test's clock, none on the real one
    // the countdown reads, so wait for that.
    await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 3200)));
    await p.settle();
    await p.settle();
    expect(p.shows('That code ran out'), true);
    await p.press('Show me a new one');
    expect(p.shows('Take a photo of this code'), true);
    expect(p.calls, ['link', 'link_fresh']);
  });

  testWidgets('offline, it says so and goes on by itself', (t) async {
    final p = await atCode(t);
    await p.say({'type': 'link_offline'});
    expect(p.shows('Can’t reach Signal'), true);
    await p.press('Try now');
    expect(p.calls, ['link', 'link_fresh']);
    await p.code();
    expect(p.shows('Point the other phone here'), true);
    expect(find.byType(QrImageView), findsOneWidget);
  });

  testWidgets('offline while sending: the next code doesn’t go out by itself', (t) async {
    final p = _Phone(t);
    await p.open();
    await p.press('A computer with sigcord');
    await p.code();
    await p.press('Send it to Note to Self');
    await p.say({'type': 'link_offline'});
    await p.code();
    expect(p.did('share'), isEmpty);
    expect(p.shows('Send it to Note to Self'), true);
  });

  testWidgets('offline doesn’t interrupt a choice', (t) async {
    final p = await atCode(t);
    await p.back();
    await p.say({'type': 'link_offline'});
    expect(p.shows('Which other screen'), true);
  });

  testWidgets('no room left, then a new code once there is', (t) async {
    final p = await atCode(t);
    await p.say({'type': 'error', 'trouble': 'no_room'});
    expect(p.shows('Signal has no room left') && p.shows('5 linked devices'), true);
    await p.press('Done, show me a new code');
    expect(p.calls, ['link', 'link'], reason: 'linking ended, so it starts again');
  });

  testWidgets('full, or not opened: what to do about it, not what the library calls it', (t) async {
    final p = await atCode(t);
    await p.say({'type': 'error', 'trouble': 'full'});
    expect(p.shows('This phone is full'), true);
    await p.press('Try again');
    expect(p.calls, ['link', 'link']);
    await p.say({'type': 'link_registered', 'text': 'Linked. Setting up…'});
    await p.say({'type': 'error', 'trouble': 'not_open'});
    expect(p.shows('Almost there') && p.shows('no need to link it again'), true);
    await p.press('Try again');
    expect(p.end, LinkEnd.reopen);
    // Back goes there too: nothing here is left to go back to.
    final q = await atCode(t);
    await q.say({'type': 'error', 'trouble': 'not_open'});
    await q.back();
    expect(q.end, LinkEnd.reopen);
  });

  testWidgets('a code that doesn’t come: what it waits for, then a way to try again', (t) async {
    final p = _Phone(t);
    await p.open(at: 'which');
    await p.press('My Signal is on another phone');
    expect(p.shows('Asking Signal for a code…'), false);
    await t.pump(SlowWait.slow);
    expect(p.shows('Asking Signal for a code…'), true);
    await t.pump(SlowWait.stuck);
    expect(p.shows('This is taking too long'), true);
    await p.press('Try again');
    expect(p.calls, ['link', 'link_fresh']);
    await p.code();
    expect(p.shows('Asking Signal'), false);
  });

  testWidgets('what stops the button is said, and in the debug log, and it works again', (t) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    final log = <String>[];
    NativeLog.heard = (tag, msg) => log.add('$tag: $msg');
    addTearDown(() => NativeLog.heard = null);
    try {
      final p = _Phone(t)..broken = PlatformException(code: 'share', message: 'No room.');
      await p.open();
      await p.press('A computer with sigcord');
      await p.code();
      for (final times in [1, 2]) {
        await p.press('Send it to Note to Self');
        expect(p.shows('couldn’t be shared'), false, reason: 'gone while it’s tried again');
        await p.code();
        expect(p.shows('It couldn’t be shared. No room.'), true);
        expect(p.did('share'), hasLength(times));
      }
      p.broken = null;
      await p.press('Send it to Note to Self');
      await p.code();
      expect(p.shows('Now show it to Signal'), true);
      p.broken = PlatformException(code: 'error', message: 'Not now.');
      await p.press('Open Signal');
      expect(p.shows('Signal didn’t open. Not now.'), true);
      expect(log, ['link: not_shared: No room.', 'link: not_shared: No room.', 'link: not_opened: Not now.']);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('the demo from here ends the linking first', (t) async {
    final p = _Phone(t);
    await p.open(demo: true);
    await p.press('Only this phone');
    await p.press('Look around until then');
    expect(p.calls, ['link_cancel']);
    expect(p.end, LinkEnd.demo);
  });

  testWidgets('back in front with a dead code, a new one is asked for', (t) async {
    final p = await atCode(t);
    await p.code(left: -1);
    for (final s in [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused, AppLifecycleState.hidden, AppLifecycleState.inactive]) {
      t.binding.handleAppLifecycleStateChanged(s);
    }
    expect(p.calls, ['link']);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await p.settle();
    expect(p.calls, ['link', 'link_fresh']);
    expect(find.byType(QrImageView), findsNothing, reason: 'nobody should scan the dead one');
    await p.code();
    expect(find.byType(QrImageView), findsOneWidget);
    // One that still works stays.
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await p.settle();
    expect(p.calls, ['link', 'link_fresh']);
    expect(find.byType(QrImageView), findsOneWidget);
    // Nor is there one to ask for once the phone has said yes.
    await p.code(left: -1);
    await p.say({'type': 'link_registered', 'text': 'Linked. Setting up…'});
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await p.settle();
    expect(p.calls, ['link', 'link_fresh']);
    expect(find.byType(EntryView), findsOneWidget);
  });
}
