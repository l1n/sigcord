import 'dart:async';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'activities.dart' show ActivityCard;
import 'admin.dart' show showMemberSheet;
import 'attachments.dart';
import 'call_ui.dart';
import 'calls.dart' show isCallChannel;
import 'commands.dart';
import 'pure.dart';
import 'sticker_panel.dart' show ChatSticker;
import 'automod.dart';
import 'dms.dart';
import 'gifs.dart';
import 'emoji.dart';
import 'in_common.dart';
import 'emoji_use.dart' show quickReactionsOf;
import 'follows.dart';
import 'jump.dart';
import 'mention_field.dart';
import 'message_view.dart';
import 'mod_reason.dart' show confirmAsk;
import 'onboarding.dart';
import 'paste.dart';
import 'polls.dart';
import 'profiles.dart';
import 'quick_react.dart';
import 'reports.dart';
import 'rich.dart';
import 'sending.dart';
import 'special.dart';
import 'store.dart';
import 'swipe_reply.dart';
import 'theme.dart';
import 'threads.dart';
import 'view_once.dart';
import 'viewed.dart';
import 'voice.dart';
import 'webhook_avatar.dart';

class ChannelView extends StatefulWidget {
  const ChannelView({super.key, required this.store});
  final GuildStore store;
  @override
  State<ChannelView> createState() => _ChannelViewState();
}

class _ChannelViewState extends State<ChannelView> {
  final text = MentionController();
  final focus = FocusNode();
  PickedFile? pending;

  /// Send [pending] as view-once (no caption); the caption typed before
  /// turning it on, to give back if it's turned off.
  bool _viewOnce = false;
  (String, List<PickedMention>)? _captionStash;

  void _setViewOnce(bool on) {
    setState(() {
      _viewOnce = on;
      if (on) {
        _captionStash = (text.text, text.mentions);
        text.clear();
      } else {
        final (t, picked) = _captionStash ?? ('', const <PickedMention>[]);
        text.setWithMentions(t, picked);
        _captionStash = null;
      }
    });
  }

  /// The rest of a share's files, staged one after another as each is sent.
  List<PickedFile> _shareQueue = [];

  /// A share for this chat (share_in.dart): its text in the box, its first
  /// file staged.
  void _takeShareDraft() {
    final d = store.shareDraft;
    if (d == null || d.group != store.group) return;
    store.shareDraft = null;
    setState(() {
      if (d.text.isNotEmpty) {
        text.text = d.text;
        text.selection = TextSelection.collapsed(offset: text.text.length);
      }
      _shareQueue = [...d.files];
      if (_shareQueue.isNotEmpty) pending = _shareQueue.removeAt(0);
    });
    if (d.files.length > 1) store.showNotice('${d.files.length} files: each is ready to send after the last.');
  }

  void _clearPending() {
    pending = null;
    _viewOnce = false;
    _captionStash = null;
  }

  /// A pasted picture (paste.dart) waits like an attached file.
  void _stagePasted(PickedFile f) {
    if (!mounted || store.editing != null) return;
    if (f.size > 100 * 1024 * 1024) {
      store.showNotice('Files over 100 MB can’t be sent on Signal.');
      return;
    }
    setState(() {
      _clearPending();
      pending = f;
    });
  }

  GuildStore get store => widget.store;

  /// The @query being typed, where its "@" is, and whom core offers for
  /// it (mention_field.dart), newest lookup wins.
  String? _mentionQuery;
  int _mentionStart = 0;
  List<Json> _candidates = const [];
  String? _candidatesFor;
  int _mentionAsk = 0;

  /// While core writes out the mentions, before the box clears, so a
  /// second tap on Send doesn't send it twice.
  bool _sending = false;

  /// "/we": the slash commands it could start, newest lookup wins.
  String? _commandQuery;
  List<Json> _commands = const [];
  int _commandAsk = 0;

  /// What the command being typed takes (its options), newest lookup wins.
  Json? _hint;
  int _hintAsk = 0;

  /// While holding the mic: time recorded, and whether letting go cancels.
  Duration? _recording;
  bool _cancelling = false;

  /// Ticks the slowmode countdown and timeout banner.
  Timer? _tick;

  /// Where the message list is, and jumps in it (jump.dart).
  final _jumps = ChatJumps();

  @override
  void initState() {
    super.initState();
    _group = store.group;
    text.addListener(_onText);
    _tick = Timer.periodic(const Duration(seconds: 1), (_) {
      final s = store.slowUntil;
      if (mounted && s != null) {
        if (!s.isAfter(DateTime.now())) store.slowUntil = null;
        setState(() {});
      }
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _syncEditing();
      if (mounted) _takeShareDraft();
    });
  }

  void _onText() {
    // "@ada" before the cursor opens member autocomplete: the query is
    // core's (mention_query_at), as is whom it offers (_lookUpMentions).
    final sel = text.selection;
    final at = sel.isValid && sel.isCollapsed ? sel.baseOffset : -1;
    final found = Pure.mentionQueryAt(text.text, at, [for (final m in text.mentions) m.toJson()]);
    if (found != null) _mentionStart = found.at;
    setState(() => _mentionQuery = found?.query);
    _lookUpMentions();
    _lookUpCommands();
    _lookUpHint();
  }

  /// Whom @[_mentionQuery] could mean here, asked of core
  /// (mention_candidates in guild_core::mention).
  void _lookUpMentions() {
    final q = _mentionQuery;
    final group = store.group;
    final key = q == null || group == null ? null : '$group\n$q';
    if (key == _candidatesFor) return;
    _candidatesFor = key;
    final ask = ++_mentionAsk;
    if (key == null) {
      if (_candidates.isNotEmpty) setState(() => _candidates = const []);
      return;
    }
    store.guild.call('mention_candidates', {'group': group, 'query': q, 'limit': 9}).then((r) {
      if (mounted && ask == _mentionAsk) setState(() => _candidates = (r as List).cast<Json>());
    }).catchError((_) {});
  }

  /// "/weather Paris …": what the command takes, for the hint above the box.
  void _lookUpHint() {
    final group = store.group;
    final ask = ++_hintAsk;
    if (group == null || store.editing != null || !RegExp(r'^/[^\s]+\s').hasMatch(text.text)) {
      if (_hint != null) setState(() => _hint = null);
      return;
    }
    _encoded().then((t) => store.guild.call('command_hint', {'group': group, 'text': t})).then((r) {
      if (mounted && ask == _hintAsk) setState(() => _hint = r as Json?);
    }).catchError((_) {});
  }

  /// Put [add] at the end of the box, first taking away the last [drop]
  /// characters (what was typed of a choice).
  void _appendToDraft(String add, {int drop = 0}) {
    var t = text.text;
    if (drop > 0 && drop <= t.length) {
      t = t.substring(0, t.length - drop);
    } else if (t.isNotEmpty && !t.endsWith(' ')) {
      t = '$t ';
    }
    t = '$t$add';
    text.value = TextEditingValue(text: t, selection: TextSelection.collapsed(offset: t.length));
    focus.requestFocus();
  }

  /// A draft that's "/" and a name (no space yet) offers the server's
  /// slash commands, and our installed apps' (in any chat, Home's too).
  void _lookUpCommands() {
    final t = text.text;
    final server = store.serverId ?? '';
    final q = store.group != null && store.editing == null && RegExp(r'^/[^\s]{0,32}$').hasMatch(t) ? t : null;
    if (q == _commandQuery) return;
    _commandQuery = q;
    final ask = ++_commandAsk;
    if (q == null) {
      if (_commands.isNotEmpty) setState(() => _commands = const []);
      return;
    }
    // Only those we may use here (a command's roles and channels).
    store.guild.call('commands', {'server': server, 'prefix': q, 'group': store.group}).then((r) {
      // Message and user commands live in Apps menus, as in Discord.
      final typed = (r as List).cast<Json>().where((c) => (c['kind'] ?? 'chat') == 'chat');
      if (mounted && ask == _commandAsk) setState(() => _commands = typed.take(25).toList());
    }).catchError((_) {});
  }

  void _pickCommand(Json c) {
    final t = '/${c['name']} ';
    text.value = TextEditingValue(text: t, selection: TextSelection.collapsed(offset: t.length));
    focus.requestFocus();
  }

  void _insertMention(Json m) {
    final end = _mentionStart + 1 + (_mentionQuery ?? '').length;
    if (m['kind'] == 'person') {
      text.insertMention(_mentionStart, end, m['name'] as String? ?? '', m['aci'] as String);
      return;
    }
    // @everyone, @here and roles go as text; core finds them there.
    final t = '@${m['name']} ';
    text.value = TextEditingValue(text: text.text.replaceRange(_mentionStart, end, t), selection: TextSelection.collapsed(offset: _mentionStart + t.length));
  }

  /// The box's text with its picked mentions as <@aci>: core encodes the
  /// picked ranges (mention_encode), so both apps send the same bytes.
  Future<String> _encoded() async {
    final t = text.text;
    final picked = text.mentions;
    if (picked.isEmpty) return t;
    return await store.guild.call('mention_encode', {'text': t, 'mentions': [for (final m in picked) m.toJson()]}) as String;
  }

  /// A message's markdown source for the box: its <@aci> back to "@Name",
  /// picked.
  (String, List<PickedMention>) _decoded(Json msg) {
    final src = msg['source'] as String? ?? '';
    if (src.isEmpty) return (msg['body'] as String? ?? '', const []);
    final names = <String, String>{
      for (final sp in ((msg['spans'] as List?) ?? []).cast<Json>())
        if (sp['mention'] != null) sp['mention'] as String: ((sp['segment'] as Json?)?['text'] as String?) ?? '',
    };
    return decodeMentions(src, (aci) {
      final name = names[aci] ?? '';
      if (name.isNotEmpty) return name;
      return '@${store.memberList.where((x) => x['aci'] == aci).firstOrNull?['name'] ?? aci}';
    });
  }

  String? _group;

  @override
  void didUpdateWidget(ChannelView old) {
    super.didUpdateWidget(old);
    _syncEditing();
    // A picked file belongs to the channel it was picked in.
    if (store.group != _group) {
      _group = store.group;
      _clearPending();
      _shareQueue = [];
      text.forgetMentions();
    }
    _takeShareDraft();
  }

  /// Follow the store's message being edited: its text goes in the
  /// composer; when the edit ends (sent, cancelled, channel switched) it's
  /// cleared.
  void _syncEditing() {
    final e = store.editing;
    final key = e == null ? null : '${e['group']}:${e['sent_at']}';
    if (key == _editingKey) return;
    _editingKey = key;
    if (e == null) {
      text.clear();
      return;
    }
    final (body, picked) = _decoded(e);
    text.setWithMentions(body, picked);
    focus.requestFocus();
  }

  @override
  void dispose() {
    _jumps.dispose();
    _tick?.cancel();
    text.removeListener(_onText);
    text.dispose();
    focus.dispose();
    super.dispose();
  }

  String? _editingKey;

  void _startEdit(Map<String, dynamic> m) {
    store.setEditing(m);
    _syncEditing();
  }

  void _cancelEdit() {
    store.setEditing(null);
    _syncEditing();
  }

  Future<void> _send() async {
    if (_sending) return;
    _sending = true;
    final String t;
    try {
      t = await _encoded();
    } catch (e) {
      store.showNotice('$e');
      return;
    } finally {
      _sending = false;
    }
    final editing = store.editing;
    if (editing != null) {
      await store.editMessage(editing, t);
      _syncEditing();
      return;
    }
    final file = pending;
    if (file != null) {
      final once = _viewOnce;
      setState(_clearPending);
      text.clear();
      once ? await store.sendViewOnce(file) : await store.sendAttachment(file, t);
      if (mounted && _shareQueue.isNotEmpty) setState(() => pending = _shareQueue.removeAt(0));
      return;
    }
    if (t.trim().isEmpty) return;
    // A command missing what it takes stays in the box, as on Discord.
    final group = store.group;
    if (t.startsWith('/') && group != null && !store.isHome) {
      try {
        final h = await store.guild.call('command_hint', {'group': group, 'text': t}) as Json?;
        if (h != null && (h['problem'] as String? ?? '').isNotEmpty) {
          store.showNotice('/${h['name']}: ${h['problem']}');
          return;
        }
      } catch (_) {}
    }
    text.clear();
    await store.send(t);
  }

  Future<void> _attach(BuildContext context) async {
    FocusManager.instance.primaryFocus?.unfocus();
    final images = await showModalBottomSheet<Object>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Padding(
            padding: const EdgeInsets.all(16),
            child: Text('Attach', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
          ),
          ListTile(
            leading: const Icon(Icons.photo_library_outlined),
            title: const Text('Photo'),
            subtitle: const Text('From your photos'),
            onTap: () => Navigator.pop(ctx, true),
          ),
          ListTile(
            leading: const Icon(Icons.attach_file_rounded),
            title: const Text('File'),
            subtitle: const Text('Any file up to 100 MB'),
            onTap: () => Navigator.pop(ctx, false),
          ),
          ListTile(
            leading: const Icon(Icons.poll_outlined),
            title: const Text('Poll'),
            subtitle: const Text('Ask a question with 2 to 10 answers'),
            onTap: () => Navigator.pop(ctx, 'poll'),
          ),
        ]),
      ),
    );
    if (images == 'poll') {
      if (context.mounted) await showCreatePoll(context, store);
      return;
    }
    if (images is! bool) return;
    try {
      final f = await NativeFiles.pick(images: images);
      if (f == null || !mounted) return;
      if (f.size > 100 * 1024 * 1024) {
        store.showNotice('Files over 100 MB can’t be sent on Signal.');
        return;
      }
      setState(() => pending = f);
    } catch (e) {
      store.showNotice('$e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final msgs = store.messages;
    final ch = store.channel!;
    final timedOut = store.isHome ? null : store.timedOutUntil;
    final request = ch['request'] == true;
    final blocked = ch['blocked'] == true;
    final mustAgree = !store.isHome && (store.tree?['must_agree'] == true || screenshotFlags.contains('must-agree'));
    final slow = store.slowUntil;
    final slowLeft = slow == null ? 0 : (slow.difference(DateTime.now()).inMilliseconds / 1000).ceil();
    final canSend = ch['can_send'] == true && timedOut == null && !request && !blocked && slowLeft <= 0;
    final editing = store.editing;
    final ready = text.text.trim().isNotEmpty || (pending != null && editing == null);
    final candidates = _mentionQuery == null ? const <Json>[] : _candidates;
    final offer = store.attachOffer;
    if (offer != null) {
      store.attachOffer = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        setState(() => pending = offer.$1);
        if (offer.$2) _setViewOnce(true);
      });
    }
    final prefill = store.prefill;
    if (prefill != null) {
      store.prefill = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        text.value = TextEditingValue(text: prefill, selection: TextSelection.collapsed(offset: prefill.length));
        focus.requestFocus();
      });
    }
    final slowmode = (ch['slowmode'] as int?) ?? 0;
    final marker = store.unreadMarker;
    final newKey = marker == null ? null : messageKey(marker);
    final dm = ch['kind'] == 'dm';
    final where = dm ? '@${ch['name']}' : (store.isHome || isCallChannel(ch['kind'] as String?) ? '${ch['name']}' : '#${ch['name']}');
    String hint;
    if (slowLeft > 0) {
      hint = 'Slowmode: wait ${Pure.shortDuration(slowLeft)}';
    } else if (ch['can_send'] != true) {
      hint = ch['joined'] != true
          ? 'You are not in this channel yet'
          : ch['kind'] == 'announcement'
              ? 'Only admins can post in this channel'
              : 'You don’t have permission to post here';
    } else if (pending != null && _viewOnce) {
      hint = 'View-once media has no caption';
    } else if (pending != null) {
      hint = 'Add a caption';
    } else {
      hint = 'Message $where${slowmode > 0 ? ' · slowmode ${Pure.shortDuration(slowmode)}' : ''}';
    }
    return Column(children: [
      if (ch['safety_changed'] == true) SafetyBanner(store: store, ch: ch),
      if (isCallChannel(ch['kind'] as String?)) VoiceJoinBar(store: store, ch: ch),
      Expanded(
        child: NotificationListener<ScrollNotification>(
          // Dragged up to the top: more history (kept here, or shared).
          onNotification: (n) {
            final byHand =
                (n is ScrollUpdateNotification && n.dragDetails != null) || (n is OverscrollNotification && n.dragDetails != null);
            if (byHand && n.metrics.extentAfter < 400) store.reachedTop();
            return false;
          },
          // The NEW line, its bar, Jump to present, and jumps to a
          // reply's original (jump.dart).
          child: JumpList(
            jumps: _jumps,
            messages: msgs,
            padding: const EdgeInsets.only(top: 12, bottom: 8),
            visit: store.visit,
            jumpTo: store.jumpTarget,
            newKey: newKey,
            // Each chat opens where it was left this run, unless it has a
            // NEW line (or a jump) to open at.
            place: store.group,
            spots: store.scrollSpots,
            reachBack: store.reachBack,
            unread: store.unreadDismissed ? null : marker,
            onMarkRead: store.dismissUnread,
            end: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              _ChannelIntro(store: store, channel: ch),
              if (store.historyState != null) HistoryPagingRow(asking: store.historyState == 'asking'),
            ]),
            row: (context, idx) {
              final m = msgs[idx];
              // Core groups (DESIGN.md, The message view); the NEW line breaks it.
              final grouped = m['grouped'] == true && messageKey(m) != newKey;
              // Swipe left to reply, as in Discord; the actions sheet's Reply otherwise.
              final tile = SwipeToReply(
                enabled: canSend && m['deleted'] != true && m['ephemeral'] != true && m['call'] == null && m['sending'] == null,
                onReply: () {
                  store.setReply(m);
                  focus.requestFocus();
                },
                child: MessageTile(
                    store: store, msg: m, grouped: grouped, onEdit: _startEdit, onQuote: (q) => _jumps.toOriginal(q, reachBack: store.reachBack)),
              );
              if (m['imported'] != true) return tile;
              // History shared with us when we joined (by an admin's client, or
              // by our own phone for a newly linked device): dimmed, with
              // one divider where it ends and our own history starts.
              final newer = idx + 1 < msgs.length ? msgs[idx + 1] : null;
              final last = newer == null || newer['imported'] != true;
              return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Opacity(opacity: 0.62, child: tile),
                if (last) const ImportedDivider(),
              ]);
            },
          ),
        ),
      ),
      if (store.typing.isNotEmpty)
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 4),
          child: Row(children: [
            const _Dots(),
            const SizedBox(width: 6),
            Flexible(
              child: EmojiText(Pure.typingLine(store.typing),
                  store: store,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 12, color: Palette.text, fontWeight: FontWeight.w600)),
            ),
          ]),
        ),
      if (blocked)
        BlockedBar(store: store, ch: ch)
      else if (request)
        RequestBar(store: store, ch: ch)
      else if (mustAgree)
        AgreeBar(store: store)
      else if (!store.isHome && store.tree?['must_onboard'] == true)
        OnboardBar(store: store)
      else if (timedOut != null)
        _HoldBar(
          icon: Icons.timer_off_outlined,
          text: 'You’re timed out until ${Pure.whenLabel(timedOut.millisecondsSinceEpoch)}. You can read, but not post or react.',
        )
      else ...[
        if (editing != null)
          Container(
            color: Palette.sidebar,
            padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
            child: Row(children: [
              Icon(Icons.edit_rounded, size: 16, color: Palette.blurple),
              const SizedBox(width: 8),
              Expanded(child: Text('Editing message', style: TextStyle(color: Palette.muted))),
              IconButton(tooltip: 'Cancel edit', icon: const Icon(Icons.close, size: 18), onPressed: _cancelEdit),
            ]),
          ),
        if (pending != null && editing == null)
          PendingAttachment(
            file: pending!,
            onRemove: () => setState(_clearPending),
            viewOnce: _viewOnce,
            onViewOnce: viewOnceExtOf(pending!) != null ? _setViewOnce : null,
          ),
        if (store.replyTo != null)
          Container(
            color: Palette.sidebar,
            padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
            child: Row(children: [
              Expanded(
                child: Row(children: [
                  Text('Replying to ', style: TextStyle(color: Palette.muted)),
                  Flexible(
                    child: EmojiText(replyName(store.replyTo!),
                        store: store, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w700)),
                  ),
                ]),
              ),
              IconButton(icon: const Icon(Icons.close, size: 18), onPressed: () => store.setReply(null)),
            ]),
          ),
        if (_commands.isNotEmpty && _commandQuery != null && candidates.isEmpty)
          CommandSuggestions(store: store, typed: _commandQuery!, commands: _commands, onPick: _pickCommand),
        if (_hint != null && _commandQuery == null && candidates.isEmpty)
          CommandOptionsHint(
            hint: _hint!,
            onAdd: (name) => _appendToDraft('$name: '),
            onChoice: (c) => _appendToDraft('$c ', drop: (_hint!['typed'] as String? ?? '').length),
          ),
        if (candidates.isNotEmpty)
          Container(
            constraints: const BoxConstraints(maxHeight: 240),
            decoration: BoxDecoration(color: Palette.sidebar, border: Border(top: BorderSide(color: Palette.rail))),
            // The tiles' ink paints on this, above the box's colour.
            child: Material(
              type: MaterialType.transparency,
              child: ListView(shrinkWrap: true, padding: const EdgeInsets.symmetric(vertical: 4), children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 6, 16, 2),
                  child: Text('MEMBERS MATCHING @${_mentionQuery!.toUpperCase()}',
                      style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w700, color: Palette.muted)),
                ),
                for (final m in candidates)
                  ListTile(
                    dense: true,
                    visualDensity: VisualDensity.compact,
                    leading: m['kind'] != 'person'
                        ? CircleAvatar(
                            radius: 14,
                            backgroundColor: Palette.rail,
                            child: Icon(m['kind'] == 'role' ? Icons.shield_rounded : Icons.alternate_email_rounded,
                                size: 16, color: roleColor(m['color']) ?? Palette.blurple),
                          )
                        : PersonAvatar(store: store, name: m['name'] as String? ?? '', seed: m['aci'] as String, radius: 14),
                    title: EmojiText(m['kind'] != 'person' ? '@${m['name']}' : m['name'] as String? ?? '',
                        store: store, style: TextStyle(fontWeight: FontWeight.w600, color: roleColor(m['color']) ?? Palette.header)),
                    trailing: (m['detail'] as String? ?? '').isNotEmpty
                        ? EmojiText(m['detail'] as String, store: store, style: TextStyle(fontSize: 12, color: Palette.muted))
                        : null,
                    onTap: () => _insertMention(m),
                  ),
              ]),
            ),
          ),
        SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(8, 4, 8, 8),
            child: Row(children: [
              if (editing == null && _recording == null)
                IconButton(
                  tooltip: 'Attach a file or start a poll',
                  onPressed: canSend ? () => _attach(context) : null,
                  icon: Icon(Icons.add_circle_rounded, color: Palette.muted),
                ),
              if (_recording == null)
                IconButton(
                  tooltip: 'Emoji',
                  onPressed: canSend ? () => _pickEmoji(context) : null,
                  icon: Icon(Icons.emoji_emotions_outlined, color: Palette.muted),
                ),
              if (editing == null && _recording == null && pending == null)
                IconButton(
                  tooltip: 'GIFs',
                  visualDensity: VisualDensity.compact,
                  onPressed: canSend ? () => showGifPicker(context, store) : null,
                  icon: Icon(Icons.gif_box_outlined, color: Palette.muted),
                ),
              Expanded(
                child: _recording != null
                    ? _RecordingBar(elapsed: _recording!, cancelling: _cancelling)
                    : Actions(
                        // Pictures pasted or from the keyboard wait above it like
                        // an attached file (paste.dart).
                        actions: {if (canSend && editing == null) PasteTextIntent: PastePictureAction(_stagePasted)},
                        child: TextField(
                          controller: text,
                          focusNode: focus,
                          enabled: canSend || editing != null,
                          contentInsertionConfiguration:
                              canSend && editing == null ? keyboardPictures(_stagePasted, failed: store.showNotice) : null,
                          contextMenuBuilder: (context, state) =>
                              pasteMenu(context, state, onPicture: canSend && editing == null ? _stagePasted : null, failed: store.showNotice),
                          // View-once media goes without a caption.
                          readOnly: pending != null && _viewOnce && editing == null,
                          minLines: 1,
                          maxLines: 5,
                          textInputAction: TextInputAction.send,
                          onSubmitted: (_) => _send(),
                          onChanged: (_) => store.typed(),
                          decoration: InputDecoration(
                            isDense: true,
                            fillColor: Palette.input,
                            contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                            hintText: hint,
                            prefixIcon: slowLeft > 0 ? Icon(Icons.hourglass_top_rounded, size: 18, color: Palette.muted) : null,
                            hintStyle: TextStyle(color: Palette.muted),
                            border: fieldBorder(22),
                            enabledBorder: fieldBorder(22),
                            focusedBorder: fieldBorder(22),
                          ),
                        ),
                      ),
              ),
              if (ready || editing != null)
                IconButton(
                  tooltip: editing != null ? 'Save edit' : 'Send',
                  onPressed: (canSend || editing != null) && ready ? _send : null,
                  icon: Icon(editing != null ? Icons.check_circle_rounded : Icons.send_rounded,
                      color: (canSend || editing != null) && ready ? Palette.blurple : Palette.muted),
                )
              else
                MicButton(
                  store: store,
                  enabled: canSend,
                  onState: (elapsed, cancelling) => setState(() {
                    _recording = elapsed;
                    _cancelling = cancelling;
                  }),
                ),
            ]),
          ),
        ),
      ],
    ]);
  }

  Future<void> _pickEmoji(BuildContext context) async {
    final e = await showEmojiPicker(context, store, allowStickers: true);
    if (e == null) return;
    // Standard emoji go in as the character itself; custom ones as :name:.
    final picked = e.insertText;
    final sel = text.selection;
    final at = sel.isValid ? sel.start : text.text.length;
    final t = text.text.replaceRange(at, sel.isValid ? sel.end : at, '$picked ');
    text.value = TextEditingValue(text: t, selection: TextSelection.collapsed(offset: at + picked.length + 1));
  }
}

class _ChannelIntro extends StatelessWidget {
  const _ChannelIntro({required this.store, required this.channel});
  final GuildStore store;
  final Map<String, dynamic> channel;
  @override
  Widget build(BuildContext context) {
    final locked = channel['locked'] == true;
    final voice = isCallChannel(channel['kind'] as String?);
    if (channel['kind'] == 'dm' || channel['kind'] == 'group') {
      final dm = channel['kind'] == 'dm';
      final name = channel['name'] as String? ?? '';
      return Padding(
        padding: const EdgeInsets.fromLTRB(16, 24, 16, 16),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          channel['note_to_self'] == true
              ? const NoteToSelfAvatar(radius: 30)
              : dm
              ? PersonAvatar(store: store, name: name, seed: channel['peer'] as String? ?? name, radius: 30)
              : CircleAvatar(
                  radius: 30, backgroundColor: Palette.input, child: Icon(Icons.group_rounded, size: 34, color: Palette.header)),
          const SizedBox(height: 12),
          EmojiText(name, store: store, style: TextStyle(fontSize: 24, fontWeight: FontWeight.w800, color: Palette.header)),
          const SizedBox(height: 4),
          EmojiText(
            dm
                ? 'This is the beginning of your direct messages with $name, end-to-end encrypted by Signal.'
                : 'A Signal group outside any server.',
            store: store,
            style: TextStyle(color: Palette.muted),
          ),
          // Signal's "Member of …" (or none in common).
          if (dm && channel['peer'] is String && channel['peer'] != store.me) ...[
            const SizedBox(height: 6),
            InCommonView(
                key: ValueKey('in-common-${channel['peer']}'),
                call: store.guild.call,
                aci: channel['peer'] as String,
                me: store.me,
                look: InCommonLook.memberOf,
                request: channel['request'] == true,
                onOpen: (group, server) => openInCommon(store, group, server)),
          ],
        ]),
      );
    }
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 24, 16, 16),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        CircleAvatar(
          radius: 30,
          backgroundColor: Palette.input,
          child: Icon(voice ? Icons.volume_up_rounded : (locked ? Icons.lock_rounded : Icons.tag), size: 34, color: Palette.header),
        ),
        const SizedBox(height: 12),
        EmojiText('Welcome to ${voice ? '' : '#'}${channel['name']}!',
            store: store, style: TextStyle(fontSize: 24, fontWeight: FontWeight.w800, color: Palette.header)),
        const SizedBox(height: 4),
        Text(
          voice
              ? 'This is the start of ${channel['name']}’s chat. It is an ordinary Signal group underneath; '
                  'desktop users can also join its call.'
              : locked
                  ? 'This channel is role-gated: its Signal group only contains people with access.'
                  : 'This is the start of the #${channel['name']} channel. It is an ordinary Signal group underneath.',
          style: TextStyle(color: Palette.muted),
        ),
      ]),
    );
  }
}

class _Dots extends StatefulWidget {
  const _Dots();
  @override
  State<_Dots> createState() => _DotsState();
}

class _DotsState extends State<_Dots> with SingleTickerProviderStateMixin {
  late final AnimationController c = AnimationController(vsync: this, duration: const Duration(milliseconds: 900))..repeat();
  @override
  void dispose() {
    c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
        animation: c,
        builder: (_, __) => Row(
          children: List.generate(3, (i) {
            final t = ((c.value * 3 - i) % 3);
            final o = t < 1 ? 1.0 : 0.35;
            return Container(
              margin: const EdgeInsets.only(right: 2),
              width: 5,
              height: 5,
              decoration: BoxDecoration(color: Palette.text.withValues(alpha: o), shape: BoxShape.circle),
            );
          }),
        ),
      );
}

/// A custom emoji or sticker image from a server sticker pack.
class PackImage extends StatelessWidget {
  const PackImage(
      {super.key,
      required this.store,
      required this.packId,
      required this.packKey,
      required this.stickerId,
      required this.size,
      this.fallback});
  final GuildStore store;
  final String packId;
  final String packKey;
  final int stickerId;
  final double size;
  final String? fallback;

  factory PackImage.segment(GuildStore store, Map<String, dynamic> seg, double size) => PackImage(
        store: store,
        packId: seg['pack_id'] as String,
        packKey: seg['pack_key'] as String,
        stickerId: seg['sticker_id'] as int,
        size: size,
        fallback: seg['fallback'] as String?,
      );

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<Uint8List?>(
      future: store.image(packId, packKey, stickerId),
      builder: (context, snap) {
        final b = snap.data;
        if (b == null) {
          // Blank while loading; if the image can't be had, the standard
          // emoji it falls back to (as Twemoji, like everything else).
          final failed = snap.connectionState == ConnectionState.done && fallback != null && fallback!.isNotEmpty;
          return SizedBox(
            width: size,
            height: size,
            child: failed ? Center(child: EmojiGlyph(fallback!, store: store, size: size * 0.8)) : null,
          );
        }
        final px = (size * MediaQuery.devicePixelRatioOf(context)).ceil();
        // Animated emoji (APNG / WebP) play, unless the system asks for
        // less motion: then their first frame. Decoded to fit the size
        // drawn, never stretched (DESIGN.md, Stickers).
        if (MediaQuery.disableAnimationsOf(context)) return _Still(bytes: b, size: size, px: px);
        return Image(
            image: ResizeImage(MemoryImage(b), width: px, height: px, policy: ResizeImagePolicy.fit),
            width: size,
            height: size,
            fit: BoxFit.contain,
            gaplessPlayback: true,
            filterQuality: FilterQuality.medium);
      },
    );
  }
}

/// Beside the name on a message posted through a webhook.
class AppTag extends StatelessWidget {
  const AppTag({super.key});
  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 1),
        decoration: BoxDecoration(color: Palette.accent, borderRadius: BorderRadius.circular(4)),
        child: Text('APP', style: TextStyle(fontSize: 10, fontWeight: FontWeight.w800, color: Palette.onAccent, height: 1.2)),
      );
}

/// Between history shared with us on joining and what came after.
class ImportedDivider extends StatelessWidget {
  const ImportedDivider({super.key});
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 10, 16, 10),
        child: Row(children: [
          Expanded(child: Divider(color: Palette.divider)),
          const SizedBox(width: 8),
          Icon(Icons.history_rounded, size: 14, color: Palette.muted),
          const SizedBox(width: 4),
          Flexible(
            flex: 4,
            child: Text('Earlier messages, shared from before you joined',
                textAlign: TextAlign.center, style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: Palette.muted)),
          ),
          const SizedBox(width: 8),
          Expanded(child: Divider(color: Palette.divider)),
        ]),
      );
}

/// An image's first frame only.
class _Still extends StatefulWidget {
  const _Still({required this.bytes, required this.size, required this.px});
  final Uint8List bytes;
  final double size;
  final int px;
  @override
  State<_Still> createState() => _StillState();
}

class _StillState extends State<_Still> {
  ui.Image? image;

  @override
  void initState() {
    super.initState();
    ui.instantiateImageCodec(widget.bytes, targetWidth: widget.px).then((c) async {
      final f = await c.getNextFrame();
      c.dispose();
      if (mounted) {
        setState(() => image = f.image);
      } else {
        f.image.dispose();
      }
    }).catchError((_) {});
  }

  @override
  void dispose() {
    image?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      SizedBox(width: widget.size, height: widget.size, child: image == null ? null : RawImage(image: image, fit: BoxFit.contain));
}

/// A call, as Signal shows it in the chat: a centred line with a phone
/// (or camera) icon, what happened, and when; a group call someone started
/// has Join ([onJoin]).
class CallLine extends StatelessWidget {
  const CallLine({super.key, required this.call, required this.sentAt, this.onJoin});
  final Json call;
  final int sentAt;
  final VoidCallback? onJoin;

  /// The wording from core, without its leading 📞 (the icon stands in for it).
  static String wording(Json call) {
    final t = (call['text'] as String? ?? '').trim();
    return t.startsWith('📞') ? t.substring('📞'.length).trimLeft() : t;
  }

  @override
  Widget build(BuildContext context) {
    final state = call['state'] as String? ?? '';
    final video = call['video'] == true;
    final color = switch (state) {
      'missed' => Palette.danger,
      'ringing' => Palette.blurple,
      _ => Palette.muted,
    };
    final icon = switch ((video, state)) {
      (true, 'missed') => Icons.videocam_off_rounded,
      (true, _) => Icons.videocam_rounded,
      (false, 'missed') => Icons.phone_missed_rounded,
      (false, 'ringing') => Icons.phone_in_talk_rounded,
      (false, _) when call['outgoing'] == true => Icons.phone_forwarded_rounded,
      _ => Icons.call_rounded,
    };
    final text = wording(call);
    final join = state == 'started' ? onJoin : null;
    return Semantics(
      container: true,
      label: '$text, ${Pure.whenLabel(sentAt)}',
      excludeSemantics: join == null,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
        child: Center(
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
            decoration: BoxDecoration(
              color: Palette.sidebar,
              borderRadius: BorderRadius.circular(18),
              border: Border.all(color: state == 'ringing' || state == 'missed' ? color.withValues(alpha: 0.45) : Palette.divider),
            ),
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              Row(mainAxisSize: MainAxisSize.min, children: [
                Icon(icon, size: 18, color: color),
                const SizedBox(width: 8),
                Flexible(
                  child: Text.rich(
                    TextSpan(text: text),
                    textAlign: TextAlign.center,
                    style: TextStyle(color: color, fontSize: 14.5, fontWeight: FontWeight.w500),
                  ),
                ),
              ]),
              const SizedBox(height: 2),
              Text(Pure.whenLabel(sentAt), style: TextStyle(color: Palette.muted, fontSize: 11.5)),
              if (join != null) ...[
                const SizedBox(height: 6),
                FilledButton.icon(
                  style: FilledButton.styleFrom(
                    backgroundColor: Palette.green,
                    visualDensity: VisualDensity.compact,
                    padding: const EdgeInsets.symmetric(horizontal: 16),
                  ),
                  onPressed: join,
                  icon: const Icon(Icons.call_rounded, size: 17),
                  label: const Text('Join'),
                ),
              ],
            ]),
          ),
        ),
      ),
    );
  }
}

class MessageTile extends StatelessWidget {
  const MessageTile(
      {super.key,
      required this.store,
      required this.msg,
      required this.grouped,
      this.onEdit,
      this.compact = false,
      this.inThread = false,
      this.onReply,
      this.onQuote});
  final GuildStore store;
  final Map<String, dynamic> msg;
  final bool grouped;

  /// A tap on the quote of what this replies to: go to the original.
  final void Function(Json quote)? onQuote;

  /// In a list of pins: no menu, no pin marks.
  final bool compact;

  /// On a thread's screen: no thread chip or Create thread.
  final bool inThread;

  /// Reply somewhere other than the channel composer (a thread's).
  final void Function(Json msg)? onReply;

  /// Starts editing this message in the composer (our own messages).
  final void Function(Map<String, dynamic>)? onEdit;

  @override
  Widget build(BuildContext context) {
    // A call's line: no header, actions, reactions or edits.
    final call = msg['call'];
    if (call is Json) {
      final group = msg['group'] as String? ?? store.group;
      return CallLine(
        call: call,
        sentAt: msg['sent_at'] as int? ?? 0,
        onJoin:
            compact || group == null ? null : () => joinGroupCall(context, store, group, store.channel?['name'] as String? ?? 'Group call'),
      );
    }
    // Screenshots: open this message's actions once.
    if (!compact && !inThread && store.actionsFor != null && store.actionsFor == msg['sent_at']) {
      store.actionsFor = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (context.mounted) _actions(context);
      });
    }
    // Posted through a webhook: its name (with an APP tag), not its host's.
    final webhook = msg['webhook'] as String?;
    final name = webhook ?? msg['author_name'] as String;
    final color = webhook != null ? null : roleColor(msg['author_color']);
    final spans = spansOf(msg);
    final quote = msg['quote'] as Map<String, dynamic>?;
    final sticker = msg['sticker'] as Map<String, dynamic>?;
    final reactions = ((msg['reactions'] as List?) ?? []).cast<Map<String, dynamic>>();
    final deleted = msg['deleted'] == true;
    final viewOnce = msg['view_once'] == true;
    final poll = msg['poll'] as Json?;
    final files = deleted || viewOnce ? const <Map<String, dynamic>>[] : store.attachmentsOf(msg);
    final previews = deleted ? const <Json>[] : ((msg['previews'] as List?) ?? []).cast<Json>();
    final mentionsMe = msg['mentions_me'] == true && !deleted;
    // Ours, on its way: it shows at once, faded, its files with progress
    // (sending.dart; DESIGN.md, Sending files).
    final sending = msg['sending'] is Map;
    final sendingActions = sending ? store.sendingActions(msg) : const SendingActions();
    // Nothing but a few emoji: core says, and they're drawn big (Discord's).
    final onlyEmoji = msg['jumbo'] == true;
    final actions = messageActions(msg);

    void openMember(String aci) {
      final m = store.isHome ? null : store.memberList.where((x) => x['aci'] == aci).firstOrNull;
      if (m != null) {
        showMemberSheet(context, store, m);
      } else {
        showProfile(context, store, aci);
      }
    }

    void openProfile(String aci) => openMember(aci);

    final content = <Widget>[
      if (msg['crosspost'] is String && !deleted) CrosspostLine(store: store, source: msg['crosspost'] as String),
      // A shared contact, payment, gift badge, story reply or reaction (special.dart).
      if (specialOf(msg) case final s?) SpecialPart(store: store, special: s),
      if (deleted)
        Text('This message was deleted.', style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic))
      else if (viewOnce)
        Padding(padding: const EdgeInsets.only(top: 2), child: ViewOnceBubble(store: store, msg: msg))
      else if (poll != null)
        PollCard(store: store, msg: msg)
      // An activity's start line shows as its card.
      else if (msg['activity'] is Map)
        ActivityCard(a: (msg['activity'] as Map).cast<String, dynamic>())
      else if (spans.isNotEmpty && msg['flagged'] == true)
        FlaggedCover(
          child: MessageText(
              store: store,
              spans: spans,
              size: onlyEmoji ? 48 : 22,
              edited: msg['edited'] == true,
              onMention: openMember,
              groupMentions: ((msg['group_mentions'] as List?) ?? const []).cast<Json>()),
        )
      else if (spans.isNotEmpty)
        SendingFade(
          sending: sending,
          child: MessageText(
              store: store,
              spans: spans,
              size: onlyEmoji ? 48 : 22,
              edited: msg['edited'] == true,
              onMention: openMember,
              groupMentions: ((msg['group_mentions'] as List?) ?? const []).cast<Json>()),
        ),
      for (final a in files) SendingOver(msg: msg, actions: sendingActions, child: AttachmentView(store: store, a: a, msg: msg)),
      // Ours, opened or played: "Viewed" / "Played by Ada" (viewed.dart).
      if (viewedOf(msg) case final v? when !deleted) ViewedMark(viewed: v),
      if (sending && files.isEmpty) SendingLine(msg: msg, actions: sendingActions),
      for (final p in previews) LinkPreviewCard(store: store, p: p),
      if (((msg['buttons'] as List?) ?? const []).isNotEmpty && !deleted) BotButtons(store: store, msg: msg),
      if (msg['ephemeral'] == true) EphemeralNote(store: store, msg: msg),
      if (msg['thread'] != null && !inThread && !deleted) ThreadChip(store: store, thread: msg['thread'] as Json),
      if (sticker != null)
        Padding(
          padding: const EdgeInsets.only(top: 4),
          // Faded while it goes, as a text; a failure gets the line below.
          child: SendingFade(sending: sending, child: ChatSticker(store: store, sticker: sticker)),
        ),
      if (reactions.isNotEmpty)
        Padding(
          padding: const EdgeInsets.only(top: 6),
          child: Wrap(spacing: 6, runSpacing: 6, children: [
            for (final r in reactions) ReactionChip(store: store, msg: msg, r: r),
          ]),
        ),
    ];

    // Double-tap: the quick reaction (the actions sheet's first), or ours
    // taken back, where reacting is allowed (as the sheet decides).
    final canQuickReact = !compact && actions.canReact;
    void quickReact() {
      final quick = quickReactionsOf(store).emoji.first;
      final mine = reactions.any((r) => r['me'] == true && (r['emoji'] as Map?)?['t'] == 'unicode' && (r['emoji'] as Map?)?['v'] == quick);
      store.react(msg, {'t': 'unicode', 'v': quick}, !mine);
    }

    final expiresIn = msg['expires_in'] as int?;
    final meta = <Widget>[
      if (msg['pinned'] == true && !compact)
        Padding(
          padding: const EdgeInsets.only(left: 6),
          child: Tooltip(message: 'Pinned', child: Icon(Icons.push_pin_rounded, size: 13, color: Palette.muted)),
        ),
      if (expiresIn != null && !deleted)
        Padding(
            padding: const EdgeInsets.only(left: 6), child: ExpiryCountdown(expiresIn: expiresIn, expiresAt: msg['expires_at'] as int?)),
    ];

    return Container(
      decoration: mentionsMe
          ? BoxDecoration(
              color: Palette.mentionBar.withAlpha(0x1A),
              border: Border(left: BorderSide(color: Palette.mentionBar, width: 2)),
            )
          : null,
      child: InkWell(
        onLongPress: deleted || compact || sending || msg['ephemeral'] == true ? null : () => _actions(context),
        child: DoubleTapToReact(onDoubleTap: canQuickReact ? quickReact : null, child: Padding(
          padding: EdgeInsets.fromLTRB(mentionsMe ? 14 : 16, grouped ? 2 : 14, 16, 2),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            if (quote != null)
              GestureDetector(
                key: const ValueKey('quote'),
                behavior: HitTestBehavior.opaque,
                onTap: onQuote == null ? null : () => onQuote!(quote),
                child: Padding(
                  padding: const EdgeInsets.only(left: 20, bottom: 4),
                  child: Row(children: [
                    Container(
                      width: 30,
                      height: 12,
                      margin: const EdgeInsets.only(top: 6, right: 6),
                      decoration: BoxDecoration(
                        border: Border(left: BorderSide(color: Palette.divider, width: 2), top: BorderSide(color: Palette.divider, width: 2)),
                        borderRadius: const BorderRadius.only(topLeft: Radius.circular(6)),
                      ),
                    ),
                    EmojiText('@${quote['author_name']} ',
                        store: store, style: TextStyle(fontSize: 13, fontWeight: FontWeight.w600, color: Palette.muted)),
                    Expanded(
                      child: EmojiText(quote['text'] as String? ?? '',
                          store: store,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: 13, color: Palette.muted)),
                    ),
                  ]),
                ),
              ),
            Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              SizedBox(
                width: 44,
                child: grouped
                    ? (meta.isEmpty
                        ? null
                        : Padding(
                            padding: const EdgeInsets.only(top: 4),
                            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: meta),
                          ))
                    : webhook != null
                        ? GestureDetector(
                            key: const ValueKey('webhook-avatar'),
                            onTap: () => showWebhookCard(context, store, msg, onViewHost: openProfile),
                            child: WebhookAvatar(store: store, name: name, picture: msg['webhook_avatar'] as Json?, radius: 20),
                          )
                        : GestureDetector(
                            onTap: () => openProfile(msg['author'] as String),
                            // Their own avatar, coloured by account (core's avatar_index), as
                            // Discord's; the role colour is the name's.
                            child: PersonAvatar(store: store, name: name, seed: msg['author'] as String, radius: 20),
                          ),
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  if (!grouped)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 2),
                      child: Row(children: [
                        Flexible(
                          child: GestureDetector(
                            onTap: webhook != null
                                ? () => showWebhookCard(context, store, msg, onViewHost: openProfile)
                                : () => openProfile(msg['author'] as String),
                            child: EmojiText(name,
                                store: store,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(fontWeight: FontWeight.w700, fontSize: 15.5, color: color ?? Palette.header)),
                          ),
                        ),
                        if (webhook != null) const Padding(padding: EdgeInsets.only(left: 6), child: AppTag()),
                        const SizedBox(width: 8),
                        Text(Pure.whenLabel(msg['sent_at'] as int), style: TextStyle(fontSize: 11.5, color: Palette.muted)),
                        ...meta,
                      ]),
                    ),
                  ...content,
                ]),
              ),
            ]),
          ]),
        )),
      ),
    );
  }

  Future<void> _actions(BuildContext context) async {
    // Don't let the composer grab focus (and the keyboard) when the sheet closes.
    FocusManager.instance.primaryFocus?.unfocus();
    // What we may do to it is core's (DESIGN.md, The message view).
    final actions = messageActions(msg);
    final canDelete = actions.canDelete;
    final pinned = msg['pinned'] == true;
    // Overrides (or a timeout) can take reacting away here.
    final canReact = actions.canReact;
    if (!context.mounted) return;
    // Super reactions (Discord's burst) are for server channels.
    final canBurst = canReact && !store.isHome;
    var burst = screenshotFlags.contains('super');
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setSheet) => SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 12, 12, 8),
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              if (canBurst)
                Padding(
                  padding: const EdgeInsets.only(bottom: 10),
                  child: Row(children: [
                    Expanded(
                      child: Text(burst ? 'Super reaction: it glows for everyone' : 'React',
                          style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: Palette.muted)),
                    ),
                    FilterChip(
                      avatar: Icon(Icons.auto_awesome_rounded, size: 16, color: burst ? superGlow : Palette.muted),
                      label: const Text('Super'),
                      selected: burst,
                      showCheckmark: false,
                      selectedColor: superGlow.withValues(alpha: 0.22),
                      side: BorderSide(color: burst ? superGlow : Palette.divider),
                      onSelected: (v) => setSheet(() => burst = v),
                    ),
                  ]),
                ),
              if (canReact)
                // Signal's six and its "more": 40 each, to fit a 320 wide phone.
                Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
                  for (final e in quickReactionsOf(store).emoji)
                    InkWell(
                      borderRadius: BorderRadius.circular(24),
                      onTap: () {
                        Navigator.pop(ctx);
                        store.react(msg, {'t': 'unicode', 'v': e}, true, burst: burst);
                      },
                      child: Container(
                        decoration: burst
                            ? BoxDecoration(
                                shape: BoxShape.circle, boxShadow: [BoxShadow(color: superGlow.withValues(alpha: 0.55), blurRadius: 10)])
                            : null,
                        child: CircleAvatar(
                          radius: 20,
                          backgroundColor: burst ? const Color(0xFF3B2F4A) : Palette.rail,
                          child: EmojiGlyph(e, store: store, size: 24),
                        ),
                      ),
                    ),
                  InkWell(
                    borderRadius: BorderRadius.circular(24),
                    onTap: () async {
                      Navigator.pop(ctx);
                      final picked = await showEmojiPicker(context, store, forReaction: true);
                      if (picked != null) store.react(msg, picked.reaction, true, burst: burst);
                    },
                    child: CircleAvatar(
                        radius: 20,
                        backgroundColor: Palette.rail,
                        child: Icon(Icons.add_reaction_outlined, color: Palette.muted, size: 22)),
                  ),
                ]),
              if (store.emoji.isNotEmpty && canReact) ...[
                Padding(
                  padding: const EdgeInsets.fromLTRB(4, 14, 4, 6),
                  child: Text('SERVER EMOJI', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                ),
                Wrap(spacing: 8, runSpacing: 8, children: [
                  for (final e in store.emoji)
                    Tooltip(
                      message: ':${e['name']}:',
                      child: InkWell(
                        borderRadius: BorderRadius.circular(10),
                        onTap: () {
                          Navigator.pop(ctx);
                          store.react(msg, {'t': 'custom', 'v': e['name']}, true, burst: burst);
                        },
                        child: Container(
                          padding: const EdgeInsets.all(6),
                          decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(10)),
                          child: PackImage.segment(store, e, 32),
                        ),
                      ),
                    ),
                ]),
              ],
              const SizedBox(height: 12),
              const Divider(),
              ListTile(
                leading: const Icon(Icons.reply_rounded),
                title: const Text('Reply'),
                onTap: () {
                  Navigator.pop(ctx);
                  onReply != null ? onReply!(msg) : store.setReply(msg);
                },
              ),
              if (!store.isHome && msg['deleted'] != true && store.channel?['can_send'] == true)
                AppsTiles(store: store, kind: 'message', onUse: (name) {
                  Navigator.pop(ctx);
                  store.useOnMessage(msg, name);
                }),
              if (actions.canThread && !inThread)
                ListTile(
                  leading: const Icon(Icons.forum_outlined),
                  title: const Text('Create thread'),
                  onTap: () {
                    Navigator.pop(ctx);
                    startThread(context, store, msg);
                  },
                ),
              if (gifAttachmentIndex(msg) != null && msg['view_once'] != true && msg['deleted'] != true)
                ListTile(
                  leading: const Icon(Icons.star_outline_rounded),
                  title: const Text('Save to favourites'),
                  subtitle: const Text('Send it again from the GIF button'),
                  onTap: () {
                    Navigator.pop(ctx);
                    saveGif(store, msg);
                  },
                ),
              if (msg['view_once'] != true && msg['poll'] == null && msg['sticker'] == null)
                ListTile(
                  leading: const Icon(Icons.copy_rounded),
                  title: const Text('Copy text'),
                  onTap: () {
                    Clipboard.setData(ClipboardData(text: msg['body'] as String? ?? ''));
                    Navigator.pop(ctx);
                  },
                ),
              if (actions.canPin)
                ListTile(
                  leading: Icon(pinned ? Icons.push_pin_outlined : Icons.push_pin_rounded),
                  title: Text(pinned ? 'Unpin message' : 'Pin message'),
                  subtitle: pinned ? null : const Text('For everyone in this chat'),
                  onTap: () {
                    Navigator.pop(ctx);
                    store.pin(msg, !pinned);
                  },
                ),
              if (actions.canEdit && onEdit != null)
                ListTile(
                  leading: const Icon(Icons.edit_rounded),
                  title: const Text('Edit message'),
                  onTap: () {
                    Navigator.pop(ctx);
                    onEdit!(msg);
                  },
                ),
              for (final a in store.attachmentsOf(msg))
                ListTile(
                  leading: const Icon(Icons.ios_share_rounded),
                  title: Text('Share ${attachmentName(a)}', maxLines: 1, overflow: TextOverflow.ellipsis),
                  onTap: () {
                    Navigator.pop(ctx);
                    store.openAttachment(a, share: true);
                  },
                ),
              if (actions.canReport) reportMessageTile(context, ctx, store, msg),
              if (canDelete)
                ListTile(
                  leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
                  title: Text('Delete for everyone', style: TextStyle(color: Palette.danger)),
                  subtitle: msg['is_me'] == true ? null : const Text('As an admin of this Signal group'),
                  onTap: () async {
                    Navigator.pop(ctx);
                    // Ours or, as an admin, someone else's: asked of core
                    // either way, as Signal and Discord ask.
                    final ask = Pure.deleteMessageConfirm(msg['author_name'] as String? ?? '', msg['is_me'] == true);
                    if (!await confirmAsk(context, store, ask)) return;
                    store.deleteMessage(msg);
                  },
                ),
            ]),
          ),
        ),
      ),
    );
  }
}

/// The colour super reactions glow in.
const superGlow = Color(0xFFFF73FA);

class ReactionChip extends StatefulWidget {
  const ReactionChip({super.key, required this.store, required this.msg, required this.r});
  final GuildStore store;
  final Map<String, dynamic> msg;
  final Map<String, dynamic> r;
  @override
  State<ReactionChip> createState() => _ReactionChipState();
}

class _ReactionChipState extends State<ReactionChip> with SingleTickerProviderStateMixin {
  // A super reaction's arrival: one short pulse of its glow.
  late final AnimationController pulse = AnimationController(vsync: this, duration: const Duration(milliseconds: 900));
  int _bursts = 0;

  int get bursts => (widget.r['burst_count'] as int?) ?? 0;

  @override
  void initState() {
    super.initState();
    _bursts = bursts;
    if (_bursts > 0) WidgetsBinding.instance.addPostFrameCallback((_) => _play());
  }

  @override
  void didUpdateWidget(ReactionChip old) {
    super.didUpdateWidget(old);
    if (bursts > _bursts) _play();
    _bursts = bursts;
  }

  void _play() {
    if (!mounted || MediaQuery.disableAnimationsOf(context)) return;
    pulse.forward(from: 0);
  }

  @override
  void dispose() {
    pulse.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final r = widget.r;
    final me = r['me'] == true || r['me_burst'] == true;
    final custom = r['custom'] as Map<String, dynamic>?;
    final users = ((r['users'] as List?) ?? []).cast<String>();
    final burstUsers = ((r['burst_users'] as List?) ?? []).cast<String>();
    final glow = bursts > 0;
    final still = MediaQuery.disableAnimationsOf(context);
    final everyone = {...burstUsers, ...users};
    return Tooltip(
      message: '${everyone.join(', ')} reacted with ${r['label']}'
          '${glow ? '\n${burstUsers.join(', ')} super-reacted' : ''}'
          '${custom != null ? '\n(official Signal shows ${r['fallback']})' : ''}',
      child: InkWell(
        borderRadius: BorderRadius.circular(8),
        // Tapping takes ours back (a super one if that's all we gave), or
        // adds a plain one.
        onTap: !messageActions(widget.msg).canReact
            ? null
            : () => r['me'] != true && r['me_burst'] == true
                ? store.react(widget.msg, r['emoji'] as Map<String, dynamic>, false, burst: true)
                : store.react(widget.msg, r['emoji'] as Map<String, dynamic>, r['me'] != true),
        onLongPress: () => showReactors(context, store, widget.msg, r),
        child: AnimatedBuilder(
          animation: pulse,
          builder: (context, child) {
            // 0 → 1 → 0 over the pulse; a steady glow otherwise.
            final t = still || !pulse.isAnimating ? 0.0 : (1 - (2 * pulse.value - 1).abs());
            return Transform.scale(
              scale: 1 + 0.12 * t,
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
                decoration: BoxDecoration(
                  color: glow ? const Color(0xFF3B2F4A) : (me ? Palette.mention : Palette.sidebar),
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: glow ? superGlow.withValues(alpha: 0.85) : (me ? Palette.blurple : Colors.transparent)),
                  boxShadow:
                      glow ? [BoxShadow(color: superGlow.withValues(alpha: 0.35 + 0.4 * t), blurRadius: 6 + 10 * t, spreadRadius: 4 * t)] : null,
                ),
                child: child,
              ),
            );
          },
          child: Row(mainAxisSize: MainAxisSize.min, children: [
            if (custom != null)
              PackImage.segment(store, custom, 18)
            else if ((r['twemoji'] as List?)?.isNotEmpty == true)
              TwemojiImage(files: r['twemoji'] as List, size: 18, text: r['label'] as String?)
            else
              EmojiGlyph(r['label'] as String, store: store, size: 18),
            if (glow) ...[
              const SizedBox(width: 3),
              const Icon(Icons.auto_awesome_rounded, size: 12, color: superGlow),
            ],
            const SizedBox(width: 5),
            Text('${r['count']}',
                style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w700,
                    color: glow ? const Color(0xFFFFC2FD) : (me ? Palette.mentionText : Palette.muted))),
          ]),
        ),
      ),
    );
  }
}

/// Who reacted with [r]: super reactions first, on their own.
Future<void> showReactors(BuildContext context, GuildStore store, Json msg, Json r) async {
  final users = ((r['users'] as List?) ?? []).cast<String>();
  final burstUsers = ((r['burst_users'] as List?) ?? []).cast<String>();
  final custom = r['custom'] as Json?;
  Widget glyph(double size) => custom != null
      ? PackImage.segment(store, custom, size)
      : (r['twemoji'] as List?)?.isNotEmpty == true
          ? TwemojiImage(files: r['twemoji'] as List, size: size, text: r['label'] as String?)
          : EmojiGlyph(r['label'] as String, store: store, size: size);
  Widget section(String title, List<String> names, {bool glow = false}) =>
      Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 14, 16, 4),
          child: Row(children: [
            if (glow) ...[const Icon(Icons.auto_awesome_rounded, size: 14, color: superGlow), const SizedBox(width: 6)],
            Text('$title — ${names.length}',
                style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: glow ? superGlow : Palette.muted)),
          ]),
        ),
        for (final n in names)
          ListTile(
            dense: true,
            leading: PersonAvatar(store: store, name: n, seed: n, radius: 16),
            title: EmojiText(n, store: store),
          ),
      ]);
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.7),
        child: ListView(shrinkWrap: true, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
            child: Row(children: [
              glyph(28),
              const SizedBox(width: 10),
              Text('${r['count']}', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const Spacer(),
              if (r['me_burst'] == true)
                TextButton.icon(
                  onPressed: () {
                    Navigator.pop(ctx);
                    store.react(msg, r['emoji'] as Json, false, burst: true);
                  },
                  icon: const Icon(Icons.close_rounded, size: 18),
                  label: const Text('Remove my super reaction'),
                ),
            ]),
          ),
          if (burstUsers.isNotEmpty) section('SUPER REACTIONS', burstUsers, glow: true),
          if (users.isNotEmpty) section('REACTIONS', users),
        ]),
      ),
    ),
  );
}

/// Under a bot's answer only we can see (Discord's ephemeral reply): say
/// so, and offer to put it away.
class EphemeralNote extends StatelessWidget {
  const EphemeralNote({super.key, required this.store, required this.msg});
  final GuildStore store;
  final Json msg;

  @override
  Widget build(BuildContext context) {
    final muted = Theme.of(context).colorScheme.onSurfaceVariant;
    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Row(children: [
        Icon(Icons.visibility_outlined, size: 14, color: muted),
        const SizedBox(width: 4),
        Text('Only you can see this · ', style: TextStyle(fontSize: 12, color: muted)),
        InkWell(
          onTap: () => store.dismissEphemeral(msg),
          child: Text('Dismiss message', style: TextStyle(fontSize: 12, color: Palette.link)),
        ),
      ]),
    );
  }
}

/// A bot's buttons under its message. A press goes to the bot's app,
/// which answers in the channel; presses are held off for 2 s.
class BotButtons extends StatefulWidget {
  const BotButtons({super.key, required this.store, required this.msg});
  final GuildStore store;
  final Json msg;
  @override
  State<BotButtons> createState() => _BotButtonsState();
}

class _BotButtonsState extends State<BotButtons> {
  /// The last press under each message (which button, and when). Kept
  /// outside the widget: the list rebuilds tiles as messages arrive.
  static final _pressed = <String, (String, DateTime)>{};
  static const _hold = Duration(seconds: 2);
  Timer? _release;

  String get _key => '${widget.msg['group']}:${widget.msg['author']}:${widget.msg['sent_at']}';

  /// The button pressed in the last 2 s, if any.
  String? get _busy {
    final p = _pressed[_key];
    return p != null && DateTime.now().difference(p.$2) < _hold ? p.$1 : null;
  }

  void _holdUntilReleased() {
    final p = _pressed[_key];
    if (p == null) return;
    final left = _hold - DateTime.now().difference(p.$2);
    if (left <= Duration.zero) return;
    _release?.cancel();
    _release = Timer(left, () => mounted ? setState(() {}) : null);
  }

  @override
  void initState() {
    super.initState();
    _holdUntilReleased();
  }

  @override
  void dispose() {
    _release?.cancel();
    super.dispose();
  }

  Future<void> _press(String id, {List<String> values = const []}) async {
    if (_busy != null) return;
    _pressed[_key] = (id, DateTime.now());
    setState(_holdUntilReleased);
    await widget.store.pressButton(widget.msg, id, values: values);
  }

  Future<void> _openMenu(Json menu) async {
    final picked = await showSelectMenu(context, widget.store, menu);
    if (picked != null) await _press(menu['id'] as String, values: picked);
  }

  @override
  Widget build(BuildContext context) {
    final all = ((widget.msg['buttons'] as List?) ?? const []).cast<Json>();
    bool isMenu(Json b) => ((b['options'] as List?) ?? const []).isNotEmpty;
    final menus = all.where(isMenu).toList();
    final buttons = all.where((b) => !isMenu(b)).toList();
    final canPress = widget.store.channel?['can_send'] == true;
    final pressed = _busy;
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        for (final m in menus)
          Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 400),
              child: OutlinedButton(
                style: OutlinedButton.styleFrom(
                  minimumSize: const Size.fromHeight(42),
                  backgroundColor: Palette.rail,
                  side: BorderSide(color: Palette.sidebar),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4)),
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                ),
                onPressed: !canPress || pressed != null ? null : () => _openMenu(m),
                child: Row(children: [
                  Expanded(child: EmojiText(m['label'] as String? ?? '', store: widget.store, style: TextStyle(color: Palette.muted), maxLines: 1)),
                  if (pressed == m['id'])
                    const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2))
                  else
                    Icon(Icons.expand_more_rounded, color: Palette.muted),
                ]),
              ),
            ),
          ),
        Wrap(spacing: 8, runSpacing: 6, children: [
        for (final b in buttons)
          Builder(builder: (context) {
            final id = b['id'] as String;
            final (bg, fg) = switch (b['style']) {
              'primary' => (Palette.accent, Palette.onAccent),
              'success' => (Palette.green, Colors.white),
              'danger' => (Palette.dangerFill, Colors.white),
              _ => (Palette.rail, Palette.header),
            };
            final busy = pressed == id;
            return FilledButton(
              style: FilledButton.styleFrom(
                backgroundColor: bg,
                foregroundColor: fg,
                disabledBackgroundColor: bg.withValues(alpha: 0.55),
                disabledForegroundColor: fg.withValues(alpha: 0.8),
                minimumSize: const Size(64, 36),
                padding: const EdgeInsets.symmetric(horizontal: 16),
                shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4)),
              ),
              onPressed: !canPress || pressed != null ? null : () => _press(id),
              child: busy
                  ? SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2, color: fg))
                  : EmojiText(b['label'] as String? ?? id, store: widget.store, style: const TextStyle(fontWeight: FontWeight.w600)),
            );
          }),
        ]),
      ]),
    );
  }
}

/// At the top of a channel's shared history: asking for the page before,
/// or nothing more came.
class HistoryPagingRow extends StatelessWidget {
  const HistoryPagingRow({super.key, required this.asking});
  final bool asking;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
        child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
          if (asking)
            const SizedBox(width: 14, height: 14, child: CircularProgressIndicator(strokeWidth: 2))
          else
            Icon(Icons.history_rounded, size: 16, color: Palette.muted),
          const SizedBox(width: 8),
          Text(asking ? 'Asking for earlier messages…' : 'That’s everything shared so far',
              style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: Palette.muted)),
        ]),
      );
}

/// How long a disappearing message has left (from when it was seen), or
/// its whole timer before then.
class ExpiryCountdown extends StatefulWidget {
  const ExpiryCountdown({super.key, required this.expiresIn, this.expiresAt});
  final int expiresIn;
  final int? expiresAt;
  @override
  State<ExpiryCountdown> createState() => _ExpiryCountdownState();
}

class _ExpiryCountdownState extends State<ExpiryCountdown> {
  Timer? _t;

  @override
  void initState() {
    super.initState();
    _schedule();
  }

  @override
  void didUpdateWidget(ExpiryCountdown old) {
    super.didUpdateWidget(old);
    _schedule();
  }

  int get _left {
    final at = widget.expiresAt;
    if (at == null) return widget.expiresIn;
    return ((at - DateTime.now().millisecondsSinceEpoch) / 1000).ceil().clamp(0, 1 << 31);
  }

  void _schedule() {
    _t?.cancel();
    if (widget.expiresAt == null) return;
    final left = _left;
    if (left <= 0) return;
    // Seconds when under two minutes, else every half minute.
    _t = Timer(Duration(seconds: left <= 120 ? 1 : 30), () {
      if (!mounted) return;
      setState(() {});
      _schedule();
    });
  }

  @override
  void dispose() {
    _t?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final left = _left;
    // Core's words (as the desktop's tooltip): the largest unit left, and
    // the whole of it on a long press.
    final label = Pure.countdown(left < 0 ? 0 : left);
    return Tooltip(
      message: Pure.expiryTip(expiresAt: widget.expiresAt, expiresIn: widget.expiresIn),
      child: Row(mainAxisSize: MainAxisSize.min, children: [
        Icon(Icons.timer_outlined, size: 13, color: Palette.muted),
        const SizedBox(width: 2),
        Text(label, style: TextStyle(fontSize: 11, color: Palette.muted, fontFeatures: const [FontFeature.tabularFigures()])),
      ]),
    );
  }
}

/// "Recording 0:03 · slide left to cancel", while the mic is held.
class _RecordingBar extends StatelessWidget {
  const _RecordingBar({required this.elapsed, required this.cancelling});
  final Duration elapsed;
  final bool cancelling;
  @override
  Widget build(BuildContext context) {
    final s = elapsed.inSeconds;
    return Container(
      height: 44,
      padding: const EdgeInsets.symmetric(horizontal: 14),
      decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(22)),
      child: Row(children: [
        Icon(Icons.fiber_manual_record, size: 14, color: cancelling ? Palette.muted : Palette.dangerFill),
        const SizedBox(width: 8),
        Text(Pure.clock(s * 1000),
            style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header, fontFeatures: const [FontFeature.tabularFigures()])),
        const Spacer(),
        Text(cancelling ? 'Release to cancel' : '‹ Slide left to cancel',
            style: TextStyle(color: cancelling ? Palette.danger : Palette.muted, fontSize: 13)),
      ]),
    );
  }
}

/// In place of the composer when we can't post (timed out).
class _HoldBar extends StatelessWidget {
  const _HoldBar({required this.icon, required this.text});
  final IconData icon;
  final String text;
  @override
  Widget build(BuildContext context) => SafeArea(
        top: false,
        child: Container(
          color: Palette.sidebar,
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
          child: Row(children: [
            Icon(icon, color: Palette.danger, size: 20),
            const SizedBox(width: 10),
            Expanded(child: Text(text, style: TextStyle(color: Palette.text))),
          ]),
        ),
      );
}

/// The open chat's pinned messages.
Future<void> showPinned(BuildContext context, GuildStore store) async {
  final pins = await store.pinned();
  if (!context.mounted) return;
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: SizedBox(
        height: MediaQuery.sizeOf(ctx).height * 0.7,
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
            child: Row(children: [
              Icon(Icons.push_pin_rounded, color: Palette.muted),
              const SizedBox(width: 8),
              Text('Pinned messages', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            ]),
          ),
          const Divider(height: 1),
          Expanded(
            child: pins.isEmpty
                ? Center(
                    child: Padding(
                      padding: const EdgeInsets.all(24),
                      child: Text('Nothing pinned yet. Long-press a message and choose Pin.',
                          textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                    ),
                  )
                : ListView.separated(
                    padding: const EdgeInsets.only(bottom: 12),
                    itemCount: pins.length,
                    separatorBuilder: (_, __) => const Divider(height: 1, indent: 16, endIndent: 16),
                    itemBuilder: (_, i) => Padding(
                      padding: const EdgeInsets.only(bottom: 10),
                      child: Stack(children: [
                        MessageTile(store: store, msg: pins[i], grouped: false, compact: true),
                        Positioned(
                          right: 4,
                          top: 4,
                          child: IconButton(
                            tooltip: 'Unpin',
                            icon: Icon(Icons.close, size: 18, color: Palette.muted),
                            onPressed: () {
                              Navigator.pop(ctx);
                              store.pin(pins[i], false);
                            },
                          ),
                        ),
                      ]),
                    ),
                  ),
          ),
        ]),
      ),
    ),
  );
}
