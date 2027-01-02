// Videos and GIFs, played in the app (see DESIGN.md, Videos and GIFs), as
// Signal plays them:
//
// * A GIF (Signal sends one as a silent MP4, flagged; or a GIF file) loops,
//   muted, in the chat while it's on screen; at most [GifHub.max] at once,
//   the rest hold still. With Reduce Motion (the system's "less motion")
//   each holds its first frame with ▶ until tapped. A tap on a playing one
//   opens the viewer.
// * A video shows its first frame, its length and ▶; a tap opens the
//   viewer full screen (image_viewer.dart), where it plays with sound and
//   controls: play/pause, a seek bar, the time, mute.
//
// The player is the platform's own, behind a Flutter texture: Player.kt
// (MediaPlayer) and Player.swift (AVPlayer), on the "signal_guilds/player"
// channel. It reads a copy in the app's private data (the core's
// `play_file`, named by type, never the sender's name), and nothing goes
// to another app unless the person shares it. Players exist only while
// their video shows; the app going to the background pauses them all.

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart';
import 'downloads.dart';
import 'image_viewer.dart';
import 'native.dart' show NativeError;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// [a] plays in our player: a video, or Signal's GIF (a video looped
/// silently), as its `kind` says (DESIGN.md, The message view); not a file
/// of ours still sending.
bool playsHere(Json a) => !isSendingFile(a) && (a['kind'] == 'video' || a['kind'] == 'gif');

/// "0:01 / 0:04" under the viewer's video (core's clock).
String timeLine(Duration at, Duration length) => length > Duration.zero
    ? '${Pure.clock((at > length ? length : at).inMilliseconds)} / ${Pure.clock(length.inMilliseconds)}'
    : Pure.clock(at.inMilliseconds);

/// The native player's channel; quiet where there's none (tests without a
/// fake, other platforms).
class NativePlayer {
  static const channel = MethodChannel('signal_guilds/player');

  static Future<T?> _call<T>(String method, [Map<String, Object?>? args]) async {
    try {
      return await channel.invokeMethod<T>(method, args);
    } on MissingPluginException {
      return null;
    } on PlatformException {
      return null;
    }
  }

  static Future<int?> create(String path, {bool loop = false, bool muted = false, bool play = false}) =>
      _call<int>('create', {'path': path, 'loop': loop, 'muted': muted, 'play': play});
  static Future<void> play(int id) => _call('play', {'id': id});
  static Future<void> pause(int id) => _call('pause', {'id': id});
  static Future<void> seek(int id, Duration at) => _call('seek', {'id': id, 'ms': at.inMilliseconds});
  static Future<void> mute(int id, bool on) => _call('mute', {'id': id, 'on': on});
  static Future<void> release(int id) => _call('release', {'id': id});
  static Future<Map?> state(int id) => _call<Map>('state', {'id': id});
  static Future<Map?> probe(String path, int max) => _call<Map>('probe', {'path': path, 'max': max});
}

/// What a video file is: its first frame, upright size and length.
class VideoInfo {
  const VideoInfo({this.poster, this.size, this.length = Duration.zero});
  final Uint8List? poster;
  final Size? size;
  final Duration length;
}

/// Players' files and what they are, once per attachment (a few dozen
/// kept: the first frames are small).
class Videos {
  static final _files = <String, Future<String?>>{};
  static final _infos = <String, Future<VideoInfo?>>{};
  static final _had = <String, (String, VideoInfo?)>{};
  static const _keep = 48;

  /// For tests.
  static void forget() {
    _files.clear();
    _infos.clear();
    _had.clear();
  }

  /// Memory is short, or nothing's shown: what's drawn keeps its own.
  static void letGo() {
    _infos.clear();
    _had.clear();
  }

  /// Deleted from this phone.
  static void gone(Iterable<String> ids) {
    for (final id in ids) {
      _files.remove(id);
      final had = _had.remove(id);
      if (had != null) _infos.remove(had.$1);
    }
  }

  /// What [of] gave for [a] before, for a first frame: null if it hasn't,
  /// or its file is gone since.
  static (String, VideoInfo?)? here(Json a) {
    final had = _had[a['id']];
    return had != null && File(had.$1).existsSync() ? had : null;
  }

  /// [a] as a private file the player can open; null if it can't be had.
  static Future<String?> file(GuildStore store, Json a) async {
    final id = a['id'] as String? ?? '';
    // Its file is gone since: made again.
    final had = await _files[id];
    if (had != null && File(had).existsSync()) return had;
    if (had != null) _files.remove(id);
    return _files.putIfAbsent(id, () async {
      try {
        final p = await store.guild.call('play_file', {'attachment': a}) as String?;
        if (p != null) Downloads.of(store).here(a);
        return p;
      } catch (e) {
        if (e is NativeError && e.code == 'gone') await Downloads.of(store).look(id);
        // Try again next time (the network may be back).
        Future.microtask(() => _files.remove(id));
        return null;
      }
    });
  }

  /// What the file at [path] is.
  static Future<VideoInfo?> info(String path) {
    if (_infos.length > _keep) _infos.remove(_infos.keys.first);
    return _infos.putIfAbsent(path, () async {
      final r = await NativePlayer.probe(path, 640);
      if (r == null) return null;
      final w = (r['width'] as num?)?.toDouble() ?? 0, h = (r['height'] as num?)?.toDouble() ?? 0;
      return VideoInfo(
        poster: r['png'] as Uint8List?,
        size: w > 0 && h > 0 ? Size(w, h) : null,
        length: Duration(milliseconds: (r['duration_ms'] as num?)?.toInt() ?? 0),
      );
    });
  }

  /// The file and what it is, together.
  static Future<(String, VideoInfo?)?> of(GuildStore store, Json a) async {
    final p = await file(store, a);
    if (p == null) return null;
    final id = a['id'] as String? ?? '';
    final had = (p, await info(p));
    _had.remove(id);
    if (_had.length >= _keep) _had.remove(_had.keys.first);
    return _had[id] = had;
  }
}

/// One video playing (or ready to): the native player behind a texture,
/// and where it is, read a few times a second while something shows it.
class PlayerController extends ChangeNotifier {
  PlayerController(this.path, {this.loop = false, this.muted = false, this.autoplay = false});
  final String path;
  final bool loop;
  final bool autoplay;

  int? texture;
  bool ready = false, failed = false, playing = false, ended = false, muted;
  Duration position = Duration.zero, length = Duration.zero;
  Timer? _poll;
  bool _gone = false;

  static final _live = <PlayerController>{};

  /// Every player starts muted (the on-device tests: never a sound).
  static bool silent = false;

  /// The app went to the background: every player stops (its sound too).
  static void pauseAll() {
    for (final c in _live.toList()) {
      c.pause();
    }
  }

  Future<void> open() async {
    _live.add(this);
    _Lifecycle.watch();
    muted = muted || silent;
    final id = await NativePlayer.create(path, loop: loop, muted: muted, play: autoplay);
    if (_gone) {
      if (id != null) NativePlayer.release(id);
      return;
    }
    texture = id;
    failed = id == null;
    playing = autoplay && id != null;
    notifyListeners();
    _watch();
  }

  /// Read its state while it plays or loads (a looping GIF only until it
  /// shows: nothing reads its place).
  void _watch() {
    _poll ??= Timer.periodic(const Duration(milliseconds: 200), (_) => _read());
  }

  Future<void> _read() async {
    final id = texture;
    if (id == null || _gone) return;
    final s = await NativePlayer.state(id);
    if (s == null || _gone) return;
    final was = (ready, failed, playing, ended, position, length);
    ready = s['ready'] == true;
    failed = s['failed'] == true;
    playing = s['playing'] == true;
    ended = s['ended'] == true;
    position = Duration(milliseconds: (s['position_ms'] as num?)?.toInt() ?? 0);
    length = Duration(milliseconds: (s['duration_ms'] as num?)?.toInt() ?? 0);
    if (was != (ready, failed, playing, ended, position, length)) notifyListeners();
    if ((loop && ready) || failed || (!playing && ready && !_scrubbing)) {
      _poll?.cancel();
      _poll = null;
    }
  }

  bool _scrubbing = false;

  void play() {
    final id = texture;
    if (id == null) return;
    NativePlayer.play(id);
    playing = true;
    ended = false;
    notifyListeners();
    _watch();
  }

  void pause() {
    final id = texture;
    if (id == null) return;
    NativePlayer.pause(id);
    playing = false;
    notifyListeners();
  }

  void toggle() => playing ? pause() : play();

  void seek(Duration at) {
    final id = texture;
    if (id == null) return;
    NativePlayer.seek(id, at);
    position = at;
    ended = false;
    notifyListeners();
    _watch();
  }

  /// Dragging the seek bar: keep reading where it is.
  set scrubbing(bool on) {
    _scrubbing = on;
    if (on) _watch();
  }

  void setMuted(bool on) {
    final id = texture;
    if (id == null) return;
    NativePlayer.mute(id, on);
    muted = on;
    notifyListeners();
  }

  @override
  void dispose() {
    _gone = true;
    _live.remove(this);
    _poll?.cancel();
    final id = texture;
    texture = null;
    if (id != null) NativePlayer.release(id);
    super.dispose();
  }
}

/// Pauses every player when the app leaves the foreground, and the GIFs
/// with them ([GifHub]).
class _Lifecycle with WidgetsBindingObserver {
  static _Lifecycle? _on;
  static bool active = true;

  static void watch() {
    if (_on != null) return;
    _on = _Lifecycle();
    WidgetsBinding.instance.addObserver(_on!);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    active = state == AppLifecycleState.resumed;
    if (!active) PlayerController.pauseAll();
    GifHub.instance._plan();
  }
}

/// A video's picture: its texture once playing, else [poster].
class PlayerView extends StatelessWidget {
  const PlayerView({super.key, required this.controller, this.poster, this.fit = BoxFit.contain});
  final PlayerController? controller;
  final Widget? poster;
  final BoxFit fit;

  @override
  Widget build(BuildContext context) {
    final c = controller;
    if (c == null) return poster ?? const SizedBox();
    return ListenableBuilder(
      listenable: c,
      builder: (context, _) {
        final id = c.texture;
        // The first frame comes once it plays; until then the poster.
        final showing = id != null && c.ready && (c.playing || c.position > Duration.zero);
        return Stack(fit: StackFit.expand, children: [
          if (poster != null) poster!,
          if (showing) Texture(textureId: id, filterQuality: FilterQuality.medium),
        ]);
      },
    );
  }
}

// ---------------------------------------------------------------- GIFs

/// Which GIFs may play: those on screen and willing, the ones already
/// playing first (so one doesn't stop for another), up to [max].
Set<String> planGifs(List<({String key, bool onScreen, bool willing, bool playing})> gifs, int max) {
  final want = gifs.where((g) => g.onScreen && g.willing).toList();
  want.sort((a, b) => (b.playing ? 1 : 0) - (a.playing ? 1 : 0));
  return want.take(max).map((g) => g.key).toSet();
}

/// The chat's GIFs: which are on screen, and which of them play.
class GifHub {
  GifHub._();
  static final instance = GifHub._();

  /// GIFs playing in the chat at once, at most.
  static int max = 3;

  final _slots = <_GifSlot>[];
  Timer? _timer;

  void _add(_GifSlot s) {
    _slots.add(s);
    _Lifecycle.watch();
    _timer ??= Timer.periodic(const Duration(milliseconds: 250), (_) => _plan());
    // Once it's laid out.
    WidgetsBinding.instance.addPostFrameCallback((_) => _plan());
  }

  void _remove(_GifSlot s) {
    _slots.remove(s);
    if (_slots.isEmpty) {
      _timer?.cancel();
      _timer = null;
    }
  }

  void _plan() {
    final play = planGifs([
      for (final (i, s) in _slots.indexed) (key: '$i', onScreen: _Lifecycle.active && s.onScreen(), willing: s.willing, playing: s.playing),
    ], max);
    for (final (i, s) in _slots.indexed) {
      s.setPlaying(play.contains('$i'));
    }
  }

  /// How many play now (tests, the itest).
  int get playing => _slots.where((s) => s.playing).length;
}

/// A GIF in the chat: plays while the hub lets it; holds still with ▶
/// under Reduce Motion until tapped.
mixin _GifSlot<T extends StatefulWidget> on State<T> {
  bool playing = false;
  bool _started = false;
  bool _still = false;
  ModalRoute<dynamic>? _route;
  Size _screen = Size.zero;

  /// Ready to play (its file is in).
  bool get ready;

  bool get willing => ready && (!_still || _started);

  void onPlaying(bool on);

  @override
  void initState() {
    super.initState();
    GifHub.instance._add(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
    _screen = MediaQuery.sizeOf(context);
    _still = MediaQuery.disableAnimationsOf(context);
  }

  @override
  void dispose() {
    GifHub.instance._remove(this);
    super.dispose();
  }

  /// Drawn on screen now (not scrolled away, nor under another screen).
  bool onScreen() {
    if (!mounted || !(_route?.isCurrent ?? true)) return false;
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return false;
    final r = box.localToGlobal(Offset.zero) & box.size;
    return r.overlaps(Offset.zero & _screen);
  }

  void setPlaying(bool on) {
    if (on == playing || !mounted) return;
    setState(() => playing = on);
    onPlaying(on);
  }

  /// Under Reduce Motion, ▶ over it; a tap starts it.
  Widget slot(Widget child) {
    if (!_still || _started) return child;
    return Semantics(button: true, label: Pure.chat('media', 'play'), child: GestureDetector(
      onTap: () {
        setState(() => _started = true);
        GifHub.instance._plan();
      },
      child: Stack(fit: StackFit.passthrough, children: [
        child,
        const Positioned.fill(child: Center(child: _PlayCircle(key: ValueKey('gif-play'), size: 48))),
      ]),
    ));
  }
}

class _PlayCircle extends StatelessWidget {
  const _PlayCircle({super.key, this.size = 56});
  final double size;
  @override
  Widget build(BuildContext context) => Container(
        width: size,
        height: size,
        decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.6), shape: BoxShape.circle),
        child: Icon(Icons.play_arrow_rounded, color: Colors.white, size: size * 0.6),
      );
}

/// "GIF", or a video's length, in a corner.
Widget _badge(String text, {IconData? icon, bool top = false}) => Positioned(
      left: 6,
      top: top ? 6 : null,
      bottom: top ? null : 6,
      // What it's on says it already.
      child: ExcludeSemantics(child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
        decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.65), borderRadius: BorderRadius.circular(4)),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          if (icon != null) ...[Icon(icon, size: 12, color: Colors.white), const SizedBox(width: 3)],
          Text(text, style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w800, color: Colors.white)),
        ]),
      )),
    );

/// The box a video shows in, in the chat.
Size chatBox(BuildContext context, Size? video) {
  final maxW = (MediaQuery.sizeOf(context).width - 90).clamp(120.0, 320.0);
  const maxH = 320.0;
  final s = video ?? const Size(16, 9);
  final k = [maxW / s.width, maxH / s.height].reduce((x, y) => x < y ? x : y);
  return Size(s.width * k, s.height * k);
}

/// A GIF file (sent as a picture): Flutter plays it, paused when the hub
/// says (TickerMode), and held to its first frame under Reduce Motion.
class GifImageSlot extends StatefulWidget {
  const GifImageSlot({super.key, required this.child});
  final Widget child;
  @override
  State<GifImageSlot> createState() => _GifImageSlotState();
}

class _GifImageSlotState extends State<GifImageSlot> with _GifSlot<GifImageSlot> {
  @override
  bool get ready => true;
  @override
  void onPlaying(bool on) {}

  @override
  Widget build(BuildContext context) => slot(TickerMode(
        enabled: playing,
        // Started by hand under Reduce Motion: it may move.
        child: MediaQuery(data: MediaQuery.of(context).copyWith(disableAnimations: false), child: widget.child),
      ));
}

/// Signal's GIF (a silent looping video) in the chat.
class InlineGifVideo extends StatefulWidget {
  const InlineGifVideo({super.key, required this.store, required this.a, this.msg, required this.fallback, this.still, this.onRead});
  final GuildStore store;
  final Json a;
  final Json? msg;
  final Widget fallback;

  /// In a link's card (card_video.dart), which has a still and the box; told
  /// when the file is read, as it says its size.
  final Widget? still;
  final ValueChanged<Size?>? onRead;
  @override
  State<InlineGifVideo> createState() => _InlineGifVideoState();
}

class _InlineGifVideoState extends State<InlineGifVideo> with _GifSlot<InlineGifVideo> {
  late final Future<(String, VideoInfo?)?> _of = Videos.of(widget.store, widget.a);
  late (String, VideoInfo?)? _got = Videos.here(widget.a);
  bool _done = false;
  PlayerController? _ctl;

  @override
  void initState() {
    super.initState();
    _of.then((v) {
      if (mounted) {
        setState(() {
          _got = v;
          _done = true;
        });
        widget.onRead?.call(v?.$2?.size);
      }
    });
  }

  @override
  bool get ready => _got != null;

  @override
  void onPlaying(bool on) {
    if (on && _ctl == null && _got != null) {
      _ctl = PlayerController(_got!.$1, loop: true, muted: true, autoplay: true)..open();
      setState(() {});
    } else if (!on && _ctl != null) {
      _ctl!.dispose();
      setState(() => _ctl = null);
    }
  }

  @override
  void dispose() {
    _ctl?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (_done && _got == null) return widget.fallback;
    final info = _got?.$2;
    final inCard = widget.still != null;
    final box = chatBox(context, info?.size ?? _sent(widget.a));
    final poster = info?.poster == null ? null : Image.memory(info!.poster!, fit: BoxFit.cover, gaplessPlayback: true);
    return Padding(
      padding: EdgeInsets.only(top: inCard ? 0 : 6),
      child: Semantics(button: true, child: GestureDetector(
        onTap: () => viewAttachment(context, widget.store, widget.a, msg: widget.msg, thumb: info?.poster),
        child: Semantics(
          label: 'GIF',
          image: true,
          child: ClipRRect(
            borderRadius: BorderRadius.circular(8),
            child: SizedBox(
              key: ValueKey('gif-video-${widget.a['id']}'),
              width: inCard ? null : box.width,
              height: inCard ? null : box.height,
              child: ColoredBox(
                color: Palette.on(context).sidebar,
                child: slot(Stack(fit: StackFit.expand, children: [
                  PlayerView(controller: _ctl, poster: poster ?? widget.still),
                  if (gifLabelOn(context, box)) _badge('GIF', top: true),
                ])),
              ),
            ),
          ),
        ),
      )),
    );
  }
}

Size? _sent(Json a) {
  final w = (a['width'] as num?)?.toDouble() ?? 0, h = (a['height'] as num?)?.toDouble() ?? 0;
  return w > 0 && h > 0 ? Size(w, h) : null;
}

// ---------------------------------------------------------------- videos

/// A video in the chat: its first frame, length and ▶; a tap opens the
/// viewer, where it plays.
class InlineVideo extends StatefulWidget {
  const InlineVideo({super.key, required this.store, required this.a, this.msg, required this.fallback, this.still, this.onRead, this.title});
  final GuildStore store;
  final Json a;
  final Json? msg;
  final Widget fallback;

  /// In a link's card (card_video.dart), which has a still and the box, and
  /// is told when the file is read; and what the card says it is, rather than
  /// the file's name.
  final Widget? still;
  final ValueChanged<Size?>? onRead;
  final String? title;
  @override
  State<InlineVideo> createState() => _InlineVideoState();
}

class _InlineVideoState extends State<InlineVideo> {
  late final Future<(String, VideoInfo?)?> _of = Videos.of(widget.store, widget.a);
  late final _here = Videos.here(widget.a);

  @override
  void initState() {
    super.initState();
    _of.then((v) {
      if (mounted) widget.onRead?.call(v?.$2?.size);
    });
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<(String, VideoInfo?)?>(
        future: _of,
        initialData: _here,
        builder: (context, snap) {
          if (snap.connectionState == ConnectionState.done && snap.data == null) return widget.fallback;
          final info = snap.data?.$2;
          final inCard = widget.still != null;
          final box = chatBox(context, info?.size ?? _sent(widget.a));
          final loading = snap.data == null && snap.connectionState != ConnectionState.done;
          final length = info != null && info.length > Duration.zero ? Pure.clock(info.length.inMilliseconds) : null;
          return Padding(
            padding: EdgeInsets.only(top: inCard ? 0 : 6),
            child: Semantics(button: true, child: GestureDetector(
              onTap: () => viewAttachment(context, widget.store, widget.a, msg: widget.msg, thumb: info?.poster),
              child: Semantics(
                label: Pure.chatLine('video', {'name': widget.title ?? attachmentName(widget.a), 'length': length}),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(8),
                  child: SizedBox(
                    key: ValueKey('video-${widget.a['id']}'),
                    width: inCard ? null : box.width,
                    height: inCard ? null : box.height,
                    child: ColoredBox(
                      color: Colors.black,
                      child: Stack(fit: StackFit.expand, children: [
                        if (widget.still case final still?) still,
                        if (info?.poster != null) Image.memory(info!.poster!, fit: BoxFit.cover, gaplessPlayback: true),
                        Center(
                          child: loading
                              ? const SizedBox(width: 24, height: 24, child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white70))
                              : const _PlayCircle(),
                        ),
                        _badge(length ?? Pure.chat('media', 'video'), icon: Icons.movie_outlined),
                      ]),
                    ),
                  ),
                ),
              ),
            )),
          );
        },
      );
}

// ---------------------------------------------------------------- viewer

/// The viewer's video: plays (with sound; a GIF loops, muted) while it's
/// the page shown, and lets its player go when it isn't. [onController]
/// hands the player to the viewer's controls.
class VideoStage extends StatefulWidget {
  const VideoStage({super.key, required this.file, required this.active, this.gif = false, this.thumb, this.onController});
  final Future<String?> Function() file;
  final bool active;
  final bool gif;
  final Uint8List? thumb;
  final ValueChanged<PlayerController?>? onController;
  @override
  State<VideoStage> createState() => _VideoStageState();
}

class _VideoStageState extends State<VideoStage> {
  String? _path;
  VideoInfo? _info;
  bool _failed = false;
  PlayerController? _ctl;

  @override
  void initState() {
    super.initState();
    widget.file().then((p) async {
      final info = p == null ? null : await Videos.info(p);
      if (!mounted) return;
      setState(() {
        _path = p;
        _info = info;
        _failed = p == null;
      });
      _sync();
    });
  }

  @override
  void didUpdateWidget(VideoStage old) {
    super.didUpdateWidget(old);
    if (old.active != widget.active) _sync();
  }

  /// A player while shown, none otherwise.
  void _sync() {
    final want = widget.active && _path != null;
    if (want && _ctl == null) {
      final still = widget.gif && MediaQuery.disableAnimationsOf(context);
      _ctl = PlayerController(_path!, loop: widget.gif, muted: widget.gif, autoplay: !still)..open();
      widget.onController?.call(_ctl);
      setState(() {});
    } else if (!want && _ctl != null) {
      _ctl!.dispose();
      _ctl = null;
      widget.onController?.call(null);
      setState(() {});
    }
  }

  @override
  void dispose() {
    final c = _ctl;
    _ctl = null;
    c?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final poster = _info?.poster ?? widget.thumb;
    if (_failed) {
      return Center(child: Column(mainAxisSize: MainAxisSize.min, children: [
        const Icon(Icons.videocam_off_outlined, size: 56, color: Colors.white54),
        const SizedBox(height: 8),
        Text(Pure.chat('media', 'not_played'), key: const ValueKey('viewer-video-failed'), textAlign: TextAlign.center, style: const TextStyle(color: Colors.white70)),
      ]));
    }
    final size = _info?.size;
    Widget picture = PlayerView(controller: _ctl, poster: poster == null ? null : Image.memory(poster, fit: BoxFit.contain, gaplessPlayback: true));
    if (size != null) picture = Center(child: AspectRatio(aspectRatio: size.width / size.height, child: picture));
    return Stack(fit: StackFit.expand, children: [
      picture,
      if (_path == null) const Center(child: SizedBox(width: 28, height: 28, child: CircularProgressIndicator(strokeWidth: 2.5, color: Colors.white70))),
      if (_ctl != null)
        ListenableBuilder(
          listenable: _ctl!,
          builder: (context, _) => _ctl!.playing || !_ctl!.ready
              ? const SizedBox()
              : Center(child: Semantics(button: true, label: Pure.chat('media', 'play'), child: GestureDetector(key: const ValueKey('viewer-video-big-play'), onTap: _ctl!.play, child: const _PlayCircle(size: 72)))),
        ),
    ]);
  }
}

/// ▶/❚❚, the time, a seek bar and mute, under the viewer's video.
class VideoControls extends StatefulWidget {
  const VideoControls({super.key, required this.controller});
  final PlayerController controller;
  @override
  State<VideoControls> createState() => _VideoControlsState();
}

class _VideoControlsState extends State<VideoControls> {
  double? _drag;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: widget.controller,
        builder: (context, _) {
          final c = widget.controller;
          final total = c.length.inMilliseconds.toDouble();
          final at = _drag ?? (total > 0 ? (c.position.inMilliseconds / total).clamp(0.0, 1.0) : 0.0);
          return Container(
            key: const ValueKey('viewer-video-controls'),
            padding: const EdgeInsets.symmetric(horizontal: 4),
            decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.6), borderRadius: BorderRadius.circular(12)),
            child: Row(children: [
              IconButton(
                key: const ValueKey('viewer-video-play'),
                tooltip: c.playing ? Pure.chat('media', 'pause') : Pure.chat('media', 'play'),
                icon: Icon(c.playing ? Icons.pause_rounded : Icons.play_arrow_rounded, color: Colors.white),
                onPressed: c.texture == null ? null : c.toggle,
              ),
              Text(timeLine(c.position, c.length),
                  key: const ValueKey('viewer-video-time'), style: const TextStyle(color: Colors.white, fontSize: 13, fontFeatures: [FontFeature.tabularFigures()])),
              Expanded(
                child: SliderTheme(
                  data: SliderTheme.of(context).copyWith(
                      activeTrackColor: Colors.white,
                      inactiveTrackColor: Colors.white30,
                      thumbColor: Colors.white,
                      overlayShape: SliderComponentShape.noOverlay,
                      thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 6)),
                  child: Slider(
                    key: const ValueKey('viewer-video-seek'),
                    value: at,
                    onChangeStart: total <= 0
                        ? null
                        : (v) {
                            c.scrubbing = true;
                            setState(() => _drag = v);
                          },
                    onChanged: total <= 0 ? null : (v) => setState(() => _drag = v),
                    onChangeEnd: total <= 0
                        ? null
                        : (v) {
                            c.seek(Duration(milliseconds: (v * total).round()));
                            c.scrubbing = false;
                            setState(() => _drag = null);
                          },
                  ),
                ),
              ),
              IconButton(
                key: const ValueKey('viewer-video-mute'),
                tooltip: Pure.chat('media', c.muted ? 'unmute' : 'mute'),
                icon: Icon(c.muted ? Icons.volume_off_rounded : Icons.volume_up_rounded, color: Colors.white),
                onPressed: c.texture == null ? null : () => c.setMuted(!c.muted),
              ),
            ]),
          );
        },
      );
}
