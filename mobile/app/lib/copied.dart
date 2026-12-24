// Saying that something was copied, once (guild_core::copied, the
// desktop's rule too). Android 13 and later shows its own confirmation,
// with a preview, whenever we put something on the clipboard, and asks
// apps not to add theirs: our SnackBar ("Group link copied.") stacked
// under it. Elsewhere (older Android, iOS) nothing would say it, so we do.
// Either way, one confirmation.
//
// And how it goes onto the clipboard (docs/design/navigation.md, Secrets on
// the clipboard): each copy says what it is, and core says whether that's a
// secret. A secret goes through the platform (Flutter's Clipboard.setData
// can't mark a copy): Android's ClipData marked sensitive (SecretCopy.kt),
// iOS's pasteboard kept off other devices and set to expire. Either
// takes it off the clipboard after a while if it's still ours.

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'pure.dart';

const _files = MethodChannel('signal_guilds/files');

/// Android's API level (MainActivity's sdkInt), learned as the app starts;
/// 0 until then, or where it can't be, so we say it rather than maybe
/// nothing.
int _androidApi = 0;

/// Learns Android's API level, once, as the app starts (main.dart).
Future<void> learnAndroidApi() async {
  if (defaultTargetPlatform != TargetPlatform.android) return;
  try {
    final api = await _files.invokeMethod<Object?>('sdkInt');
    if (api is int) _androidApi = api;
  } on MissingPluginException {
    // Not on a device: say it.
  } on PlatformException {
    // Nor here.
  }
}

/// Android's API level, as a test's phone has it.
@visibleForTesting
void setAndroidApiForTest(int api) => _androidApi = api;

/// Whether we say ourselves that something was copied, here: core's rule
/// for this system.
bool appConfirmsCopy() => switch (defaultTargetPlatform) {
      TargetPlatform.android => Pure.appConfirmsCopy('android', api: _androidApi),
      TargetPlatform.iOS => Pure.appConfirmsCopy('ios'),
      TargetPlatform.macOS => Pure.appConfirmsCopy('mac'),
      TargetPlatform.windows => Pure.appConfirmsCopy('windows'),
      TargetPlatform.linux || TargetPlatform.fuchsia => Pure.appConfirmsCopy('linux'),
    };

/// What a copy puts on the clipboard, as core names it
/// (guild_core::copied::What): core says how each goes.
enum Copying {
  /// The encrypted backup's recovery key.
  recoveryKey('recovery_key'),

  /// A webhook's address (its token lets anyone post).
  webhookUrl('webhook_url'),

  /// A link made to be passed on: an invite, a group's, a call's, a
  /// sticker pack's, the source code's.
  link('link'),

  /// Anything else: an id, a name, a number, a template, the debug log.
  text('text');

  const Copying(this.core);

  /// Core's name for it.
  final String core;
}

/// A test's shorter wait before a secret comes off the clipboard (core's
/// is a minute); null: core's.
int? _clearAfterForTest;

@visibleForTesting
void setSecretClearForTest(int? secs) => _clearAfterForTest = secs;

/// Puts [text], a [what], on the clipboard as core says it goes.
Future<void> copyOnly(String text, Copying what) async {
  final h = Pure.copyHandling(what.core);
  final phone = defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;
  if (h['secret'] == true && phone) {
    // MainActivity's and AppDelegate's copySecret.
    await _files.invokeMethod<void>('copySecret', {'text': text, 'clearAfterSecs': _clearAfterForTest ?? h['clear_after_secs']});
    return;
  }
  await Clipboard.setData(ClipboardData(text: text));
}

/// Puts [text], a [what], on the clipboard, then has [say] tell [words]
/// where the system doesn't confirm a copy itself.
Future<void> copyText(String text, String words, void Function(String) say, {required Copying what}) async {
  await copyOnly(text, what);
  if (appConfirmsCopy()) say(words);
}
