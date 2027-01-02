// Threads: a named side conversation on a message in a server channel.
// Replies are Signal replies to the root (so plain Signal shows them as
// quotes); guild-core keeps them out of the channel and lists them here.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'automod.dart' show showRulesSheet;
import 'chat_media.dart' show showChatMedia;
import 'chat_style.dart';
import 'composer_held.dart';
import 'composer_lists.dart';
import 'composer_notice.dart';
import 'composer_panel.dart';
import 'copy_ids.dart';
import 'downloads.dart' show PhotoQualityRow;
import 'emoji.dart';
import 'forum.dart';
import 'jump.dart';
import 'mention_field.dart';
import 'name_tag.dart' show afterName;
import 'messages.dart';
import 'mod_reason.dart' show confirmAsk;
import 'native.dart' show NativeError;
import 'notice_lift.dart';
import 'panel_dock.dart';
import 'paste.dart';
import 'pure.dart';
import 'row_sheet.dart';
import 'scheduled.dart';
import 'screen_reader.dart' show JustCame, News, readerTo;
import 'share_contact.dart';
import 'skin.dart';
import 'slash_builtin.dart' show newestSeen, runSlash;
import 'staging.dart';
import 'sticker_suggest.dart';
import 'store.dart';
import 'swipe_reply.dart';
import 'text_spacing.dart';
import 'theme.dart';
import 'voice.dart' show MicButton, RecordingBar;
import 'webhook_avatar.dart' show replyName;
import 'bold_line.dart';

/// "🧵 name · N messages" under a thread's root.
class ThreadChip extends StatelessWidget {
  const ThreadChip({super.key, required this.store, required this.thread});
  final GuildStore store;
  final Json thread;

  @override
  Widget build(BuildContext context) {
    final n = (thread['count'] as int?) ?? 0;
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Material(
        color: Palette.on(context).sidebar,
        borderRadius: BorderRadius.circular(6),
        child: HeldIds.thread(context, store, thread, builder: (held) => Semantics(button: true, child: InkWell(
          borderRadius: BorderRadius.circular(6),
          onTap: () => openThread(context, store, thread),
          onLongPress: held,
          child: Container(
            constraints: const BoxConstraints(maxWidth: 340),
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
            decoration: BoxDecoration(borderRadius: BorderRadius.circular(6), border: Border.all(color: Palette.on(context).rail)),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(Icons.forum_outlined, size: 16, color: Palette.muted),
              const SizedBox(width: 6),
              Flexible(
                child: EmojiText(thread['name'] as String? ?? '',
                    store: store,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
              ),
              Text(' · ${Pure.threadCount(n)}', style: TextStyle(color: linkBlue, fontWeight: FontWeight.w600)),
              if (thread['archived'] == true) ...[
                const SizedBox(width: 6),
                Icon(Icons.inventory_2_outlined, size: 14, color: Palette.muted),
              ],
              Icon(Icons.chevron_right, size: 18, color: Palette.muted),
            ]),
          ),
        ))),
      ),
    );
  }
}

Color get linkBlue => Palette.link;

Future<void> openThread(BuildContext context, GuildStore store, Json thread) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => ThreadScreen(store: store, thread: thread)));

/// Name a new thread on [msg] and open it.
Future<void> startThread(BuildContext context, GuildStore store, Json msg) async {
  // Core's dialog: the suggested name, Discord's longest, its words.
  final f = Pure.threadCreateForm(msg['body'] as String? ?? '');
  final name = TextEditingController(text: f['name'] as String);
  name.selection = TextSelection(baseOffset: 0, extentOffset: name.text.length);
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => AlertDialog(
        scrollable: true,
        title: Text(f['title'] as String),
        content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          if ((f['note'] as String).isNotEmpty) ...[
            Text(f['note'] as String, style: TextStyle(color: Palette.muted)),
            // The name's label sits on its box's edge, over what's above it.
            const SizedBox(height: 14),
          ],
          TextField(
            controller: name,
            autofocus: true,
            maxLength: f['max'] as int,
            decoration: InputDecoration(labelText: f['hint'] as String),
            onChanged: (_) => set(() {}),
            // As its button, which is off with no name.
            onSubmitted: (v) => Pure.threadName(v) == null ? null : Navigator.pop(ctx, true),
          ),
        ]),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
          FilledButton(onPressed: Pure.threadName(name.text) == null ? null : () => Navigator.pop(ctx, true), child: Text(f['action'] as String)),
        ],
      ),
    ),
  );
  if (ok != true) return;
  String? id;
  await store.run(() async {
    id = await store.guild.call('create_thread', {
      'group': msg['group'],
      'author': msg['author'],
      'sent_at': msg['sent_at'],
      'name': name.text,
    }) as String;
    await store.reload();
  });
  if (id == null || !context.mounted) return;
  final threads = await store.threads();
  final t = threads.where((t) => t['id'] == id).firstOrNull;
  if (t != null && context.mounted) await openThread(context, store, t);
}

/// A channel's threads, from the header.
Future<void> showThreads(BuildContext context, GuildStore store) async {
  final threads = await store.threads();
  if (!context.mounted) return;
  final words = Pure.threadWords;
  // Core's parts: active, then archived, each with how many.
  final sections = Pure.threadSections([for (final t in threads) t['archived'] == true]);
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: SizedBox(
        height: MediaQuery.sizeOf(ctx).height * 0.6,
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
            child: Row(children: [
              Icon(Icons.forum_outlined, color: Palette.muted),
              const SizedBox(width: 8),
              Expanded(
                child: Text(words['threads'] as String,
                    style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              ),
            ]),
          ),
          const Divider(height: 1),
          Expanded(
            child: threads.isEmpty
                ? Center(
                    child: Padding(
                      padding: const EdgeInsets.all(24),
                      child: Column(mainAxisSize: MainAxisSize.min, children: [
                        Text(words['empty_title'] as String,
                            textAlign: TextAlign.center, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
                        const SizedBox(height: 6),
                        Text(words['empty_body'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                      ]),
                    ),
                  )
                : ListView(children: [
                    for (final part in sections) ...[
                        Padding(
                          padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                          child: Text(part['title'] as String,
                              style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                        ),
                        for (final t in [for (final i in (part['rows'] as List).cast<int>()) threads[i]])
                          HeldIds.thread(ctx, store, t, builder: (held) => ListTile(
                            leading: const Icon(Icons.forum_outlined),
                            title: EmojiText(t['name'] as String? ?? '', store: store, style: const TextStyle(fontWeight: FontWeight.w600)),
                            subtitle: EmojiText(
                              Pure.threadLine((t['count'] as int?) ?? 0, t['last_at'] as int?, t['created_by_name'] as String? ?? ''),
                              store: store, ours: true,
                              style: TextStyle(fontSize: 12.5, color: Palette.muted),
                            ),
                            onTap: () {
                              Navigator.pop(ctx);
                              openThread(context, store, t);
                            },
                            onLongPress: held,
                          )),
                      ],
                  ]),
          ),
        ]),
      ),
    ),
  );
}

class ThreadScreen extends StatefulWidget {
  const ThreadScreen({super.key, required this.store, required this.thread, this.flash});
  final GuildStore store;
  final Json thread;

  /// A message to show and flash once the thread loads (the inbox's Jump).
  final String? flash;
  @override
  State<ThreadScreen> createState() => _ThreadScreenState();
}

class _ThreadScreenState extends State<ThreadScreen> {
  GuildStore get store => widget.store;
  late Json thread = widget.thread;
  List<Json>? msgs;

  /// Which of them a screen reader says as they come (screen_reader.dart).
  final _news = News();
  Json? replyTo;

  /// Ours, being edited in this composer (Edit, as in the channel's).
  Json? editing;
  final text = MentionController();
  final focus = FocusNode();

  /// The @, : and / lists above the box, as the channel's.
  late final _lists = ComposerLists(
      store: widget.store, text: text, focus: focus, noCommands: () => editing != null, thread: widget.thread['group'] as String?);

  /// Picked or pasted files waiting above the box, to go in the thread
  /// with what's typed as the first one's caption, as in the channel's
  /// composer (staging.dart).
  List<PickedFile> staged = [];

  /// The composer's own notices, on a line in it (composer_notice.dart).
  final _notice = ComposerNotice();
  StreamSubscription<Json>? _sub;
  bool _loading = false;
  bool _again = false;

  /// Ticks slowmode's countdown on the box, as the channel's composer's,
  /// until a frame shows Send free again ([_slowShown]: the last one held it).
  Timer? _tick;
  bool _slowShown = false;

  /// While core takes a send, before the box clears: a second tap on
  /// Send doesn't send it twice.
  bool _sending = false;

  /// While holding the mic: time recorded, and whether letting go cancels.
  Duration? _recording;
  bool _cancelling = false;

  /// The panel under the box (panel_dock.dart).
  final _dock = GlobalKey<PanelDockState>();
  bool get _panelOpen => _dock.currentState?.open ?? false;

  /// Jumps to a reply's original (oldest first, as the thread reads).
  final _jumps = ChatJumps(reverse: false);

  String get server => store.serverId ?? '';

  /// What this thread's box holds, not sent, for when it's opened again: a
  /// notification closes it over what's half typed (drafts.dart).
  String get _draftKey => 'thread/${thread['id']}';

  void _leaveDraft() {
    // An edit's text isn't a draft.
    if (editing != null) return;
    store.drafts.leave(_draftKey, (text: text.text, mentions: text.mentions, files: staged, viewOnce: false, caption: null));
  }

  @override
  void initState() {
    super.initState();
    final draft = store.drafts.take(_draftKey);
    if (draft != null) {
      text.setWithMentions(draft.text, draft.mentions);
      staged = draft.files;
    }
    // For the quick switcher's recents (core's), as the desktop's thread panel.
    store.guild.call('note_visit', {'key': thread['id']}).catchError((_) => null);
    _load();
    // Reload on changes to the thread's channel (new replies, reactions).
    _sub = store.guild.changes.listen((c) {
      if ((c['type'] == 'messages' && c['group'] == thread['group']) || c['type'] == 'members' || c['type'] == 'servers') _load();
    });
    text.addListener(() => setState(() {}));
    focus.onKeyEvent = _lists.keys(store.enterKey.keys(text, _send));
    // It follows what's typed from the start.
    _lists;
    _tick = Timer.periodic(const Duration(seconds: 1), (_) {
      if (mounted && (_slowShown || _slowLeft > 0)) setState(() {});
    });
  }

  @override
  void dispose() {
    _leaveDraft();
    _tick?.cancel();
    _jumps.dispose();
    _sub?.cancel();
    _notice.dispose();
    _lists.dispose();
    text.dispose();
    focus.dispose();
    super.dispose();
  }

  /// The thread's channel, as the channel list has it.
  Json? get _channel => store.allChannels.where((c) => c['group'] == thread['group']).firstOrNull;

  /// The channel's slowmode (seconds; 0 is off), which holds a thread's
  /// sends too.
  int get _slowmode => (_channel?['slowmode'] as int?) ?? 0;

  /// Seconds until slowmode lets us send here (0: now): the store's wait
  /// for the open channel, which a thread opens over. A wait it hadn't
  /// counted, core says when it refuses (_send).
  int get _slowLeft {
    final s = _slowmode > 0 && store.group == thread['group'] ? store.slowUntil : null;
    return s == null ? 0 : (s.difference(DateTime.now()).inMilliseconds / 1000).ceil();
  }

  /// A picked or pasted file waits above the box (_stageAll).
  void _stage(PickedFile f) => _stageAll([f]);

  /// Files wait above the box after those there, as in the channel's
  /// composer (paste.dart's takeFiles, for this thread's composer). Pasted
  /// into an edit, they wait all the same, to go as new messages in the
  /// thread, and the edit stays as it was.
  void _stageAll(List<PickedFile> files) {
    if (!mounted) return;
    final take = takeFiles(files, waiting: staged, chat: _channel, thread: thread, editing: editing != null, say: _notice.show);
    if (take.isNotEmpty) setState(() => staged = [...staged, ...take]);
  }

  /// Why a picture pasted here can't wait, asked before it's read
  /// (paste.dart's PasteRefusal); takeFiles says the same after.
  String? _pasteRefused() => Pure.pasteRefusal(_channel, thread: thread, editing: editing != null);

  /// The +: photos or files, to wait above the box (_stageAll), or a
  /// contact, which goes at once. Core says which, and why not a poll.
  Future<void> _attach({required bool now}) async {
    _stageAll(await pickAttachments(context, waiting: staged, thread: true, now: now, contact: () async {
      if (mounted) await showShareContact(context, store, server: server, thread: thread, reply: replyTo, replied: _replied);
    }, failed: _notice.show));
  }

  /// A recording that didn't go waits above the box, as in the chat's
  /// composer (messages.dart); with the thread closed by now, for when it's
  /// opened again.
  void _keepVoice(String? key, PickedFile f) =>
      mounted ? setState(() => staged = [...staged, f]) : store.drafts.giveBack(key, '', const [], [f]);

  /// A recording, sent as this thread's other messages are; false if it
  /// was refused, and it's still ours.
  Future<bool> _sendVoice(String path) async {
    final r = replyTo;
    final taken = await _take('send_voice', {
      'group': thread['group'],
      'thread': thread['id'],
      'path': path,
      if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
    });
    if (!taken || !mounted) return taken;
    setState(() {
      if (identical(replyTo, r)) replyTo = null;
    });
    await _sent();
    return true;
  }

  /// The reply to [r] went: done with, unless it's another's by now.
  void _replied(Json? r) {
    if (mounted && identical(replyTo, r)) setState(() => replyTo = null);
  }

  /// A sticker or a GIF from the panel, which stays for the next: one tap
  /// sends it in the thread, as its other messages are.
  Future<void> _sendPicked(String method, Json params, {bool apart = false}) async {
    final r = replyTo;
    final taken = await _take(method, {
      'group': thread['group'],
      'thread': thread['id'],
      ...params,
      if (r != null) 'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
    }, apart: apart);
    if (!taken || !mounted) return;
    _replied(r);
    await _sent();
  }

  Future<void> _sendSticker(Json s) => _sendPicked('start_sticker',
      {'pack_id': s['pack_id'], 'pack_key': s['pack_key'], 'sticker_id': s['sticker_id'], 'emoji': s['fallback'] ?? s['emoji'] ?? ''});

  /// (A found one is fetched first, which can take a moment.)
  Future<void> _sendGif({String? saved, Json? found}) =>
      saved != null ? _sendPicked('send_gif', {'id': saved}) : _sendPicked('send_found_gif', {'gif': found}, apart: true);

  /// A send given to core, which says whether it took it.
  Future<bool> _take(String method, Json params, {bool apart = false}) async {
    var taken = false;
    await store.run(() async {
      try {
        final all = {'server': server, ...params};
        await (apart ? store.guild.callApart(method, all) : store.guild.call(method, all));
        taken = true;
      } on NativeError catch (e) {
        if (e.code != 'slowmode') rethrow;
        // A wait we hadn't counted: core's words on the composer's line,
        // not a SnackBar over the box, and its countdown on the box.
        mounted ? _notice.show(e.text ?? e.message) : store.showNotice(e.text ?? e.message);
        if (store.group == thread['group']) store.slowUntil = DateTime.now().add(Duration(seconds: e.wait ?? 0));
      }
    });
    return taken;
  }

  /// Our wait starts now: the channel's, from core, as the channel's
  /// composer has it after a send.
  Future<void> _sent() async {
    if (_slowmode > 0) await store.reload();
    await _load();
  }

  Future<void> _load() async {
    if (_loading) {
      _again = true;
      return;
    }
    _loading = true;
    try {
      final m = ((await store.guild.call('thread_messages', {'server': server, 'id': thread['id']})) as List).cast<Json>();
      final t = (await store.threads(group: thread['group'] as String)).where((x) => x['id'] == thread['id']).firstOrNull;
      if (!mounted) return;
      // A post of ours that never went, deleted: its thread went with it.
      if (t == null && thread['sending'] != null) {
        Navigator.of(context).maybePop();
        return;
      }
      setState(() {
        msgs = m;
        if (t != null) thread = t;
      });
    } catch (e) {
      if (mounted) setState(() => msgs ??= []);
    } finally {
      _loading = false;
      if (_again) {
        _again = false;
        _load();
      }
    }
  }

  void _startEdit(Json m) {
    setState(() {
      editing = m;
      replyTo = null;
      final (body, picked) = sourceForBox(store, m);
      text.setWithMentions(body, picked);
    });
    focus.requestFocus();
  }

  void _cancelEdit() => setState(() {
        editing = null;
        text.clear();
      });

  Future<void> _send() async {
    if (_sending) return;
    // (Send becomes the microphone once there's nothing to send.)
    readerTo(focus);
    _sending = true;
    try {
      await _sendNow(newestSeen(msgs ?? const []));
    } finally {
      _sending = false;
    }
  }

  /// [seen]: the newest message here as Send was pressed.
  Future<void> _sendNow(Json? seen) async {
    // What's typed, with its mentions as core takes them.
    final String full;
    try {
      full = await encodeMentions(store, text);
    } catch (e) {
      store.showNotice('$e');
      return;
    }
    if (!mounted) return;
    final e = editing;
    if (e != null) {
      if (full.trim().isEmpty) return;
      _cancelEdit();
      // Unchanged: nothing to send. Core refuses what can't be edited.
      if (!GuildStore.unchanged(e, full)) {
        await store.run(() => store.guild.call('edit', {'group': e['group'], 'sent_at': e['sent_at'], 'text': full}));
      }
      await _load();
      return;
    }
    final files = staged;
    if (full.trim().isEmpty && files.isEmpty) return;
    // Slowmode holds the send, not what's typed or the file (core's rule,
    // guild_core::paste): Send, and the keyboard's send key, wait out its
    // countdown, as in the channel's composer.
    if (_slowLeft > 0) return;
    final r = replyTo;
    final group = thread['group'] as String;
    if (files.isEmpty && await commandUnfinished(store, group, full, inThread: true)) return;
    if (!mounted) return;
    // Core takes it before the box clears, so a refusal keeps the text,
    // the file and the reply: they were cleared first, and slowmode's
    // refusal lost them (the desktop's thread composer asks first too).
    var taken = false;
    // A command, +:emoji: or s/old/new, for this thread (slash_builtin.dart).
    if (files.isEmpty && Pure.typedRuns(full, reply: r != null)) {
      taken = await runSlash(context, store, group, full, reply: r, seen: seen, thread: {'server': server, 'id': thread['id']});
    } else {
      // Shows at once; a failure stays in the thread to retry (sending.dart).
      // The first file takes the text as its caption, and the reply, as in
      // the channel; several go a message each (core's
      // start_attachments_in_thread), and a refusal queues none.
      final photos = PhotoQualityRow.picked(files);
      final reply = {
        if (r != null) ...{
          'group': thread['group'],
          'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
        },
      };
      // A recording that waited goes as the voice message it is.
      final voice = files.length == 1 && files.single.voice && full.trim().isEmpty;
      taken = voice
          ? await _take('send_voice', {'group': thread['group'], 'thread': thread['id'], 'path': files.single.path, ...reply})
          : await _take(
              files.isEmpty
                  ? 'start_in_thread'
                  : files.length == 1 && photos == null
                      ? 'start_attachment_in_thread'
                      : 'start_attachments_in_thread',
              {
                'id': thread['id'],
                if (files.isEmpty)
                  'text': full
                else if (files.length == 1 && photos == null)
                  ...{'path': files.single.path, 'caption': full}
                else
                  ...{'paths': [for (final f in files) f.path], 'caption': full, if (photos != null) 'photos': photos},
                ...reply,
              });
    }
    if (!mounted) {
      // Closed meanwhile, its box kept: it went.
      if (taken) store.drafts.take(_draftKey);
      return;
    }
    if (!taken) {
      setState(() {});
      return;
    }
    text.clear();
    setState(() {
      replyTo = null;
      staged = [];
    });
    if (files.isNotEmpty) _notice.clear();
    await _sent();
  }

  /// Send, held: it goes in this thread at a time picked (scheduled.dart).
  Future<void> _schedule() async {
    final due = await showScheduleTimes(context);
    if (due == null || !mounted || _sending || editing != null) return;
    _sending = true;
    try {
      final full = await encodeMentions(store, text);
      // Core takes it before the box clears, as in _sendNow.
      if (!await store.schedule(due, group: thread['group'] as String, thread: thread['id'] as String, text: full, files: staged, reply: replyTo)) return;
      if (!mounted) {
        store.drafts.take(_draftKey);
        return;
      }
      text.clear();
      setState(() {
        replyTo = null;
        staged = [];
      });
      _notice.clear();
    } catch (e) {
      store.showNotice('$e');
    } finally {
      _sending = false;
    }
  }

  /// The gate's button: Unarchive, or the server's rules.
  Future<void> _gateAction(String id) async {
    if (id == 'rules') return showRulesSheet(context, store);
    await store.run(() => store.guild.call('edit_thread', {'server': server, 'id': thread['id'], 'archived': false}));
  }

  Future<void> _menu() async {
    final archived = thread['archived'] == true;
    final forumTags = ((store.allChannels.where((c) => c['group'] == thread['group']).firstOrNull?['tags'] as List?) ?? []).cast<String>();
    // Core's words, the computer's too.
    final w = Pure.threadWords;
    final tagged = ((thread['tags'] as List?) ?? []).isNotEmpty;
    final pick = await showRows<String>(context, (ctx) => [
      if (forumTags.isNotEmpty)
        ListTile(
            leading: const Icon(Icons.sell_outlined),
            title: Text((tagged ? w['edit_tags'] : w['add_tags']) as String),
            onTap: () => Navigator.pop(ctx, 'tags')),
      ListTile(leading: const Icon(Icons.edit_rounded), title: Text(w['rename'] as String), onTap: () => Navigator.pop(ctx, 'rename')),
      ListTile(
        leading: Icon(archived ? Icons.unarchive_outlined : Icons.inventory_2_outlined),
        title: Text((archived ? w['unarchive'] : w['archive']) as String),
        subtitle: archived ? null : Text(w['archive_note'] as String),
        onTap: () => Navigator.pop(ctx, 'archive'),
      ),
      ListTile(
        leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
        title: Text(w['delete'] as String, style: TextStyle(color: Palette.danger)),
        subtitle: Text(w['delete_note'] as String),
        onTap: () => Navigator.pop(ctx, 'delete'),
      ),
      // Developer Mode's ids (copy_ids.dart).
      CopyTiles(store: store, target: {'kind': 'thread', 'group': thread['group'], 'thread': thread['id']}),
    ]);
    if (pick == null || !mounted) return;
    switch (pick) {
      case 'tags':
        var picked = ((thread['tags'] as List?) ?? []).cast<String>().toSet();
        final ok = await showDialog<bool>(
          context: context,
          builder: (ctx) => StatefulBuilder(
            builder: (ctx, set) => AlertDialog(
              scrollable: true,
              title: Text(w['post_tags'] as String),
              content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(w['tags_pick'] as String, style: TextStyle(color: Palette.muted)),
                const SizedBox(height: 10),
                TagPicker(store: store, all: forumTags, picked: picked, onChanged: (v) => set(() => picked = v)),
              ]),
              actions: [
                TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
                FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(Pure.button('save'))),
              ],
            ),
          ),
        );
        if (ok == true) {
          await store.run(() => store.guild.call('set_thread_tags', {
                'server': server,
                'id': thread['id'],
                'tags': [
                  for (final t in forumTags)
                    if (picked.contains(t)) t
                ]
              }));
        }
      case 'rename':
        final f = Pure.threadRenameForm(thread['name'] as String? ?? '');
        final c = TextEditingController(text: f['name'] as String);
        final name = await showDialog<String>(
          context: context,
          builder: (ctx) => StatefulBuilder(builder: (ctx, set) => AlertDialog(
            scrollable: true,
            title: Text(f['title'] as String),
            content: TextField(
                controller: c,
                autofocus: true,
                maxLength: f['max'] as int,
                decoration: InputDecoration(labelText: f['hint'] as String),
                onChanged: (_) => set(() {}),
                // As its button, which is off with no name.
                onSubmitted: (v) => Pure.threadName(v) == null ? null : Navigator.pop(ctx, v)),
            actions: [
              TextButton(onPressed: () => Navigator.pop(ctx), child: Text(Pure.button('cancel'))),
              FilledButton(onPressed: Pure.threadName(c.text) == null ? null : () => Navigator.pop(ctx, c.text), child: Text(f['action'] as String)),
            ],
          )),
        );
        if (name != null) {
          await store.run(() => store.guild.call('edit_thread', {'server': server, 'id': thread['id'], 'name': name}));
        }
      case 'archive':
        await store.run(() => store.guild.call('edit_thread', {'server': server, 'id': thread['id'], 'archived': !archived}));
      case 'delete':
        // Core's question, the desktop's too.
        if (!await confirmAsk(context, store, Pure.deleteThreadConfirm(thread['name'] as String? ?? ''))) return;
        await store.run(() => store.guild.call('delete_thread', {'server': server, 'id': thread['id']}));
        await store.reload();
        if (mounted) Navigator.of(context).pop();
        return;
    }
    await store.reload();
    await _load();
  }

  // Beside its chat's wallpaper, if there's one. Its notices rest above its
  // composer (notice_lift.dart), as the channel's.
  @override
  Widget build(BuildContext context) => PopScope(
        // Android's back closes the panel first, as in the channel; iOS's
        // swipe leaves, as it does over the keyboard.
        canPop: !_panelOpen || Theme.of(context).platform == TargetPlatform.iOS,
        onPopInvokedWithResult: (didPop, _) {
          if (!didPop) _dock.currentState?.close();
        },
        child: ChatBars(child: OnPaper(Ground.beside, child: NoticeLift(child: Builder(builder: _screen)))),
      );

  Widget _screen(BuildContext context) {
    final m = msgs;
    if (m != null) _news.look(thread['id'] as String, m);
    final channel = _channel;
    // A post of ours not sent yet: nobody else has it to reply to.
    final pending = thread['sending'] != null;
    final canReply = !pending && thread['archived'] != true && channel?['can_send'] != false;
    // Files may wait above the box where core lets them (paste.dart's
    // takeFiles asks the same); an archived thread, say, says why not.
    final staging = Pure.uploadRefusal(channel, thread: thread) == null;
    final boxOpen = canReply || editing != null;
    final ready = text.text.trim().isNotEmpty || (staged.isNotEmpty && editing == null);
    // Slowmode's wait holds Send (not an edit's), as in the channel's
    // composer; the box stays open, for the text and a file to wait.
    final slowLeft = _slowLeft;
    _slowShown = slowLeft > 0;
    final timedOut = store.isHome ? null : store.timedOutUntil;
    // Core's gate in the box's place (archived, a post not yet sent, the
    // rules not agreed to), as the computer's; an edit begun before keeps
    // its box.
    final posted = (thread['sending'] as Map?)?['posted'] == true;
    final gate = editing != null
        ? null
        : Pure.threadGate(
            archived: thread['archived'] == true,
            sending: pending ? posted : null,
            mustAgree: !store.isHome && (store.tree?['must_agree'] == true || screenshotFlags.contains('must-agree')),
            canManage: thread['can_manage'] == true,
          );
    // The channel's slowmode note, in core's words, as over its composer.
    final slowNote = pending || thread['archived'] == true || timedOut != null
        ? null
        : Pure.slowmodeNote(_slowmode, slowLeft, channel?['slowmode_exempt'] == true);
    final canSend = ready && boxOpen && (editing != null || slowLeft <= 0);
    // What goes at once (a contact, a sticker) may: Send is free.
    final now = canReply && editing == null && slowLeft <= 0 && timedOut == null && gate == null;
    final mine = ChatStyles.of(store).mine(thread['group'] as String?);
    return Scaffold(
      appBar: AppBar(
        leading: BackButton(onPressed: () => Navigator.of(context).pop()),
        titleSpacing: 0,
        title: Row(children: [
          Icon(Icons.forum_outlined, color: Palette.muted, size: 22),
          const SizedBox(width: 8),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              EmojiText(thread['name'] as String? ?? '',
                  store: store,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: textAt(context, 17).copyWith(fontWeight: FontWeight.w700)),
              EmojiText(Pure.chatLine('under_thread', {'channel': channel?['name'] ?? '', 'archived': thread['archived'] == true}),
                  store: store, ours: true, maxLines: 1, style: textAt(context, 12).copyWith(color: Palette.muted)),
            ]),
          ),
        ]),
        actions: [
          if (!pending)
            IconButton(
              key: const ValueKey('thread-media'),
              tooltip: Pure.chatMediaWords['title'] as String,
              icon: const Icon(Icons.perm_media_outlined),
              onPressed: () => showChatMedia(context, store, thread['group'] as String, thread['name'] as String? ?? '', thread: thread['id'] as String),
            ),
          if (thread['can_manage'] == true)
            IconButton(tooltip: Pure.threadWords['options'] as String, icon: const Icon(Icons.more_vert), onPressed: _menu),
        ],
      ),
      body: PanelDock(
        key: _dock,
        store: store,
        focus: focus,
        enabled: gate == null && timedOut == null,
        onChanged: () => setState(() {}),
        panel: (context) => composerPanel(
          store: store,
          dock: _dock,
          text: text,
          editing: editing != null,
          now: now,
          onSticker: _sendSticker,
          sendGif: _sendGif,
        ),
        messages: Column(children: [
        if (((thread['tags'] as List?) ?? []).isNotEmpty)
          Container(
            width: double.infinity,
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Wrap(spacing: 4, runSpacing: 4, children: [
              for (final t in (thread['tags'] as List).cast<String>()) TagPill(store: store, tag: t),
            ]),
          ),
        Expanded(
          child: m == null
              ? const Center(child: CircularProgressIndicator())
              // A reply's quote jumps to its original here too (jump.dart).
              : JumpList(
                  jumps: _jumps,
                  messages: m,
                  visit: widget.flash == null ? null : 'jump',
                  jumpTo: widget.flash,
                  present: false,
                  padding: const EdgeInsets.only(top: 8, bottom: 8),
                  row: (context, i) {
                    // Core leaves out replies' quotes of the root (they say
                    // so by being here) and groups as a channel does.
                    final msg = m[i];
                    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                      SwipeToReply(
                        enabled: canReply && msg['deleted'] != true && msg['ephemeral'] != true && msg['call'] == null,
                        onReply: () => setState(() => replyTo = msg),
                        child: JustCame(
                          now: _news.has(msg),
                          child: MessageTile(
                              store: store,
                              msg: msg,
                              grouped: msg['grouped'] == true,
                              inThread: true,
                              onEdit: _startEdit,
                              onReply: (r) => setState(() => replyTo = r),
                              onQuote: (q) => _jumps.toOriginal(q)),
                        ),
                      ),
                      if (i == 0)
                        Padding(
                          padding: const EdgeInsets.fromLTRB(16, 10, 16, 2),
                          child: LayoutBuilder(
                            builder: (context, box) => Row(children: [
                              // All but the line's least, so it's on two lines before it's cut.
                              ConstrainedBox(
                                constraints: BoxConstraints(maxWidth: math.max(0, box.maxWidth - 32)),
                                child: Text(Pure.threadPanelLine(m.length - 1),
                                    key: const ValueKey('thread-count'),
                                    style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: Palette.muted)),
                              ),
                              const SizedBox(width: 8),
                              Expanded(child: Divider(color: Palette.on(context).divider)),
                            ]),
                          ),
                        ),
                    ]);
                  },
                ),
        ),
        ]),
        composer: Column(mainAxisSize: MainAxisSize.min, children: [
        // Where the messages end: notices rest above the composer
        // (notice_lift.dart), as in the channel.
        const NoticeClear.composerTop(),
        ScheduledBar(store: store, group: thread['group'] as String, thread: thread['id'] as String),
        // Timed out: core's gate in its place, as under the channel (and the
        // desktop's thread).
        if (gate != null)
          _GateBar(gate: gate, onAction: _gateAction)
        else if (timedOut != null)
          TimeoutGate(until: timedOut, server: store.tree?['name'] as String? ?? '')
        else ...[
          // Over what it's about, never over the box (composer_notice.dart).
          ComposerNoticeLine(notice: _notice),
          if (slowNote != null) SlowmodeNoteLine(note: slowNote),
          // While editing too, above the edit: a picture pasted into an edit
          // waits here to go as a new message in the thread (_stageAll).
          if (staged.isNotEmpty)
            WaitingFiles(
              files: staged,
              onRemove: (i) {
                _notice.clear();
                setState(() => staged = [...staged]..removeAt(i));
              },
              captionHint: editing == null,
            ),
          if (editing != null)
            Container(
              key: const ValueKey('thread-editing'),
              color: Palette.on(context).sidebar,
              padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
              child: Row(children: [
                Icon(Icons.edit_rounded, size: 16, color: Palette.blurple),
                const SizedBox(width: 8),
                Expanded(child: Text(Pure.chat('composer', 'editing'), style: TextStyle(color: Palette.muted))),
                IconButton(tooltip: Pure.chat('composer', 'cancel_edit'), icon: const Icon(Icons.close, size: 18), onPressed: _cancelEdit),
              ]),
            ),
          if (replyTo != null)
            Container(
              color: Palette.on(context).sidebar,
              padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
              child: Row(children: [
                Expanded(
                    child: Row(children: [
                  Flexible(child: BoldLine(Pure.replying(replyName(replyTo!)), store: store, style: TextStyle(color: Palette.muted))),
                  ...afterName(replyTo!['tag'], app: false),
                ])),
                IconButton(tooltip: Pure.spoken('cancel_reply'), icon: const Icon(Icons.close, size: 18), onPressed: () => setState(() => replyTo = null)),
              ]),
            ),
          if (boxOpen) ComposerListsView(lists: _lists),
          if (now && staged.isEmpty && !_panelOpen)
            StickerSuggestions(
              store: store,
              text: text,
              onSend: (s) {
                text.clear();
                _sendSticker(s);
              },
            ),
          SafeArea(
            top: false,
            child: Padding(
              padding: EdgeInsets.fromLTRB(editing == null ? 8 : 12, 4, 8, 8),
              child: Row(children: [
                if (editing == null && _recording == null)
                  IconButton(
                    tooltip: Pure.attachMenu(thread: true, now: now)['tip'] as String,
                    onPressed: staging ? () => _attach(now: now) : null,
                    icon: Icon(Icons.add_circle_rounded, color: Palette.muted),
                  ),
                if (_recording == null) ExpressionsButton(open: _panelOpen, onPressed: boxOpen ? () => _dock.currentState?.toggle() : null),
                Expanded(
                  // Keyed: the buttons beside it come and go (editing takes some
                  // away), and a box made anew would lose its focus, and the
                  // keyboard with it.
                  key: const ValueKey('composer-box'),
                  child: _recording != null
                      ? RecordingBar(elapsed: _recording!, cancelling: _cancelling)
                      : Actions(
                          // Pictures pasted or from the keyboard wait above the box,
                          // as in the channel's composer (paste.dart); into an edit
                          // too, where core says what becomes of them (_stage).
                          actions: {
                            if (boxOpen) PasteTextIntent: PastePictureAction(_stage, refused: _pasteRefused, failed: _notice.show)
                          },
                          child: TextField(
                            controller: text,
                            focusNode: focus,
                            // As what's typed reads, and as Signal's box.
                            textDirection: directionOf(text.text),
                            minLines: 1,
                            maxLines: 5,
                            enabled: boxOpen,
                            contentInsertionConfiguration:
                                boxOpen ? keyboardPictures(_stage, failed: _notice.show, refused: _pasteRefused) : null,
                            contextMenuBuilder: (context, state) => pasteMenu(context, state,
                                onPicture: boxOpen ? _stage : null, failed: _notice.show, refused: _pasteRefused),
                            keyboardType: TextInputType.multiline,
                            textCapitalization: TextCapitalization.sentences,
                            textInputAction: store.enterKey.action,
                            // The keyboard stays for the next one.
                            onEditingComplete: text.clearComposing,
                            onSubmitted: (_) => _send(),
                            decoration: InputDecoration(
                              isDense: true,
                              fillColor: Palette.on(context).input,
                              contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                              hintText: slowNote?['hint'] != null
                                  ? slowNote!['hint'] as String
                                  : staged.isNotEmpty && editing == null
                                      ? Pure.chat('composer', 'caption')
                                      : Pure.composerPlaceholder('thread', thread['name'] as String?),
                              // One line beside the buttons, however narrow the phone.
                              hintMaxLines: 1,
                              hintStyle: TextStyle(color: Palette.muted, overflow: TextOverflow.ellipsis),
                              border: fieldBorder(22),
                              enabledBorder: fieldBorder(22),
                              focusedBorder: fieldBorder(22),
                            ),
                          ),
                        ),
                ),
                if (editing != null)
                  IconButton(
                    tooltip: Pure.chat('composer', 'save_edit'),
                    onPressed: canSend ? _send : null,
                    icon: canSend && mine != null
                        ? MineIcon(Icons.check_rounded, mine: mine)
                        : Icon(Icons.check_circle_rounded, color: canSend ? Palette.blurple : Palette.muted),
                  )
                else if (ready)
                  SendButton(
                    mine: mine,
                    onSend: canSend ? _send : null,
                    // A voice message goes now.
                    onSchedule: boxOpen && !staged.any((f) => f.voice) ? _schedule : null,
                  )
                else
                  MicButton(
                    store: store,
                    chat: () => _draftKey,
                    send: _sendVoice,
                    // During slowmode too: it waits above the box for Send.
                    enabled: Pure.voiceRefusal(channel, thread: thread) == null,
                    onState: (elapsed, cancelling) {
                      if (!mounted) return;
                      setState(() {
                        _recording = elapsed;
                        _cancelling = cancelling;
                      });
                    },
                    onKept: _keepVoice,
                  ),
              ]),
            ),
          ),
        ],
        ]),
      ),
    );
  }
}

/// Core's gate in place of a thread's composer, with its button.
class _GateBar extends StatelessWidget {
  const _GateBar({required this.gate, required this.onAction});
  final Json gate;
  final void Function(String id) onAction;

  @override
  Widget build(BuildContext context) {
    final action = (gate['action'] as Map?)?.cast<String, dynamic>();
    return SafeArea(
      top: false,
      child: Container(
        key: const ValueKey('thread-gate'),
        color: Palette.on(context).sidebar,
        padding: const EdgeInsets.fromLTRB(16, 10, 12, 10),
        child: Row(children: [
          Expanded(child: Text(gate['text'] as String, style: TextStyle(color: Palette.muted))),
          if (action != null) ...[
            const SizedBox(width: 10),
            FilledButton(onPressed: () => onAction(action['id'] as String), child: Text(action['label'] as String)),
          ],
        ]),
      ),
    );
  }
}
