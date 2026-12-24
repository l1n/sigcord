// Linking a Signal account: a code for the phone's Signal to scan. Once it
// has said yes the code is gone and going back no longer stops it (core's
// rule and words: guild_core::linking).

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:qr_flutter/qr_flutter.dart';

import 'attachments.dart';
import 'background.dart';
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

class _LinkScreenState extends State<LinkScreen> {
  String? url;
  /// How to scan it, as core says.
  String scan = '';
  String? error;
  /// The phone said yes: what core says until the account opens.
  String? settingUp;
  bool leaving = false;
  /// Share the next code (a fresh one, so it has its whole minute and a half).
  bool shareNext = false;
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
            scan = c['text'] as String? ?? '';
            error = null;
          });
          if (shareNext) {
            shareNext = false;
            NativeFiles.shareToSignal(url!);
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
          setState(() {
            url = null;
            settingUp = null;
            error = c['text'] as String?;
          });
      }
    });
    NativeBackground.linking(true);
    _link();
  }

  void _link() {
    setState(() => error = null);
    widget.call('link', {'device_name': 'sigcord (${Platform.operatingSystem})'}).catchError((e) {
      if (mounted) setState(() => error = '$e');
      return null;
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
    NativeBackground.linking(false);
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
                  onPressed: shareNext
                      ? null
                      : () {
                          setState(() => shareNext = true);
                          _link();
                        },
                ),
                const SizedBox(height: 6),
                _small('Opens Signal: pick Note to Self (search for it). sigcord on your computer shows it there as a code to scan.', size: 12),
              ] else if (error != null) ...[
                Text(error!, textAlign: TextAlign.center, style: TextStyle(color: Palette.danger)),
                const SizedBox(height: 12),
                FilledButton(onPressed: _link, child: const Text('Try again')),
              ] else
                const CircularProgressIndicator(),
            ]),
          ),
        ),
      ),
    );
  }
}
