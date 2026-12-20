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
import 'emoji.dart';
import 'pure.dart';
import 'sending.dart';
import 'store.dart';
import 'theme.dart';
import 'threads.dart';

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
    // In core's order: newest activity first, archived posts last.
    final shown = posts?.where((p) => picked.isEmpty || ((p['tags'] as List?) ?? []).any(picked.contains)).toList();
    final canPost = ch['can_send'] == true && store.timedOutUntil == null;
    final media = ch['kind'] == 'media';
    final columns = (MediaQuery.sizeOf(context).width / 180).floor().clamp(2, 5);
    return Scaffold(
      backgroundColor: Palette.chat,
      floatingActionButton: canPost
          ? FloatingActionButton.extended(
              onPressed: () => media ? showNewMediaPost(context, store) : showNewPost(context, store),
              icon: Icon(media ? Icons.add_photo_alternate_rounded : Icons.post_add_rounded),
              label: const Text('New post'),
            )
          : null,
      body: RefreshIndicator(
        onRefresh: _load,
        child: ListView(padding: const EdgeInsets.fromLTRB(12, 12, 12, 96), children: [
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
            Padding(
              padding: const EdgeInsets.all(32),
              child: Text(
                picked.isNotEmpty
                    ? 'No posts with those tags.'
                    : media
                        ? 'No posts yet. Share a picture or video with New post.'
                        : 'No posts yet. Start one with New post.',
                textAlign: TextAlign.center,
                style: TextStyle(color: Palette.muted),
              ),
            )
          else if (media)
            GridView.count(
              crossAxisCount: columns,
              shrinkWrap: true,
              physics: const NeverScrollableScrollPhysics(),
              mainAxisSpacing: 10,
              crossAxisSpacing: 10,
              childAspectRatio: 0.78,
              children: [for (final p in shown) _MediaTile(store: store, post: p)],
            )
          else
            for (final p in shown) _PostCard(store: store, post: p),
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
    final last = (post['last_at'] as int?) ?? 0;
    // Ours, not sent yet: its first message, as the outbox knows it.
    final root = post['sending'] is Map ? {'group': post['group'], 'sent_at': post['root_sent_at'], 'sending': post['sending']} : null;
    return Card(
      color: Palette.sidebar,
      margin: const EdgeInsets.only(bottom: 10),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10), side: BorderSide(color: Palette.rail)),
      child: InkWell(
        borderRadius: BorderRadius.circular(10),
        onTap: () => openThread(context, store, post),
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
              Row(children: [
                Flexible(
                  child: EmojiText(post['created_by_name'] as String? ?? '',
                      store: store, maxLines: 1, style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: Palette.muted)),
                ),
                const SizedBox(width: 10),
                Icon(Icons.chat_bubble_outline_rounded, size: 14, color: Palette.muted),
                const SizedBox(width: 3),
                Text('$n', style: TextStyle(fontSize: 12.5, color: Palette.muted)),
                if (last > 0) ...[
                  const SizedBox(width: 10),
                  Flexible(child: Text(Pure.whenLabel(last), maxLines: 1, style: TextStyle(fontSize: 12.5, color: Palette.muted))),
                ],
                if (post['archived'] == true) ...[
                  const SizedBox(width: 8),
                  Icon(Icons.inventory_2_outlined, size: 14, color: Palette.muted),
                ],
              ]),
          ]),
        ),
      ),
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
      color: Palette.sidebar,
      borderRadius: BorderRadius.circular(10),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: () => openThread(context, store, post),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Expanded(
            child: root == null
                ? MediaCover(store: store, cover: cover)
                : SendingOver(msg: root, actions: store.sendingActions(root), child: SizedBox.expand(child: MediaCover(store: store, cover: cover))),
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
              Row(children: [
                if (tags.isNotEmpty)
                  Flexible(
                    child: EmojiText(tags.join(', '),
                        store: store,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 12, color: Palette.muted)),
                  )
                else
                  const Spacer(),
                if (tags.isNotEmpty) const Spacer(),
                Icon(Icons.chat_bubble_outline_rounded, size: 13, color: Palette.muted),
                const SizedBox(width: 3),
                Text('$n', style: TextStyle(fontSize: 12, color: Palette.muted)),
              ]),
            ]),
          ),
        ]),
      ),
    );
  }
}

/// A media post's image, or a video's first frame with a play mark.
class MediaCover extends StatelessWidget {
  const MediaCover({super.key, required this.store, required this.cover});
  final GuildStore store;
  final Json? cover;

  Future<Uint8List?> _bytes() async {
    final a = cover!;
    if (a['kind'] == 'picture') return store.attachmentBytes(a);
    try {
      return await NativeFiles.thumbnail((await store.localFile(a)).path);
    } catch (_) {
      return null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final a = cover;
    final blank = ColoredBox(color: Palette.rail, child: Center(child: Icon(Icons.image_outlined, size: 36, color: Palette.muted)));
    if (a == null) return blank;
    final video = a['kind'] == 'video' || a['kind'] == 'gif';
    final px = (240 * MediaQuery.devicePixelRatioOf(context)).ceil();
    return FutureBuilder<Uint8List?>(
      future: _bytes(),
      builder: (context, snap) {
        final b = snap.data;
        if (b == null) {
          if (snap.connectionState != ConnectionState.done) return ColoredBox(color: Palette.rail);
          return ColoredBox(
            color: Palette.rail,
            child: Center(child: Icon(video ? Icons.movie_outlined : Icons.broken_image_outlined, size: 36, color: Palette.muted)),
          );
        }
        return Semantics(
          image: true,
          label: video ? 'Video ${attachmentName(a)}' : 'Image ${attachmentName(a)}',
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
  }
}

/// Extensions guild-core takes for a media post.
const _visualExts = ['png', 'jpg', 'jpeg', 'gif', 'webp', 'heic', 'mp4', 'mov', 'webm', 'm4v'];

/// A new media post: an image or video, a title, a message and tags.
Future<void> showNewMediaPost(BuildContext context, GuildStore store) async {
  final ch = store.channel!;
  final tags = ((ch['tags'] as List?) ?? []).cast<String>();
  final title = TextEditingController();
  final body = TextEditingController();
  var picked = <String>{};
  PickedFile? file;
  Uint8List? preview;
  Future<void> choose(void Function(void Function()) set) async {
    PickedFile? f;
    try {
      f = await NativeFiles.pick(media: true);
    } catch (e) {
      store.showNotice('$e');
      return;
    }
    if (f == null) return;
    if (!f.mime.startsWith('image/') && !f.mime.startsWith('video/')) {
      store.showNotice('A media post is a picture or a video.');
      return;
    }
    Uint8List? p;
    try {
      p = f.isImage ? await File(f.path).readAsBytes() : await NativeFiles.thumbnail(f.path);
    } catch (_) {}
    set(() {
      file = f;
      preview = p;
      if (title.text.trim().isEmpty) title.text = f!.name.replaceAll(RegExp(r'\.[A-Za-z0-9]+$'), '');
    });
  }

  final ok = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              EmojiText('New post in #${ch['name']}',
                  store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 14),
              Material(
                color: Palette.rail,
                borderRadius: BorderRadius.circular(10),
                clipBehavior: Clip.antiAlias,
                child: InkWell(
                  onTap: () => choose(set),
                  child: SizedBox(
                    height: 180,
                    child: file == null
                        ? Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                            Icon(Icons.add_photo_alternate_outlined, size: 40, color: Palette.muted),
                            const SizedBox(height: 6),
                            Text('Pick a picture or video', style: TextStyle(color: Palette.muted)),
                          ])
                        : Stack(fit: StackFit.expand, children: [
                            if (preview != null)
                              Image.memory(preview!, fit: BoxFit.cover, errorBuilder: (_, __, ___) => const SizedBox())
                            else
                              Icon(Icons.movie_outlined, size: 40, color: Palette.muted),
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
                ),
              ),
              const SizedBox(height: 12),
              TextField(
                controller: title,
                maxLength: 100,
                decoration: const InputDecoration(labelText: 'Title', counterText: ''),
                onChanged: (_) => set(() {}),
              ),
              const SizedBox(height: 10),
              TextField(
                controller: body,
                minLines: 2,
                maxLines: 6,
                decoration: const InputDecoration(labelText: 'Message (optional)', alignLabelWithHint: true),
              ),
              if (tags.isNotEmpty) ...[
                const SizedBox(height: 12),
                Text('TAGS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                const SizedBox(height: 6),
                TagPicker(store: store, all: tags, picked: picked, onChanged: (v) => set(() => picked = v)),
              ],
              const SizedBox(height: 14),
              FilledButton(
                onPressed: file == null || title.text.trim().isEmpty ? null : () => Navigator.pop(ctx, true),
                child: const Text('Post'),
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
    // guild-core goes by the file's extension.
    var path = f.path;
    final ext = path.contains('.') ? path.split('.').last.toLowerCase() : '';
    if (!_visualExts.contains(ext)) {
      final want = mimeExtension(f.mime);
      if (want == null) throw 'A media post is a picture or a video.';
      path = (await File(path).rename('$path.$want')).path;
    }
    // Shows at once, its upload over its cover; a failure stays to retry.
    id = await store.guild.call('start_media_post', {
      'group': ch['group'],
      'title': title.text.trim(),
      'body': body.text.trim(),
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

class TagPill extends StatelessWidget {
  const TagPill({super.key, required this.store, required this.tag});
  final GuildStore store;
  final String tag;
  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
        decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(10)),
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
  final body = TextEditingController();
  var picked = <String>{};
  final ok = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              EmojiText('New post in #${ch['name']}',
                  store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 14),
              TextField(
                controller: title,
                autofocus: true,
                maxLength: 100,
                decoration: const InputDecoration(labelText: 'Title', counterText: ''),
                onChanged: (_) => set(() {}),
              ),
              const SizedBox(height: 10),
              TextField(
                controller: body,
                minLines: 3,
                maxLines: 8,
                decoration: const InputDecoration(labelText: 'Message', alignLabelWithHint: true),
              ),
              if (tags.isNotEmpty) ...[
                const SizedBox(height: 12),
                Text('TAGS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                const SizedBox(height: 6),
                TagPicker(store: store, all: tags, picked: picked, onChanged: (v) => set(() => picked = v)),
              ],
              const SizedBox(height: 14),
              FilledButton(onPressed: title.text.trim().isEmpty ? null : () => Navigator.pop(ctx, true), child: const Text('Post')),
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
      'body': body.text.trim(),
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
    if (t.isEmpty || widget.tags.contains(t) || widget.tags.length >= 20) return;
    widget.onChanged([...widget.tags, t]);
    add.clear();
  }

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Wrap(spacing: 6, runSpacing: 4, children: [
          for (final t in widget.tags)
            InputChip(label: EmojiText(t, store: widget.store), onDeleted: () => widget.onChanged([...widget.tags]..remove(t))),
        ]),
        TextField(
          controller: add,
          maxLength: 20,
          decoration: InputDecoration(
            labelText: 'Add a tag',
            counterText: '',
            suffixIcon: IconButton(tooltip: 'Add tag', icon: const Icon(Icons.add), onPressed: _add),
          ),
          onSubmitted: (_) => _add(),
        ),
      ]);
}
