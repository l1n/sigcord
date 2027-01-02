// The image viewer: tap a picture to see it on its own, full screen, as
// Discord and Signal do (see DESIGN.md, Image viewer). Pinch, or double-tap
// to switch between fitted and 2× at the finger; drag to pan when zoomed;
// swipe sideways through the chat's pictures; swipe down, ✕, Back or Esc
// to close. Save, Share, Go to message and Open link act on the picture
// shown. The desktop's twin is apps/desktop/src/app/viewer.rs. Videos and
// GIFs play here too, full screen, as Signal's phones play them, with
// their controls (player.dart). A file still waiting to be sent opens here
// with Remove alone (waiting_view.dart).
//
// The gestures are ours rather than InteractiveViewer in a PageView: those
// two fight over a one-finger drag, so a zoomed picture would page instead
// of panning. One recogniser here decides: two fingers zoom, one pans when
// zoomed, and at fit it pages (sideways) or closes (down).

import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show ValueListenable;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart';
import 'card_video.dart' show withCardVideos;
import 'files_again.dart';
import 'forward.dart' show showForward;
import 'jump.dart' show messageKey, rowOf;
import 'message_view.dart' show messageActions;
import 'pictures.dart' show within;
import 'player.dart';
import 'pure.dart';
import 'rich.dart' show openLink;
import 'store.dart';
import 'system_bars.dart' show BehindBars;

/// One picture the viewer can show.
class ViewerItem {
  const ViewerItem({
    required this.name,
    required this.load,
    this.thumb,
    this.size = 0,
    this.width = 0,
    this.height = 0,
    this.mime = '',
    this.file,
    this.store,
    this.message,
    this.link,
    this.forward,
    this.videoFile,
    this.gif = false,
    this.preview,
    this.decodeMax,
  });
  final String name;

  /// A video's (or GIF's) file for the player (player.dart); null for a picture.
  final Future<String?> Function()? videoFile;
  bool get video => videoFile != null;

  /// Signal's GIF: loops, muted, with no controls.
  final bool gif;

  /// The full-size bytes (through the attachment cache); null if they
  /// can't be had.
  final Future<Uint8List?> Function() load;

  /// What the chat already shows, drawn until [load] is in (and kept, with
  /// a note, if it fails).
  final Uint8List? thumb;

  /// The same, for a picture with no bytes at hand: what already draws it
  /// small, from the image cache.
  final ImageProvider? preview;

  /// Decoded at most this big each way: a camera's own file can have
  /// several times the pixels of one sent through Signal. Null: as it is.
  final int? decodeMax;

  /// Bytes, and pixels as the sender gave them (0: unknown).
  final int size;
  final int width;
  final int height;
  final String mime;

  /// The attachment it is, for Save and Share.
  final Json? file;

  /// Whose attachment it is: says so if Signal has deleted it
  /// (files_again.dart).
  final GuildStore? store;

  /// The message it came in: Go to message.
  final Json? message;

  /// A link preview's page: Open link.
  final String? link;

  /// The message to forward, where core says it may be: Forward.
  final Json? forward;
}

/// What the picture's buttons do; a null one isn't shown. What it returns
/// shows for a moment over the picture ("Saved to Photos"): the chat's own
/// notices would land under the viewer.
typedef ViewerAction = Future<String?> Function(ViewerItem item, Uint8List bytes);

/// Where the picture sits after zooming from [scale] to [next] about
/// [focus], keeping the point under it still. [offset] and [focus] are
/// from the viewport's centre.
Offset zoomAbout(Offset offset, double scale, double next, Offset focus) => focus - (focus - offset) * (next / scale);

/// [offset] held so a picture [fitted] in [view], at [scale], never pulls
/// away from an edge it covers (and stays centred on an axis it doesn't).
Offset clampPan(Offset offset, Size fitted, double scale, Size view) {
  final mx = math.max(0.0, (fitted.width * scale - view.width) / 2);
  final my = math.max(0.0, (fitted.height * scale - view.height) / 2);
  return Offset(offset.dx.clamp(-mx, mx), offset.dy.clamp(-my, my));
}

/// The image type in [b]'s first bytes (PNG, JPEG, GIF, WebP), for a file
/// with no type of its own (a profile photo).
String sniffImageMime(List<int> b) {
  bool at(int i, List<int> s) => b.length >= i + s.length && [for (var j = 0; j < s.length; j++) b[i + j] == s[j]].every((x) => x);
  if (at(0, [0x89, 0x50, 0x4E, 0x47])) return 'image/png';
  if (at(0, [0xFF, 0xD8, 0xFF])) return 'image/jpeg';
  if (at(0, [0x47, 0x49, 0x46, 0x38])) return 'image/gif';
  if (at(0, [0x52, 0x49, 0x46, 0x46]) && at(8, [0x57, 0x45, 0x42, 0x50])) return 'image/webp';
  return 'image/png';
}

class MediaViewer extends StatefulWidget {
  const MediaViewer({super.key, required this.items, this.initial = 0, this.onSave, this.onShare, this.onGoTo, this.onOpenLink, this.onShareFile, this.onRemove, this.onForward, this.feed, this.onNearEnd});
  final List<ViewerItem> items;

  /// A list that goes on as it's gone through (chat_media.dart), and can
  /// lose one that's deleted: what [items] is now. [onNearEnd] asks for
  /// more of it.
  final ValueListenable<List<ViewerItem>>? feed;
  final VoidCallback? onNearEnd;
  final void Function(Json message)? onForward;

  /// Remove: takes the file shown out of what's waiting to be sent
  /// (waiting_view.dart). The next one shows, or the viewer closes.
  final void Function(ViewerItem item)? onRemove;

  /// A video's Share: the share sheet, from the attachment's file.
  final void Function(ViewerItem item)? onShareFile;
  final int initial;
  final ViewerAction? onSave;
  final ViewerAction? onShare;
  final void Function(Json message)? onGoTo;
  final void Function(String url)? onOpenLink;

  /// How far a picture zooms past fitted.
  static const maxScale = 8.0;

  @override
  State<MediaViewer> createState() => MediaViewerState();
}

class MediaViewerState extends State<MediaViewer> with SingleTickerProviderStateMixin {
  /// What it pages through: Remove takes from it.
  late final items = [...widget.items];
  late int index = widget.initial.clamp(0, items.length - 1);
  // By item, not by place: places move when one is removed.
  final _bytes = <ViewerItem, Future<Uint8List?>>{};
  final _got = <ViewerItem, Uint8List>{};
  final _dims = <ViewerItem, Size>{};

  /// Animated pictures started by hand while the system asks for less motion.
  final _play = <ViewerItem>{};

  /// The shown video's player, for its controls, and its page.
  PlayerController? _video;
  int? _videoPage;

  void _setVideo(int page, PlayerController? c) {
    if (c == null && _videoPage != page) return;
    _video = c;
    _videoPage = c == null ? null : page;
    // Told mid-build (paging): redraw after.
    Future.microtask(() {
      if (mounted) setState(() {});
    });
  }
  bool chrome = true;

  /// What Save or Share said, shown for a moment.
  String? note;
  Timer? _noteTimer;

  /// The shown picture's zoom (1: fitted) and its pan from the centre.
  double scale = 1;
  Offset offset = Offset.zero;

  /// A drag at fit: sideways to page, down to close.
  double dx = 0, dy = 0;
  Axis? _axis;
  double _startScale = 1;
  Offset _last = Offset.zero, _moved = Offset.zero, _tapAt = Offset.zero;
  Size _view = Size.zero;
  final _focus = FocusNode();
  late final AnimationController _anim = AnimationController(vsync: this, duration: const Duration(milliseconds: 220))
    ..addListener(() => _step?.call(Curves.easeOutCubic.transform(_anim.value)));
  void Function(double t)? _step;

  static const _gap = 24.0;

  @override
  void initState() {
    super.initState();
    widget.feed?.addListener(_fed);
  }

  /// The list is other than it was: the one shown stays, or, gone from it,
  /// the one in its place shows; with none left the viewer closes.
  void _fed() {
    final now = widget.feed!.value;
    if (now.isEmpty) return close();
    final at = now.indexOf(item);
    setState(() {
      items
        ..clear()
        ..addAll(now);
      if (at >= 0) {
        index = at;
        return;
      }
      index = math.min(index, items.length - 1);
      _anim.stop();
      _step = null;
      _video = null;
      _videoPage = null;
      dx = dy = 0;
      scale = 1;
      offset = Offset.zero;
    });
  }

  /// A long list's far pictures aren't kept: each is its whole file.
  void _letGo() {
    bool far(ViewerItem it) => (items.indexOf(it) - index).abs() > 2;
    _bytes.removeWhere((it, _) => far(it));
    _got.removeWhere((it, _) => far(it));
  }

  @override
  void dispose() {
    widget.feed?.removeListener(_fed);
    _noteTimer?.cancel();
    _anim.dispose();
    _focus.dispose();
    super.dispose();
  }

  ViewerItem get item => items[index];

  Future<void> _run(ViewerAction act, ViewerItem it, Uint8List b) async {
    final said = await act(it, b);
    if (said == null || !mounted) return;
    _noteTimer?.cancel();
    setState(() => note = said);
    _noteTimer = Timer(const Duration(seconds: 2), () {
      if (mounted) setState(() => note = null);
    });
  }

  bool get _still => MediaQuery.disableAnimationsOf(context);

  Future<Uint8List?> _load(ViewerItem it) => _bytes.putIfAbsent(it, () async {
        Uint8List? b;
        try {
          b = await it.load();
        } catch (_) {}
        if (b != null && mounted) {
          // Save and Share need it (the bars aren't under the page's builder).
          setState(() => _got[it] = b!);
          _measure(it, b);
        }
        return b;
      });

  /// The picture's pixels, from its header, when the sender didn't say.
  Future<void> _measure(ViewerItem it, Uint8List b) async {
    if ((it.width > 0 && it.height > 0) || _dims.containsKey(it)) return;
    try {
      final buf = await ui.ImmutableBuffer.fromUint8List(b);
      final d = await ui.ImageDescriptor.encoded(buf);
      final s = Size(d.width.toDouble(), d.height.toDouble());
      d.dispose();
      buf.dispose();
      if (mounted && s.width > 0) setState(() => _dims[it] = s);
    } catch (_) {}
  }

  Size? _size(ViewerItem it) => it.width > 0 && it.height > 0 ? Size(it.width.toDouble(), it.height.toDouble()) : _dims[it];

  /// The shown picture fitted to the screen (the whole screen until its
  /// size is known).
  Size get _fitted {
    final s = _size(item);
    if (s == null || _view.isEmpty) return _view;
    return applyBoxFit(BoxFit.contain, s, _view).destination;
  }

  Matrix4 get _matrix {
    final c = _view.center(Offset.zero);
    return Matrix4.identity()
      ..setEntry(0, 0, scale)
      ..setEntry(1, 1, scale)
      ..setEntry(0, 3, c.dx + offset.dx - scale * c.dx)
      ..setEntry(1, 3, c.dy + offset.dy - scale * c.dy);
  }

  /// Move zoom, pan and the drag to where they're going, gently, or at
  /// once when the system asks for less motion.
  void _animate({double? toScale, Offset? toOffset, double toDx = 0, double toDy = 0, VoidCallback? then}) {
    final s0 = scale, o0 = offset, x0 = dx, y0 = dy;
    final s1 = toScale ?? s0, o1 = toOffset ?? o0;
    _anim.stop();
    void at(double t) => setState(() {
          scale = ui.lerpDouble(s0, s1, t)!;
          offset = Offset.lerp(o0, o1, t)!;
          dx = ui.lerpDouble(x0, toDx, t)!;
          dy = ui.lerpDouble(y0, toDy, t)!;
        });
    if (_still) {
      at(1);
      then?.call();
      return;
    }
    _step = at;
    _anim.forward(from: 0).then((_) {
      _step = null;
      then?.call();
    });
  }

  /// The previous or next picture, if there is one.
  void go(int to) {
    if (to < 0 || to >= items.length || to == index) return;
    final w = _view.width + _gap;
    // By item: the list can change on the way there.
    final next = items[to];
    _animate(
        toDx: to > index ? -w : w,
        then: () => setState(() {
              final at = items.indexOf(next);
              index = at < 0 ? math.min(to, items.length - 1) : at;
              _letGo();
              if (index + 5 > items.length) widget.onNearEnd?.call();
              // Its player goes as the page does.
              _video = null;
              _videoPage = null;
              dx = 0;
              scale = 1;
              offset = Offset.zero;
            }));
  }

  void close() => Navigator.of(context).maybePop();

  /// Remove: out of the message, and the one after it shows (the one
  /// before, after the last); with none left the viewer closes.
  void _remove() {
    final it = item;
    // Still drawn while the viewer fades out.
    if (items.length == 1) {
      close();
    } else {
      _anim.stop();
      _step = null;
      setState(() {
        items.removeAt(index);
        index = math.min(index, items.length - 1);
        // Its player goes with its page.
        _video = null;
        _videoPage = null;
        dx = dy = 0;
        scale = 1;
        offset = Offset.zero;
      });
    }
    widget.onRemove!(it);
  }

  /// Double-tap: 2× about [at], or back to fitted.
  void toggleZoom(Offset at) {
    if (scale > 1.01) return _animate(toScale: 1, toOffset: Offset.zero);
    const s = 2.0;
    final f = at - _view.center(Offset.zero);
    _animate(toScale: s, toOffset: clampPan(zoomAbout(offset, scale, s, f), _fitted, s, _view));
  }

  /// ⌘+ and ⌘− (a hardware keyboard), about the centre.
  void _zoomBy(double k) {
    final s = (scale * k).clamp(1.0, MediaViewer.maxScale);
    _animate(toScale: s, toOffset: s <= 1.01 ? Offset.zero : clampPan(zoomAbout(offset, scale, s, Offset.zero), _fitted, s, _view));
  }

  void _onStart(ScaleStartDetails d) {
    _anim.stop();
    _step = null;
    _startScale = scale;
    _last = d.localFocalPoint;
    _moved = Offset.zero;
    _axis = null;
  }

  void _onUpdate(ScaleUpdateDetails d) {
    final delta = d.localFocalPoint - _last;
    _last = d.localFocalPoint;
    setState(() {
      if (d.pointerCount > 1) {
        final next = (_startScale * d.scale).clamp(1.0, MediaViewer.maxScale);
        final f = d.localFocalPoint - _view.center(Offset.zero);
        offset = clampPan(zoomAbout(offset, scale, next, f) + delta, _fitted, next, _view);
        scale = next;
        dx = 0;
        dy = 0;
        _axis = null;
        return;
      }
      if (scale > 1.01) {
        offset = clampPan(offset + delta, _fitted, scale, _view);
        return;
      }
      _moved += delta;
      _axis ??= _moved.distance < 8 ? null : (_moved.dx.abs() > _moved.dy.abs() ? Axis.horizontal : Axis.vertical);
      if (_axis == Axis.horizontal) {
        final next = dx + delta.dx;
        // Past the first or last picture it gives a little, then stops.
        final end = (next > 0 && index == 0) || (next < 0 && index == items.length - 1);
        dx += end ? delta.dx / 3 : delta.dx;
      } else if (_axis == Axis.vertical) {
        dy += delta.dy;
      }
    });
  }

  void _onEnd(ScaleEndDetails d) {
    final v = d.velocity.pixelsPerSecond;
    final axis = _axis;
    _axis = null;
    if (scale > 1 && scale < 1.01) return _animate(toScale: 1, toOffset: Offset.zero);
    // Fingers still down (a pinch began mid-swipe): just settle.
    if (d.pointerCount > 0) {
      if (dx != 0 || dy != 0) _animate();
      return;
    }
    if (axis == Axis.horizontal) {
      final w = _view.width;
      if ((dx < -w * 0.2 || v.dx < -600) && index < items.length - 1) return go(index + 1);
      if ((dx > w * 0.2 || v.dx > 600) && index > 0) return go(index - 1);
      _animate();
    } else if (axis == Axis.vertical) {
      if (dy.abs() > 120 || v.dy.abs() > 900) return close();
      _animate();
    }
  }

  KeyEventResult _key(FocusNode _, KeyEvent e) {
    if (e is! KeyDownEvent && e is! KeyRepeatEvent) return KeyEventResult.ignored;
    final k = e.logicalKey;
    final kb = HardwareKeyboard.instance;
    final cmd = kb.isMetaPressed || kb.isControlPressed;
    if (k == LogicalKeyboardKey.escape) {
      close();
    } else if (k == LogicalKeyboardKey.space && _video != null) {
      _video!.toggle();
    } else if (k == LogicalKeyboardKey.arrowLeft) {
      go(index - 1);
    } else if (k == LogicalKeyboardKey.arrowRight) {
      go(index + 1);
    } else if (cmd && (k == LogicalKeyboardKey.equal || k == LogicalKeyboardKey.add || k == LogicalKeyboardKey.numpadAdd)) {
      _zoomBy(1.5);
    } else if (cmd && (k == LogicalKeyboardKey.minus || k == LogicalKeyboardKey.numpadSubtract)) {
      _zoomBy(1 / 1.5);
    } else if (cmd && (k == LogicalKeyboardKey.digit0 || k == LogicalKeyboardKey.numpad0)) {
      _animate(toScale: 1, toOffset: Offset.zero);
    } else {
      return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final n = items.length;
    return Focus(
      focusNode: _focus,
      autofocus: true,
      includeSemantics: false,
      onKeyEvent: _key,
      child: BehindBars(color: Colors.black, child: Material(
        type: MaterialType.transparency,
        child: LayoutBuilder(builder: (context, c) {
          _view = c.biggest;
          final fade = 1 - (dy.abs() / 300).clamp(0.0, 1.0) * 0.7;
          return Stack(children: [
            Positioned.fill(child: ColoredBox(color: Colors.black.withValues(alpha: fade))),
            Positioned.fill(
              child: Semantics(
                // The picture by its file's name; up and down go through
                // them, as a swipe across does.
                container: true,
                image: true,
                label: item.name,
                value: n > 1 ? Pure.chatLine('nth', {'at': index + 1, 'of': n}) : null,
                increasedValue: index + 1 < n ? Pure.chatLine('nth', {'at': index + 2, 'of': n}) : null,
                decreasedValue: index > 0 ? Pure.chatLine('nth', {'at': index, 'of': n}) : null,
                onIncrease: index + 1 < n ? () => go(index + 1) : null,
                onDecrease: index > 0 ? () => go(index - 1) : null,
                child: GestureDetector(
                key: const ValueKey('viewer-gestures'),
                behavior: HitTestBehavior.opaque,
                excludeFromSemantics: true,
                onTap: () => setState(() => chrome = !chrome),
                onDoubleTapDown: (d) => _tapAt = d.localPosition,
                onDoubleTap: () => toggleZoom(_tapAt),
                onScaleStart: _onStart,
                onScaleUpdate: _onUpdate,
                onScaleEnd: _onEnd,
                child: ClipRect(
                  child: Stack(children: [
                    for (final i in [index - 1, index, index + 1])
                      if (i >= 0 && i < n)
                        Positioned.fill(
                          // The item's, so its neighbours stay as they are when one is
                          // removed.
                          key: ObjectKey(items[i]),
                          child: Transform.translate(
                            offset: Offset((i - index) * (_view.width + _gap) + dx, i == index ? dy : 0),
                            child: i == index ? Transform(key: const ValueKey('viewer-zoom'), transform: _matrix, child: _page(i)) : _page(i),
                          ),
                        ),
                  ]),
                ),
              )),
            ),
            // (Its buttons stay with a screen reader on.)
            if (chrome || MediaQuery.accessibleNavigationOf(context)) ..._chrome(context, n),
            if (chrome && _video != null && !item.gif)
              Positioned(
                left: 12,
                right: 12,
                bottom: 64,
                child: SafeArea(top: false, child: VideoControls(controller: _video!)),
              ),
            if (note != null)
              Positioned(
                left: 24,
                right: 24,
                bottom: 96,
                child: SafeArea(
                  top: false,
                  child: Center(
                    child: DecoratedBox(
                      key: const ValueKey('viewer-note'),
                      decoration: BoxDecoration(color: const Color(0xE6202225), borderRadius: BorderRadius.circular(18)),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                        child: Text(note!, textAlign: TextAlign.center, style: const TextStyle(color: Colors.white, fontSize: 14)),
                      ),
                    ),
                  ),
                ),
              ),
          ]);
        }),
      )),
    );
  }

  Widget _page(int i) {
    final it = items[i], store = it.store, a = it.file;
    if (store == null || a == null) return _stage(i);
    return GoneInViewer(key: ValueKey('viewer-${a['id']}'), store: store, a: a, back: () => _bytes.remove(it), child: (_) => _stage(i));
  }

  Widget _stage(int i) {
    final it = items[i];
    if (it.video) {
      return VideoStage(
        key: ValueKey('viewer-video-$i'),
        file: it.videoFile!,
        active: i == index,
        gif: it.gif,
        thumb: it.thumb,
        onController: (c) => _setVideo(i, c),
      );
    }
    final small = it.thumb == null ? it.preview : MemoryImage(it.thumb!);
    final thumb = small == null ? null : Image(image: within(small, MediaQuery.sizeOf(context), context), fit: BoxFit.contain, gaplessPlayback: true, errorBuilder: (_, __, ___) => const SizedBox());
    return FutureBuilder<Uint8List?>(
      future: _load(it),
      builder: (context, snap) {
        final b = snap.data;
        if (b != null) {
          return _Picture(
            key: ValueKey('viewer-picture-$i'),
            bytes: b,
            decodeMax: it.decodeMax,
            thumb: thumb,
            still: _still && !_play.contains(it),
            onPlay: () => setState(() => _play.add(it)),
          );
        }
        if (snap.connectionState != ConnectionState.done) {
          return Stack(fit: StackFit.expand, children: [
            if (thumb != null) thumb,
            const Center(child: SizedBox(width: 28, height: 28, child: CircularProgressIndicator(strokeWidth: 2.5, color: Colors.white70))),
          ]);
        }
        // The full size couldn't be had: the chat's copy if there is one.
        return Stack(fit: StackFit.expand, children: [
          thumb ?? const Center(child: Icon(Icons.broken_image_outlined, size: 64, color: Colors.white54)),
          Align(
            alignment: const Alignment(0, 0.72),
            child: Container(
              key: const ValueKey('viewer-fallback'),
              margin: const EdgeInsets.symmetric(horizontal: 12),
              padding: const EdgeInsets.fromLTRB(14, 6, 6, 6),
              decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.7), borderRadius: BorderRadius.circular(20)),
              // In large text, Retry goes under the words, which wrap.
              child: Wrap(alignment: WrapAlignment.center, crossAxisAlignment: WrapCrossAlignment.center, children: [
                Text(Pure.chat('media', thumb == null ? 'not_loaded' : 'not_full'),
                    textAlign: TextAlign.center, style: const TextStyle(color: Colors.white, fontSize: 13.5)),
                TextButton(
                  onPressed: () => setState(() {
                    _bytes.remove(it);
                  }),
                  child: Text(Pure.chat('media', 'retry')),
                ),
              ]),
            ),
          ),
        ]);
      },
    );
  }

  List<Widget> _chrome(BuildContext context, int n) {
    final it = item;
    final dims = _size(it);
    final details = Pure.pictureLine(dims == null ? null : (dims.width.round(), dims.height.round()), it.size, index, n);
    final bytes = _got[it];
    const fg = Colors.white;
    Widget action(String key, IconData icon, String label, VoidCallback? onTap) => TextButton.icon(
          key: ValueKey(key),
          onPressed: onTap,
          style: TextButton.styleFrom(foregroundColor: fg, disabledForegroundColor: Colors.white38),
          icon: Icon(icon, size: 20),
          label: Text(label),
        );
    final shade = BoxDecoration(
        gradient: LinearGradient(
            begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [Colors.black.withValues(alpha: 0.75), Colors.black.withValues(alpha: 0)]));
    return [
      Positioned(
        left: 0,
        right: 0,
        top: 0,
        child: DecoratedBox(
          decoration: shade,
          child: SafeArea(
            bottom: false,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(4, 4, 12, 16),
              child: Row(children: [
                IconButton(
                    key: const ValueKey('viewer-close'), tooltip: Pure.button('close'), icon: const Icon(Icons.close_rounded, color: fg), onPressed: close),
                const SizedBox(width: 4),
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                    Text(it.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(color: fg, fontSize: 16, fontWeight: FontWeight.w600)),
                    if (details.isNotEmpty)
                      Text(details, key: const ValueKey('viewer-details'), style: const TextStyle(color: Colors.white70, fontSize: 12.5)),
                  ]),
                ),
              ]),
            ),
          ),
        ),
      ),
      Positioned(
        left: 0,
        right: 0,
        bottom: 0,
        child: DecoratedBox(
          decoration: BoxDecoration(
              gradient: LinearGradient(
                  begin: Alignment.bottomCenter,
                  end: Alignment.topCenter,
                  colors: [Colors.black.withValues(alpha: 0.75), Colors.black.withValues(alpha: 0)])),
          child: SafeArea(
            top: false,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(8, 16, 8, 6),
              child: Wrap(alignment: WrapAlignment.center, spacing: 4, children: [
                if (it.message != null && widget.onGoTo != null)
                  action('viewer-goto', Icons.chat_bubble_outline_rounded, Pure.chatMediaWords['go_to'] as String, () => widget.onGoTo!(it.message!)),
                if (it.link != null && widget.onOpenLink != null)
                  action('viewer-link', Icons.open_in_new_rounded, Pure.chat('media', 'open_link'), () => widget.onOpenLink!(it.link!)),
                if (it.forward != null && widget.onForward != null)
                  action('viewer-forward', Icons.forward_rounded, Pure.chatMediaWords['forward'] as String, () => widget.onForward!(it.forward!)),
                // A video: the share sheet (Save Video, Save to Files, an app).
                if (it.video && widget.onShareFile != null)
                  action('viewer-share', Platform.isIOS ? Icons.ios_share_rounded : Icons.share_rounded, Pure.chat('media', 'share'), () => widget.onShareFile!(it)),
                if (widget.onSave != null && !it.video)
                  action('viewer-save', Icons.download_rounded, Pure.chat('media', 'save'), bytes == null ? null : () => _run(widget.onSave!, it, bytes)),
                if (widget.onShare != null && !it.video)
                  action('viewer-share', Platform.isIOS ? Icons.ios_share_rounded : Icons.share_rounded, Pure.chat('media', 'share'),
                      bytes == null ? null : () => _run(widget.onShare!, it, bytes)),
                // Core's words, as the small ✕'s.
                if (widget.onRemove != null)
                  action('viewer-remove', Icons.delete_outline_rounded, Pure.chatWords['remove_attachment'] as String, _remove),
              ]),
            ),
          ),
        ),
      ),
    ];
  }
}

/// The full-size picture, fitted; the chat's copy until it's decoded. An
/// animated one plays, unless the system asks for less motion ([still]):
/// then its first frame, with Play.
class _Picture extends StatefulWidget {
  const _Picture({super.key, required this.bytes, this.decodeMax, this.thumb, required this.still, required this.onPlay});
  final Uint8List bytes;
  final int? decodeMax;
  final Widget? thumb;
  final bool still;
  final VoidCallback onPlay;

  @override
  State<_Picture> createState() => _PictureState();
}

class _PictureState extends State<_Picture> {
  ui.Image? _first;
  bool _checked = false;

  @override
  void initState() {
    super.initState();
    _check();
  }

  @override
  void didUpdateWidget(_Picture old) {
    super.didUpdateWidget(old);
    _check();
  }

  /// With less motion: is it animated, and if so its first frame.
  void _check() {
    if (!widget.still || _checked) return;
    _checked = true;
    ui.instantiateImageCodec(widget.bytes).then((c) async {
      if (c.frameCount <= 1) {
        c.dispose();
        return;
      }
      final f = await c.getNextFrame();
      c.dispose();
      if (mounted) {
        setState(() => _first = f.image);
      } else {
        f.image.dispose();
      }
    }).catchError((_) {});
  }

  @override
  void dispose() {
    _first?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.still && _first != null) {
      return Stack(fit: StackFit.expand, children: [
        RawImage(image: _first, fit: BoxFit.contain),
        Center(
          child: FilledButton.tonalIcon(
            key: const ValueKey('viewer-play'),
            onPressed: widget.onPlay,
            icon: const Icon(Icons.play_arrow_rounded),
            label: Text(Pure.chat('media', 'play')),
          ),
        ),
      ]);
    }
    final max = widget.decodeMax;
    final whole = MemoryImage(widget.bytes);
    return Image(
      // Never enlarged: a smaller picture is decoded as it is.
      image: max == null ? whole : ResizeImage(whole, width: max, height: max, policy: ResizeImagePolicy.fit),
      fit: BoxFit.contain,
      gaplessPlayback: true,
      filterQuality: FilterQuality.medium,
      frameBuilder: (context, child, frame, sync) => frame == null && !sync ? (widget.thumb ?? const SizedBox()) : child,
      errorBuilder: (_, __, ___) => widget.thumb ?? const Center(child: Icon(Icons.broken_image_outlined, size: 64, color: Colors.white54)),
    );
  }
}

// ---------------------------------------------------------------- opening

/// Open the viewer on [items] at [index], fading in (at once with less
/// motion). Save, Share, Go to message and Open link go through [store].
/// For a chat's own list (chat_media.dart), [feed] is how it goes on, and
/// [onGoTo] where a message is.
Future<void> openViewer(BuildContext context, GuildStore store, List<ViewerItem> items,
    {int index = 0, ValueListenable<List<ViewerItem>>? feed, VoidCallback? onNearEnd, void Function(Json message)? onGoTo}) {
  if (items.isEmpty) return Future.value();
  final nav = Navigator.of(context);
  return nav.push(viewerRoute(
    context,
    MediaViewer(
      items: items,
      initial: index,
      onSave: (it, b) => saveImage(store, it, b),
      onShare: (it, b) async {
        await NativeFiles.share(await _fileFor(store, it, b), _mimeOf(it, b));
        return null;
      },
      feed: feed,
      onNearEnd: onNearEnd,
      onForward: (m) => showForward(context, store, m),
      onGoTo: onGoTo ?? (m) {
        nav.pop();
        // In the chat shown, so in the server shown: no server means Home.
        store.jumpToMessage(m['group'] as String, m['author'] as String, (m['sent_at'] as num).toInt(),
            server: store.isHome ? null : store.serverId);
      },
      onOpenLink: (url) => openLink(store, url),
      onShareFile: (it) => store.openAttachment(it.file!, share: true),
    ),
  ));
}

/// [viewer] over what's shown, fading in and out.
Route<void> viewerRoute(BuildContext context, MediaViewer viewer) {
  final still = MediaQuery.disableAnimationsOf(context);
  return PageRouteBuilder<void>(
    opaque: false,
    transitionDuration: still ? Duration.zero : const Duration(milliseconds: 180),
    reverseTransitionDuration: still ? Duration.zero : const Duration(milliseconds: 140),
    pageBuilder: (_, __, ___) => viewer,
    transitionsBuilder: (ctx, a, _, child) => FadeTransition(opacity: a, child: child),
  );
}

String _mimeOf(ViewerItem it, Uint8List b) => isImageType(it.mime) ? it.mime : sniffImageMime(b);

/// The picture as a file the share sheet and Save can hand out: the
/// attachment's own copy, or (a profile photo) one written out here.
Future<String> _fileFor(GuildStore store, ViewerItem it, Uint8List b) async {
  if (it.file != null) return (await store.localFile(it.file!)).path;
  final ext = mimeExtension(_mimeOf(it, b)) ?? 'png';
  final safe = it.name.replaceAll(RegExp(r'[^A-Za-z0-9 _-]'), '_').trim();
  final f = File('${await NativeFiles.tempDir()}/viewer/${safe.isEmpty ? 'picture' : safe}.$ext');
  await f.parent.create(recursive: true);
  await f.writeAsBytes(b, flush: true);
  return f.path;
}

/// Into the phone's photos (Android: Pictures/sigcord; iOS: Photos, which
/// asks first). Where that can't be done (Android 9 and older, or Photos
/// refused), the share sheet, whose Save to Files or Save Image will.
Future<String?> saveImage(GuildStore store, ViewerItem it, Uint8List b) async {
  try {
    final path = await _fileFor(store, it, b);
    if (await NativeFiles.saveImage(path, _mimeOf(it, b), it.name)) {
      return Pure.chat('media', Platform.isIOS ? 'saved_ios' : 'saved_android');
    }
    await NativeFiles.share(path, _mimeOf(it, b));
    return null;
  } catch (e) {
    return Pure.chatLine('not_saved', {'file': it.name, 'why': '$e'});
  }
}

/// [a] as a picture of [msg] (when it's in the chat shown: Go to message).
ViewerItem attachmentItem(GuildStore store, Json a, {Json? msg, Uint8List? thumb, String? link, String? name, Json? forward}) => ViewerItem(
      name: name ?? attachmentName(a),
      load: () => store.attachmentBytes(a),
      thumb: thumb,
      size: (a['size'] as num?)?.toInt() ?? 0,
      width: (a['width'] as num?)?.toInt() ?? 0,
      height: (a['height'] as num?)?.toInt() ?? 0,
      mime: attachmentMime(a),
      file: a,
      store: store,
      message: msg,
      link: link,
      forward: forward,
      videoFile: playsHere(a) ? () => Videos.file(store, a) : null,
      gif: playsHere(a) && a['kind'] == 'gif',
    );

/// Whether [a] is a picture the viewer shows (what the chat draws inline),
/// or a video or GIF it plays.
bool viewable(Json a) => playsHere(a) || (a['kind'] == 'picture' && ((a['size'] as num?)?.toInt() ?? 0) <= inlineImageLimit);

String _key(Json a) => (a['local_path'] ?? a['id'] ?? '') as String;

/// The chat's pictures, oldest first, and where [a] is among them; just
/// [msg]'s when it isn't in the chat shown (a thread, the pins).
({List<ViewerItem> items, int index}) chatGallery(GuildStore store, Json a, {Json? msg, Uint8List? thumb}) {
  final want = _key(a);
  final inChat = msg == null || rowOf(messageKey(msg), store.messages) != null;
  final source = inChat ? store.messages : [msg];
  final items = <ViewerItem>[];
  var at = -1;
  for (final m in withCardVideos(source)) {
    if (m['view_once'] == true || m['deleted'] == true) continue;
    for (final x in store.attachmentsOf(m)) {
      if (!viewable(x)) continue;
      final hit = at < 0 && _key(x) == want;
      if (hit) at = items.length;
      items.add(attachmentItem(store, x, msg: inChat ? m : null, thumb: hit ? thumb : null, forward: messageActions(m).canForward ? m : null));
    }
  }
  if (at < 0) return (items: [attachmentItem(store, a, thumb: thumb)], index: 0);
  return (items: items, index: at);
}

/// Tap on a picture in a message.
Future<void> viewAttachment(BuildContext context, GuildStore store, Json a, {Json? msg, Uint8List? thumb}) {
  final g = chatGallery(store, a, msg: msg, thumb: thumb);
  return openViewer(context, store, g.items, index: g.index);
}

/// Someone's profile photo, full size, as Signal opens it; nothing if
/// they have none.
Future<void> viewAvatar(BuildContext context, GuildStore store, String aci, String name) async {
  final b = await store.avatarOf(aci);
  if (b == null || !context.mounted) return;
  await openViewer(context, store, [ViewerItem(name: name, load: () async => b, thumb: b, size: b.length, mime: sniffImageMime(b))]);
}
