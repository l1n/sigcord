// On the device, on the demo (./dev itest; see itest.dart): secrets on the
// clipboard (docs/design/navigation.md; copied.dart, SecretCopy.kt, the
// iOS FilesChannel's copySecret). The recovery key's Copy key puts it on
// the system's clipboard marked, Android's IS_SENSITIVE extra read back
// through the debug channel; after its wait it comes off if it's still
// ours, and something copied since stays; a link goes on plainly. iOS's
// marks (localOnly, its expiry) can't be read back; that it comes off
// after its wait is iOS's expiry at work. The widget tests check the
// call sites (test/secret_copy_test.dart); this checks the platforms.
//
// The key is made up, and is off the clipboard by the end.

import 'dart:io' show Platform;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/backups.dart' show RecoveryKeyDialog;
import 'package:signal_guilds/copied.dart';
import 'package:signal_guilds/home.dart' show HomeScreen;

import 'itest.dart';

const _key = 'TEST KEY0 NOT1 REAL 2345 6789';
const _link = 'https://signal.group/#not-a-real-group';
const _since = 'copied since';

/// What the clipboard holds: Android's {text, sensitive, ours}
/// (SecretCopy.describe); on iOS only its text.
Future<Map<Object?, Object?>> _board() async {
  if (Platform.isAndroid) {
    return (await const MethodChannel('signal_guilds/debug').invokeMethod<Map<Object?, Object?>>('clipboard'))!;
  }
  return {'text': (await Clipboard.getData(Clipboard.kTextPlain))?.text};
}

void main() {
  initBinding();

  testWidgets('the recovery key goes on marked and comes off after its wait; a link goes plainly', (tester) async {
    final store = await openDemo(tester);
    addTearDown(() => setSecretClearForTest(null));

    // The Copy key a person presses: core's minute.
    final ctx = tester.element(find.byType(HomeScreen));
    // ignore: unawaited_futures (the dialog stays up while we look)
    showDialog<void>(context: ctx, builder: (_) => RecoveryKeyDialog(recoveryKey: _key, path: '/nowhere/b.sgbackup', store: store));
    await showsUp(tester, find.text('Copy key'));
    await tester.tap(find.text('Copy key'));
    await pumpFor(tester, const Duration(milliseconds: 500));
    var b = await _board();
    expect(b['text'], _key);
    if (Platform.isAndroid) {
      expect(b['sensitive'], isTrue, reason: 'IS_SENSITIVE: no preview, no keyboard suggestion');
      expect(b['ours'], isTrue);
    }
    await shot(tester, 'secret-copy-key');
    Navigator.of(tester.element(find.text('Copy key'))).pop();
    await pumpFor(tester, const Duration(milliseconds: 300));

    // A link: plainly.
    await copyOnly(_link, Copying.link);
    b = await _board();
    expect(b['text'], _link);
    if (Platform.isAndroid) {
      expect(b['sensitive'], isFalse);
      expect(b['ours'], isFalse);
    }

    // A wait of 3 s in place of the minute: off once it's done.
    setSecretClearForTest(3);
    await copyOnly(_key, Copying.recoveryKey);
    expect((await _board())['text'], _key);
    final end = DateTime.now().add(const Duration(seconds: 15));
    String? left = _key;
    while (DateTime.now().isBefore(end)) {
      await pumpFor(tester, const Duration(milliseconds: 500));
      left = (await _board())['text'] as String?;
      if (left == null || left.isEmpty) break;
    }
    expect(left ?? '', isEmpty, reason: 'off after its wait');

    // Copied since: stays after the secret's wait.
    await copyOnly(_key, Copying.recoveryKey);
    await Clipboard.setData(const ClipboardData(text: _since));
    await pumpFor(tester, const Duration(seconds: 6));
    b = await _board();
    expect(b['text'], _since, reason: 'not ours any more, so left alone');
    if (Platform.isAndroid) expect(b['sensitive'], isFalse);
    await Clipboard.setData(const ClipboardData(text: ''));
  });
}
