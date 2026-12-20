// Video in calls: a tile's picture is a Flutter Texture the calls plugin
// draws into (Calls.kt / Calls.swift): RingRTC's decoded frames, our camera
// or screen, or (the demo) a test pattern drawn natively. See [NativeCalls]
// for the channel API.

import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'calls.dart';

/// A [VideoFeed]'s picture, filling its box ([fit]); dark until the first
/// frame (and where there's no plugin, as in tests).
class VideoView extends StatefulWidget {
  const VideoView({super.key, required this.feed, this.fit = BoxFit.cover, this.mirror = false});
  final VideoFeed feed;
  final BoxFit fit;

  /// Flipped left to right (our front camera, as a mirror shows us).
  final bool mirror;

  @override
  State<VideoView> createState() => _VideoViewState();
}

class _VideoViewState extends State<VideoView> {
  int? _texture;
  Size? _size;
  StreamSubscription<Map<String, dynamic>>? _sizes;
  bool _gone = false;

  @override
  void initState() {
    super.initState();
    _open();
  }

  @override
  void didUpdateWidget(VideoView old) {
    super.didUpdateWidget(old);
    if (old.feed != widget.feed) {
      _close();
      _size = null;
      _open();
    }
  }

  Future<void> _open() async {
    final feed = widget.feed;
    _sizes ??= NativeCalls.events.where((e) => e['type'] == 'video_size').listen((e) {
      if (e['texture'] != _texture || !mounted) return;
      final w = (e['width'] as num?)?.toDouble() ?? 0, h = (e['height'] as num?)?.toDouble() ?? 0;
      if (w > 0 && h > 0) setState(() => _size = Size(w, h));
    }, onError: (Object _) {});
    try {
      final id = await NativeCalls.invoke<int>('videoTexture', {
        'source': feed.source,
        if (feed.pattern != null) 'pattern': jsonEncode(feed.pattern),
      });
      if (id == null) return;
      // Gone (or showing something else) meanwhile.
      if (_gone || feed != widget.feed) {
        NativeCalls.invoke('releaseTexture', {'id': id}).catchError((Object _) => null);
        return;
      }
      setState(() => _texture = id);
    } on MissingPluginException {
      // No plugin (tests): stays dark.
    } on PlatformException {
      // No video here.
    }
  }

  void _close() {
    final id = _texture;
    _texture = null;
    if (id != null) NativeCalls.invoke('releaseTexture', {'id': id}).catchError((Object _) => null);
  }

  @override
  void dispose() {
    _gone = true;
    _sizes?.cancel();
    _close();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final id = _texture, size = _size;
    if (id == null || size == null) return const ColoredBox(color: Color(0xFF111214));
    Widget t = SizedBox(width: size.width, height: size.height, child: Texture(textureId: id, filterQuality: FilterQuality.medium));
    if (widget.mirror) t = Transform.flip(flipX: true, child: t);
    return ColoredBox(
      color: Colors.black,
      child: ClipRect(child: FittedBox(fit: widget.fit, clipBehavior: Clip.hardEdge, child: t)),
    );
  }
}
