// Verify, for a message held up by Signal's spam check (see DESIGN.md,
// Spam checks). As in Signal's Android and iOS apps, the captcha page opens
// in the app's own web view (Captcha.kt, Captcha.swift), which catches the
// signalcaptcha:// link the page opens at the end instead of following it:
// no other app (Signal itself, say) can take the answer. The core sends it
// to Signal and sends the held-up messages again. The demo's challenge
// comes with a page of our own instead of Signal's URL (guild-ffi
// challenge.rs), so the demo never opens Signal's site.

import 'package:flutter/services.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'native.dart' show NativeError;
import 'store.dart';

/// Shows a captcha page (`url`, or a page of our own as `html`) and
/// returns the `signalcaptcha://` link it opened, or null if it was
/// closed first.
typedef CaptchaPage = Future<String?> Function({String? url, String? html});

class Captcha {
  static const _channel = MethodChannel('signal_guilds/captcha');

  /// The native web view; tests put a fake page here.
  static CaptchaPage open = _native;

  static Future<String?> _native({String? url, String? html}) => _channel.invokeMethod<String>('open', {'url': url, 'html': html});
}

const verifyText = 'Signal wants to check that a person is sending from this device before it takes more messages. '
    'Answer its captcha, and the messages it held up go again.';

/// Verify: say why, show the check, send its answer, and say how it went.
/// [ask]: false goes straight to the check (screenshots).
Future<void> verifyChallenge(BuildContext context, GuildStore store, {bool ask = true}) async {
  final Json? ch;
  try {
    ch = await store.guild.call('challenge') as Json?;
  } catch (e) {
    store.showNotice('Couldn’t verify: ${_said(e)}');
    return;
  }
  if (ch == null) {
    store.showNotice('Signal isn’t asking for a check now. Retry the message.');
    return;
  }
  if (!context.mounted) return;
  final demo = ch['html'] != null;
  final go = !ask || await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      key: const ValueKey('verify-dialog'),
      title: const Text('Verify you’re human'),
      content: Text(demo ? '$verifyText\n\nThis is the demo: its check is made up, and nothing leaves this device.' : verifyText),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Not now')),
        FilledButton(key: const ValueKey('verify-continue'), onPressed: () => Navigator.pop(ctx, true), child: const Text('Continue')),
      ],
    ),
      ) ==
      true;
  if (!go) return;
  final String? link;
  try {
    link = await Captcha.open(url: ch['url'] as String?, html: ch['html'] as String?);
  } catch (e) {
    store.showNotice('Couldn’t show the check: ${_said(e)}');
    return;
  }
  if (link == null) return;
  try {
    final n = await store.guild.call('answer_challenge', {'token': ch['token'], 'captcha': link}) as int? ?? 0;
    store.showNotice(switch (n) {
      0 => 'Thanks: you’re verified.',
      1 => 'Thanks: your message is going again.',
      _ => 'Thanks: your $n messages are going again.',
    });
  } catch (e) {
    store.showNotice('Couldn’t verify: ${_said(e)}');
  }
}

String _said(Object e) {
  final s = (e is NativeError ? e.message : '$e').trim();
  return s.endsWith('.') ? s : '$s.';
}

/// SG_OPEN=challenge, challenge-verify or challenge-page (home.dart), for
/// screenshots and the emulator's smoke test: the demo asks for the check
/// and a text meets it; challenge-verify presses Verify too (its dialog,
/// then the demo's own page), and challenge-page goes straight to the page
/// (the iOS simulator has no taps to get past the dialog).
Future<void> challengeForScreenshot(BuildContext context, GuildStore store, Json general,
    {required String open, required Future<void> Function(bool Function()) until, required VoidCallback ready}) async {
  await store.guild.call('demo_demand_challenge');
  await store.selectChannel(general);
  await store.send('is the roof open tonight?');
  await until(() => store.messages.any((m) => m['sending'] is Map && (m['sending'] as Map)['verify'] == true));
  ready();
  if (open != 'challenge' && context.mounted) await verifyChallenge(context, store, ask: open == 'challenge-verify');
}
