// View-once media, as Signal does it (see DESIGN.md, View-once media).
// Someone's view-once photo or video shows as "View photo" (or video),
// with no preview. One tap opens it, once: the core downloads it, marks it
// viewed here and on our other devices, and hands back a photo's bytes (to
// show from memory) or a video's private file (for the native player).
// The photo opens in the image viewer with no Save, Share, Go to message
// or Open link; the bubble then says "Viewed". Ours say "Photo" or
// "Video" and never open.
//
// While it shows: on Android the window is FLAG_SECURE (no screenshots,
// recordings or Recents thumbnail); on iOS, which can't stop a screenshot,
// the picture is covered while the screen is being recorded or mirrored
// (UIScreen.isCaptured). Leaving the app, like closing it, ends the view,
// and the core deletes any file it left. The native halves are
// ViewOnce.kt and ViewOnce.swift.

import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_lock.dart';
import 'image_viewer.dart';
import 'native.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// How a view-once message's bubble reads.
typedef OnceLook = ({String label, IconData icon, bool canOpen, String state});

OnceLook onceLook(Json msg) {
  final once = msg['once'] is Map ? (msg['once'] as Map).cast<String, dynamic>() : null;
  final video = once?['video'] == true;
  // Its words are core's, the desktop's too (DESIGN.md, The message view).
  final label = once?['label'] as String? ?? '';
  return switch (once?['state']) {
    'unopened' => (label: label, icon: video ? Icons.play_circle_outline_rounded : Icons.filter_1_rounded, canOpen: true, state: 'unopened'),
    'sent' => (label: label, icon: Icons.filter_1_rounded, canOpen: false, state: 'sent'),
    _ => (label: label, icon: Icons.visibility_off_outlined, canOpen: false, state: 'viewed'),
  };
}

/// The native side: keeping the screen private, and the video player.
class ViewOnceNative {
  static const _ch = MethodChannel('signal_guilds/view_once');

  /// Whether the screen is being captured now (iOS); [captured] hears
  /// when that changes while [secure] is on.
  static final captured = ValueNotifier<bool>(false);
  static bool _listening = false;

  /// Keep what's shown private (Android: FLAG_SECURE; iOS: watch for
  /// screen capture), or stop.
  static Future<void> secure(bool on) async {
    if (!_listening) {
      _listening = true;
      _ch.setMethodCallHandler((call) async {
        if (call.method == 'captured') captured.value = call.arguments == true;
      });
    }
    try {
      final now = await _ch.invokeMethod<bool>('secure', {'on': on});
      captured.value = on && now == true;
    } on MissingPluginException {
      // Tests: nothing native.
    }
  }

  /// Play a view-once video once, full screen; done when it closes. Not
  /// over App lock: once it's open.
  static Future<void> playVideo(String path) async {
    await AppLock.instance.untilOpen();
    try {
      await _ch.invokeMethod('playVideo', {'path': path});
    } on MissingPluginException {
      // Tests: nothing native.
    }
  }
}

/// The bubble: "View photo" to open it once, "Viewed" after, and ours.
class ViewOnceBubble extends StatefulWidget {
  const ViewOnceBubble({super.key, required this.store, required this.msg});
  final GuildStore store;
  final Json msg;

  @override
  State<ViewOnceBubble> createState() => _ViewOnceBubbleState();
}

class _ViewOnceBubbleState extends State<ViewOnceBubble> {
  bool _opening = false;

  Future<void> _open() async {
    if (_opening) return;
    setState(() => _opening = true);
    try {
      await openViewOnce(context, widget.store, widget.msg);
    } finally {
      if (mounted) setState(() => _opening = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final look = onceLook(widget.msg);
    final open = look.canOpen;
    final fg = open ? Palette.header : Palette.muted;
    return Semantics(
      button: open,
      label: look.label,
      child: Material(
        key: ValueKey('view-once-${look.state}'),
        color: open ? Palette.on(context).chip : Palette.on(context).sidebar,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(18), side: BorderSide(color: Palette.on(context).rail)),
        child: InkWell(
          borderRadius: BorderRadius.circular(18),
          onTap: open && !_opening ? _open : null,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              if (_opening)
                const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2))
              else
                Icon(look.icon, size: 18, color: fg),
              const SizedBox(width: 8),
              Text(look.label, semanticsLabel: '', style: TextStyle(color: fg, fontWeight: open ? FontWeight.w600 : FontWeight.w500, fontStyle: open ? null : FontStyle.italic)),
            ]),
          ),
        ),
      ),
    );
  }
}

/// Open [msg]'s view-once media, once, and show it until closed.
Future<void> openViewOnce(BuildContext context, GuildStore store, Json msg) async {
  final Map<String, dynamic> o;
  try {
    final r = await store.guild.call('open_view_once', {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at']});
    o = (r as Map).cast<String, dynamic>();
  } catch (e) {
    // Core's words, the desktop's too.
    store.showNotice(Pure.viewOnceFailed(e is NativeError ? e.code : null, '$e'));
    return;
  }
  try {
    final path = o['path'] as String?;
    if (o['video'] == true && path != null) {
      await ViewOnceNative.playVideo(path);
    } else if (o['data'] is String && context.mounted) {
      final bytes = base64Decode(o['data'] as String);
      await Navigator.of(context).push(PageRouteBuilder<void>(
        opaque: true,
        pageBuilder: (_, __, ___) => ViewOnceScreen(bytes: bytes, mime: o['content_type'] as String? ?? ''),
        transitionsBuilder: (ctx, a, _, child) => FadeTransition(opacity: a, child: child),
      ));
    }
  } finally {
    try {
      await store.guild.call('close_view_once');
    } catch (_) {}
  }
}

/// A view-once photo, full screen: the image viewer with nothing to save,
/// share or copy it with, kept private while it shows.
class ViewOnceScreen extends StatefulWidget {
  const ViewOnceScreen({super.key, required this.bytes, required this.mime});
  final Uint8List bytes;
  final String mime;

  @override
  State<ViewOnceScreen> createState() => _ViewOnceScreenState();
}

class _ViewOnceScreenState extends State<ViewOnceScreen> with WidgetsBindingObserver {
  /// The app is going out of view (the app switcher's snapshot comes
  /// next): blank it at once, while frames are still drawn.
  bool _away = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    ViewOnceNative.secure(true);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    ViewOnceNative.secure(false);
    super.dispose();
  }

  /// Leaving the app ends the view, as closing it does.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (!mounted) return;
    setState(() => _away = state != AppLifecycleState.resumed);
    if (state == AppLifecycleState.paused || state == AppLifecycleState.hidden) {
      Navigator.of(context).maybePop();
    }
  }

  @override
  Widget build(BuildContext context) => Stack(children: [
        MediaViewer(items: [
          ViewerItem(name: Pure.chat('media', 'once_photo'), load: () async => widget.bytes, mime: widget.mime),
        ]),
        if (_away) const Positioned.fill(child: ColoredBox(key: ValueKey('view-once-away'), color: Colors.black)),
        ValueListenableBuilder<bool>(
          valueListenable: ViewOnceNative.captured,
          builder: (_, captured, __) => captured
              ? Positioned.fill(
                  child: ColoredBox(
                    key: const ValueKey('view-once-hidden'),
                    color: Colors.black,
                    child: SafeArea(
                      child: Stack(children: [
                        Center(
                          child: Padding(
                            padding: const EdgeInsets.all(32),
                            child: Text(Pure.chat('media', 'hidden'), textAlign: TextAlign.center, style: TextStyle(color: Colors.white.withValues(alpha: 0.8), fontSize: 16)),
                          ),
                        ),
                        Positioned(
                          top: 4,
                          right: 4,
                          child: IconButton(
                            tooltip: Pure.button('close'),
                            icon: const Icon(Icons.close_rounded, color: Colors.white),
                            onPressed: () => Navigator.of(context).maybePop(),
                          ),
                        ),
                      ]),
                    ),
                  ),
                )
              : const SizedBox.shrink(),
        ),
      ]);
}
