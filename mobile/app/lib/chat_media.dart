// A chat's photos, files and links on the phone (docs/design/chat-
// media.md): from the chat's or channel's sheet, and a thread's bar. What's
// in each list, its order, its words and how long a page is are core's
// (guild-ffi's chat_media.rs), the computer's too; here is only drawing it,
// a row at a time, so nothing is fetched for a picture that isn't on
// screen. A tap opens the viewer on the same list, or the file, link or
// recording as in the chat; a long press has the rest.

import 'dart:async';
import 'dart:io' show Platform;
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'downloads.dart';
import 'fit_title.dart';
import 'forward.dart' show showForward;
import 'image_viewer.dart';
import 'inbox.dart' show openMention;
import 'player.dart';
import 'pure.dart';
import 'rich.dart' show openLink;
import 'row_sheet.dart';
import 'screen_reader.dart' show HeldMenu;
import 'store.dart';
import 'text_spacing.dart';
import 'theme.dart';
import 'voice.dart' show VoicePlayer;

/// Photos, files and links, in a chat's or channel's sheet.
Widget chatMediaTile(BuildContext context, BuildContext sheet, GuildStore store, Json ch) => ListTile(
      key: const ValueKey('chat-media'),
      leading: const Icon(Icons.perm_media_outlined),
      title: Text(Pure.chatMediaWords['title'] as String),
      onTap: () {
        Navigator.pop(sheet);
        showChatMedia(context, store, ch['group'] as String, ch['name'] as String? ?? '');
      },
    );

/// [group]'s, or its [thread]'s.
Future<void> showChatMedia(BuildContext context, GuildStore store, String group, String name, {String? thread}) =>
    Navigator.of(context).push<void>(MaterialPageRoute(builder: (_) => ChatMediaScreen(store: store, group: group, name: name, thread: thread)));

class ChatMediaScreen extends StatelessWidget {
  const ChatMediaScreen({super.key, required this.store, required this.group, required this.name, this.thread});
  final GuildStore store;
  final String group;
  final String name;
  final String? thread;

  @override
  Widget build(BuildContext context) {
    final words = Pure.chatMediaWords;
    final tabs = (words['tabs'] as List).cast<Json>();
    return DefaultTabController(
      length: tabs.length,
      child: Scaffold(
        appBar: AppBar(
          title: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            FitTitle(words['title'] as String, style: textAt(context, 17).copyWith(fontWeight: FontWeight.w700)),
            if (name.isNotEmpty) Text(name, maxLines: 1, overflow: TextOverflow.ellipsis, style: textAt(context, 12).copyWith(color: Palette.muted)),
          ]),
          bottom: TabBar(
            isScrollable: true,
            tabAlignment: TabAlignment.start,
            tabs: [for (final t in tabs) Tab(key: ValueKey('chat-media-${t['id']}'), text: t['name'] as String)],
          ),
        ),
        body: TabBarView(children: [
          for (final t in tabs) _MediaList(key: ValueKey(t['id']), store: store, group: group, thread: thread, tab: t['id'] as String, empty: t['empty'] as String),
        ]),
      ),
    );
  }
}

/// How long an open list rests between two readings, however fast messages
/// come in.
const _rest = Duration(seconds: 1);
const _columns = 4;

class _MediaList extends StatefulWidget {
  const _MediaList({super.key, required this.store, required this.group, required this.thread, required this.tab, required this.empty});
  final GuildStore store;
  final String group;
  final String? thread;
  final String tab;
  final String empty;
  @override
  State<_MediaList> createState() => _MediaListState();
}

class _MediaListState extends State<_MediaList> with AutomaticKeepAliveClientMixin {
  List<Json> items = [];

  /// The list's rows: a month's name, some pictures, or one item.
  List<Object> rows = [];

  /// Where to go on from; null at the end (or before the first page).
  Json? next;
  bool begun = false, loading = false;

  /// The last page couldn't be read: what's here stays, and a tap on the
  /// line under it tries again.
  bool failed = false;

  /// The chat changed since it was read, and it will be read again.
  bool stale = false;
  Timer? _wait;
  DateTime _readAt = DateTime.fromMillisecondsSinceEpoch(0);
  StreamSubscription<Json>? _sub;

  /// The viewer's items, kept as they are over a reading (it knows them by
  /// identity), and the list as it goes on under an open viewer.
  final _views = <String, ViewerItem>{};
  final _feed = ValueNotifier<List<ViewerItem>>(const []);

  bool get _media => widget.tab == 'media';

  @override
  bool get wantKeepAlive => true;

  @override
  void initState() {
    super.initState();
    _sub = widget.store.guild.changes.listen((c) {
      if (c['type'] == 'messages' && c['group'] == widget.group) _changed();
    });
    unawaited(_read());
  }

  @override
  void dispose() {
    unawaited(_sub?.cancel());
    _wait?.cancel();
    _feed.dispose();
    super.dispose();
  }

  /// Read again now, or once it has rested.
  void _changed() {
    stale = true;
    if (loading || _wait != null) return;
    final left = _rest - DateTime.now().difference(_readAt);
    _wait = Timer(left.isNegative ? Duration.zero : left, () {
      _wait = null;
      unawaited(_read());
    });
  }

  /// The first page, the next, or (when the chat has changed) all of it
  /// again as far as it had got.
  Future<void> _read() async {
    if (loading) return;
    final again = stale && begun;
    if (begun && !again && next == null) return;
    stale = false;
    failed = false;
    loading = true;
    _readAt = DateTime.now();
    Json? page;
    try {
      final ask = {'group': widget.group, 'thread': widget.thread, 'tab': widget.tab};
      page = (await widget.store.guild.call(again ? 'chat_media_again' : 'chat_media', {...ask, again ? 'to' : 'before': next}) as Map).cast<String, dynamic>();
    } catch (_) {
      // The line under the list says so.
    }
    loading = false;
    if (!mounted) return;
    if (page == null) {
      if (again) stale = true;
      setState(() => failed = true);
      return;
    }
    final read = page;
    setState(() {
      begun = true;
      final got = ((read['items'] as List?) ?? const []).cast<Json>();
      items = again ? got : [...items, ...got];
      next = (read['next'] as Map?)?.cast<String, dynamic>();
      rows = _laid();
    });
    if (_media) _feed.value = [for (final i in items) _view(i)];
    if (stale) _changed();
  }

  List<Object> _laid() {
    if (!_media) return items;
    final out = <Object>[];
    String? month;
    for (final i in items) {
      final m = Pure.monthLabel((i['sent_at'] as num).toInt());
      if (m != month) out.add(month = m);
      final last = out.last;
      if (last is List<Json> && last.length < _columns) {
        last.add(i);
      } else {
        out.add(<Json>[i]);
      }
    }
    return out;
  }

  static String _key(Json i) => '${i['author']}:${i['sent_at']}:${i['place']}';

  ViewerItem _view(Json i) => _views[_key(i)] ??= attachmentItem(widget.store, _file(i)!, msg: i, forward: i['can_forward'] == true ? i : null);

  static Json? _file(Json i) => (i['attachment'] as Map?)?.cast<String, dynamic>();

  void _open(Json i) {
    if (!viewable(_file(i)!)) {
      unawaited(widget.store.openAttachment(_file(i)!));
      return;
    }
    final all = _feed.value;
    unawaited(openViewer(context, widget.store, all, index: all.indexOf(_view(i)), feed: _feed, onNearEnd: _read, onGoTo: _goTo));
  }

  /// Go to Message: in the chat, or in its thread or post. Everything over
  /// the chat goes first.
  void _goTo(Json i) {
    final nav = Navigator.of(context);
    nav.popUntil((r) => r.isFirst);
    unawaited(openMention(nav, widget.store, {'message': i, 'thread': i['thread'], 'server': widget.store.isHome ? null : widget.store.serverId}));
  }

  /// A long press on [i], or its ⋮.
  void _more(Json i) {
    final (a, link) = (_file(i), i['link'] as Map?);
    final words = Pure.chatMediaWords;
    ListTile row(BuildContext ctx, String key, IconData icon, String label, VoidCallback act) => ListTile(
          key: ValueKey('chat-media-$key'),
          leading: Icon(icon),
          title: Text(label),
          onTap: () {
            Navigator.pop(ctx);
            act();
          },
        );
    unawaited(showRows<void>(context, (ctx) => [
      row(ctx, 'goto', Icons.chat_bubble_outline_rounded, words['go_to'] as String, () => _goTo(i)),
      if (i['can_forward'] == true) row(ctx, 'forward', Icons.forward_rounded, words['forward'] as String, () => showForward(context, widget.store, i)),
      if (a != null)
        row(ctx, 'share', Platform.isIOS ? Icons.ios_share_rounded : Icons.share_rounded, Pure.chat('media', 'share'), () => widget.store.openAttachment(a, share: true)),
      if (link != null) row(ctx, 'open', Icons.open_in_new_rounded, Pure.chat('media', 'open_link'), () => openLink(widget.store, link['url'] as String)),
    ]));
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final done = begun && next == null && !failed;
    if (done && items.isEmpty) {
      return _Empty(says: widget.empty, under: Pure.chatMediaWords['end'] as String);
    }
    return ListView.builder(
      padding: EdgeInsets.only(bottom: MediaQuery.paddingOf(context).bottom + 12),
      itemCount: rows.length + 1,
      itemBuilder: (context, n) {
        if (n == rows.length) {
          // Drawn, there's room for more.
          if (!done && !loading && !failed) scheduleMicrotask(_read);
          if (failed) {
            return TextButton(
              key: const ValueKey('chat-media-failed'),
              onPressed: () => setState(() => unawaited(_read())),
              child: Padding(padding: const EdgeInsets.all(12), child: Text(Pure.chatMediaWords['failed'] as String, textAlign: TextAlign.center)),
            );
          }
          return Padding(
            padding: const EdgeInsets.all(20),
            child: Text(Pure.chatMediaWords[done ? 'end' : 'loading'] as String,
                key: ValueKey(done ? 'chat-media-end' : 'chat-media-loading'), textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
          );
        }
        return switch (rows[n]) {
          final String month => Padding(
              padding: const EdgeInsets.fromLTRB(12, 14, 12, 6), child: Text(month, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.muted))),
          final List<Json> some => Padding(
              padding: const EdgeInsets.fromLTRB(2, 0, 2, 2),
              child: Row(spacing: 2, children: [
                for (var c = 0; c < _columns; c++)
                  Expanded(
                    child: c < some.length
                        ? AspectRatio(
                            aspectRatio: 1,
                            child: MediaSquare(
                                key: ValueKey('media-${some[c]['sent_at']}-${some[c]['place']}'),
                                group: widget.group,
                                store: widget.store,
                                a: _file(some[c])!,
                                label: _line(some[c]),
                                onTap: () => _open(some[c]),
                                onLongPress: () => _more(some[c])),
                          )
                        : const SizedBox(),
                  ),
              ])),
          final Object one => _row(one as Json),
        };
      },
    );
  }

  static String _line(Json i) => Pure.chatMediaLine((_file(i)?['size'] as num?)?.toInt(), i['author_name'] as String? ?? '', (i['sent_at'] as num).toInt());

  Widget _row(Json i) {
    final a = _file(i);
    final key = ValueKey('media-${i['sent_at']}-${i['place']}');
    final more = IconButton(tooltip: Pure.chat('media', 'more'), icon: Icon(Icons.more_vert, color: Palette.muted), onPressed: () => _more(i));
    final under = TextStyle(fontSize: 12, color: Palette.muted);
    if (a == null) {
      final link = (i['link'] as Map).cast<String, dynamic>();
      final image = (link['image'] as Map?)?.cast<String, dynamic>();
      final host = link['host'] as String? ?? '';
      return HeldMenu(open: () => _more(i), child: ListTile(
        key: key,
        leading: ClipRRect(
          borderRadius: BorderRadius.circular(6),
          child: SizedBox.square(
              dimension: 44,
              child: image == null
                  ? ColoredBox(color: Palette.sidebar, child: Icon(Icons.link_rounded, color: Palette.muted))
                  : MediaSquare(store: widget.store, a: image, group: widget.group, label: '')),
        ),
        title: Text(link['title'] as String, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.link)),
        subtitle: Text(Pure.facts([host, _line(i)]), maxLines: 2, overflow: TextOverflow.ellipsis, style: under),
        trailing: more,
        onTap: () => openLink(widget.store, link['url'] as String),
        onLongPress: () => _more(i),
      ));
    }
    if (a['kind'] == 'voice') {
      return Padding(
        key: key,
        padding: const EdgeInsets.fromLTRB(16, 4, 4, 8),
        child: Row(children: [
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              VoicePlayer(store: widget.store, a: a, msg: i),
              const SizedBox(height: 4),
              Text(_line(i), maxLines: 2, overflow: TextOverflow.ellipsis, style: under),
            ]),
          ),
          more,
        ]),
      );
    }
    return HeldMenu(open: () => _more(i), child: ListTile(
      key: key,
      leading: Icon(fileIcon(attachmentMime(a)), size: 34, color: Palette.blurple),
      title: Text(attachmentName(a), maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: Text(_line(i), maxLines: 2, overflow: TextOverflow.ellipsis, style: under),
      trailing: more,
      onTap: () => widget.store.openAttachment(a),
      onLongPress: () => _more(i),
    ));
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.says, required this.under});
  final String says;
  final String under;
  @override
  Widget build(BuildContext context) => Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Text(says, textAlign: TextAlign.center, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 6),
            Text(under, key: const ValueKey('chat-media-end'), textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
          ]),
        ),
      );
}

/// A photo, or a video's or GIF's first frame, filling its square; fetched
/// as the chat itself would (big ones only once opened).
class MediaSquare extends StatefulWidget {
  const MediaSquare({super.key, required this.store, required this.a, this.group, required this.label, this.onTap, this.onLongPress, this.fit = BoxFit.cover});
  final GuildStore store;
  final Json a;

  /// The chat it's in.
  final String? group;
  final BoxFit fit;
  final String label;
  final VoidCallback? onTap;
  final VoidCallback? onLongPress;
  @override
  State<MediaSquare> createState() => _SquareState();
}

class _SquareState extends State<MediaSquare> {
  /// The first frame alone, even of a GIF: dozens would move at once.
  ui.Image? _picture;
  String? _badge;

  bool get _still => widget.a['kind'] == 'picture';

  bool _loading = false;
  Downloads get _downloads => Downloads.of(widget.store);

  /// Opened since, or allowed: here to be drawn after all.
  void _again() {
    if (_picture == null && !_loading) unawaited(_load());
  }

  @override
  void initState() {
    super.initState();
    if (widget.a['kind'] == 'gif' || attachmentMime(widget.a) == 'image/gif') _badge = 'GIF';
    _downloads.addListener(_again);
    unawaited(_load());
  }

  @override
  void dispose() {
    _downloads.removeListener(_again);
    _picture?.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    if (!drawnInline(widget.a) || !await _downloads.comes(widget.a, widget.group) || !mounted || _loading) return;
    _loading = true;
    Uint8List? got;
    if (_still) {
      got = await widget.store.attachmentBytes(widget.a);
    } else {
      final info = (await Videos.of(widget.store, widget.a))?.$2;
      got = info?.poster;
      if (info != null && info.length > Duration.zero) _badge ??= Pure.clock(info.length.inMilliseconds);
    }
    _loading = false;
    if (got == null || !mounted) return;
    final side = MediaQuery.sizeOf(context).width / (widget.fit == BoxFit.cover ? _columns : 1.5) * MediaQuery.devicePixelRatioOf(context);
    try {
      final codec = await ui.instantiateImageCodecWithSize(await ui.ImmutableBuffer.fromUint8List(got), getTargetSize: (w, h) {
        // As small as fills the square; never enlarged.
        final k = side / math.min(w, h);
        return k >= 1 ? const ui.TargetImageSize() : ui.TargetImageSize(width: math.max(1, (w * k).round()), height: math.max(1, (h * k).round()));
      });
      final frame = (await codec.getNextFrame()).image;
      codec.dispose();
      if (!mounted) return frame.dispose();
      setState(() => _picture = frame);
    } catch (_) {
      // Not a picture this phone can draw: the icon stays.
    }
  }

  @override
  Widget build(BuildContext context) {
    final none = ColoredBox(color: Palette.sidebar, child: Icon(_still ? Icons.image_outlined : Icons.movie_outlined, color: Palette.muted));
    final p = _picture;
    return Semantics(
      // Its own, not its row's: a photo alone in a row would name the row.
      container: true,
      label: Pure.said([if (widget.onTap != null) attachmentName(widget.a), widget.label]),
      image: true,
      button: widget.onTap != null,
      child: HeldMenu(open: widget.onLongPress, child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        onLongPress: widget.onLongPress,
        child: Stack(fit: StackFit.expand, children: [
          if (p == null) none else RawImage(image: p, fit: widget.fit),
          if (_badge != null)
            Positioned(
              left: 4,
              bottom: 4,
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 1),
                decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.65), borderRadius: BorderRadius.circular(4)),
                child: Text(_badge!, style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w800, color: Colors.white)),
              ),
            ),
        ]),
      )),
    );
  }
}
