// Linking a Signal account: a code for the phone's Signal to scan. Once it
// has said yes the code is gone and going back no longer stops it (core's
// rule and words: guild_core::linking).

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:qr_flutter/qr_flutter.dart';

import 'debug_log.dart' show NativeLog, describeError;
import 'link_native.dart';
import 'slow_wait.dart';
import 'theme.dart';

/// Shows the sgnl://linkdevice URL as a QR code to scan from the phone's
/// Signal app. Pops true once linked, false if stopped before that.
class LinkScreen extends StatefulWidget {
  const LinkScreen({super.key, required this.call, required this.changes});
  final Future<dynamic> Function(String method, [Map<String, dynamic> args]) call;
  final Stream<Map<String, dynamic>> changes;
  @override
  State<LinkScreen> createState() => _LinkScreenState();
}

class _LinkScreenState extends State<LinkScreen> with WidgetsBindingObserver {
  String? url;
  /// When it stops working (Unix ms), as core says.
  int until = 0;
  /// How to scan it, as core says.
  String scan = '';
  String? error;
  /// The phone said yes: what core says until the account opens.
  String? settingUp;
  bool leaving = false;
  /// Share the next code (a fresh one, so it has its whole minute and a half).
  bool shareNext = false;
  /// Why the last one wasn't shared.
  String? notShared;
  /// When we were last back in front, and the new code that may be due.
  DateTime? back;
  Timer? renew;
  late final StreamSubscription<Map<String, dynamic>> sub;

  @override
  void initState() {
    super.initState();
    sub = widget.changes.listen((c) {
      if (!mounted) return;
      switch (c['type']) {
        // A new code each time the last one expires unscanned.
        case 'link_url':
          setState(() {
            url = c['url'] as String;
            until = (c['until'] as num).toInt();
            scan = c['text'] as String? ?? '';
            error = null;
          });
          if (shareNext) {
            shareNext = false;
            unawaited(_share(url!));
          }
        case 'link_registered':
          setState(() {
            url = null;
            error = null;
            settingUp = c['text'] as String;
          });
        case 'linked':
          Navigator.of(context).pop(true);
        case 'error':
          // The connection didn't outlive our time away: a new code, once.
          if (settingUp == null && back != null && DateTime.now().difference(back!) < const Duration(seconds: 10)) {
            back = null;
            return _link();
          }
          _failed(c['text'] as String? ?? '');
      }
    });
    WidgetsBinding.instance.addObserver(this);
    LinkNative.hold(true);
    _link();
  }

  /// A new code. The last one stops working with it.
  void _link({bool share = false}) {
    renew?.cancel();
    setState(() {
      url = null;
      error = null;
      notShared = null;
      shareNext = share;
    });
    widget.call('link', {'device_name': 'sigcord (${Platform.operatingSystem})'}).catchError((e) {
      if (mounted) _failed('$e');
      return null;
    });
  }

  void _failed(String why) {
    NativeLog.log(1, 'link', describeError(why, null));
    setState(() {
      url = null;
      shareNext = false;
      settingUp = null;
      error = why;
    });
  }

  Future<void> _share(String code) async {
    try {
      await LinkNative.share(code);
    } catch (e) {
      NativeLog.log(1, 'link', 'the code was not shared: ${LinkNative.why(e)}');
      if (mounted) setState(() => notShared = 'It couldn’t be shared. ${LinkNative.why(e)}');
    }
  }

  /// Back from Signal, or a locked phone: iOS stops us there after a while,
  /// so the code may have run out unnoticed. Then it's gone at once, and a
  /// new one is asked for; a little later, as the phone's yes may be among
  /// what came meanwhile.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) return;
    back = DateTime.now();
    if (url == null || back!.millisecondsSinceEpoch < until) return;
    setState(() => url = null);
    renew?.cancel();
    renew = Timer(const Duration(seconds: 4), () {
      if (mounted && url == null && settingUp == null && error == null) _link();
    });
  }

  /// Going back stops the code, unless the phone said yes to it first: then
  /// this stays, and `linked` closes it. Asked before the session stops,
  /// which is what comes next.
  Future<void> _leave() async {
    if (leaving || settingUp != null) return;
    leaving = true;
    var linked = false;
    try {
      linked = ((await widget.call('link_cancel')) as Map?)?['linked'] == true;
    } catch (_) {
      // No session to ask: nothing is linking.
    }
    leaving = false;
    if (mounted && !linked) Navigator.of(context).pop(false);
  }

  @override
  void dispose() {
    sub.cancel();
    renew?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    LinkNative.hold(false);
    super.dispose();
  }

  Widget _small(String text, {double size = 13}) =>
      Text(text, textAlign: TextAlign.center, style: TextStyle(fontSize: size, color: Palette.muted));

  @override
  Widget build(BuildContext context) {
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) _leave();
      },
      child: Scaffold(
        appBar: AppBar(title: const Text('Link Signal'), automaticallyImplyLeading: settingUp == null),
        body: Center(
          // Scrolls when a small phone (or large text) has no room.
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(24),
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              if (settingUp != null) ...[
                const CircularProgressIndicator(),
                const SizedBox(height: 24),
                Semantics(liveRegion: true, child: Text(settingUp!, textAlign: TextAlign.center)),
              ] else if (url != null) ...[
                Text(scan, textAlign: TextAlign.center),
                const SizedBox(height: 24),
                Container(
                  color: Colors.white,
                  padding: const EdgeInsets.all(12),
                  child: QrImageView(data: url!, size: 260),
                ),
                const SizedBox(height: 16),
                _small('When your phone asks, choose Transfer to bring your message history here too.'),
                const SizedBox(height: 8),
                _small('A new code appears every minute or so until one is scanned.'),
                const SizedBox(height: 20),
                // A phone can't scan its own screen: send the code to Note to
                // Self, where sigcord on a computer draws it to scan.
                OutlinedButton.icon(
                  icon: const Icon(Icons.computer_rounded),
                  label: const Text('Show on my computer'),
                  onPressed: () => _link(share: true),
                ),
                const SizedBox(height: 6),
                if (notShared != null)
                  Semantics(liveRegion: true, child: Text(notShared!, textAlign: TextAlign.center, style: TextStyle(color: Palette.danger))),
                _small(
                    LinkNative.iphone
                        ? 'Choose Signal, then Note to Self. sigcord on your computer shows it there as a code to scan.'
                        : 'Opens Signal: pick Note to Self (search for it). sigcord on your computer shows it there as a code to scan.',
                    size: 12),
              ] else if (error != null) ...[
                Text(error!, textAlign: TextAlign.center, style: TextStyle(color: Palette.danger)),
                const SizedBox(height: 12),
                FilledButton(onPressed: _link, child: const Text('Try again')),
              ] else
                SlowWait('Asking Signal for a code…', again: _link),
            ]),
          ),
        ),
      ),
    );
  }
}
