// Forum channels: instead of a chat, a list of posts. Each post is a
// thread (a title, a first message and tags); opening one shows the
// thread screen. Media channels are forums whose posts are each an image
// or video, shown as a grid of covers. A new post of ours shows at once,
// on its way (a media post's cover with its upload over its foot), and
// stays, failed, with Retry and Delete if it can't go (DESIGN.md, New
// forum posts).

import 'dart:io';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'composer_lists.dart';
import 'copy_ids.dart' show HeldIds;
import 'downloads.dart';
import 'emoji.dart';
import 'mention_field.dart';
import 'pictures.dart' show Kept;
import 'pure.dart';
import 'sending.dart';
import 'steady.dart';
import 'store.dart';
import 'theme.dart';
import 'threads.dart';
import 'waiting_view.dart';

class ForumView extends StatefulWidget {
  const ForumView({super.key, required this.store});
  final GuildStore store;
  @override
  State<ForumView> createState() => _ForumViewState();
}

class _ForumViewState extends State<ForumView> {
  GuildStore get store => widget.store;
  List<Json>? posts;
  String? group;
  final picked = <String>{};
  bool _loading = false;
  bool _again = false;
  int _lastVersion = -1;

  @override
  void initState() {
    super.initState();
    store.addListener(_changed);
    _load();
  }

  @override
  void dispose() {
    store.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (store.group != group) {
      picked.clear();
      posts = null;
    }
    // Posts change with the manifest (new posts, tags) and with replies.
    final v = Object.hash(store.messages.length, store.channel?['last_activity'], store.servers.length, store.tree.hashCode);
    if (v != _lastVersion || store.group != group) _load();
    _lastVersion = v;
  }

  Future<void> _load() async {
    if (_loading) {
      _again = true;
      return;
    }
    _loading = true;
    final g = store.group;
    try {
      final p = await store.threads(group: g);
      if (mounted && g == store.group) {
        setState(() {
          posts = p;
          group = g;
        });
      }
    } catch (_) {
      if (mounted) setState(() => posts ??= []);
    } finally {
      _loading = false;
      if (_again) {
        _again = false;
        _load();
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final ch = store.channel!;
    final tags = ((ch['tags'] as List?) ?? []).cast<String>();
    // In core's order: newest activity first, archived posts last; those
    // with any tag picked, as core filters (the computer's too).
    final all = posts;
    final shown = all == null
        ? null
        : [for (final i in Pure.forumShown([for (final p in all) ((p['tags'] as List?) ?? []).cast<String>()], tags, picked)) all[i]];
    final canPost = ch['can_send'] == true && store.timedOutUntil == null;
    final media = ch['kind'] == 'media';
    final columns = (MediaQuery.sizeOf(context).width / 180).floor().clamp(2, 5);
    return Scaffold(
      backgroundColor: Palette.on(context).chat,
      floatingActionButton: canPost
          ? FloatingActionButton.extended(
              onPressed: () => media ? showNewMediaPost(context, store) : showNewPost(context, store),
              icon: Icon(media ? Icons.add_photo_alternate_rounded : Icons.post_add_rounded),
              label: Text(Pure.forumWords['new_post'] as String),
            )
          : null,
      body: RefreshIndicator(
        onRefresh: _load,
        // Posts are made as they come near the view: a grid inside a list
        // made all of them, and fetched every cover, at once.
        child: CustomScrollView(slivers: [
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(12, 12, 12, 0),
            sliver: SliverList.list(children: [
              if ((ch['topic'] as String? ?? '').isNotEmpty)
                Padding(
                  padding: const EdgeInsets.fromLTRB(4, 0, 4, 10),
                  child: EmojiText(ch['topic'] as String, store: store, style: TextStyle(color: Palette.muted)),
                ),
              if (tags.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(bottom: 10),
                  child: Wrap(spacing: 6, runSpacing: 6, children: [
                    for (final t in tags)
                      FilterChip(
                        label: EmojiText(t, store: store),
                        selected: picked.contains(t),
                        onSelected: (on) => setState(() => on ? picked.add(t) : picked.remove(t)),
                      ),
                  ]),
                ),
              if (shown == null)
                const Padding(padding: EdgeInsets.all(32), child: Center(child: CircularProgressIndicator()))
              else if (shown.isEmpty)
                Builder(builder: (context) {
                  final e = Pure.forumEmpty(any: all!.isNotEmpty, media: media);
                  return Padding(
                    padding: const EdgeInsets.all(32),
                    child: Column(children: [
                      Text(e['title'] as String,
                          textAlign: TextAlign.center, style: TextStyle(fontSize: 17, fontWeight: FontWeight.w800, color: Palette.header)),
                      const SizedBox(height: 6),
                      Text(e['body'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                    ]),
                  );
                }),
            ]),
          ),
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 96),
            sliver: media
                ? SliverGrid.builder(
                    gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                        crossAxisCount: columns, mainAxisSpacing: 10, crossAxisSpacing: 10, childAspectRatio: 0.78),
                    itemCount: shown?.length ?? 0,
                    itemBuilder: (_, i) => _MediaTile(store: store, post: shown![i]),
                  )
                : SliverList.builder(itemCount: shown?.length ?? 0, itemBuilder: (_, i) => _PostCard(store: store, post: shown![i])),
          ),
        ]),
      ),
    );
  }
}

class _PostCard extends StatelessWidget {
  const _PostCard({required this.store, required this.post});
  final GuildStore store;
  final Json post;

  @override
  Widget build(BuildContext context) {
    final tags = ((post['tags'] as List?) ?? []).cast<String>();
    final n = (post['count'] as int?) ?? 0;
    final preview = (post['preview'] as String? ?? '').trim();
    // Core's words, the computer's too: "Ada · Today at 2:05 PM", "3 replies".
    final foot = Pure.forumPostWords(n, post['created_by_name'] as String? ?? '', post['last_at'] as int?);
    // Ours, not sent yet: its first message, as the outbox knows it.
    final root = post['sending'] is Map ? {'group': post['group'], 'sent_at': post['root_sent_at'], 'sending': post['sending']} : null;
    return Card(
      color: Palette.on(context).sidebar,
      margin: const EdgeInsets.only(bottom: 10),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10), side: BorderSide(color: Palette.on(context).rail)),
      child: HeldIds.thread(context, store, post, builder: (held) => Semantics(button: true, child: InkWell(
        borderRadius: BorderRadius.circular(10),
        onTap: () => openThread(context, store, post),
        onLongPress: held,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 14, 12),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            if (tags.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: Wrap(spacing: 4, runSpacing: 4, children: [for (final t in tags) TagPill(store: store, tag: t)]),
              ),
            SendingFade(
              sending: root != null,
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                EmojiText(post['name'] as String? ?? '',
                    store: store, maxLines: 2, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
                if (preview.isNotEmpty) ...[
                  const SizedBox(height: 4),
                  EmojiText(preview, store: store, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.text)),
                ],
              ]),
            ),
            const SizedBox(height: 8),
            // On its way or failed: that, in place of who and how many.
            if (root != null)
              ValueListenableBuilder<Json>(
                valueListenable: Uploads.of(root),
                builder: (_, s, __) => SendingStrip(s: s, actions: store.sendingActions(root), over: false),
              )
            else
              Wrap(spacing: 10, runSpacing: 2, crossAxisAlignment: WrapCrossAlignment.center, children: [
                Row(mainAxisSize: MainAxisSize.min, children: [
                  Icon(Icons.chat_bubble_outline_rounded, size: 14, color: Palette.muted),
                  const SizedBox(width: 3),
                  Flexible(child: Text(foot['replies'] as String, style: TextStyle(fontSize: 12.5, color: Palette.muted))),
                ]),
                EmojiText(foot['line'] as String,
                    store: store,
                    ours: true,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: Palette.muted)),
                if (post['archived'] == true)
                  Tooltip(
                      message: Pure.forumWords['archived'] as String,
                      child: Icon(Icons.inventory_2_outlined, size: 14, color: Palette.muted)),
              ]),
          ]),
        ),
      ))),
    );
  }
}

/// A media post in the grid: its cover, title and reply count. Ours on
/// its way: the cover faded, with its upload (or Couldn't send, Retry and
/// Delete) over its foot, as a file in the chat has.
class _MediaTile extends StatelessWidget {
  const _MediaTile({required this.store, required this.post});
  final GuildStore store;
  final Json post;

  @override
  Widget build(BuildContext context) {
    final n = (post['count'] as int?) ?? 0;
    final tags = ((post['tags'] as List?) ?? []).cast<String>();
    final cover = post['cover'] as Json?;
    // Ours, not sent yet: its first message, as the outbox knows it.
    final root = post['sending'] is Map ? {'group': post['group'], 'sent_at': post['root_sent_at'], 'sending': post['sending']} : null;
    return Material(
      color: Palette.on(context).sidebar,
      borderRadius: BorderRadius.circular(10),
      clipBehavior: Clip.antiAlias,
      child: HeldIds.thread(context, store, post, builder: (held) => Semantics(button: true, child: InkWell(
        onTap: () => openThread(context, store, post),
        onLongPress: held,
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Expanded(
            child: root == null
                ? MediaCover(store: store, cover: cover, group: post['group'] as String?)
                : SendingOver(msg: root, actions: store.sendingActions(root), child: SizedBox.expand(child: MediaCover(store: store, cover: cover, group: post['group'] as String?))),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 8, 10, 8),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              EmojiText(post['name'] as String? ?? '',
                  store: store,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 14, fontWeight: FontWeight.w700, color: Palette.header)),
              const SizedBox(height: 2),
              if (tags.isNotEmpty)
                EmojiText(Pure.commas(tags),
                    store: store,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 12, color: Palette.muted)),
              Row(children: [
                Icon(Icons.chat_bubble_outline_rounded, size: 13, color: Palette.muted),
                const SizedBox(width: 3),
                // "3 replies · Ada", as the computer's tile: a long name is
                // cut, never the count.
                Flexible(
                  child: EmojiText(Pure.facts([Pure.forumPostWords(n, '', null)['replies'] as String, post['created_by_name'] as String? ?? '']),
                      store: store,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: 12, color: Palette.muted)),
                ),
              ]),
            ]),
          ),
        ]),
      ))),
    );
  }
}

/// A media post's image, or a video's first frame with a play mark.
class MediaCover extends StatelessWidget {
  const MediaCover({super.key, required this.store, required this.cover, this.group});
  final GuildStore store;
  final Json? cover;

  /// The chat it's in.
  final String? group;

  /// Videos' first frames, once each (a few dozen kept): asked for at every
  /// draw, they were made again at every draw.
  static final _frames = Expando<Kept<Uint8List>>();

  Future<Uint8List?> _bytes(Json a) {
    if (a['kind'] == 'picture') return store.attachmentBytes(a);
    final frames = _frames[store] ??= Kept.bytes(most: 8 << 20, count: 48), id = a['id'] as String? ?? '';
    return frames.putIfAbsent(id, () async {
      Uint8List? frame;
      try {
        frame = await NativeFiles.thumbnail((await store.localFile(a)).path);
      } catch (_) {}
      // Asked again next time.
      if (frame == null) frames.remove(id);
      return frame;
    });
  }

  @override
  Widget build(BuildContext context) {
    final a = cover;
    final blank = ColoredBox(color: Palette.on(context).rail, child: Center(child: Icon(Icons.image_outlined, size: 36, color: Palette.muted)));
    if (a == null) return blank;
    final video = a['kind'] == 'video' || a['kind'] == 'gif';
    final px = (240 * MediaQuery.devicePixelRatioOf(context)).ceil();
    Widget icon(IconData i) => ColoredBox(color: Palette.on(context).rail, child: Center(child: Icon(i, size: 36, color: Palette.muted)));
    Widget drawn(BuildContext context) => Loaded<Uint8List>(
      key: ValueKey(a['id']),
      future: _bytes(a),
      builder: (context, snap) {
        final b = snap.data;
        if (b == null) {
          if (snap.connectionState != ConnectionState.done) return ColoredBox(color: Palette.on(context).rail);
          return icon(video ? Icons.movie_outlined : Icons.broken_image_outlined);
        }
        return Semantics(
          image: true,
          label: video ? Pure.chatLine('video', {'name': attachmentName(a), 'length': null}) : Pure.chatLine('picture', {'name': attachmentName(a)}),
          child: Stack(fit: StackFit.expand, children: [
            Image.memory(b, fit: BoxFit.cover, cacheWidth: px, gaplessPlayback: true, errorBuilder: (_, __, ___) => blank),
            if (video)
              Center(
                child: Container(
                  padding: const EdgeInsets.all(8),
                  decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.55), shape: BoxShape.circle),
                  child: const Icon(Icons.play_arrow_rounded, size: 30, color: Colors.white),
                ),
              ),
          ]),
        );
      },
    );
    // One that waits for a tap is fetched in its post, not on its cover.
    return Comes(
      key: ValueKey(a['id']),
      store: store,
      a: a,
      group: group,
      builder: (context, comes, _) => switch (comes) {
        true => drawn(context),
        false => icon(video ? Icons.movie_outlined : Icons.image_outlined),
        null => ColoredBox(color: Palette.on(context).rail),
      },
    );
  }
}

/// A new media post: an image or video, a title, a message and tags.
Future<void> showNewMediaPost(BuildContext context, GuildStore store) async {
  final ch = store.channel!;
  final tags = ((ch['tags'] as List?) ?? []).cast<String>();
  final title = TextEditingController();
  final body = _PostBody(store);
  var picked = <String>{};
  PickedFile? file;
  Uint8List? preview;
  // Core's form and words, the computer's too.
  final form = Pure.forumPostForm(ch['name'] as String? ?? '', media: true);
  String? error;
  Future<void> choose(void Function(void Function()) set) async {
    PickedFile? f;
    try {
      f = await NativeFiles.pick(media: true);
    } catch (e) {
      store.showNotice('$e');
      return;
    }
    if (f == null) return;
    if (Pure.mediaPostExt(f.path, f.mime) == null) {
      store.showNotice(Pure.forumWords['not_media'] as String);
      return;
    }
    Uint8List? p;
    try {
      p = f.isImage ? await File(f.path).readAsBytes() : await NativeFiles.thumbnail(f.path);
    } catch (_) {}
    set(() {
      file = f;
      preview = p;
      if (title.text.trim().isEmpty) title.text = Pure.forumTitleFromFile(f!.name);
    });
  }

  final ok = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              EmojiText(form['title'] as String,
                  store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 14),
              Material(
                color: Palette.rail,
                borderRadius: BorderRadius.circular(10),
                clipBehavior: Clip.antiAlias,
                child: Semantics(button: true, child: InkWell(
                  key: const ValueKey('post-file'),
                  // Once chosen, it opens full size; Change chooses another.
                  onTap: file == null
                      ? () => choose(set)
                      : () => viewWaiting(ctx, [file!], file!, onRemove: (_) {
                            if (ctx.mounted) set(() => file = preview = null);
                          }),
                  child: SizedBox(
                    height: 180,
                    child: file == null
                        ? Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                            Icon(Icons.add_photo_alternate_outlined, size: 40, color: Palette.muted),
                            const SizedBox(height: 6),
                            Text(form['choose'] as String, style: TextStyle(color: Palette.muted)),
                          ])
                        : Stack(fit: StackFit.expand, children: [
                            if (preview != null)
                              Image.memory(preview!, fit: BoxFit.cover, cacheWidth: 1080, semanticLabel: Pure.openWaiting(file!.name), errorBuilder: (_, __, ___) => const SizedBox())
                            else
                              Icon(Icons.movie_outlined, size: 40, color: Palette.muted, semanticLabel: Pure.openWaiting(file!.name)),
                            Positioned(
                              top: 4,
                              right: 4,
                              child: TextButton(
                                key: const ValueKey('post-file-change'),
                                style: TextButton.styleFrom(foregroundColor: Colors.white, backgroundColor: Colors.black54),
                                onPressed: () => choose(set),
                                child: Text(form['change'] as String),
                              ),
                            ),
                            Positioned(
                              left: 8,
                              bottom: 8,
                              right: 8,
                              child: Text(file!.name,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style:
                                      const TextStyle(color: Colors.white, fontWeight: FontWeight.w600, shadows: [Shadow(blurRadius: 4)])),
                            ),
                          ]),
                  ),
                )),
              ),
              const SizedBox(height: 12),
              ..._postFields(store, form, title, body, tags, picked, (v) => set(() => picked = v), set, error, bodyLines: 2),
              FilledButton(
                onPressed: title.text.trim().isEmpty
                    ? null
                    : () {
                        final why = Pure.forumPostProblem(title.text, media: true, hasFile: file != null);
                        if (why != null) return set(() => error = why);
                        Navigator.pop(ctx, true);
                      },
                child: Text(form['action'] as String),
              ),
            ]),
          ),
        ),
      ),
    ),
  );
  final f = file;
  if (ok != true || f == null) return;
  String? id;
  await store.run(() async {
    // guild-core goes by the file's extension: core's for a picture or a
    // video (its path's, else its type's), named so first if it isn't.
    var path = f.path;
    final want = Pure.mediaPostExt(path, f.mime);
    if (want == null) throw Pure.forumWords['not_media'] as String;
    if (!path.toLowerCase().endsWith('.$want')) path = (await File(path).rename('$path.$want')).path;
    // Shows at once, its upload over its cover; a failure stays to retry.
    id = await store.guild.call('start_media_post', {
      'group': ch['group'],
      'title': title.text.trim(),
      'body': await body.source(),
      'tags': [
        for (final t in tags)
          if (picked.contains(t)) t
      ],
      'path': path,
    }) as String;
    await store.reload();
  });
  if (id == null || !context.mounted) return;
  final post = (await store.threads()).where((t) => t['id'] == id).firstOrNull;
  if (post != null && context.mounted) await openThread(context, store, post);
}

/// New Post's message box, with the composer's "@" and ":" lists.
class _PostBody {
  _PostBody(this.store) {
    focus.onKeyEvent = lists.keys((_, __) => KeyEventResult.ignored);
  }
  final GuildStore store;
  final text = MentionController();
  final focus = FocusNode();
  late final lists = ComposerLists(store: store, text: text, focus: focus, noCommands: () => true);

  /// As it's sent: whom it mentions as core has them.
  Future<String> source() async => (await encodeMentions(store, text)).trim();
}

/// New Post's title, message, tags, note and problem: the words are [Pure.forumPostForm]'s.
List<Widget> _postFields(GuildStore store, Json form, TextEditingController title, _PostBody body, List<String> tags,
        Set<String> picked, void Function(Set<String>) onPicked, void Function(void Function()) set, String? error,
        {bool autofocus = false, int bodyLines = 3}) =>
    [
      TextField(
        controller: title,
        autofocus: autofocus,
        maxLength: form['max'] as int,
        textCapitalization: TextCapitalization.sentences,
        decoration: InputDecoration(labelText: form['name'] as String, counterText: ''),
        onChanged: (_) => set(() {}),
      ),
      const SizedBox(height: 10),
      TextField(
        controller: body.text,
        focusNode: body.focus,
        minLines: bodyLines,
        maxLines: bodyLines * 3,
        textCapitalization: TextCapitalization.sentences,
        decoration: InputDecoration(labelText: form['body'] as String, hintText: form['body_hint'] as String, alignLabelWithHint: true),
      ),
      ComposerListsView(lists: body.lists),
      if (tags.isNotEmpty) ...[
        const SizedBox(height: 12),
        Text(Pure.capitals(form['tags'] as String), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        const SizedBox(height: 6),
        TagPicker(store: store, all: tags, picked: picked, onChanged: onPicked),
      ],
      const SizedBox(height: 10),
      Text(form['note'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
      if (error != null) Padding(padding: const EdgeInsets.only(top: 8), child: Text(error, style: TextStyle(color: Palette.danger))),
      const SizedBox(height: 14),
    ];

class TagPill extends StatelessWidget {
  const TagPill({super.key, required this.store, required this.tag});
  final GuildStore store;
  final String tag;
  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
        decoration: BoxDecoration(color: Palette.on(context).input, borderRadius: BorderRadius.circular(10)),
        child: EmojiText(tag, store: store, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: Palette.text)),
      );
}

/// Tags to pick from [all], starting with [initial].
class TagPicker extends StatelessWidget {
  const TagPicker({super.key, required this.store, required this.all, required this.picked, required this.onChanged});
  final GuildStore store;
  final List<String> all;
  final Set<String> picked;
  final void Function(Set<String>) onChanged;
  @override
  Widget build(BuildContext context) => Wrap(spacing: 6, runSpacing: 4, children: [
        for (final t in all)
          FilterChip(
            label: EmojiText(t, store: store),
            selected: picked.contains(t),
            onSelected: (on) => onChanged(on ? {...picked, t} : ({...picked}..remove(t))),
          ),
      ]);
}

/// A new post: title, first message and tags.
Future<void> showNewPost(BuildContext context, GuildStore store) async {
  final ch = store.channel!;
  final tags = ((ch['tags'] as List?) ?? []).cast<String>();
  final title = TextEditingController();
  final body = _PostBody(store);
  var picked = <String>{};
  // Core's form and words, the computer's too.
  final form = Pure.forumPostForm(ch['name'] as String? ?? '');
  String? error;
  final ok = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              EmojiText(form['title'] as String,
                  store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 14),
              ..._postFields(store, form, title, body, tags, picked, (v) => set(() => picked = v), set, error, autofocus: true),
              FilledButton(
                  onPressed: title.text.trim().isEmpty
                      ? null
                      : () {
                          final why = Pure.forumPostProblem(title.text);
                          if (why != null) return set(() => error = why);
                          Navigator.pop(ctx, true);
                        },
                  child: Text(form['action'] as String)),
            ]),
          ),
        ),
      ),
    ),
  );
  if (ok != true) return;
  String? id;
  // Shows at once, its thread with it; a failure stays in the list to retry.
  await store.run(() async {
    id = await store.guild.call('start_post', {
      'group': ch['group'],
      'title': title.text.trim(),
      'body': await body.source(),
      'tags': [
        for (final t in tags)
          if (picked.contains(t)) t
      ],
    }) as String;
    await store.reload();
  });
  if (id == null || !context.mounted) return;
  final post = (await store.threads()).where((t) => t['id'] == id).firstOrNull;
  if (post != null && context.mounted) await openThread(context, store, post);
}

/// The tag editor for a forum's settings: chips to remove, a field to add.
class TagEditor extends StatefulWidget {
  const TagEditor({super.key, required this.store, required this.tags, required this.onChanged});
  final GuildStore store;
  final List<String> tags;
  final void Function(List<String>) onChanged;
  @override
  State<TagEditor> createState() => _TagEditorState();
}

class _TagEditorState extends State<TagEditor> {
  final add = TextEditingController();

  void _add() {
    final t = add.text.trim();
    if (t.isEmpty || widget.tags.contains(t) || widget.tags.length >= (Pure.limits['forum_tags'] as int)) return;
    widget.onChanged([...widget.tags, t]);
    add.clear();
  }

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Wrap(spacing: 6, runSpacing: 4, children: [
          for (final t in widget.tags)
            InputChip(label: EmojiText(t, store: widget.store), deleteButtonTooltipMessage: Pure.spokenDoes('remove', t), onDeleted: () => widget.onChanged([...widget.tags]..remove(t))),
        ]),
        TextField(
          controller: add,
          maxLength: 20,
          decoration: InputDecoration(
            labelText: Pure.chat('posts', 'add_tag'),
            counterText: '',
            suffixIcon: IconButton(tooltip: Pure.chat('posts', 'add_tag_button'), icon: const Icon(Icons.add), onPressed: _add),
          ),
          onSubmitted: (_) => _add(),
        ),
      ]);
}
