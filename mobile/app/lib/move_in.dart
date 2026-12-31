// The new sigcord's side of the move from the old Android package
// (org.signalguilds.signal_guilds), in Google Play's build as in ours: its
// first screen offers it, the old app hands its backup over, and once an
// account is open here, what's left of the old one is said (still running,
// or stopped and ready to go). The old app's side is move.dart and
// move_offer.dart; the native half is MoveIn.kt. See docs/design/updates.md,
// "The move". Nothing of it on iOS.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_lock.dart';
import 'main.dart' show StartScreen, appNavigator;
import 'map_extras.dart' show MapExtrasHub;
import 'privacy_page.dart' show showPrivacy;
import 'pure.dart';
import 'store.dart' show GuildStore, Json;
import 'theme.dart';

/// Something the native side says happened, to whoever's listening.
class MoveNews extends ChangeNotifier {
  void say() => notifyListeners();
}

/// MoveIn.kt, over "signal_guilds/move". Where there's none (iOS, tests)
/// everything is empty.
class MoveNative {
  static const ch = MethodChannel('signal_guilds/move');

  /// The old app opened us again, already running, with its backup.
  static final arrived = MoveNews();

  /// The new app opened us (the old one) again, for the move screen.
  static final show = MoveNews();

  /// The other sigcord was installed, updated or uninstalled.
  static final changed = MoveNews();

  /// Hear them (main.dart, before the first frame).
  static void listen() => ch.setMethodCallHandler((call) async => switch (call.method) {
        'in' => arrived.say(),
        'show' => show.say(),
        'changed' => changed.say(),
        _ => null,
      });

  Future<T?> _call<T>(String method, [Object? args]) async {
    try {
      return await ch.invokeMethod<T>(method, args);
    } on MissingPluginException {
      return null;
    }
  }

  /// The backup the old app handed over, once copied in: {path, name, size,
  /// key, me, demo, early: this one wasn't linked yet, theme}; {refused, need} if it
  /// couldn't be (the old app has heard); or null. In memory: if this app
  /// ends, the old one is asked for another.
  Future<Json?> take() async => (await _call<Map>('take'))?.cast<String, dynamic>();

  /// Done with it: [restored] tells the old app, which stops. Either way
  /// the copy and its key are deleted. Whether the old app heard.
  Future<bool> done({required bool restored}) async => await _call<bool>('done', {'restored': restored}) ?? false;

  /// It can't go in ([why]: "linked"): deleted, and the old app hears.
  Future<void> refuse(String why) => _call('refuse', {'why': why});

  /// The old app, if it's on this phone and really it: {here, knows: its
  /// build knows this move, closed: the banner put away, "running" or
  /// "stopped"}.
  Future<Json> old() async => (await _call<Map>('old'))?.cast<String, dynamic>() ?? const {};

  /// The other app's own word: {linked, moved, same: it's the account that's
  /// linked here (null: not known), demo_account: see main.dart}, or null.
  /// It may have to be started for it, so this can take a moment.
  Future<Json?> ask() async => (await _call<Map>('ask'))?.cast<String, dynamic>();

  /// Opens the old app at its move screen: '' once it's open, else why not.
  Future<String> openOld() async => await _call<String>('openOld') ?? 'It can’t be opened.';

  Future<void> close(String what) => _call('close', {'what': what});

  /// Linked here and waiting: ask the old app to bring everything over (it's
  /// opened next: [openOld]). {ok, why: "account", "nothing"}, or null if
  /// it can't be asked.
  Future<Json?> want() async => (await _call<Map>('want'))?.cast<String, dynamic>();

  /// The handed-over copy is about to be restored ([on]), or something else:
  /// if this app ends right after the restore, the next start knows
  /// ([begun]) to tell the old one.
  Future<void> restoring(bool on) => _call('restoring', {'on': on});
  Future<bool> begun() async => await _call<bool>('begun') ?? false;

  /// App lock was on in the old app, and nobody has said yet that it's off
  /// here ([unlockedSaid]).
  Future<bool> unlocked() async => await _call<bool>('unlocked') ?? false;
  Future<void> unlockedSaid() => _call('unlockedSaid');

  /// Whether an account is open here, or linked and [waiting] for what it
  /// starts with, for the other app to ask about; and [who] it is, which the
  /// other app only hears compared with its own.
  Future<void> account(bool open, {bool waiting = false, String? who, bool demo = false}) =>
      _call('account', {'open': open, 'waiting': waiting, 'who': who, 'demo': demo});

  /// The old app: opened by the new one for its move screen (once).
  Future<bool> shows() async => await _call<bool>('show') ?? false;

  /// Android's App info for this app, or the [other] one: Uninstall and
  /// Storage are there.
  Future<bool> info({bool other = false}) async => await _call<bool>('info', {'other': other}) ?? false;

  /// sigcord's page in Google Play.
  Future<bool> store() async => await _call<bool>('store') ?? false;
}

/// Why the old app's backup didn't come over ([m]: take's answer), for the
/// start screen.
String notTakenWords(Json m) => m['refused'] == 'space'
    ? 'There’s no room here for what comes from the old sigcord: it needs about ${Pure.sizeText((m['need'] as num?)?.toInt() ?? 0)} free. '
        'Make room, then try again.'
    : 'What the old sigcord sent didn’t arrive. Try again.';

/// The old sigcord, seen from the new one with an account open
/// (main.dart starts it): whether it's still here, running or stopped, for
/// the banner and Settings; and a backup it hands over now, which can't go
/// in any more.
class OldApp extends ChangeNotifier with WidgetsBindingObserver {
  OldApp({MoveNative? native}) : native = native ?? MoveNative();
  static final instance = OldApp();

  final MoveNative native;

  /// The demo stands for a linked account here (tests on a device, which
  /// can't link one).
  static bool standsForAccount = false;

  /// A backup was refused before the account was open (Move.kt knew it
  /// was linked): say so once it is.
  bool refused = false;

  GuildStore? _store;
  Json? _old;
  bool _listening = false;
  bool _unlocked = false;

  /// App lock was on in the old one and isn't here: said until it's on, or
  /// the person says that's fine.
  bool get unlocked => _unlocked && !AppLock.instance.on;

  bool get here => _old != null;

  /// It has moved, and stopped for good.
  bool get stopped => _old?['moved'] == true;

  /// It has an account of its own, or is too old to say.
  bool get running => here && !stopped && _old?['linked'] != false;

  bool get knows => _old?['knows'] == true;

  /// The banner over the chat: until it's put away, once for each.
  bool get banner => (stopped || running) && _old?['closed'] != _now;
  String get _now => stopped ? 'stopped' : 'running';

  void start(GuildStore store) {
    _store = store;
    if (!store.demo || standsForAccount) unawaited(native.account(true, who: store.me, demo: store.demo));
    if (!_listening) {
      _listening = true;
      WidgetsBinding.instance.addObserver(this);
      MoveNative.changed.addListener(look);
      MoveNative.arrived.addListener(_arrived);
      AppLock.instance.addListener(_lockNow);
    }
    if (!store.demo || standsForAccount) unawaited(_lookLock());
    unawaited(look());
    unawaited(_arrived());
  }

  void stop() {
    _store = null;
    if (!_listening) return;
    _listening = false;
    WidgetsBinding.instance.removeObserver(this);
    MoveNative.changed.removeListener(look);
    MoveNative.arrived.removeListener(_arrived);
    AppLock.instance.removeListener(_lockNow);
  }

  Future<void> _lookLock() async {
    _unlocked = await native.unlocked();
    _lockNow();
    notifyListeners();
  }

  /// On now, so turning it off later is their own doing.
  void _lockNow() {
    if (_unlocked && AppLock.instance.on) unawaited(unlockedSaid());
  }

  Future<void> unlockedSaid() async {
    _unlocked = false;
    notifyListeners();
    await native.unlockedSaid();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(look());
  }

  Future<void> look() async {
    final o = await native.old();
    final at = o['here'] == true && o['knows'] == true ? await native.ask() : null;
    _old = o['here'] == true ? {...o, ...?at} : null;
    notifyListeners();
  }

  Future<void> putAway() async {
    final o = _old;
    if (o == null) return;
    _old = {...o, 'closed': _now};
    notifyListeners();
    await native.close(_now);
  }

  /// The old app hands its backup over, with an account open here: it only
  /// goes into a sigcord that was just linked, so say what can be done. The
  /// demo is no account: it closes, and the start screen takes the backup.
  Future<void> _arrived() async {
    final s = _store;
    if (s == null) return;
    final m = await native.take();
    if (m == null && !refused) return;
    refused = false;
    if (s.demo && !standsForAccount) {
      if (m?['refused'] != null) {
        final c = appNavigator.currentContext;
        if (c != null && c.mounted) ScaffoldMessenger.of(c).showSnackBar(SnackBar(content: Text(notTakenWords(m!)), duration: const Duration(seconds: 10)));
        return;
      }
      return _leaveDemo(s);
    }
    if (m != null && m['refused'] == null) await native.refuse('linked');
    AppLock.instance.whenOpen(() => openOldApp(this, refused: true));
  }

  Future<void> _leaveDemo(GuildStore s) async {
    _store = null;
    await MapExtrasHub.stop();
    try {
      await s.guild.stop();
    } catch (e) {
      debugPrint('move: closing the demo: $e');
    }
    await appNavigator.currentState?.pushAndRemoveUntil(MaterialPageRoute<void>(builder: (_) => const StartScreen()), (_) => false);
  }
}

/// What can be done about the old app: one page of it at most.
void openOldApp(OldApp old, {bool refused = false}) {
  final nav = appNavigator.currentState;
  if (nav == null) return;
  if (_OldAppScreenState.open) nav.popUntil((r) => r.settings.name != OldAppScreen.route);
  unawaited(nav.push(MaterialPageRoute<void>(
      settings: const RouteSettings(name: OldAppScreen.route), builder: (_) => OldAppScreen(old: old, refused: refused))));
}

/// The new app's first screen, with the old one on this phone: before its
/// buttons (main.dart). Linking comes first: from then on Signal keeps what
/// comes for this one, so nothing is missed however long the rest takes.
class MoveFromOldCard extends StatelessWidget {
  const MoveFromOldCard({super.key, required this.old, required this.onLink, this.onDemo, required this.onOpen, required this.onSkip});

  /// MoveNative.old's and ask's answers: {knows, moved}.
  final Json old;
  final VoidCallback onLink;

  /// Debug and profile builds, when the old app runs the demo: stand for an
  /// install linked to its account (no account to link in a test).
  final VoidCallback? onDemo;
  final VoidCallback onOpen;
  final VoidCallback onSkip;

  @override
  Widget build(BuildContext context) {
    final knows = old['knows'] == true;
    final body = !knows
        ? 'It can bring your servers, settings and history, once it’s up to date: this version of it can’t yet. Open it, let it '
            'update, then come back here.'
        : old['moved'] == true
            ? 'It stopped when you moved before, and still has your servers, settings and history. Link this one to your Signal '
                'account first. Then bring them over.'
            : 'Link this one to your Signal account first, as you did the old one. Then it brings your servers, settings and '
                'history over. The old one keeps working until that’s done.';
    final wide = FilledButton.styleFrom(backgroundColor: Palette.blurple, padding: const EdgeInsets.symmetric(vertical: 16));
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
      Container(
        padding: const EdgeInsets.all(14),
        decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(10)),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Semantics(
            header: true,
            child: Text('Moving from the old sigcord?', style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700, fontSize: 16)),
          ),
          const SizedBox(height: 6),
          Text(body, style: TextStyle(color: Palette.muted, height: 1.35)),
        ]),
      ),
      const SizedBox(height: 16),
      if (knows)
        FilledButton(onPressed: onLink, style: wide, child: const Text('Link your Signal account', textAlign: TextAlign.center))
      else
        FilledButton(onPressed: onOpen, style: wide, child: const Text('Open the old sigcord', textAlign: TextAlign.center)),
      if (knows && onDemo != null) ...[
        const SizedBox(height: 12),
        OutlinedButton(
          onPressed: onDemo,
          style: OutlinedButton.styleFrom(
              foregroundColor: Palette.header, side: BorderSide(color: Palette.divider), padding: const EdgeInsets.symmetric(vertical: 16)),
          child: const Text('Link to its demo account'),
        ),
      ],
      const SizedBox(height: 4),
      TextButton(onPressed: onSkip, child: Text('Set up without it', style: TextStyle(color: Palette.muted))),
    ]);
  }
}

/// A line over the chat with a button and a way to put it off (the move's,
/// in either app). Nothing's cut off: with very large text the words scroll
/// in a third of the screen, and the buttons go under them.
class MoveLine extends StatelessWidget {
  const MoveLine({super.key, required this.icon, required this.text, required this.action, required this.onAction, required this.later, required this.onLater});
  final IconData icon;
  final String text;
  final String action;
  final VoidCallback onAction;
  final String later;
  final VoidCallback onLater;

  @override
  Widget build(BuildContext context) {
    final fg = Palette.onAccent;
    final bold = TextStyle(color: fg, fontWeight: FontWeight.w700);
    return Material(
      color: Palette.blurple,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 10, 6, 0),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          ConstrainedBox(
            constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.3),
            child: SingleChildScrollView(
              child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Icon(icon, size: 20, color: fg),
                const SizedBox(width: 10),
                // Said when it appears: it may, on coming back to the app.
                Expanded(child: Semantics(liveRegion: true, child: Text(text, style: TextStyle(color: fg, height: 1.3)))),
                const SizedBox(width: 8),
              ]),
            ),
          ),
          Wrap(alignment: WrapAlignment.end, children: [
            TextButton(onPressed: onLater, child: Text(later, style: TextStyle(color: fg))),
            TextButton(onPressed: onAction, child: Text(action, style: bold)),
          ]),
        ]),
      ),
    );
  }
}

/// Over the chat (home.dart), in the new app: App lock is off here though it
/// was on in the old one; then, that one is still running beside this, or has
/// stopped and can go.
class OldAppBanner extends StatelessWidget {
  OldAppBanner({super.key, OldApp? old}) : old = old ?? OldApp.instance;
  final OldApp old;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: old,
        builder: (context, _) => old.unlocked
            ? MoveLine(
                icon: Icons.lock_open_rounded,
                text: 'App lock was on in the old sigcord. It’s off here: anyone who has this phone unlocked can read your messages.',
                action: 'Turn it on',
                onAction: () => showPrivacy(context),
                later: 'Leave it off',
                onLater: old.unlockedSaid,
              )
            : !old.banner
            ? const SizedBox.shrink()
            : MoveLine(
                icon: old.stopped ? Icons.check_circle_outline_rounded : Icons.info_outline_rounded,
                text: old.stopped
                    ? 'You’ve moved. The old sigcord has stopped, so you can uninstall it.'
                    : 'The old sigcord is on this phone too, still running beside this one.',
                action: old.stopped ? 'Uninstall it' : 'What to do',
                onAction: old.stopped ? () => old.native.info(other: true) : () => openOldApp(old),
                later: 'Close',
                onLater: old.putAway,
              ),
      );
}

/// Settings (home.dart), in the new app while the old one is on the phone.
class OldAppTile extends StatelessWidget {
  OldAppTile({super.key, OldApp? old}) : old = old ?? OldApp.instance;
  final OldApp old;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: old,
        builder: (context, _) => !old.stopped && !old.running
            ? const SizedBox.shrink()
            : ListTile(
                leading: const Icon(Icons.drive_file_move_outlined),
                title: Text(old.stopped ? 'Uninstall the old sigcord' : 'The old sigcord'),
                subtitle: Text(old.stopped ? 'It has stopped. In Android’s App info, tap Uninstall.' : 'Still running on this phone. What you can do'),
                onTap: () => old.stopped ? old.native.info(other: true) : openOldApp(old),
              ),
      );
}

/// Two sigcords on one phone, both set up: what can be done. Opened from the
/// banner, Settings, and when the old one's backup can't go in ([refused]).
class OldAppScreen extends StatefulWidget {
  const OldAppScreen({super.key, required this.old, this.refused = false});
  static const route = 'old-sigcord';
  final OldApp old;
  final bool refused;

  @override
  State<OldAppScreen> createState() => _OldAppScreenState();
}

class _OldAppScreenState extends State<OldAppScreen> {
  static bool open = false;
  String? error;

  OldApp get old => widget.old;

  @override
  void initState() {
    super.initState();
    open = true;
  }

  @override
  void dispose() {
    open = false;
    super.dispose();
  }

  Future<void> _openOld() async {
    final why = await old.native.openOld();
    if (mounted) setState(() => error = why.isEmpty ? null : why);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: old,
        builder: (context, _) {
          final text = TextStyle(color: Palette.text, height: 1.35);
          return Scaffold(
            appBar: AppBar(title: const Text('The old sigcord')),
            body: ListView(padding: const EdgeInsets.all(20), children: [
              if (old.stopped) ...[
                Text('It has stopped, so your account runs only here. Uninstall it: Android’s App info opens, tap Uninstall there.', style: text),
                const SizedBox(height: 14),
                Align(
                  alignment: Alignment.centerLeft,
                  child: FilledButton(onPressed: () => old.native.info(other: true), child: const Text('Uninstall the old sigcord')),
                ),
              ] else if (!old.here)
                Text('It isn’t on this phone any more.', style: text)
              else ...[
                Text(
                  widget.refused
                      ? 'What the old one has can’t go in here: only into a sigcord that has just been linked, and this one is in use '
                          'already. Nothing here has changed. You can:'
                      : 'It still runs beside this one, as a linked device of its own, and has what you had before. You can:',
                  style: text,
                ),
                _Choice(
                  title: 'Keep this one as it is',
                  body: 'Open the old one and tap “Stop this copy now”, so only one runs. Older messages and settings that only the old one has '
                      'stay there, and go when you uninstall it.',
                  button: 'Open the old sigcord',
                  onPressed: _openOld,
                ),
                _Choice(
                  title: 'Bring everything over instead',
                  body: 'Start this one over: in Android’s App info, tap Storage, then Clear storage. That deletes this copy’s account, '
                      'messages and settings, not the old one’s. Then open sigcord again: it offers the move.',
                  button: 'Open App info',
                  onPressed: () => old.native.info(),
                ),
                if (!old.knows)
                  Padding(
                    padding: const EdgeInsets.only(top: 14),
                    child: Text('The old one needs an update first: this version of it can’t hand anything over.', style: text),
                  ),
              ],
              if (error != null)
                Padding(padding: const EdgeInsets.only(top: 14), child: Text('The old sigcord: $error', style: TextStyle(color: Palette.danger))),
              const SizedBox(height: 18),
              Text('Signal on your phone lists both under Settings › Linked devices. Remove the one you stop using there.',
                  style: TextStyle(color: Palette.muted, height: 1.35)),
            ]),
          );
        },
      );
}

class _Choice extends StatelessWidget {
  const _Choice({required this.title, required this.body, required this.button, required this.onPressed});
  final String title;
  final String body;
  final String button;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(top: 14),
        child: Material(
          color: Palette.sidebar,
          borderRadius: BorderRadius.circular(10),
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Semantics(header: true, child: Text(title, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700, fontSize: 15.5))),
              const SizedBox(height: 4),
              Text(body, style: TextStyle(color: Palette.muted, height: 1.35)),
              const SizedBox(height: 10),
              FilledButton.tonal(onPressed: onPressed, child: Text(button, textAlign: TextAlign.center)),
            ]),
          ),
        ),
      );
}
