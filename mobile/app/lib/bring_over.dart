// The old sigcord bringing everything over to the new one, once that's
// linked and waiting: what doesn't come along is asked about first, then a
// screen covers this app while it catches up with Signal, makes the copy
// and opens the new one with it. So nothing here changes that the copy
// doesn't have. This app goes on receiving until the new one says it has
// restored (move.dart's stopHere). See docs/design/updates.md, "The move".

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'app_lock.dart';
import 'appearance.dart';
import 'main.dart' show appDataDir;
import 'mod_reason.dart' show confirmAsk;
import 'move_offer.dart' show MoveOffer;
import 'scheduled.dart' show Scheduling;
import 'store.dart' show GuildStore, Json;
import 'theme.dart';
import 'updates.dart' show UpdateNative;

/// A backup for the new app: its file and recovery key, which is only ever
/// in memory here.
typedef MoveCopy = ({String path, String key});

/// What the account open here does for the move (tests stand in for it).
class MoveOut {
  MoveOut(this.store);
  final GuildStore store;

  UpdateNative get _native => store.updates.native;
  String get me => store.me;

  /// Scheduled messages and what hasn't been sent stay here: go on?
  Future<bool> ask(BuildContext context) => store.askLeavingScheduled(context, 'move');

  /// All that waited at Signal for this copy is in: null. Else the question
  /// whether to go on without it.
  Future<Json?> catchUp() async => (await store.guild.call('catch_up', {'seconds': 45}) as Map?)?.cast<String, dynamic>();

  Future<bool> goOn(BuildContext context, Json ask) => confirmAsk(context, store, ask);

  /// One at a time: a second, after going back and starting again, would
  /// take the first one's file away as it's written.
  static Future<void> _copying = Future.value();

  static Directory get _dir => Directory('${appDataDir()}/move');
  static Future<void> _clear() async {
    if (await _dir.exists()) await _dir.delete(recursive: true);
  }

  /// One this app ended in the middle of making, as big as everything is and
  /// no use to anyone.
  static Future<void> clearLeft() => _copying = _copying.then((_) => _clear()).catchError((Object e) => debugPrint('move: a copy that was left: $e'));

  Future<MoveCopy> copy() {
    final c = _copying.then((_) async {
      final dir = _dir;
      await _clear();
      await dir.create(recursive: true);
      final path = '${dir.path}/sigcord-move.sgbackup';
      return (path: path, key: await store.guild.call('export_backup', {'path': path, 'moving': true}) as String);
    });
    _copying = c.then((_) {}, onError: (_) {});
    return c;
  }

  /// Opens the new app with it: '' once it's open, else why not.
  Future<String> handOver(MoveCopy c) => _native.moveOpen(
      backup: c.path, key: c.key, me: store.me, demo: store.demo, theme: Appearance.instance.choice, lock: AppLock.instance.on);

  Future<void> openNew() => _native.openNew();

  /// Not after all: the copy goes.
  Future<void> drop() async {
    await _native.moveBack();
    await clearLeft();
  }
}

/// Bring everything over, from the move screen's button or as the new app
/// asked for it: asked again, it has lost the copy it had (it ended before
/// that was in place), so it gets another.
Future<void> bringOver(BuildContext context, MoveOut out, MoveOffer beside) async {
  if (_BringingScreenState.open case final s?) return s.askedAgain();
  if (!await out.ask(context) || !context.mounted || _BringingScreenState.open != null) return;
  await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => BringingScreen(out: out, beside: beside)));
}

enum _At { catchingUp, copying, opening, there, failed }

/// Covers the old app from before the copy is made until it has stopped, or
/// the person goes back.
class BringingScreen extends StatefulWidget {
  const BringingScreen({super.key, required this.out, required this.beside});
  final MoveOut out;
  final MoveOffer beside;

  @override
  State<BringingScreen> createState() => _BringingScreenState();
}

class _BringingScreenState extends State<BringingScreen> {
  static _BringingScreenState? open;

  _At at = _At.catchingUp;
  String error = '';

  /// Which try: gone back from, or begun again, the one before stops.
  int _try = 0;

  @override
  void initState() {
    super.initState();
    open = this;
    unawaited(_run());
  }

  @override
  void dispose() {
    if (open == this) open = null;
    _try++;
    super.dispose();
  }

  /// One that's still being made goes to it as it is.
  void askedAgain() {
    if (at == _At.there || at == _At.failed) unawaited(_run());
  }

  Future<void> _run() async {
    final mine = ++_try;
    bool on() => mounted && mine == _try;
    void say(_At a, [String why = '']) => setState(() {
          at = a;
          error = why;
        });
    final out = widget.out;
    say(_At.catchingUp);
    try {
      final behind = await out.catchUp();
      if (!mounted || !on()) return;
      if (behind != null) {
        final go = await out.goOn(context, behind);
        if (!on()) return;
        if (!go) return _back();
      }
      say(_At.copying);
      final c = await out.copy();
      if (!on()) return;
      say(_At.opening);
      final why = await out.handOver(c);
      if (on()) say(why.isEmpty ? _At.there : _At.failed, why);
    } catch (e) {
      if (on()) say(_At.failed, '$e');
    }
  }

  void _back() {
    unawaited(widget.out.drop());
    Navigator.of(context).pop();
  }

  /// What the new app said of the copy, once it had it.
  String? get _refused => switch (widget.beside.refused) {
        'space' => 'The new sigcord had no room for the copy: it needs about ${widget.beside.need} free. Make room, then try again.',
        'failed' => 'The copy didn’t reach the new sigcord.',
        _ => null,
      };

  @override
  Widget build(BuildContext context) => PopScope(
        canPop: false,
        child: Scaffold(
          backgroundColor: Palette.rail,
          body: SafeArea(
            child: Center(
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(28),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 420),
                  child: ListenableBuilder(listenable: widget.beside, builder: (context, _) => _body()),
                ),
              ),
            ),
          ),
        ),
      );

  Widget _body() {
    final why = at == _At.failed ? error : (at == _At.there ? _refused : null);
    final (title, text) = why != null
        ? ('That didn’t work', 'Nothing here has changed, and this copy of sigcord works as before.')
        : switch (at) {
            _At.there => (
                'Carry on in the new sigcord',
                'It has the copy and is putting everything in place. This one keeps receiving until that’s done, then stops by itself.'
              ),
            _At.catchingUp => ('Bringing everything over…', 'Getting the last of your messages from Signal.'),
            _ => ('Bringing everything over…', 'Making a copy of your servers, settings and message history. With a long history this takes a while.'),
          };
    final wide = FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 14));
    return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (why == null && at != _At.there)
        const Center(child: SizedBox(width: 44, height: 44, child: CircularProgressIndicator(strokeWidth: 3)))
      else
        Icon(why != null ? Icons.error_outline_rounded : Icons.drive_file_move_rounded, size: 56, color: why != null ? Palette.danger : Palette.blurple),
      const SizedBox(height: 20),
      Semantics(
        header: true,
        liveRegion: true,
        child: Text(title, textAlign: TextAlign.center, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
      ),
      const SizedBox(height: 10),
      if (why != null) ...[
        Text(why, textAlign: TextAlign.center, style: TextStyle(color: Palette.danger, height: 1.35)),
        const SizedBox(height: 8),
      ],
      Text(text, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, height: 1.35)),
      const SizedBox(height: 28),
      if (why != null)
        FilledButton(onPressed: _run, style: wide, child: const Text('Try again'))
      else if (at == _At.there)
        FilledButton.icon(
          onPressed: widget.out.openNew,
          style: wide,
          icon: const Icon(Icons.open_in_new_rounded, size: 18),
          label: const Text('Open the new sigcord'),
        ),
      const SizedBox(height: 4),
      TextButton(onPressed: _back, child: const Text('Go back to this copy')),
    ]);
  }
}

/// The new app has everything, and a message is still on its way out of this
/// one: it goes first (core's words: leaving_last), or the person stops this
/// one now.
class LastSendsScreen extends StatelessWidget {
  const LastSendsScreen({super.key, required this.ask, required this.onStop});
  final ValueNotifier<Json?> ask;
  final VoidCallback onStop;

  @override
  Widget build(BuildContext context) => Scaffold(
        backgroundColor: Palette.rail,
        body: SafeArea(
          child: Center(
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(28),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 420),
                child: ValueListenableBuilder(
                  valueListenable: ask,
                  builder: (context, a, _) => Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                    const Center(child: SizedBox(width: 44, height: 44, child: CircularProgressIndicator(strokeWidth: 3))),
                    const SizedBox(height: 20),
                    Text('${a?['title'] ?? ''}',
                        textAlign: TextAlign.center, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
                    const SizedBox(height: 10),
                    Text('${a?['body'] ?? ''}', textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, height: 1.35)),
                    const SizedBox(height: 28),
                    TextButton(onPressed: onStop, child: Text('${a?['action'] ?? ''}', style: TextStyle(color: Palette.danger))),
                  ]),
                ),
              ),
            ),
          ),
        ),
      );
}
