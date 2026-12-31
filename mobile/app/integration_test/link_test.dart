// On the device (./dev itest; see itest.dart): the way in, from the first
// screen to linked, through the phone's own library, on a linking that's
// made up (guild-ffi's link_demo: its codes link nothing, and the phone
// that scans them is played here). What Signal's own app shows and asks
// isn't in it: nobody's Signal is opened.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:signal_guilds/attachments.dart' show NativeFiles;
import 'package:signal_guilds/entry/link_flow.dart';
import 'package:signal_guilds/entry/view.dart';
import 'package:signal_guilds/link_native.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/system_bars.dart';
import 'package:signal_guilds/theme.dart';

import 'itest.dart';

/// Pictures of every step, not only the ones a test needs.
const _all = bool.fromEnvironment('SG_LINK_PICTURES');

class _Linking {
  _Linking(this.t, this.guild, this.dark);
  final WidgetTester t;
  final Guild guild;
  final bool dark;
  LinkEnd? end;

  Future<void> play(String what) => guild.call('link_demo', {'play': what});

  Future<void> see(String name) async {
    if (_all) await shot(t, 'link-$name-${dark ? 'dark' : 'light'}');
  }

  Future<void> press(String label) async {
    await showsUp(t, find.text(label));
    await t.ensureVisible(find.text(label));
    await tapStill(t, find.text(label));
    await pumpFor(t, const Duration(milliseconds: 400));
  }

  Future<void> back() async {
    await t.binding.handlePopRoute();
    await pumpFor(t, const Duration(milliseconds: 400));
  }

  Future<void> title(String words) => showsUp(t, find.text(words));
}

/// The first screen on a new install, and what's behind its button. Signal
/// is there, opens and takes what's shared, as far as the app can tell.
Future<_Linking> _open(WidgetTester t, {bool dark = false}) async {
  final messenger = t.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(LinkNative.ch, (c) async => true);
  addTearDown(() => messenger.setMockMethodCallHandler(LinkNative.ch, null));
  final guild = await Guild.start({'mode': 'link_demo', 'data_dir': await NativeFiles.tempDir()});
  addTearDown(guild.stop);
  final l = _Linking(t, guild, dark);
  await l.play('online');
  await t.pumpWidget(MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: buildTheme(),
    builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(platformBrightness: dark ? Brightness.dark : Brightness.light), child: SystemBars(child: child!)),
    home: Builder(
      builder: (c) => EntryView(
        screen: Pure.entryScreen('welcome', {'demo': true}),
        onGo: (_) async => l.end = await Navigator.of(c).push<LinkEnd>(
            MaterialPageRoute(builder: (_) => LinkFlow(call: guild.call, changes: guild.changes, demo: true))),
      ),
    ),
  ));
  await l.title('A home for your group');
  return l;
}

void main() {
  initBinding();
  edgeToEdge();

  for (final dark in [false, true]) {
    testWidgets('a photo of the code, and in${dark ? ', in the dark' : ''}', (t) async {
      final l = await _open(t, dark: dark);
      await l.see('01-welcome');
      await l.press('Start with Signal');
      await l.see('02-which');
      await l.press('Any other phone or screen');
      await showsUp(t, find.byType(QrImageView));
      await l.see('03-photo');
      await l.press('I have the photo');
      await l.see('04-photo-point');
      await l.press('Something else happened');
      await l.see('05-help');
      for (final (choice, name) in [
        ('“This QR code is not valid”', '06-not-valid'),
        ('Only a warning, no camera', '07-lost'),
        ('“Too many devices”, or “You can only have…”', '08-no-room'),
        ('“Network error”, or “Couldn’t link device”', '09-ran-out'),
      ]) {
        await l.press(choice);
        await l.see(name);
        await l.back();
      }
      // From "ran out", back is to what they were doing.
      await l.title('Now show Signal the picture');
      await l.play('scan_and_transfer');
      await l.title('Hello, Robin!');
      await showsUp(t, find.text('Take me in'));
      await l.see('10-hello');
      await l.press('Take me in');
      expect(l.end, LinkEnd.linked);
      // It asks what to start with next (RestoreScreen), and takes nothing
      // from Signal till then.
      expect((await l.guild.call('status') as Map)['restore'], isTrue);
    });
  }

  // In the dark only for its pictures: it's the same way.
  for (final dark in [false, if (_all) true]) {
    testWidgets('a computer’s, another phone’s, and none${dark ? ', in the dark' : ''}', (t) async {
      final l = await _open(t, dark: dark);
      await l.press('Start with Signal');
      await l.press('A computer with sigcord');
      await l.see('11-computer');
      await l.press('Send it to Note to Self');
      await l.title('Now show it to Signal');
      await l.see('12-computer-point');
      await l.back();
      await l.back();
      await l.press('My Signal is on another phone');
      await showsUp(t, find.byType(QrImageView));
      await l.see('13-other-phone');
      await l.back();
      await l.press('Only this phone');
      await l.see('14-only');
      await l.back();
      await l.back();
      await l.title('A home for your group');
      expect(l.end, LinkEnd.left);
    });
  }

  // In the dark only for its pictures: it's the same way.
  for (final dark in [false, if (_all) true]) {
    testWidgets('offline, back by itself, and a refusal${dark ? ', in the dark' : ''}', (t) async {
      final l = await _open(t, dark: dark);
      await l.play('offline');
      await l.press('Start with Signal');
      await l.press('Any other phone or screen');
      await l.title('Can’t reach Signal');
      await l.see('15-offline');
      await l.play('online');
      await l.press('Try now');
      await l.title('Take a photo of this code');
      await showsUp(t, find.byType(QrImageView));
      await l.play('no_room');
      await l.title('Signal has no room left');
      await l.see('16-no-room');
      await l.press('Done, show me a new code');
      await showsUp(t, find.byType(QrImageView));
      await l.play('fail');
      await l.title('That didn’t work');
      await l.see('17-failed');
    });
  }

  // The steps no made-up phone leads to, each drawn whole.
  testWidgets('beside the old sigcord, and what this phone can’t do', (t) async {
    for (final dark in [false, true]) {
      final on = {'on': LinkNative.iphone ? 'ios' : 'android'};
      Future<void> draw(String name, String at, Map<String, dynamic> facts) async {
        await t.pumpWidget(MaterialApp(
          debugShowCheckedModeBanner: false,
          builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(platformBrightness: dark ? Brightness.dark : Brightness.light), child: SystemBars(child: child!)),
          home: EntryView(screen: Pure.entryScreen(at, facts), onGo: (_) {}, onBack: () {}),
        ));
        await pumpFor(t, const Duration(milliseconds: 400));
        expect(t.takeException(), isNull);
        if (_all) await shot(t, 'link-$name-${dark ? 'dark' : 'light'}');
      }

      for (final (i, old) in ['here', 'stopped', 'behind', 'gave', 'empty'].indexed) {
        await draw('${18 + i}-old-$old', 'welcome', {...on, 'old': old, 'demo': true});
      }
      await draw('23-no-signal', 'no_signal', on);
      await draw('24-full', 'full', on);
      await draw('25-not-open', 'not_open', on);
    }
  });

  // Linking.kt and Linking.swift themselves: no Signal on a test's phone.
  testWidgets('the phone’s own side says there’s no Signal here', (t) async {
    expect(await LinkNative.signal(), isFalse);
    expect(await LinkNative.open(Pure.entryWords['opens'] as String), isFalse);
    expect(await LinkNative.open('https://example.com'), isFalse, reason: 'only Signal’s own links');
    if (!LinkNative.iphone) expect(await LinkNative.share(text: 'made up', toSignal: true), isFalse);
  });

  testWidgets('in to link and straight out again', (t) async {
    // What the code's page asks as it comes and goes. Left before Android had
    // brought our service up, it ended the app (HeldService.kt; its own test
    // is held_service_test.dart).
    for (var i = 0; i < 30; i++) {
      await LinkNative.hold(true);
      await LinkNative.hold(false);
      await pumpFor(t, const Duration(milliseconds: 100));
    }
    await LinkNative.hold(true);
    await pumpFor(t, const Duration(seconds: 1));
    await LinkNative.hold(false);
    await pumpFor(t, const Duration(seconds: 1));
    expect(await LinkNative.signal(), isFalse, reason: 'still here to answer');
  });
}
