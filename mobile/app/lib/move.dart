// sigcord has moved: from the old Android package
// (org.signalguilds.signal_guilds, signed with the Mac's debug key) to
// com.noblejury.sigcord, signed with sigcord's own release key. To Android that's
// another app, which installs beside the old one. So the old app walks
// people over: install the new app, link it, and once it's linked bring
// everything over (bring_over.dart). The new app restores it and tells the
// old one, which goes on receiving until then, stops for good, and only says
// where sigcord went. The new app may be here already, from Google Play:
// then there's nothing to install (move_offer.dart). Its own side is
// move_in.dart. See docs/design/updates.md, "The move", and Move.kt.

import 'dart:async';

import 'package:flutter/foundation.dart' show kReleaseMode;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'app_lock.dart';
import 'background.dart' show NativeBackground;
import 'bring_over.dart';
import 'main.dart' show StartScreen, appNavigator;
import 'move_in.dart';
import 'move_offer.dart';
import 'move_restore.dart' show staysBehind;
import 'scheduled_alarms.dart';
import 'store.dart' show GuildStore, Json;
import 'theme.dart';
import 'updates.dart';

/// The old app, its account open (main.dart calls this): offers the move
/// whenever the new app is on this phone (the demo too, but in a release),
/// shows the move screen when the new app asks for it, and once the move is
/// done (the new app has restored, or the person says so), stops.
void watchForMove(GuildStore store) {
  final u = store.updates;
  var done = false;
  void check() {
    if (done || !u.moved) return;
    done = true;
    MoveNative.show.removeListener(_shown);
    unawaited(stopHere(store));
  }

  u.addListener(check);
  if (store.demo && kReleaseMode) return;
  _showFor = store;
  unawaited(u.beside.start().then((old) async {
    if (!old || done) return;
    unawaited(MoveOut.clearLeft());
    // Heard here too: the updater may be off (update.json empty).
    u.native.onMoved(u.stopped);
    await MoveNative().account(true, who: store.me, demo: store.demo);
    MoveNative.show
      ..removeListener(_shown)
      ..addListener(_shown);
    // Asked for as we were opened.
    await _shown();
  }));
}

/// Asked for its move screen by the new app, as we were opened or while we
/// ran: taken, so it's shown once. Linked, the new one has asked for
/// everything too ([UpdateNative.moveWanted]; only it can), and gets it if
/// it's this account's.
Future<void> _shown() async {
  if (!await MoveNative().shows()) return;
  final u = _showFor?.updates;
  if (u == null) return;
  final wanted = await u.native.moveWanted();
  await u.beside.refresh();
  AppLock.instance.whenOpen(() {
    final store = _showFor;
    if (store == null || store.updates.moved || appNavigator.currentContext == null) return;
    openMoveOf(appNavigator.currentState!, store);
    if (wanted == store.me) unawaited(bringOver(appNavigator.currentContext!, MoveOut(store), store.updates.beside));
  });
}

GuildStore? _showFor;

/// The move screen.
void openMoveOf(NavigatorState nav, GuildStore store) => _openMove(nav, store.updates, MoveOut(store));

void openMove(BuildContext context, UpdateWatcher updates, MoveOut? out) => _openMove(Navigator.of(context), updates, out);

/// One at a time.
void _openMove(NavigatorState nav, UpdateWatcher updates, MoveOut? out) {
  if (_MoveScreenState.open > 0) return;
  unawaited(nav.push(MaterialPageRoute<void>(builder: (_) => MoveScreen(updates: updates, out: out))));
}

/// This copy has moved: what's still on its way out goes first, then the
/// account stops, so nothing more goes to or comes from Signal here, and only
/// where sigcord went is shown.
Future<void> stopHere(GuildStore store) async {
  void only(Widget screen) => appNavigator.currentState?.pushAndRemoveUntil(MaterialPageRoute<void>(builder: (_) => screen), (_) => false);
  unawaited(LaterAlarms.stop());
  final last = ValueNotifier<Json?>(null);
  final now = Completer<void>();
  while (!now.isCompleted) {
    final ask = await store.guild.call('scheduled_leaving', {'leaving': 'moved'}).catchError((_) => null) as Map?;
    if (ask == null) break;
    final first = last.value == null;
    last.value = ask.cast<String, dynamic>();
    if (first) only(LastSendsScreen(ask: last, onStop: () => now.isCompleted ? null : now.complete()));
    await Future.any([now.future, Future<void>.delayed(const Duration(seconds: 1))]);
  }
  only(MovedScreen(native: store.updates.native));
  unawaited(NativeBackground.setStay(false));
  try {
    await store.guild.stop();
  } catch (e) {
    debugPrint('move: stopping the account: $e');
  }
  // Its last notifications too.
  await store.updates.native.moveStop();
}

/// The move, from the old app: Show me on the update banner (updates.dart).
class MoveScreen extends StatefulWidget {
  const MoveScreen({super.key, required this.updates, this.out});
  final UpdateWatcher updates;

  /// The account open here (bring_over.dart).
  final MoveOut? out;

  @override
  State<MoveScreen> createState() => _MoveScreenState();
}

class _MoveScreenState extends State<MoveScreen> with WidgetsBindingObserver {
  /// How many are open (one: [openMove]).
  static int open = 0;

  UpdateWatcher get u => widget.updates;
  String get name => u.offer?.name ?? 'the new version';

  MoveOffer get beside => u.beside;

  /// The new app is installed here, signed with sigcord's key or Google's.
  bool get installed => beside.here || u.newApp == 'installed';

  /// ... and can still be given everything.
  bool get ready => installed && beside.takes && !beside.setUp;

  @override
  void initState() {
    super.initState();
    open++;
    WidgetsBinding.instance.addObserver(this);
    unawaited(beside.refresh());
  }

  @override
  void dispose() {
    open--;
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(beside.refresh());
  }

  Future<void> _stop() async {
    final go = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        scrollable: true,
        title: const Text('Stop this copy?'),
        content: const Text(
          'It stops for good: it won’t send or receive anything more, and only says where sigcord went. Do this once '
          'the new app has your account and servers.',
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Stop this copy')),
        ],
      ),
    );
    if (go != true) return;
    u.stopped();
  }

  /// The new app's install, as a step: done already, wherever it came from.
  Widget _install() {
    if (installed && !beside.takes) {
      return MoveStep(
        n: 1,
        title: 'Update the new app',
        body: beside.fromPlay
            ? 'It’s on this phone, but this version of it can’t take anything over yet. Update it in Google Play, then come back here.'
            : 'It’s on this phone, but this version of it can’t take anything over yet. Open it and let it update, then come back here.',
        action: FilledButton.icon(
          onPressed: () => beside.fromPlay ? MoveNative().store() : u.native.openNew(),
          icon: const Icon(Icons.system_update_rounded, size: 18),
          label: Text(beside.fromPlay ? 'Open Google Play' : 'Open the new sigcord'),
        ),
      );
    }
    // Uninstalled half-way, with nothing from the update group to put back.
    final nothing = !installed && u.moveApk == null;
    return MoveStep(
      n: 1,
      title: 'Install the new app',
      body: nothing
          ? 'It isn’t on this phone${beside.gone ? ' any more' : ''}. Install it where you got it, or wait for the update group to offer it, then come back here.'
          : installed
              ? 'It’s on this phone, beside this copy.'
              : 'Android asks you to confirm. Nothing here changes or goes.',
      done: installed ? (beside.fromPlay ? 'Installed, from Google Play' : 'Installed') : null,
      note: installed
          ? null
          : switch (u.newApp) {
              'permission' => 'Allow “Install unknown apps” for sigcord, then come back here.',
              'confirming' => 'Confirm on Android’s screen.',
              _ => null,
            },
      error: installed ? null : u.moveError,
      action: installed || nothing
          ? null
          : FilledButton.icon(
              onPressed: u.newApp == 'confirming' ? null : u.installNewApp,
              icon: const Icon(Icons.install_mobile_rounded, size: 18),
              label: const Text('Install'),
            ),
    );
  }

  /// The new app was set up by itself: nothing can go in any more. What
  /// can be done instead of leaving the two running.
  Widget _setUpAlready() => Padding(
        padding: const EdgeInsets.only(top: 14),
        child: Material(
          color: Palette.sidebar,
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10), side: BorderSide(color: Palette.blurple)),
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Semantics(
                header: true,
                liveRegion: true,
                child: Text('The new sigcord is set up already', style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700, fontSize: 15.5)),
              ),
              const SizedBox(height: 4),
              Text(
                'What’s here can only go into a sigcord that has just been linked, and that one is in use already. To bring '
                'everything over, start it over: in its App info, tap Storage, then Clear storage. That deletes what the new '
                'one has, nothing here. Then come back here and go on.',
                style: TextStyle(color: Palette.muted, height: 1.35),
              ),
              const SizedBox(height: 10),
              FilledButton.icon(
                onPressed: () => MoveNative().info(other: true),
                icon: const Icon(Icons.info_outline_rounded, size: 18),
                label: const Text('App info of the new sigcord'),
              ),
              const SizedBox(height: 10),
              Text('Happy with it as it is? Stop this copy instead, below, so only one runs.', style: TextStyle(color: Palette.muted, height: 1.35)),
            ]),
          ),
        ),
      );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: Listenable.merge([u, beside]),
        builder: (context, _) {
          final muted = TextStyle(color: Palette.muted, height: 1.35);
          final out = widget.out;
          final why = beside.waiting && beside.anothers
              ? 'The new sigcord is linked to another Signal account, so nothing from here can go to it. Start it over (its App info, '
                  'Storage, Clear storage), and link it to this account.'
              : null;
          return Scaffold(
            appBar: AppBar(title: const Text('sigcord has moved')),
            body: ListView(padding: const EdgeInsets.all(20), children: [
              Text(
                installed
                    ? 'The new sigcord is on this phone, beside this copy. It’s where updates come from now. Your servers, settings '
                        'and history go over to it. Then this copy stops.'
                    : 'sigcord $name is a new app, signed with sigcord’s own key instead of the old testing one, and it’s '
                        'where updates come from now. It installs beside this copy, nothing uninstalled first, and your servers, '
                        'settings and history go over to it. Then this copy stops.',
                style: TextStyle(color: Palette.text, height: 1.35),
              ),
              if (beside.setUp) _setUpAlready(),
              _install(),
              MoveStep(
                n: 2,
                title: 'Link it',
                body: 'Open the new one and link it to your Signal account as you did this one (Signal on your phone: Settings › '
                    'Linked devices). Nothing changes here yet: this copy keeps working.',
                done: beside.waiting ? 'Linked' : null,
                action: beside.waiting
                    ? null
                    : FilledButton.icon(
                        onPressed: ready ? () => u.native.openNew() : null,
                        icon: const Icon(Icons.open_in_new_rounded, size: 18),
                        label: const Text('Open the new sigcord'),
                      ),
              ),
              MoveStep(
                n: 3,
                title: 'Bring everything over',
                body: 'Once it’s linked, the new one asks for your servers, settings and message history. You can start that here '
                    'too. Messages that come meanwhile aren’t missed.\n\n$staysBehind',
                error: why,
                action: out == null
                    ? null
                    : FilledButton.icon(
                        onPressed: ready && beside.waiting && why == null ? () => bringOver(context, out, beside) : null,
                        icon: const Icon(Icons.drive_file_move_rounded, size: 18),
                        label: const Text('Bring everything over'),
                      ),
              ),
              const MoveStep(
                n: 4,
                title: 'This copy stops',
                body: 'By itself, once the new one has everything. Until then nothing is lost, whatever happens to the new one. '
                    'Then you can uninstall this one.',
              ),
              if (AppLock.instance.on)
                Padding(
                  padding: const EdgeInsets.only(top: 14),
                  child: Text('App lock doesn’t come along: turn it on in the new sigcord’s settings too.', style: TextStyle(color: Palette.text, height: 1.35)),
                ),
              const SizedBox(height: 18),
              Text('Set the new app up another way?', style: muted),
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton(onPressed: _stop, child: const Text('Stop this copy now')),
              ),
              Text('Not now? This copy keeps working, but gets no more updates.', style: muted),
            ]),
          );
        },
      );
}

/// What the old app shows, and all it does, once it has moved.
class MovedScreen extends StatefulWidget {
  const MovedScreen({super.key, this.native});
  final UpdateNative? native;

  @override
  State<MovedScreen> createState() => _MovedScreenState();
}

class _MovedScreenState extends State<MovedScreen> with WidgetsBindingObserver {
  late final UpdateNative native = widget.native ?? UpdateNative();
  bool installed = false;

  /// The new app is gone from this phone, or has no account (uninstalled,
  /// or cleared: the two look alike), so all there was is only here. This
  /// copy may run again.
  bool alone = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _refresh();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _refresh();
  }

  Future<void> _refresh() async {
    final t = await native.moveState();
    final here = t['pinned'] == true;
    final said = here && t['takes'] != false ? await native.newState() : null;
    if (mounted) {
      setState(() {
        installed = here;
        alone = !here || (said != null && said['linked'] == false);
      });
    }
  }

  Future<void> _again() async {
    if (!await native.moveAgain()) return _refresh();
    await appNavigator.currentState?.pushAndRemoveUntil(MaterialPageRoute<void>(builder: (_) => const StartScreen()), (_) => false);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
        backgroundColor: Palette.rail,
        body: SafeArea(
          child: Center(
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(28),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 420),
                child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  Icon(Icons.drive_file_move_rounded, size: 56, color: Palette.blurple),
                  const SizedBox(height: 18),
                  Text('sigcord moved',
                      textAlign: TextAlign.center, style: TextStyle(fontSize: 26, fontWeight: FontWeight.w800, color: Palette.header)),
                  const SizedBox(height: 10),
                  Text(alone ? 'Your servers and history are still here.' : 'Open the new app, then uninstall this one.',
                      textAlign: TextAlign.center, style: TextStyle(fontSize: 16, color: Palette.text, height: 1.35)),
                  const SizedBox(height: 10),
                  Text(
                    alone
                        ? '${installed ? 'The new sigcord on this phone has no account' : 'The new sigcord isn’t on this phone any more'}, '
                            'and this copy has stopped. Use it again, and move once more whenever you like. Don’t uninstall it before '
                            'that: what it has goes with it.'
                        : 'This copy has stopped: it doesn’t send or receive anything, so your account runs in the new sigcord '
                            'only.',
                    textAlign: TextAlign.center,
                    style: TextStyle(color: Palette.muted, height: 1.35),
                  ),
                  const SizedBox(height: 28),
                  if (alone) ...[
                    FilledButton.icon(
                      onPressed: _again,
                      style: FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 14)),
                      icon: const Icon(Icons.restart_alt_rounded, size: 18),
                      label: const Text('Use this copy again'),
                    ),
                    const SizedBox(height: 10),
                  ] else ...[
                    FilledButton.icon(
                      onPressed: () => native.openNew(),
                      style: FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 14)),
                      icon: const Icon(Icons.open_in_new_rounded, size: 18),
                      label: const Text('Open the new sigcord'),
                    ),
                    const SizedBox(height: 10),
                  ],
                  OutlinedButton.icon(
                    onPressed: () => native.appInfo(),
                    style: OutlinedButton.styleFrom(
                        foregroundColor: Palette.header,
                        side: BorderSide(color: Palette.divider),
                        padding: const EdgeInsets.symmetric(vertical: 14)),
                    icon: const Icon(Icons.info_outline_rounded, size: 18),
                    label: const Text('Open App info'),
                  ),
                  const SizedBox(height: 6),
                  if (!alone) Text('Uninstall it there.', textAlign: TextAlign.center, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
                  if (!alone) ...[
                    const SizedBox(height: 20),
                    Text(
                      'Signal on your phone still lists this copy under Settings › Linked devices: remove the older of the '
                      'two sigcords there.',
                      textAlign: TextAlign.center,
                      style: TextStyle(fontSize: 12.5, color: Palette.muted, height: 1.35),
                    ),
                  ],
                ]),
              ),
            ),
          ),
        ),
      );
}

/// The new app, given a backup by an old one from before it was linked first:
/// link, then it can be restored (main.dart's start screen shows this instead
/// of its buttons).
class MoveInCard extends StatelessWidget {
  const MoveInCard({super.key, required this.onLink, required this.onSkip});
  final VoidCallback onLink;
  final VoidCallback onSkip;

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
        Container(
          padding: const EdgeInsets.all(14),
          decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(10)),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text('Moving in', style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700, fontSize: 16)),
            const SizedBox(height: 6),
            Text(
              'Your backup from the old sigcord is here. Link this app to your Signal account, as you did the old one, '
              'and you can restore it straight after.',
              style: TextStyle(color: Palette.muted, height: 1.35),
            ),
          ]),
        ),
        const SizedBox(height: 16),
        FilledButton(
          onPressed: onLink,
          style: FilledButton.styleFrom(backgroundColor: Palette.blurple, padding: const EdgeInsets.symmetric(vertical: 16)),
          child: const Text('Link your Signal account'),
        ),
        const SizedBox(height: 4),
        TextButton(onPressed: onSkip, child: Text('Set up without it', style: TextStyle(color: Palette.muted))),
      ]);
}

/// A numbered step of the move.
class MoveStep extends StatelessWidget {
  const MoveStep({super.key, required this.n, required this.title, required this.body, this.action, this.done, this.note, this.error});
  final int n;
  final String title;
  final String body;
  final Widget? action;
  final String? done;

  /// Where it's got to, when that's up to the person (Android's screens).
  final String? note;
  final String? error;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(top: 14),
        child: Material(
          color: Palette.sidebar,
          borderRadius: BorderRadius.circular(10),
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              CircleAvatar(
                radius: 13,
                backgroundColor: Palette.blurple,
                child: Text('$n', style: TextStyle(color: Palette.onAccent, fontWeight: FontWeight.w700, fontSize: 13)),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(title, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700, fontSize: 15.5)),
                  const SizedBox(height: 4),
                  Text(body, style: TextStyle(color: Palette.muted, height: 1.35)),
                  if (done != null) ...[
                    const SizedBox(height: 8),
                    Row(children: [
                      Icon(Icons.check_circle_rounded, size: 18, color: Palette.blurple),
                      const SizedBox(width: 6),
                      Expanded(child: Text(done!, style: TextStyle(color: Palette.text))),
                    ]),
                  ],
                  if (note != null) ...[
                    const SizedBox(height: 8),
                    Text(note!, style: TextStyle(color: Palette.text)),
                  ],
                  if (error != null) ...[
                    const SizedBox(height: 8),
                    Text(error!, style: TextStyle(color: Palette.danger)),
                  ],
                  if (action != null) ...[
                    const SizedBox(height: 10),
                    action!,
                  ],
                ]),
              ),
            ]),
          ),
        ),
      );
}
