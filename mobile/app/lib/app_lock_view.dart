// The lock over the app (docs/design/app-lock.md): what it draws, in core's
// words, and how it keeps the app behind it out of reach.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'app_lock.dart';
import 'store.dart';
import 'theme.dart';

/// Around the whole app, above its navigator: while locked only the lock is
/// drawn, and nothing of the app is painted, read out, focused or pressed.
/// The app keeps its place (what was typed, a sheet left open) for after.
/// A start that's locked has nothing of an account in it at all: the home
/// screen isn't made before it's open (main.dart).
class AppLockGate extends StatelessWidget {
  const AppLockGate({super.key, required this.lock, required this.child});
  final AppLock lock;
  final Widget child;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: lock,
        child: child,
        builder: (context, app) {
          final locked = lock.locked;
          lock.paint(Palette.rail);
          // The same widgets either way, or the app would start over.
          return Stack(fit: StackFit.expand, children: [
            Offstage(
              offstage: locked,
              child: ExcludeSemantics(
                excluding: locked,
                child: ExcludeFocus(excluding: locked, child: TickerMode(enabled: !locked, child: app!)),
              ),
            ),
            if (locked) LockScreen(lock: lock),
          ]);
        },
      );
}

/// "sigcord is locked", the button that raises the phone's own check, and a
/// call's own screen if there's one: its buttons work, and it's all there is
/// of the account here. Not a Scaffold: the app's notices show on every one
/// there is.
class LockScreen extends StatelessWidget {
  const LockScreen({super.key, required this.lock});
  final AppLock lock;

  @override
  Widget build(BuildContext context) {
    final words = (lock.view['screen'] as Map).cast<String, dynamic>();
    return Material(
      key: const ValueKey('app-lock'),
      color: Palette.rail,
      child: SafeArea(
        child: LayoutBuilder(
          builder: (context, room) => SingleChildScrollView(
            child: ConstrainedBox(
              constraints: BoxConstraints(minHeight: room.maxHeight),
              child: Padding(
                padding: const EdgeInsets.all(28),
                child: Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                  ValueListenableBuilder(
                    valueListenable: lock.account,
                    builder: (context, store, _) => store == null ? const SizedBox() : LockScreenCall(store: store),
                  ),
                  Container(
                    width: 84,
                    height: 84,
                    alignment: Alignment.center,
                    decoration: BoxDecoration(color: const Color(0xFFE8503A), borderRadius: BorderRadius.circular(26)),
                    child: const Icon(Icons.lock_rounded, size: 44, color: Colors.white),
                  ),
                  const SizedBox(height: 24),
                  Text(words['title'] as String,
                      textAlign: TextAlign.center, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w700, color: Palette.header)),
                  const SizedBox(height: 10),
                  Text(words['line'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, height: 1.4)),
                  const SizedBox(height: 28),
                  FilledButton.icon(
                    key: const ValueKey('app-unlock'),
                    onPressed: () => lock.tell(const {'do': 'unlock'}),
                    icon: const Icon(Icons.lock_open_rounded),
                    label: Text(words['button'] as String),
                  ),
                ]),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The call, on the lock: who, how it stands, and its buttons, as over the
/// phone's own lock screen (core's calls::screen, lock_call.dart).
class LockScreenCall extends StatefulWidget {
  const LockScreenCall({super.key, required this.store});
  final GuildStore store;

  @override
  State<LockScreenCall> createState() => _LockScreenCallState();
}

class _LockScreenCallState extends State<LockScreenCall> {
  Timer? _tick;

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: Listenable.merge([widget.store, widget.store.calls]),
        builder: (context, _) {
          final s = widget.store.lockCall.screen;
          // A connected call's time.
          _tick?.cancel();
          _tick = s?['tick'] == true ? Timer(const Duration(seconds: 1), () => mounted ? setState(() {}) : null) : null;
          if (s == null) return const SizedBox();
          return Container(
            key: const ValueKey('app-lock-call'),
            margin: const EdgeInsets.only(bottom: 40),
            padding: const EdgeInsets.all(20),
            constraints: const BoxConstraints(maxWidth: 420),
            decoration: BoxDecoration(color: Palette.modal, borderRadius: BorderRadius.circular(20)),
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              Text(s['title'] as String? ?? '',
                  textAlign: TextAlign.center, style: TextStyle(fontSize: 24, fontWeight: FontWeight.w700, color: Palette.header)),
              const SizedBox(height: 6),
              Text(s['status'] as String? ?? '',
                  textAlign: TextAlign.center, style: TextStyle(fontSize: 16, color: s['bad'] == true ? Palette.warning : Palette.muted)),
              const SizedBox(height: 18),
              Wrap(alignment: WrapAlignment.center, spacing: 22, runSpacing: 12, children: [
                for (final b in (s['buttons'] as List).cast<Map>())
                  _CallButton(
                    id: b['id'] as String,
                    label: b['label'] as String,
                    on: b['on'] == true,
                    press: () => widget.store.callButton(b['id'] as String),
                  ),
              ]),
            ]),
          );
        },
      );
}

class _CallButton extends StatelessWidget {
  const _CallButton({required this.id, required this.label, required this.on, required this.press});
  final String id;
  final String label;
  final bool on;
  final VoidCallback press;

  @override
  Widget build(BuildContext context) {
    final (Color fill, IconData icon) = switch (id) {
      'decline' || 'hangup' => (Palette.danger, Icons.call_end_rounded),
      'accept' || 'join' => (Palette.green, Icons.call_rounded),
      'mute' => (on ? Palette.header : Palette.chip, on ? Icons.mic_off_rounded : Icons.mic_rounded),
      'speaker' => (on ? Palette.header : Palette.chip, Icons.volume_up_rounded),
      _ => (Palette.chip, Icons.help_outline_rounded),
    };
    return Semantics(
      button: true,
      label: label,
      excludeSemantics: true,
      onTap: press,
      child: Column(mainAxisSize: MainAxisSize.min, children: [
        IconButton.filled(
          onPressed: press,
          iconSize: 28,
          padding: const EdgeInsets.all(16),
          style: IconButton.styleFrom(backgroundColor: fill, foregroundColor: on ? Palette.rail : Colors.white),
          icon: Icon(icon),
        ),
        const SizedBox(height: 6),
        Text(label, style: TextStyle(fontSize: 13, color: Palette.text)),
      ]),
    );
  }
}
