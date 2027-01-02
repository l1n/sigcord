// Our messages on their way out (see DESIGN.md, Sending files). The core
// shows such a message at once with a 'sending' state; here its text is
// faded until it's sent, and each of its files gets a strip over its foot:
// "Preparing…" while its files are copied and readied, a ring with the
// percentage (a spinner where the backend can't count bytes) and ✕ while
// it uploads, then "Couldn't send" with Retry and Delete (and Verify
// first, when Signal's spam check held it up: captcha.dart; Delete alone
// when its file went before it was copied; "Couldn't make the thread" for
// a new post that went without it). Over the file, not under it, so the row is the same height
// before and after, and the chat doesn't move when it's sent. A text
// alone gets no strip while it goes (one under every message would
// flash), only the "Couldn't send" line if it fails.

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'captcha.dart';
import 'native.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// Each sending message's latest state, from the core's 'upload' changes,
/// so a step of an upload redraws its strip alone, not the whole chat.
class Uploads {
  static final _latest = <String, ValueNotifier<Json>>{};

  static String _key(Object? group, Object? sentAt) => '$group:$sentAt';

  /// An 'upload' change: {group, sent_at, sending}.
  static void apply(Json c) {
    final s = c['sending'];
    if (s is! Map) return;
    final state = s.cast<String, dynamic>();
    final n = _latest[_key(c['group'], c['sent_at'])];
    if (n != null) {
      n.value = state;
      return;
    }
    _latest[_key(c['group'], c['sent_at'])] = ValueNotifier(state);
    // Sent ones leave no trace in the chat; keep only the recent few.
    if (_latest.length > 64) _latest.remove(_latest.keys.first);
  }

  /// [msg]'s state, kept up to date: its view's until a change comes.
  static ValueListenable<Json> of(Json msg) =>
      _latest.putIfAbsent(_key(msg['group'], msg['sent_at']), () => ValueNotifier((msg['sending'] as Map).cast<String, dynamic>()));

  @visibleForTesting
  static void clear() => _latest.clear();
}

/// What the strip's buttons do (the tile wires them to the store).
class SendingActions {
  const SendingActions({this.cancel, this.retry, this.delete, this.verify});
  final VoidCallback? cancel;
  final VoidCallback? retry;
  final VoidCallback? delete;

  /// Held up by Signal's spam check: answer it (then it goes by itself).
  final void Function(BuildContext)? verify;

  /// What one of core's offers does ([offersOf]).
  VoidCallback? of(BuildContext context, Json offer) => switch (offer['does']) {
        'verify' => verify == null ? null : () => verify!(context),
        'retry' => retry,
        'delete' => delete,
        _ => cancel,
      };
}

/// What can be done about a message in the state [s], in order: core's
/// (`guild_core::send_offers`), each {does, label}.
List<Json> offersOf(Json s) => [for (final o in (s['offers'] as List?) ?? const []) (o as Map).cast<String, dynamic>()];

/// A file of a message: faded, with its strip over it, while the message
/// is sending. Always the same shape in the tree, so the file's picture
/// (already loaded) stays put when the sent copy takes over.
class SendingOver extends StatelessWidget {
  const SendingOver({super.key, required this.msg, required this.actions, required this.child});
  final Json msg;
  final SendingActions actions;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final sending = msg['sending'] is Map;
    return Stack(children: [
      Opacity(opacity: sending ? 0.6 : 1, child: child),
      if (sending)
        Positioned(
          left: 0,
          right: 0,
          bottom: 0,
          // Not over a picture still decoding (no size yet) or a tiny one:
          // the fade says it's on its way there.
          child: LayoutBuilder(
            builder: (_, box) => box.maxWidth < 96
                ? const SizedBox.shrink()
                : ValueListenableBuilder<Json>(
                    valueListenable: Uploads.of(msg),
                    builder: (_, s, __) => SendingStrip(s: s, actions: actions),
                  ),
          ),
        ),
    ]);
  }
}

/// A message's text, faded while it's on its way, as Discord greys it.
/// Always the same shape in the tree, so the text keeps its state when the
/// sent copy takes over.
class SendingFade extends StatelessWidget {
  const SendingFade({super.key, required this.sending, required this.child});
  final bool sending;
  final Widget child;

  @override
  Widget build(BuildContext context) => Opacity(opacity: sending ? 0.5 : 1, child: child);
}

/// [builder] with [msg]'s latest state while it's sending ({} once it's
/// sent), as a screen reader's actions follow it. Always the same shape in
/// the tree, as [SendingFade].
class SendingState extends StatelessWidget {
  const SendingState({super.key, required this.msg, required this.builder, required this.child});
  final Json msg;
  final Widget Function(Json state, Widget child) builder;
  final Widget child;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<Json>(
        valueListenable: msg['sending'] is Map ? Uploads.of(msg) : const AlwaysStoppedAnimation<Json>({}),
        builder: (_, s, child) => builder(s, child!),
        child: child,
      );
}

/// For a sending message with no file to put it over: view-once's strip,
/// or a text's "Couldn't send" once it fails (nothing while it goes).
class SendingLine extends StatelessWidget {
  const SendingLine({super.key, required this.msg, required this.actions});
  final Json msg;
  final SendingActions actions;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<Json>(
        valueListenable: Uploads.of(msg),
        builder: (_, s, __) => msg['view_once'] == true || s['stage'] == 'failed'
            ? SendingStrip(s: s, actions: actions, over: false)
            : const SizedBox.shrink(),
      );
}

/// The progress, or the failure, of one sending message.
class SendingStrip extends StatelessWidget {
  const SendingStrip({super.key, required this.s, required this.actions, this.over = true});
  final Json s;
  final SendingActions actions;

  /// Drawn over a file (dark, white text) rather than as a line.
  final bool over;

  static const _icons = {'verify': Icons.verified_user_outlined, 'retry': Icons.refresh_rounded, 'delete': Icons.delete_outline_rounded};

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) => _row(context, box.maxWidth < 240));

  Widget _row(BuildContext context, bool narrow) {
    final fg = over ? Colors.white : Palette.muted;
    final failed = s['stage'] == 'failed';
    final small = TextStyle(fontSize: 13, color: fg);
    // Words where there's room; on a small picture, icons with tooltips.
    Widget button(String label, IconData icon, VoidCallback? onPressed, Key key) => narrow
        ? IconButton(
            key: key,
            tooltip: label,
            onPressed: onPressed,
            icon: Icon(icon, size: 18, color: over ? Colors.white : Palette.link),
            visualDensity: VisualDensity.compact,
            constraints: const BoxConstraints(minWidth: 32, minHeight: 32),
            padding: EdgeInsets.zero,
          )
        : TextButton(
            key: key,
            onPressed: onPressed,
            style: TextButton.styleFrom(
              foregroundColor: over ? Colors.white : Palette.link,
              padding: const EdgeInsets.symmetric(horizontal: 8),
              minimumSize: const Size(0, 32),
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              visualDensity: VisualDensity.compact,
            ),
            child: Text(label, style: const TextStyle(fontWeight: FontWeight.w700)),
          );
    // The strip's words and figures are core's, in the state's JSON
    // (SendingView: label, percent, bytes_label).
    final words = s['label'] as String? ?? '';
    final List<Widget> row;
    if (failed) {
      final why = (s['error'] as String?)?.trim() ?? '';
      row = [
        // Tap the icon or the words for why.
        Expanded(
          // Said when it happens, wherever the reader is: nothing else tells
          // of it but the row far down the chat.
          child: Semantics(container: true, liveRegion: true, label: narrow ? words : null, child: Tooltip(
            // A post without its thread: the reason says it all ("Posted, but…").
            message: why.isEmpty ? words : (s['posted'] == true ? why : '$words: $why'),
            triggerMode: TooltipTriggerMode.tap,
            child: Row(children: [
              Icon(Icons.error_outline_rounded, size: 18, color: over ? const Color(0xFFFF8A80) : Palette.danger),
              const SizedBox(width: 6),
              // On a small picture the icon says it, and its tooltip why.
              if (!narrow)
                Flexible(
                  child: Text(words,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: small.copyWith(color: over ? Colors.white : Palette.danger, fontWeight: FontWeight.w700)),
                ),
            ]),
          )),
        ),
        for (final o in offersOf(s)) button(o['label'] as String, _icons[o['does']]!, actions.of(context, o), ValueKey('send-${o['does']}')),
      ];
    } else {
      final p = (s['percent'] as num?)?.toInt();
      final bytes = narrow ? null : s['bytes_label'] as String?;
      // On a small picture (a GIF is 128 across) the ring says it's
      // sending; the words are the figure alone, if there is one.
      final label = narrow && p != null ? '$p%' : words;
      row = [
        SizedBox(
          width: 18,
          height: 18,
          child: CircularProgressIndicator(
            key: const ValueKey('send-progress'),
            strokeWidth: 2.4,
            value: p == null ? null : p / 100,
            color: over ? Colors.white : Palette.accent,
            backgroundColor: (over ? Colors.white : Palette.muted).withValues(alpha: 0.25),
          ),
        ),
        SizedBox(width: narrow ? 6 : 8),
        Expanded(
          child: Text(Pure.facts([label, bytes]), maxLines: 1, overflow: TextOverflow.ellipsis, style: small),
        ),
        for (final o in offersOf(s))
          IconButton(
            key: ValueKey('send-${o['does']}'),
            tooltip: o['label'] as String,
            onPressed: actions.of(context, o),
            icon: Icon(Icons.close_rounded, size: 18, color: fg),
            visualDensity: VisualDensity.compact,
            constraints: const BoxConstraints(minWidth: 28, minHeight: 32),
            padding: EdgeInsets.zero,
          ),
      ];
    }
    return Container(
      height: 36,
      // As a line, its icon lines up with the message's text.
      padding: EdgeInsets.only(left: over ? (narrow ? 8 : 10) : 0, right: 2),
      decoration: over
          ? const BoxDecoration(color: Color(0xB8000000), borderRadius: BorderRadius.vertical(bottom: Radius.circular(8)))
          : null,
      child: Row(children: row),
    );
  }
}

/// Cancel, Retry and Delete for a sending message, through the core.
extension SendingStore on GuildStore {
  SendingActions sendingActions(Json msg) {
    final args = {'group': msg['group'], 'sent_at': msg['sent_at']};
    return SendingActions(
      // Too late to cancel is fine: it's on its way.
      cancel: () => guild.call('cancel_send', args).catchError((_) => null),
      retry: () => run(() => guild.call('retry_send', args)),
      delete: () => run(() => guild.call('discard_send', args)),
      verify: (context) => verifyChallenge(context, this),
    );
  }
}

/// A reply typed in a notification, through the outbox as the composer
/// sends (FFI start_text), so one that fails stays in its chat, failed,
/// with Retry. [shown] runs once it's queued (it's in the chat now); then
/// this waits for the end ("send_outcome", apart from the other calls, as
/// it holds its thread), as iOS keeps the app running until the answer.
/// Null when sent (or still going after [wait]), else why not.
Future<String?> replyThrough(Guild guild, String group, String text,
    {Future<void> Function()? shown, Duration wait = const Duration(seconds: 25)}) async {
  final Object? at;
  try {
    at = await guild.call('start_text', {'group': group, 'text': text});
  } on NativeError catch (e) {
    // Refused outright: nothing was queued. Core's words, as the desktop's.
    return e.text ?? e.message;
  } catch (e) {
    return e.toString();
  }
  await shown?.call();
  try {
    await guild.callApart('send_outcome', {'group': group, 'sent_at': at, 'wait_ms': wait.inMilliseconds});
  } on NativeError catch (e) {
    // Core's words here too (a refusal Signal made on the way), not its
    // English.
    return e.text ?? e.message;
  } catch (e) {
    return e.toString();
  }
  return null;
}
