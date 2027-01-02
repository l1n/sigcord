// The story viewer, as Signal's: full screen, a bar per story in the row
// filling over its time (core's `duration_ms`; a video its own length, at
// most 30 s, once the player knows it), the next story when it's full,
// then the next row's, then closed. A tap on the left fifth goes back, on
// the rest forward; holding pauses; a swipe down closes. Each story shown
// is reported viewed (`story_view`; core ignores repeats).
//
// Someone's story takes a reply or one of Signal's six reactions when its
// author allows it (`can_reply`); typing pauses it. The reactions are
// the account's quick reactions (see DESIGN.md, Recent emoji and quick
// reactions). Ours show who has viewed it and can be deleted for everyone.

import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../emoji.dart';
import '../emoji_use.dart';
import '../mod_reason.dart' show confirmAsk;
import '../pictures.dart';
import '../player.dart';
import '../pure.dart';
import '../store.dart';
import '../system_bars.dart' show BehindBars;
import '../theme.dart';
import 'stories_model.dart';
import 'stories_screen.dart' show StoryFace;
import 'story_card.dart';

/// A caption longer than this is cut, with "Read more" (Signal's 200).
const captionCut = 200;

/// The caption as first shown, and whether there's more.
(String, bool) cutCaption(String c) {
  final chars = c.characters;
  if (chars.length <= captionCut) return (c, false);
  return (chars.take(captionCut).toString().trimRight(), true);
}

/// Play [rows] from row [row], at its story [at] (else where core says
/// to start: the first not yet viewed).
Future<void> showStoryViewer(BuildContext context, GuildStore store, {required List<Json> rows, int row = 0, int? at}) {
  if (rows.isEmpty) return Future.value();
  return Navigator.of(context).push(PageRouteBuilder(
    opaque: true,
    barrierColor: Colors.black,
    transitionDuration: const Duration(milliseconds: 180),
    reverseTransitionDuration: const Duration(milliseconds: 150),
    pageBuilder: (_, __, ___) => StoryViewer(store: store, rows: rows, row: row, at: at),
    transitionsBuilder: (_, a, __, child) => FadeTransition(opacity: a, child: child),
  ));
}

/// Open the story [author] sent at [sentAt] (from a reply's quote). False
/// if it's gone.
Future<bool> openStory(BuildContext context, GuildStore store, String author, int sentAt) async {
  final m = StoriesModel.of(store);
  await m.load();
  if (!context.mounted) return false;
  bool same(Json s) => s['author'] == author && s['sent_at'] == sentAt;
  final mine = m.mine;
  final i = mine.indexWhere(same);
  if (i >= 0) {
    await showStoryViewer(context, store, rows: [myRow(mine)], at: i);
    return true;
  }
  for (final r in [...m.rows, ...m.hidden]) {
    final j = stories(r).indexWhere(same);
    if (j >= 0) {
      await showStoryViewer(context, store, rows: [r], at: j);
      return true;
    }
  }
  return false;
}

class StoryViewer extends StatefulWidget {
  const StoryViewer({super.key, required this.store, required this.rows, this.row = 0, this.at});
  final GuildStore store;
  final List<Json> rows;
  final int row;
  final int? at;

  @override
  State<StoryViewer> createState() => StoryViewerState();
}

class StoryViewerState extends State<StoryViewer> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  late final StoriesModel model = StoriesModel.of(widget.store);

  // What we play, held as opened (core's list reorders as stories are
  // viewed); a deleted one of ours leaves it.
  late final List<Json> rows = [
    for (final r in widget.rows)
      if (stories(r).isNotEmpty) {...r, 'stories': stories(r)}
  ];
  late int row = widget.row.clamp(0, math.max(0, rows.length - 1));
  late int at = widget.at ?? ((rows.isEmpty ? 0 : rows[row]['start'] as int?) ?? 0);

  // A story's time on screen is a timer, not a motion: with animations
  // off (Android's "Remove animations" or its animation scales at 0, iOS's
  // Reduce Motion) Flutter runs an ordinary controller at 5% of its time,
  // so each story would be gone in a quarter of a second.
  late final AnimationController progress = AnimationController(vsync: this, animationBehavior: AnimationBehavior.preserve)
    ..addStatusListener((s) {
      // With a screen reader on it stays until it's been heard.
      if (s == AnimationStatus.completed && !MediaQuery.accessibleNavigationOf(context)) next();
    });

  /// Why it's paused: "hold", "typing", "sheet", "caption", "drag",
  /// "app", or "loading" (a photo or video not in yet).
  final pauses = <String>{};
  final reply = TextEditingController();
  final focus = FocusNode();
  PlayerController? _video;
  bool _videoTimed = false;
  bool captionOpen = false;
  bool sending = false;
  bool _closing = false;
  double _drag = 0;
  String? toast;
  Timer? _toastTimer;

  List<Json> get list => stories(rows[row]);

  /// The story shown, as core has it now (its views and replies change).
  Json get shown {
    final s = list[at.clamp(0, list.length - 1)];
    return model.find(s['author'] as String? ?? '', (s['sent_at'] as num?)?.toInt() ?? 0) ?? s;
  }

  bool get paused => pauses.isNotEmpty;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    model.addListener(_modelChanged);
    focus.addListener(() => focus.hasFocus ? pause('typing') : resume('typing'));
    focus.onKeyEvent = widget.store.enterKey.keys(reply, _send);
    if (rows.isEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) => close());
    } else {
      at = at.clamp(0, list.length - 1);
      _show();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    model.removeListener(_modelChanged);
    _video?.removeListener(_videoChanged);
    _toastTimer?.cancel();
    progress.dispose();
    reply.dispose();
    focus.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) => state == AppLifecycleState.resumed ? resume('app') : pause('app');

  void _modelChanged() {
    if (mounted) setState(() {});
  }

  /// Start the story at [at] from the beginning.
  void _show() {
    final s = list[at];
    _video?.removeListener(_videoChanged);
    _video = null;
    _videoTimed = false;
    captionOpen = false;
    pauses.removeAll(['caption', 'hold', 'drag']);
    progress.stop();
    progress.value = 0;
    progress.duration = Duration(milliseconds: math.max(1000, (s['duration_ms'] as num?)?.toInt() ?? 5000));
    if (storyFile(s) != null) {
      pauses.add('loading');
    } else {
      pauses.remove('loading');
    }
    model.viewed(s);
    _run();
  }

  /// Play or hold the bar (and a video) as [pauses] say.
  void _run() {
    final v = _video;
    if (paused) {
      progress.stop();
      if (v != null && v.playing) v.pause();
    } else {
      if (!progress.isAnimating) progress.forward();
      if (v != null && !v.playing && v.ready && !v.failed) v.play();
    }
  }

  void pause(String why) {
    if (pauses.add(why)) {
      _run();
      if (mounted) setState(() {});
    }
  }

  void resume(String why) {
    if (pauses.remove(why)) {
      _run();
      if (mounted) setState(() {});
    }
  }

  void next() {
    if (_closing || rows.isEmpty) return;
    if (at + 1 < list.length) {
      at++;
    } else if (row + 1 < rows.length) {
      row++;
      at = ((rows[row]['start'] as int?) ?? 0).clamp(0, list.length - 1);
    } else {
      return close();
    }
    setState(_show);
  }

  void previous() {
    if (_closing || rows.isEmpty) return;
    if (at > 0) {
      at--;
    } else if (row > 0) {
      row--;
      at = list.length - 1;
    } else {
      // The very first: from its start again.
      _video?.seek(Duration.zero);
    }
    setState(_show);
  }

  void close() {
    if (_closing) return;
    _closing = true;
    progress.stop();
    Navigator.of(context).maybePop();
  }

  /// The photo is in, or couldn't be had: its time starts.
  void _loaded() => resume('loading');

  void _onVideo(PlayerController? c) {
    _video?.removeListener(_videoChanged);
    _video = c;
    c?.addListener(_videoChanged);
    _run();
  }

  /// Its length known, the bar fills over it (at most 30 s).
  void _videoChanged() {
    final c = _video;
    if (c == null || _videoTimed) return;
    if (c.failed) {
      _videoTimed = true;
      return resume('loading');
    }
    if (!c.ready || c.length <= Duration.zero) return;
    _videoTimed = true;
    final ms = math.min(c.length.inMilliseconds, 30000);
    progress.duration = Duration(milliseconds: math.max(500, ms));
    progress.value = (c.position.inMilliseconds / ms).clamp(0.0, 1.0);
    resume('loading');
    _run();
  }

  void _toast(String text) {
    _toastTimer?.cancel();
    setState(() => toast = text);
    _toastTimer = Timer(const Duration(milliseconds: 1800), () {
      if (mounted) setState(() => toast = null);
    });
  }

  Future<void> _send() async {
    final text = reply.text.trim();
    if (text.isEmpty || sending) return;
    final s = shown;
    setState(() => sending = true);
    try {
      await model.reply(s, text);
      reply.clear();
      focus.unfocus();
      _toast(Pure.chat('stories', 'reply_sent'));
    } catch (e) {
      _toast(Pure.chatLine('story_not_replied', {'why': '$e'}));
    } finally {
      if (mounted) setState(() => sending = false);
    }
  }

  Future<void> _react(String emoji) async {
    final s = shown;
    try {
      await model.react(s, emoji);
      focus.unfocus();
      _toast(Pure.chat('stories', 'reaction_sent'));
    } catch (e) {
      _toast(Pure.chatLine('story_not_reacted', {'why': '$e'}));
    }
  }

  Future<void> _views() async {
    pause('sheet');
    final key = list[at];
    await showModalBottomSheet<void>(
      context: context,
      backgroundColor: const Color(0xFF1E1F22),
      builder: (ctx) => ListenableBuilder(
        listenable: model,
        builder: (ctx, _) {
          final s = model.find(key['author'] as String? ?? '', (key['sent_at'] as num?)?.toInt() ?? 0) ?? key;
          final v = (s['views'] as Map?)?.cast<String, dynamic>() ?? const {};
          final by = ((v['by'] as List?) ?? const []).cast<Map>();
          const muted = TextStyle(color: Colors.white70);
          return SafeArea(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(20, 16, 20, 8),
                child: Text(Pure.chat('stories', 'views'), style: const TextStyle(color: Colors.white, fontSize: 17, fontWeight: FontWeight.w700)),
              ),
              if (v['receipts_on'] != true)
                Padding(
                  padding: const EdgeInsets.fromLTRB(20, 8, 20, 24),
                  child: Text(Pure.chat('stories', 'views_off'), key: const ValueKey('story-views-off'), style: muted),
                )
              else if (by.isEmpty)
                Padding(padding: const EdgeInsets.fromLTRB(20, 8, 20, 24), child: Text(v['label'] as String? ?? '', key: const ValueKey('story-views-none'), style: muted))
              else
                Flexible(
                  child: ListView(shrinkWrap: true, children: [
                    for (final b in by)
                      ListTile(
                        key: ValueKey('story-viewer-${b['aci']}'),
                        leading: StoryFace(store: widget.store, row: {'aci': b['aci'], 'name': b['name']}, radius: 16),
                        title: Text('${b['name']}', style: const TextStyle(color: Colors.white)),
                        trailing: Text('${b['time']}', style: muted),
                      ),
                  ]),
                ),
            ]),
          );
        },
      ),
    );
    resume('sheet');
  }

  Future<void> _delete() async {
    pause('sheet');
    final s = list[at];
    final ok = await confirmAsk(context, widget.store, Pure.deleteStoryConfirm());
    if (ok && mounted) {
      try {
        await model.delete(s);
      } catch (e) {
        _toast(Pure.chatLine('story_not_deleted', {'why': '$e'}));
        return resume('sheet');
      }
      if (!mounted) return;
      final left = [...list]..removeAt(at);
      if (left.isEmpty) {
        rows.removeAt(row);
        if (row >= rows.length) return close();
        at = ((rows[row]['start'] as int?) ?? 0).clamp(0, stories(rows[row]).length - 1);
      } else {
        rows[row] = {...rows[row], 'stories': left};
        at = math.min(at, left.length - 1);
      }
      pauses.remove('sheet');
      setState(_show);
      return;
    }
    resume('sheet');
  }

  @override
  Widget build(BuildContext context) {
    if (rows.isEmpty) return const ColoredBox(color: Colors.black);
    final s = shown;
    final file = storyFile(s);
    return BehindBars(color: Colors.black, child: Scaffold(
      backgroundColor: Colors.black,
      body: SafeArea(
        child: Transform.translate(
          offset: Offset(0, _drag),
          child: Opacity(
            opacity: (1 - _drag / 600).clamp(0.3, 1.0),
            child: Column(children: [
              Expanded(
                child: Stack(children: [
                  Positioned.fill(child: _stage(s, file)),
                  Positioned(left: 0, right: 0, top: 0, child: _top(s)),
                  if (file != null && storyCaption(s).isNotEmpty) Positioned(left: 0, right: 0, bottom: 0, child: _caption(storyCaption(s))),
                  if (toast != null)
                    Positioned.fill(
                      child: IgnorePointer(
                        child: Center(
                          child: Container(
                            key: const ValueKey('story-toast'),
                            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                            decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.75), borderRadius: BorderRadius.circular(20)),
                            child: Text(toast!, style: const TextStyle(color: Colors.white, fontWeight: FontWeight.w600)),
                          ),
                        ),
                      ),
                    ),
                ]),
              ),
              s['is_me'] == true ? _mine(s) : _theirs(s),
            ]),
          ),
        ),
      ),
    ));
  }

  /// The story itself, and the taps, hold and swipe that move through them.
  Widget _stage(Json s, Json? file) {
    final Widget inside;
    if (file == null) {
      inside = Padding(padding: const EdgeInsets.fromLTRB(4, 4, 4, 0), child: Center(child: StoryCard.of(s, store: widget.store)));
    } else if (s['video'] == true) {
      inside = _StoryVideo(store: widget.store, file: file, onController: _onVideo, onFailed: _loaded);
    } else {
      inside = _StoryPhoto(store: widget.store, file: file, onLoaded: _loaded);
    }
    return LayoutBuilder(
      builder: (context, c) => Semantics(
        container: true,
        label: file == null ? null : (s['video'] == true ? Pure.chat('media', 'video') : Pure.spoken('picture')),
        // Up and down go through them, as the map's stories.
        slider: true,
        value: Pure.chatLine('nth', {'at': at + 1, 'of': list.length}),
        increasedValue: Pure.chatLine('nth', {'at': math.min(at + 2, list.length), 'of': list.length}),
        decreasedValue: Pure.chatLine('nth', {'at': math.max(at, 1), 'of': list.length}),
        onIncrease: next,
        onDecrease: previous,
        child: GestureDetector(
        key: const ValueKey('story-stage'),
        behavior: HitTestBehavior.opaque,
        excludeFromSemantics: true,
        onTapUp: (d) {
          if (focus.hasFocus) return focus.unfocus();
          d.localPosition.dx < c.maxWidth * 0.2 ? previous() : next();
        },
        onLongPressStart: (_) => pause('hold'),
        onLongPressEnd: (_) => resume('hold'),
        onLongPressCancel: () => resume('hold'),
        onVerticalDragStart: (_) => pause('drag'),
        onVerticalDragUpdate: (d) => setState(() => _drag = math.max(0, _drag + d.delta.dy)),
        onVerticalDragEnd: (d) {
          if (_drag > 120 || (d.primaryVelocity ?? 0) > 800) return close();
          setState(() => _drag = 0);
          resume('drag');
        },
        onVerticalDragCancel: () {
          setState(() => _drag = 0);
          resume('drag');
        },
        child: KeyedSubtree(key: ValueKey('story-${storyKey(s)}'), child: inside),
      )),
    );
  }

  /// The bars, whose story it is and when, and close.
  Widget _top(Json s) {
    final n = list.length;
    final group = s['group'] != null;
    final face = s['is_me'] == true || !group ? {'aci': s['author'], 'name': s['author_name']} : {'chat': s['group'], 'name': s['group_name'] ?? s['title'], 'is_group': true};
    return Container(
      padding: const EdgeInsets.fromLTRB(8, 8, 4, 12),
      decoration: const BoxDecoration(gradient: LinearGradient(begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [Color(0x99000000), Color(0x00000000)])),
      child: Column(children: [
        IgnorePointer(
          child: AnimatedBuilder(
            animation: progress,
            builder: (context, _) => Row(children: [
              for (var i = 0; i < n; i++)
                Expanded(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 2),
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(2),
                      child: SizedBox(
                        key: ValueKey('story-bar-$i'),
                        height: 3,
                        child: Stack(fit: StackFit.expand, children: [
                          const ColoredBox(color: Color(0x59FFFFFF)),
                          FractionallySizedBox(
                            alignment: Alignment.centerLeft,
                            widthFactor: i < at ? 1 : (i > at ? 0 : progress.value),
                            child: const ColoredBox(color: Colors.white),
                          ),
                        ]),
                      ),
                    ),
                  ),
                ),
            ]),
          ),
        ),
        const SizedBox(height: 8),
        Row(children: [
          Expanded(
            child: IgnorePointer(
              child: Row(children: [
                const SizedBox(width: 4),
                StoryFace(store: widget.store, row: face, radius: 16),
                const SizedBox(width: 10),
                Flexible(
                  child: Text(s['title'] as String? ?? '',
                      key: const ValueKey('story-title'),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(color: Colors.white, fontWeight: FontWeight.w700, fontSize: 15)),
                ),
                const SizedBox(width: 8),
                Text(s['time'] as String? ?? '', key: const ValueKey('story-time'), style: const TextStyle(color: Colors.white70, fontSize: 13)),
                if (paused && pauses.contains('hold')) const Padding(padding: EdgeInsets.only(left: 8), child: Icon(Icons.pause_rounded, size: 16, color: Colors.white70)),
              ]),
            ),
          ),
          if (_video != null)
            ListenableBuilder(
              listenable: _video!,
              builder: (context, _) => IconButton(
                key: const ValueKey('story-mute'),
                tooltip: Pure.chat('media', _video!.muted ? 'unmute' : 'mute'),
                icon: Icon(_video!.muted ? Icons.volume_off_rounded : Icons.volume_up_rounded, color: Colors.white),
                onPressed: () => _video!.setMuted(!_video!.muted),
              ),
            ),
          IconButton(
            key: const ValueKey('story-close'),
            tooltip: Pure.button('close'),
            icon: const Icon(Icons.close_rounded, color: Colors.white),
            onPressed: close,
          ),
        ]),
      ]),
    );
  }

  /// A photo's caption over its foot, cut at 200 characters with "Read
  /// more" (which shows it all and holds the story).
  Widget _caption(String text) {
    final (cut, more) = cutCaption(text);
    const style = TextStyle(color: Colors.white, fontSize: 15, height: 1.3);
    final body = captionOpen
        ? ConstrainedBox(
            constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.45),
            child: SingleChildScrollView(child: EmojiText(text, key: const ValueKey('story-caption'), store: widget.store, style: style)),
          )
        : Text.rich(
            TextSpan(children: [
              ...emojiSpans(widget.store, widget.store.segmentsOf(cut) ?? pendingSegments(cut), 19),
              if (more) TextSpan(text: Pure.chat('stories', 'more_after'), style: const TextStyle(fontWeight: FontWeight.w700)),
            ]),
            key: const ValueKey('story-caption'),
            style: style,
          );
    final box = Container(
      width: double.infinity,
      padding: const EdgeInsets.fromLTRB(16, 28, 16, 14),
      decoration: BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [const Color(0x00000000), Colors.black.withValues(alpha: captionOpen ? 0.9 : 0.7)],
        ),
      ),
      child: body,
    );
    if (!more) return IgnorePointer(child: box);
    return Semantics(button: true, child: GestureDetector(
      key: const ValueKey('story-read-more'),
      behavior: HitTestBehavior.opaque,
      onTap: () {
        setState(() => captionOpen = !captionOpen);
        captionOpen ? pause('caption') : resume('caption');
      },
      child: box,
    ));
  }

  Widget _replies(Json s) {
    final n = (s['replies'] as num?)?.toInt() ?? 0;
    if (n <= 0) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Text(Pure.chatLine('story_replies', {'n': n}), key: const ValueKey('story-replies'), style: const TextStyle(color: Colors.white70, fontSize: 13)),
    );
  }

  /// Someone's story: a reply box and the reactions, when it takes them.
  Widget _theirs(Json s) {
    final canReply = s['can_reply'] == true;
    return Padding(
      padding: const EdgeInsets.fromLTRB(10, 6, 10, 8),
      child: Column(mainAxisSize: MainAxisSize.min, children: [
        _replies(s),
        if (canReply && focus.hasFocus)
          Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
              for (final e in quickReactionsOf(widget.store).emoji.take(6))
                Semantics(button: true, label: Pure.spokenDoes('react_with', e), child: InkResponse(
                  key: ValueKey('story-react-$e'),
                  radius: 24,
                  onTap: () => _react(e),
                  child: Padding(padding: const EdgeInsets.all(6), child: ExcludeSemantics(child: EmojiGlyph(e, store: widget.store, size: 30))),
                )),
            ]),
          ),
        if (canReply)
          ListenableBuilder(
            listenable: reply,
            builder: (context, _) => Row(children: [
              Expanded(
                child: TextField(
                  key: const ValueKey('story-reply-field'),
                  controller: reply,
                  focusNode: focus,
                  minLines: 1,
                  maxLines: 4,
                  textCapitalization: TextCapitalization.sentences,
                  style: const TextStyle(color: Colors.white),
                  cursorColor: Colors.white,
                  keyboardType: TextInputType.multiline,
                  textInputAction: widget.store.enterKey.action,
                  onSubmitted: (_) => _send(),
                  decoration: InputDecoration(
                    hintText: s['reply_hint'] as String? ?? Pure.chat('stories', 'reply'),
                    hintStyle: const TextStyle(color: Colors.white60),
                    filled: true,
                    fillColor: const Color(0x33FFFFFF),
                    isDense: true,
                    contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
                    border: OutlineInputBorder(borderRadius: BorderRadius.circular(24), borderSide: BorderSide.none),
                  ),
                ),
              ),
              if (reply.text.trim().isNotEmpty)
                IconButton(
                  key: const ValueKey('story-reply-send'),
                  tooltip: Pure.chat('composer', 'send'),
                  icon: sending
                      ? const SizedBox(width: 20, height: 20, child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white))
                      : const Icon(Icons.send_rounded, color: Colors.white),
                  onPressed: sending ? null : _send,
                ),
            ]),
          ),
      ]),
    );
  }

  /// Ours: who has viewed it, and Delete.
  Widget _mine(Json s) {
    final v = (s['views'] as Map?)?.cast<String, dynamic>() ?? const {};
    return Padding(
      padding: const EdgeInsets.fromLTRB(6, 4, 6, 6),
      child: Row(children: [
        Expanded(
          // At the two ends, or under each other in large letters.
          child: Wrap(alignment: WrapAlignment.spaceBetween, crossAxisAlignment: WrapCrossAlignment.center, children: [
            TextButton.icon(
              key: const ValueKey('story-views'),
              style: TextButton.styleFrom(foregroundColor: Colors.white),
              onPressed: _views,
              icon: const Icon(Icons.visibility_outlined, size: 20),
              label: Text(v['label'] as String? ?? ''),
            ),
            _replies(s),
          ]),
        ),
        IconButton(
          key: const ValueKey('story-delete'),
          tooltip: Pure.chat('stories', 'delete'),
          icon: const Icon(Icons.delete_outline_rounded, color: Colors.white),
          onPressed: _delete,
        ),
      ]),
    );
  }
}

/// A photo story, fitted on black.
class _StoryPhoto extends StatefulWidget {
  const _StoryPhoto({required this.store, required this.file, required this.onLoaded});
  final GuildStore store;
  final Json file;
  final VoidCallback onLoaded;

  @override
  State<_StoryPhoto> createState() => _StoryPhotoState();
}

class _StoryPhotoState extends State<_StoryPhoto> {
  Uint8List? bytes;
  bool done = false;

  @override
  void initState() {
    super.initState();
    widget.store.attachmentBytes(widget.file).catchError((Object _) => null).then((b) {
      if (!mounted) return;
      setState(() {
        bytes = b;
        done = true;
      });
      widget.onLoaded();
    });
  }

  @override
  Widget build(BuildContext context) {
    final b = bytes;
    if (b != null) {
      return Image(image: within(MemoryImage(b), MediaQuery.sizeOf(context), context), key: const ValueKey('story-photo'), fit: BoxFit.contain, gaplessPlayback: true, errorBuilder: (_, __, ___) => _Failed(Pure.chat('stories', 'photo_not_loaded')));
    }
    return done ? _Failed(Pure.chat('stories', 'photo_not_loaded')) : const _Spinner();
  }
}

/// A video story: our player, playing while shown.
class _StoryVideo extends StatefulWidget {
  const _StoryVideo({required this.store, required this.file, required this.onController, required this.onFailed});
  final GuildStore store;
  final Json file;
  final ValueChanged<PlayerController?> onController;
  final VoidCallback onFailed;

  @override
  State<_StoryVideo> createState() => _StoryVideoState();
}

class _StoryVideoState extends State<_StoryVideo> {
  VideoInfo? info;
  PlayerController? ctl;
  bool failed = false;

  @override
  void initState() {
    super.initState();
    () async {
      final p = await Videos.file(widget.store, widget.file);
      final i = p == null ? null : await Videos.info(p);
      if (!mounted) return;
      if (p == null) {
        setState(() => failed = true);
        return widget.onFailed();
      }
      setState(() {
        info = i;
        ctl = PlayerController(p, autoplay: true)..open();
      });
      widget.onController(ctl);
    }();
  }

  @override
  void dispose() {
    ctl?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (failed) return _Failed(Pure.chat('media', 'not_played'));
    final poster = info?.poster;
    final size = info?.size;
    Widget picture = PlayerView(controller: ctl, poster: poster == null ? null : Image.memory(poster, fit: BoxFit.contain, gaplessPlayback: true));
    if (size != null) picture = Center(child: AspectRatio(aspectRatio: size.width / size.height, child: picture));
    return Stack(key: const ValueKey('story-video'), fit: StackFit.expand, children: [
      picture,
      if (ctl == null) const _Spinner(),
      if (ctl != null)
        ListenableBuilder(
          listenable: ctl!,
          builder: (context, _) => ctl!.failed ? _Failed(Pure.chat('media', 'not_played')) : const SizedBox.shrink(),
        ),
    ]);
  }
}

class _Spinner extends StatelessWidget {
  const _Spinner();
  @override
  Widget build(BuildContext context) =>
      const Center(child: SizedBox(width: 28, height: 28, child: CircularProgressIndicator(strokeWidth: 2.5, color: Colors.white70)));
}

class _Failed extends StatelessWidget {
  const _Failed(this.text);
  final String text;
  @override
  Widget build(BuildContext context) => Center(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          const Icon(Icons.broken_image_outlined, size: 48, color: Colors.white54),
          const SizedBox(height: 8),
          Text(text, textAlign: TextAlign.center, style: const TextStyle(color: Colors.white70)),
        ]),
      );
}

/// A story reply's or reaction's story in a chat ("Ada · Story" over what
/// it was), opening it while it's still here (core's `story` link on the
/// special view; none once it's gone).
class StoryQuote extends StatelessWidget {
  const StoryQuote({super.key, required this.store, required this.link});
  final GuildStore store;
  final Json link;

  @override
  Widget build(BuildContext context) {
    final what = link['what'] as String? ?? '';
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Semantics(button: true, child: InkWell(
        key: const ValueKey('story-quote'),
        borderRadius: BorderRadius.circular(6),
        onTap: () async {
          final ok = await openStory(context, store, link['author'] as String? ?? '', (link['sent_at'] as num?)?.toInt() ?? 0);
          if (!ok && context.mounted) {
            ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text(Pure.chat('stories', 'gone'))));
          }
        },
        child: Container(
          padding: const EdgeInsets.fromLTRB(8, 4, 8, 4),
          decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(6), border: Border(left: BorderSide(color: Palette.accent, width: 3))),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            Text(link['label'] as String? ?? Pure.chat('stories', 'title'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: Palette.header)),
            if (what.isNotEmpty) Text(what, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: Palette.muted)),
          ]),
        ),
      )),
    );
  }
}
