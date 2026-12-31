// The old sigcord offering to move, when it finds the new one on this phone
// (com.noblejury.sigcord, from Google Play or anywhere, signed with our key
// or Google's: Move.kt, Moving.kt). At start, on coming back, and when it's
// installed meanwhile, with no post in the update group: a banner, whose
// Show me opens the move screen (move.dart), its install step done. Later
// puts it off for a day; Settings keeps it. Without the new app here, the
// update group's offer goes on as before (updates.dart). See
// docs/design/updates.md, "The move".

import 'dart:async';

import 'package:flutter/foundation.dart' show mapEquals;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'move_in.dart';
import 'store.dart' show Json;
import 'updates.dart' show UpdateNative;

/// The new sigcord beside this, the old one: whether it's here, and how it
/// stands. Nothing in the new app.
class MoveOffer extends ChangeNotifier with WidgetsBindingObserver {
  MoveOffer(this.native, {DateTime Function()? now}) : _now = now ?? DateTime.now;
  final UpdateNative native;
  final DateTime Function() _now;

  /// How long Later puts the banner off.
  static const again = Duration(days: 1);

  /// UpdateNative.moveState's answer.
  Json state = const {};

  /// How far the new app is, by its own word (UpdateNative.newState); null
  /// if it didn't say (not there, too old).
  Json? said;

  bool? get linked => said?['linked'] as bool?;

  /// It's linked, and waits for what we bring over.
  bool get waiting => here && said?['waiting'] == true;

  /// ... but to another account.
  bool get anothers => said?['same'] == false;

  /// It was here, and isn't now.
  bool gone = false;

  bool _listening = false;
  bool _disposed = false;

  /// The new app is installed here, and signed as it should be.
  bool get here => state['old'] == true && state['pinned'] == true;

  /// Its build knows how to take the backup in.
  bool get takes => state['takes'] != false;

  /// Google Play installed it, so Play updates it.
  bool get fromPlay => state['play'] == true;

  /// Why it couldn't take the last copy in: "space" or "failed", until the
  /// next one ("linked" is [setUp]).
  String? get refused => switch (state['refused']) { 'space' => 'space', 'failed' => 'failed', _ => null };
  String get need => state['need'] as String? ?? '';

  /// It's set up already, so a backup can't go in. Its own word first: it
  /// may have been started over since it refused one.
  bool get setUp => here && (linked ?? state['refused'] == 'linked');

  /// The banner is put off. A clock set back doesn't hide it for longer.
  bool get putOff {
    final at = (state['later'] as num?)?.toInt() ?? 0;
    final since = _now().millisecondsSinceEpoch - at;
    return since >= 0 && since < again.inMilliseconds;
  }

  bool get banner => here && state['moved'] != true && !putOff;

  /// In the old app, with an account open (move.dart).
  Future<bool> start() async {
    await refresh();
    if (state['old'] != true || _disposed) return false;
    if (!_listening) {
      _listening = true;
      WidgetsBinding.instance.addObserver(this);
      MoveNative.changed.addListener(refresh);
      native.onRefused(refresh);
    }
    return true;
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(refresh());
  }

  Future<void> refresh() async {
    final was = here;
    final s = await native.moveState();
    if (_disposed) return;
    state = s;
    gone = !here && (gone || was);
    if (!here) said = null;
    notifyListeners();
    if (!here || !takes) return;
    // Its own word: it may have to be started for it.
    final t = await native.newState();
    if (_disposed || !here || mapEquals(t, said)) return;
    said = t;
    notifyListeners();
  }

  Future<void> later() async {
    final at = _now().millisecondsSinceEpoch;
    state = {...state, 'later': at};
    notifyListeners();
    await native.moveLater(at);
  }

  @override
  void dispose() {
    _disposed = true;
    if (_listening) {
      WidgetsBinding.instance.removeObserver(this);
      MoveNative.changed.removeListener(refresh);
    }
    super.dispose();
  }
}

/// "The new sigcord is on this phone", over the chat (updates.dart's banner
/// shows it in its place).
class MoveBanner extends StatelessWidget {
  const MoveBanner({super.key, required this.offer, required this.onShow});
  final MoveOffer offer;
  final VoidCallback onShow;

  @override
  Widget build(BuildContext context) => MoveLine(
        icon: Icons.drive_file_move_outlined,
        text: offer.waiting
            ? 'The new sigcord is linked, and waits for your servers and history.'
            : 'The new sigcord is on this phone. Move your servers and history to it.',
        action: 'Show me',
        onAction: onShow,
        later: 'Later',
        onLater: offer.later,
      );
}

/// Settings (home.dart), in the old app: the move, also with the banner put
/// off, whenever there's a new app to move to ([offered]: the update
/// group's, not installed yet).
class MoveTile extends StatelessWidget {
  const MoveTile({super.key, required this.offer, required this.offered, required this.onTap});
  final MoveOffer offer;
  final bool offered;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: offer,
        builder: (context, _) => !offer.here && !offered
            ? const SizedBox.shrink()
            : ListTile(
                leading: const Icon(Icons.drive_file_move_outlined),
                title: const Text('Move to the new sigcord'),
                subtitle: Text(offer.here ? 'It’s on this phone. Your servers, settings and history come along' : 'With your servers, settings and history'),
                onTap: onTap,
              ),
      );
}
