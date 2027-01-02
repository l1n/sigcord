import 'dart:async';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'activities.dart' show ActivityCard;
import 'attachments.dart';
import 'call_ui.dart';
import 'calls.dart' show isCallChannel;
import 'cards.dart';
import 'commands.dart';
import 'chat_style.dart';
import 'composer_held.dart';
import 'composer_lists.dart';
import 'composer_notice.dart';
import 'composer_panel.dart';
import 'copy_ids.dart' show copyItems, copyTile;
import 'core_icons.dart' show chatIcon;
import 'pure.dart';
import 'scheduled.dart';
import 'sticker_panel.dart' show ChatSticker;
import 'automod.dart';
import 'dms.dart';
import 'gifs.dart';
import 'panel_dock.dart';
import 'sticker_suggest.dart';
import 'emoji.dart';
import 'in_common.dart';
import 'emoji_info.dart' show showEmojiInfo;
import 'emoji_use.dart' show quickReactionsOf;
import 'follows.dart';
import 'jump.dart';
import 'mention_field.dart';
import 'message_heading.dart';
import 'message_view.dart';
import 'mod_reason.dart' show confirmAsk;
import 'name_tag.dart' show afterName;
import 'notice_lift.dart';
import 'onboarding.dart';
import 'paste.dart';
import 'polls.dart';
import 'share_contact.dart';
import 'people_sheet.dart';
import 'quick_react.dart';
import 'reports.dart';
import 'rich.dart';
import 'screen_reader.dart';
import 'sending.dart';
import 'slash_builtin.dart' show newestSeen, runSlash;
import 'special.dart';
import 'staging.dart';
import 'steady.dart';
import 'store.dart';
import 'swipe_reply.dart';
import 'text_blocks.dart';
import 'theme.dart';
import 'threads.dart';
import 'view_once.dart';
import 'viewed.dart';
import 'voice.dart';
import 'webhook_avatar.dart';
import 'bold_line.dart';

class ChannelView extends StatefulWidget {
  const ChannelView({super.key, required this.store});
  final GuildStore store;
  @override
  State<ChannelView> createState() => _ChannelViewState();
}

class _ChannelViewState extends State<ChannelView> {
  final text = MentionController();
  final focus = FocusNode();

  /// Files waiting above the box (staging.dart), in order: the first takes
  /// the caption.
  List<PickedFile> pending = [];

  /// The composer's own notices, on a line in it (composer_notice.dart).
  final _notice = ComposerNotice();

  /// Send [pending]'s one photo or video as view-once (no caption); the
  /// caption typed before turning it on, to give back if it's turned off.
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
    _takeAdded();
  }

  /// A share for this chat (share_in.dart): its text in the box, and its
  /// files waiting above it, all at once (they waited one by one).
  void _takeShareDraft() {
    final d = store.shareDraft;
    if (d == null || d.group != store.group) return;
    store.shareDraft = null;
    if (d.text.isNotEmpty) _append(d.text);
    _stageAll(d.files);
  }

  /// [more] in the box, after what was typed here already.
  void _append(String more) {
    final typed = text.text.trim().isEmpty ? '' : '${text.text}\n';
    setState(() {
      text.setWithMentions('$typed$more', typed.isEmpty ? const [] : text.mentions);
    });
  }

  /// Replies that waited behind App lock (drafts.dart). Not into an edit's
  /// text, nor a view-once photo's box, which has none: once that's done.
  void _takeAdded() {
    if (store.editing != null || _viewOnce) return;
    if (store.drafts.takeAdded(store.group) case final String more) _append(more);
  }

  /// The box as it is, for when [chat] is opened again (drafts.dart).
  void _leaveDraft(String? chat) {
    // An edit's text isn't a draft.
    if (_editingKey != null) return;
    store.drafts.leave(chat, (text: text.text, mentions: text.mentions, files: pending, viewOnce: _viewOnce, caption: _captionStash));
  }

  void _takeDraft(String? chat) {
    final d = store.drafts.take(chat);
    text.setWithMentions(d?.text ?? '', d?.mentions ?? const []);
    pending = d?.files ?? [];
    _viewOnce = d?.viewOnce ?? false;
    _captionStash = d?.caption;
  }

  void _clearPending() {
    pending = [];
    _viewOnce = false;
    _captionStash = null;
  }

  /// A picked or pasted file (paste.dart) waits above the box.
  void _stage(PickedFile f) => _stageAll([f]);

  /// A recording cut short or refused (voice.dart) waits in the chat it's
  /// for: another may be open by the time it has stopped. It isn't asked
  /// whether files may wait here, as a picked one is (takeFiles): that may be
  /// why it was refused, and it's the only copy.
  void _keepVoice(String? chat, PickedFile f) =>
      mounted && chat == _group ? _wait([f]) : store.drafts.giveBack(chat, '', const [], [f]);

  /// Picked, pasted or shared files wait above the box, after those there,
  /// as many as core lets (paste.dart's takeFiles), as on the computer;
  /// they replaced the one there. Pasted into an edit, which carries text
  /// only, they wait all the same, to go as new messages once the edit's
  /// done, and the edit stays as it was. takeFiles says so, or why they
  /// can't wait here, on the composer's own line.
  void _stageAll(List<PickedFile> files) {
    if (!mounted) return;
    final take = takeFiles(files, waiting: pending, chat: store.channel, editing: store.editing != null, say: _notice.show);
    if (take.isNotEmpty) _wait(take);
  }

  void _wait(List<PickedFile> take) {
    setState(() => pending = [...pending, ...take]);
    // View-once is one photo or video alone (core's): a second file turns
    // it off, and the caption comes back (not over an edit's text).
    if (_viewOnce && store.editing == null && !Pure.viewOnceOk(filesJson(pending))) _setViewOnce(false);
  }

  /// Why a picture pasted here can't wait, asked before it's read
  /// (paste.dart's PasteRefusal); takeFile says the same after.
  String? _pasteRefused() => Pure.pasteRefusal(store.channel, editing: store.editing != null);

  GuildStore get store => widget.store;

  /// The @, : and / lists above the box (composer_lists.dart).
  late final _lists = ComposerLists(store: widget.store, text: text, focus: focus, noCommands: () => store.editing != null);

  /// While core writes out the mentions, before the box clears, so a
  /// second tap on Send doesn't send it twice.
  bool _sending = false;

  /// While holding the mic: time recorded, and whether letting go cancels.
  Duration? _recording;
  bool _cancelling = false;

  /// Ticks the slowmode countdown and timeout banner.
  Timer? _tick;

  /// Where the message list is, and jumps in it (jump.dart).
  final _jumps = ChatJumps();

  /// The cards of each chat's messages, where they're on them.
  final _cards = <String?, Cards>{};

  /// Which messages a screen reader says as they come (screen_reader.dart).
  final _news = News();

  @override
  void initState() {
    super.initState();
    _group = store.group;
    _takeDraft(_group);
    text.addListener(_onText);
    focus.onKeyEvent = _lists.keys(store.enterKey.keys(text, _enter));
    _lists.addListener(_onText);
    _tick = Timer.periodic(const Duration(seconds: 1), (_) {
      final s = store.slowUntil;
      if (mounted && s != null) {
        if (!s.isAfter(DateTime.now())) store.slowUntil = null;
        setState(() {});
      }
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _syncEditing();
      if (mounted) _takeAdded();
      if (mounted) _takeShareDraft();
    });
  }

  bool get _panelOpen => _dock.currentState?.open ?? false;

  void _onText() => setState(() {});

  String? _group;

  @override
  void didUpdateWidget(ChannelView old) {
    super.didUpdateWidget(old);
    // What's typed and picked belongs to the chat it was typed in.
    if (store.group != _group) {
      _leaveDraft(_group);
      _group = store.group;
      _editingKey = null;
      _takeDraft(_group);
      _notice.clear();
      if (_panelOpen) WidgetsBinding.instance.addPostFrameCallback((_) => _dock.currentState?.close(now: true));
    }
    _syncEditing();
    _takeAdded();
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
    final (body, picked) = sourceForBox(store, e);
    text.setWithMentions(body, picked);
    focus.requestFocus();
  }

  @override
  void dispose() {
    _leaveDraft(_group);
    _jumps.dispose();
    _tick?.cancel();
    _notice.dispose();
    text.removeListener(_onText);
    _lists.dispose();
    text.dispose();
    focus.dispose();
    super.dispose();
  }

  /// Enter, as the Send button: slowmode's wait holds it.
  void _enter() {
    if (_canSend || store.editing != null) _send();
  }

  /// Send is free (the last frame's).
  bool _canSend = false;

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
    // (Send becomes the microphone once there's nothing to send.)
    readerTo(focus);
    final seen = newestSeen(store.messages);
    _sending = true;
    final String t;
    try {
      t = await encodeMentions(store, text);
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
    final files = pending;
    // Another chat may be open by the time a send is refused.
    final chat = _group;
    if (files.isNotEmpty) {
      final once = _viewOnce;
      final (typed, picked) = (text.text, text.mentions);
      setState(_clearPending);
      _notice.clear();
      text.clear();
      // A message each, the text with the first (core's start_attachments).
      final voice = files.length == 1 && files.first.voice && t.trim().isEmpty;
      final taken = once
          ? await store.sendViewOnce(files.first)
          : voice
              ? await store.sendVoice(files.first.path)
              : await store.sendAttachments(files, t);
      // Refused: the files and what was typed come back (core queued none),
      // unless something else took their place meanwhile (as the
      // desktop's composer does).
      if (!taken && (!mounted || _group != chat)) {
        store.drafts.giveBack(chat, typed, picked, files, once);
      } else if (!taken) {
        if (mounted && pending.isEmpty) {
          setState(() {
            pending = files;
            _viewOnce = once;
          });
        }
        if (mounted && text.text.isEmpty) text.setWithMentions(typed, picked);
      }
      return;
    }
    if (t.trim().isEmpty) return;
    final group = store.group;
    if (group != null && await commandUnfinished(store, group, t)) return;
    final (typed, picked) = (text.text, text.mentions);
    void back() {
      if (!mounted || _group != chat) return store.drafts.giveBack(chat, typed, picked);
      if (mounted && text.text.isEmpty) text.setWithMentions(typed, picked);
    }

    text.clear();
    // A built-in command or a typed shortcut runs in core; the rest goes as
    // typed (slash_builtin.dart).
    if (group != null && Pure.typedRuns(t, reply: store.replyTo != null)) {
      if (!mounted) return;
      if (!await runSlash(context, store, group, t, seen: seen)) back();
      return;
    }
    // Refused (AutoMod, a timeout): back in the box, as on the computer
    // and in a thread; it was lost. The notice gives core's words.
    if (!await store.send(t)) back();
  }

  /// Send, held: it goes at a time picked instead (scheduled.dart).
  Future<void> _schedule() async {
    final chat = _group;
    final due = await showScheduleTimes(context);
    if (due == null || !mounted || chat == null || _group != chat || _sending) return;
    _sending = true;
    final String t;
    try {
      t = await encodeMentions(store, text);
    } catch (e) {
      store.showNotice('$e');
      return;
    } finally {
      _sending = false;
    }
    if (!mounted) return;
    final (typed, picked, files, once) = (text.text, text.mentions, pending, _viewOnce);
    // View-once media goes without the reply, which stays.
    final reply = once ? null : store.replyTo;
    setState(_clearPending);
    _notice.clear();
    text.clear();
    if (reply != null) store.setReply(null);
    if (await store.schedule(due, group: chat, text: once ? '' : t, files: files, reply: reply, viewOnce: once)) return;
    // Refused: all of it comes back, as a send's does.
    if (!mounted || _group != chat) return store.drafts.giveBack(chat, typed, picked, files, once);
    if (pending.isEmpty) {
      setState(() {
        pending = files;
        _viewOnce = once;
      });
    }
    if (text.text.isEmpty) text.setWithMentions(typed, picked);
    if (store.replyTo == null) store.setReply(reply);
  }

  /// The +: photos or files wait above the box (_stageAll), or a poll or
  /// a contact is started, offered only while we can send [now] (slowmode
  /// holds those, which go at once, but not a file, which waits for Send).
  Future<void> _attach(BuildContext context, {required bool now}) async {
    Future<void> start(Future<void> Function(BuildContext, GuildStore) show) async {
      if (context.mounted) await show(context, store);
    }

    final files = await pickAttachments(context,
        waiting: pending, now: now, poll: () => start(showCreatePoll), contact: () => start((c, s) => showShareContact(c, s, reply: s.replyTo, replied: s.replied)), failed: _notice.show);
    _stageAll(files);
  }

  @override
  Widget build(BuildContext context) {
    final msgs = store.messages;
    _news.look(store.group, msgs);
    final ch = store.channel!;
    final timedOut = store.isHome ? null : store.timedOutUntil;
    final request = ch['request'] == true;
    final blocked = ch['blocked'] == true;
    final mustAgree = !store.isHome && (store.tree?['must_agree'] == true || screenshotFlags.contains('must-agree'));
    final slow = store.slowUntil;
    final slowLeft = slow == null ? 0 : (slow.difference(DateTime.now()).inMilliseconds / 1000).ceil();
    final canSend = ch['can_send'] == true && timedOut == null && !request && !blocked && slowLeft <= 0;
    _canSend = canSend;
    final editing = store.editing;
    final ready = text.text.trim().isNotEmpty || (pending.isNotEmpty && editing == null);
    // Files may wait above the box wherever core lets them (paste.dart's
    // takeFiles asks the same): in slowmode too, which holds only the send.
    final staging = Pure.uploadRefusal(ch) == null;
    // The box is open for a message; for an edit even where we can't post
    // now; and during slowmode, for text and files to wait for Send. It
    // takes pasted pictures each way (_stage).
    final boxOpen = canSend || editing != null || staging;
    final offer = store.attachOffer;
    if (offer != null) {
      store.attachOffer = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        setState(() => pending = [offer.$1]);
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
    // Core's slowmode note (the desktop's under its box), drawn over ours.
    final slowNote = Pure.slowmodeNote(slowmode, slowLeft, ch['slowmode_exempt'] == true);
    String hint;
    if (slowNote?['hint'] != null) {
      hint = slowNote!['hint'] as String;
    } else if (ch['can_send'] != true) {
      // Core's words for why (ChannelView.send_refusal), the desktop's too.
      hint = (ch['send_refusal'] as String?) ?? Pure.chat('composer', 'may_not');
    } else if (pending.isNotEmpty && editing == null) {
      // Core's words, the computer's too.
      hint = Pure.waitingPlaceholder(_viewOnce);
    } else {
      // Core's words, the computer's too: "Message #general", "Message @Ada".
      hint = Pure.composerPlaceholder(ch['kind'] as String?, ch['name'] as String?, noteToSelf: ch['note_to_self'] == true);
    }
    final mine = ChatStyles.of(store).mine(ch['group'] as String?);
    final on = Palette.on(context);
    bool grouped(int i) => msgs[i]['grouped'] == true && messageKey(msgs[i]) != newKey && msgs[i]['imported'] == msgs[i - 1]['imported'];
    final messages = Column(children: [
      ColoredBox(
        color: on.bar ?? Colors.transparent,
        child: Column(children: [
          if (ch['safety_changed'] == true) SafetyBanner(store: store, ch: ch),
          if (isCallChannel(ch['kind'] as String?)) VoiceJoinBar(store: store, ch: ch),
        ]),
      ),
      Expanded(
        child: NotificationListener<ScrollNotification>(
          // Dragged up to the top: more history (kept here, or shared).
          onNotification: (n) {
            final byHand =
                (n is ScrollUpdateNotification && n.dragDetails != null) || (n is OverscrollNotification && n.dragDetails != null);
            if (byHand && n.metrics.extentAfter < 400) store.reachedTop();
            // Back down to the last one here, when newer ones were let go.
            if (n is ScrollUpdateNotification && n.metrics.extentBefore < 400) store.reachedBottom();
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
            moreBelow: store.moreBelow,
            back: store.back,
            onNewest: store.readWaits ? (scrolled) => store.reachedNewest(scrolled: scrolled) : null,
            unread: store.unreadDismissed ? null : marker,
            onMarkRead: store.dismissUnread,
            end: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              if (store.above case {'begins': true})
                OwnCard(child: _ChannelIntro(store: store, channel: ch))
              else if (store.above case {'line': final String line, 'asking': final bool asking})
                OwnCard(pill: true, child: HistoryPagingRow(line: line, asking: asking)),
            ]),
            row: (context, idx) {
              final m = msgs[idx];
              // Core groups (DESIGN.md, The message view); the NEW line breaks it.
              final goesOn = m['grouped'] == true && messageKey(m) != newKey;
              // Swipe left to reply, as in Discord; the actions sheet's Reply otherwise.
              final tile = SwipeToReply(
                enabled: canSend && m['deleted'] != true && m['ephemeral'] != true && m['call'] == null && m['sending'] == null,
                onReply: () {
                  store.setReply(m);
                  focus.requestFocus();
                },
                child: MessageTile(
                    store: store,
                    msg: m,
                    grouped: goesOn,
                    card: on.card == null ? null : (_cards[store.group] ??= Cards()).row(msgs, idx, grouped),
                    flashing: _jumps.flashing == messageKey(m),
                    onEdit: _startEdit,
                    onQuote: (q) => _jumps.toOriginal(q, reachBack: store.reachBack)),
              );
              if (m['imported'] != true) return JustCame(now: _news.has(m), child: tile);
              // History shared with us when we joined (by an admin's client, or
              // by our own phone for a newly linked device): dimmed, with
              // one divider where it ends and our own history starts.
              final newer = idx + 1 < msgs.length ? msgs[idx + 1] : null;
              final last = newer == null || newer['imported'] != true;
              return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Opacity(opacity: Palette.onPaper ? 1 : 0.62, child: tile),
                if (last) const ImportedDivider(),
              ]);
            },
          ),
        ),
      ),
    ]);
    final composer = Column(mainAxisSize: MainAxisSize.min, children: [
      // Where the messages end: notices rest above what's under them
      // (notice_lift.dart), as the desktop's toasts do.
      const NoticeClear.composerTop(),
      if (store.typing.isNotEmpty)
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 4),
          child: Row(children: [
            const _Dots(),
            const SizedBox(width: 6),
            Flexible(
              child: EmojiText(Pure.typingLine(store.typing),
                  store: store, ours: true,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 12, color: Palette.text, fontWeight: FontWeight.w600)),
            ),
          ]),
        ),
      ScheduledBar(store: store, group: ch['group'] as String),
      if (blocked)
        BlockedBar(store: store, ch: ch)
      else if (request)
        RequestBar(store: store, ch: ch)
      else if (mustAgree)
        AgreeBar(store: store)
      else if (!store.isHome && store.tree?['must_onboard'] == true)
        OnboardBar(store: store)
      else if (timedOut != null)
        TimeoutGate(until: timedOut, server: store.tree?['name'] as String? ?? '')
      else ...[
        // Over what it's about, never over the box (composer_notice.dart).
        ComposerNoticeLine(notice: _notice),
        if (slowNote != null) SlowmodeNoteLine(note: slowNote),
        // While editing too, above the edit: a picture pasted into an edit
        // waits here to go as a new message (_stageAll).
        if (pending.isNotEmpty)
          WaitingFiles(
            files: pending,
            onRemove: (i) {
              _notice.clear();
              // View-once took the caption out of the box: back it comes.
              if (pending.length == 1 && _viewOnce && editing == null) _setViewOnce(false);
              setState(() {
                if (pending.length == 1) {
                  _clearPending();
                } else {
                  pending = [...pending]..removeAt(i);
                }
              });
            },
            viewOnce: _viewOnce,
            // One photo or video alone (core's). View-once takes the box's
            // text away: not while it's an edit's.
            onViewOnce: editing == null && Pure.viewOnceOk(filesJson(pending)) ? _setViewOnce : null,
            captionHint: editing == null,
          ),
        if (editing != null)
          Container(
            color: on.sidebar,
            padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
            child: Row(children: [
              Icon(Icons.edit_rounded, size: 16, color: Palette.blurple),
              const SizedBox(width: 8),
              Expanded(child: Text(Pure.chat('composer', 'editing'), style: TextStyle(color: Palette.muted))),
              IconButton(tooltip: Pure.chat('composer', 'cancel_edit'), icon: const Icon(Icons.close, size: 18), onPressed: _cancelEdit),
            ]),
          ),
        if (store.replyTo != null)
          Container(
            color: on.sidebar,
            padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
            child: Row(children: [
              Expanded(
                // View-once media goes without it (core's attach_menu).
                child: _viewOnce && pending.isNotEmpty && editing == null
                    ? EmojiText(Pure.noReply('view_once', replyName(store.replyTo!)),
                        key: const ValueKey('no-reply'), store: store, style: TextStyle(color: Palette.muted))
                    : Row(children: [
                        Flexible(
                          child: BoldLine(Pure.replying(replyName(store.replyTo!)),
                              store: store, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted)),
                        ),
                        ...afterName(store.replyTo!['tag'], app: false),
                      ]),
              ),
              IconButton(tooltip: Pure.spoken('cancel_reply'), icon: const Icon(Icons.close, size: 18), onPressed: () => store.setReply(null)),
            ]),
          ),
        ComposerListsView(lists: _lists),
        if (canSend && editing == null && pending.isEmpty && !_panelOpen)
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
            padding: const EdgeInsets.fromLTRB(8, 4, 8, 8),
            child: Row(children: [
              if (editing == null && _recording == null)
                IconButton(
                  tooltip: Pure.attachMenu(now: canSend)['tip'] as String,
                  onPressed: staging ? () => _attach(context, now: canSend) : null,
                  icon: Icon(Icons.add_circle_rounded, color: Palette.muted),
                ),
              // While slowmode counts down too: an emoji goes in the words.
              if (_recording == null) ExpressionsButton(open: _panelOpen, onPressed: boxOpen ? () => _dock.currentState?.toggle() : null),
              Expanded(
                // Keyed: the buttons beside it come and go (editing takes some
                // away), and a box made anew would lose its focus, and the
                // keyboard with it.
                key: const ValueKey('composer-box'),
                child: _recording != null
                    ? RecordingBar(elapsed: _recording!, cancelling: _cancelling)
                    : Actions(
                        // Pictures pasted or from the keyboard wait above it like
                        // an attached file (paste.dart); into an edit too, where
                        // core says what becomes of them (_stage).
                        actions: {
                          if (boxOpen) PasteTextIntent: PastePictureAction(_stage, refused: _pasteRefused, failed: _notice.show)
                        },
                        child: TextField(
                          controller: text,
                          focusNode: focus,
                          // As what's typed reads, and as Signal's box.
                          textDirection: directionOf(text.text),
                          enabled: boxOpen,
                          contentInsertionConfiguration:
                              boxOpen ? keyboardPictures(_stage, failed: _notice.show, refused: _pasteRefused) : null,
                          contextMenuBuilder: (context, state) => pasteMenu(context, state,
                              onPicture: boxOpen ? _stage : null, failed: _notice.show, refused: _pasteRefused),
                          // View-once media goes without a caption.
                          readOnly: pending.isNotEmpty && _viewOnce && editing == null,
                          minLines: 1,
                          maxLines: 5,
                          keyboardType: TextInputType.multiline,
                          // As Signal's and Discord's boxes ask.
                          textCapitalization: TextCapitalization.sentences,
                          textInputAction: store.enterKey.action,
                          // The keyboard stays for the next one.
                          onEditingComplete: text.clearComposing,
                          onSubmitted: (_) => _enter(),
                          onChanged: (_) => store.typed(),
                          decoration: InputDecoration(
                            isDense: true,
                            fillColor: on.input,
                            contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                            hintText: hint,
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
                  onPressed: ready ? _send : null,
                  icon: ready && mine != null
                      ? MineIcon(Icons.check_rounded, mine: mine)
                      : Icon(Icons.check_circle_rounded, color: ready ? Palette.blurple : Palette.muted),
                )
              else if (ready)
                SendButton(
                  mine: mine,
                  onSend: canSend ? _send : null,
                  // Slowmode will be over by then. A voice message goes now.
                  onSchedule: ch['can_send'] == true && !pending.any((f) => f.voice) ? _schedule : null,
                )
              else
                MicButton(
                  store: store,
                  chat: () => store.group,
                  send: store.sendVoice,
                  // During slowmode too: it waits above the box for Send.
                  enabled: Pure.voiceRefusal(ch) == null && !request && !blocked,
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
    ]);
    // The box shows (none of the bars above).
    final boxed = !blocked && !request && !mustAgree && !(!store.isHome && store.tree?['must_onboard'] == true) && timedOut == null;
    return PanelDock(
      key: _dock,
      store: store,
      focus: focus,
      enabled: boxed,
      onChanged: () => setState(() {}),
      messages: messages,
      composer: composer,
      panel: (context) => composerPanel(
        store: store,
        dock: _dock,
        text: text,
        editing: editing != null,
        now: canSend,
        onTyped: store.typed,
        onSticker: _sendSticker,
        sendGif: ({saved, found}) => saved != null ? store.sendGif(saved) : store.sendFoundGif(found!),
      ),
    );
  }

  /// The panel under the box (panel_dock.dart).
  final _dock = GlobalKey<PanelDockState>();

  /// One tap sends it; the panel stays for the next.
  void _sendSticker(Json sticker) => store.sendSticker(sticker);
}

class _ChannelIntro extends StatelessWidget {
  const _ChannelIntro({required this.store, required this.channel});
  final GuildStore store;
  final Map<String, dynamic> channel;
  @override
  Widget build(BuildContext context) {
    final locked = channel['locked'] == true;
    // Core's words, the computer's too.
    final welcome = Pure.chatWelcome(channel['kind'] as String?, channel['name'] as String?,
        noteToSelf: channel['note_to_self'] == true, locked: locked);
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
                  radius: 30, backgroundColor: Palette.on(context).input, child: Icon(Icons.group_rounded, size: 34, color: Palette.header)),
          const SizedBox(height: 12),
          EmojiText(welcome['title'] as String, store: store, style: TextStyle(fontSize: 24, fontWeight: FontWeight.w800, color: Palette.header)),
          const SizedBox(height: 4),
          EmojiText(welcome['body'] as String, store: store, ours: true, style: TextStyle(color: Palette.muted)),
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
                store: store,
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
          backgroundColor: Palette.on(context).input,
          // The icon core names for its kind, the channel list's.
          child: Icon(chatIcon(channel['kind'] as String?, locked: locked), size: 34, color: Palette.header),
        ),
        const SizedBox(height: 12),
        EmojiText(welcome['title'] as String, store: store, style: TextStyle(fontSize: 24, fontWeight: FontWeight.w800, color: Palette.header)),
        const SizedBox(height: 4),
        EmojiText(welcome['body'] as String, store: store, ours: true, style: TextStyle(color: Palette.muted)),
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
      this.fallback,
      this.placeholder = false,
      this.still = false});
  final GuildStore store;
  final String packId;
  final String packKey;
  final int stickerId;
  final double size;
  final String? fallback;

  /// A faint round shape until the picture's drawn (the panel's grid,
  /// where a gap looks broken); blank otherwise.
  final bool placeholder;

  /// Its first frame only.
  final bool still;

  static Widget shape(double size) => SizedBox(
        width: size,
        height: size,
        child: Padding(
          padding: EdgeInsets.all(size * 0.08),
          child: DecoratedBox(decoration: BoxDecoration(color: Palette.hoverStrong, shape: BoxShape.circle)),
        ),
      );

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
    return Loaded<Uint8List>(
      key: ValueKey((packId, stickerId)),
      future: store.image(packId, packKey, stickerId),
      builder: (context, snap) {
        final b = snap.data;
        if (b == null) {
          // Blank while loading; if the image can't be had, the standard
          // emoji it falls back to (as Twemoji, like everything else).
          final failed = snap.connectionState == ConnectionState.done && fallback != null && fallback!.isNotEmpty;
          if (!failed && placeholder) return shape(size);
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
        if (still || MediaQuery.disableAnimationsOf(context)) return _Still(bytes: b, size: size, px: px, waiting: placeholder ? shape(size) : null);
        return Image(
            image: ResizeImage(MemoryImage(b), width: px, height: px, policy: ResizeImagePolicy.fit),
            width: size,
            height: size,
            fit: BoxFit.contain,
            gaplessPlayback: true,
            excludeFromSemantics: true,
            frameBuilder: placeholder ? (_, child, frame, now) => frame == null && !now ? shape(size) : child : null,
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
        child: Text(Pure.chat('bots', 'app'), style: TextStyle(fontSize: 10, fontWeight: FontWeight.w800, color: Palette.onAccent, height: 1.2)),
      );
}

/// Between history shared with us on joining and what came after.
class ImportedDivider extends StatelessWidget {
  const ImportedDivider({super.key});
  @override
  Widget build(BuildContext context) => OwnCard(pill: true, child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 10, 16, 10),
        child: Row(children: [
          Expanded(child: Divider(color: Palette.line)),
          const SizedBox(width: 8),
          Icon(Icons.history_rounded, size: 14, color: Palette.muted),
          const SizedBox(width: 4),
          Flexible(
            flex: 4,
            child: Text(Pure.chat('message', 'shared_before'),
                textAlign: TextAlign.center, style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: Palette.muted)),
          ),
          const SizedBox(width: 8),
          Expanded(child: Divider(color: Palette.line)),
        ]),
      ));
}

/// An image's first frame only.
class _Still extends StatefulWidget {
  const _Still({required this.bytes, required this.size, required this.px, this.waiting});
  final Widget? waiting;
  final Uint8List bytes;
  final double size;
  final int px;
  @override
  State<_Still> createState() => _StillState();
}

class _StillState extends State<_Still> {
  /// Those decoded, by size, as long as their bytes are kept: shown again
  /// in the first frame.
  static final _done = Expando<Map<int, ui.Image>>();
  late ui.Image? image = _done[widget.bytes]?[widget.px]?.clone();

  @override
  void initState() {
    super.initState();
    if (image != null) return;
    ui.instantiateImageCodec(widget.bytes, targetWidth: widget.px).then((c) async {
      final f = await c.getNextFrame();
      c.dispose();
      (_done[widget.bytes] ??= {}).putIfAbsent(widget.px, () => f.image.clone());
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
      SizedBox(width: widget.size, height: widget.size, child: image == null ? widget.waiting : RawImage(image: image, fit: BoxFit.contain));
}

/// A call, as Signal shows it in the chat: a centred line with a phone
/// (or camera) icon, what happened, and when; a group call someone started
/// has Join ([onJoin]).
class CallLine extends StatelessWidget {
  const CallLine({super.key, required this.call, required this.sentAt, this.onJoin});
  final Json call;
  final int sentAt;
  final VoidCallback? onJoin;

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
    final text = call['line'] as String? ?? '';
    final join = state == 'started' ? onJoin : null;
    final on = Palette.on(context);
    return Semantics(
      container: true,
      label: Pure.said([text, Pure.whenLabel(sentAt)]),
      excludeSemantics: join == null,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
        child: Center(
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
            decoration: BoxDecoration(
              color: on.alone(on.sidebar),
              borderRadius: BorderRadius.circular(18),
              border: Border.all(color: state == 'ringing' || state == 'missed' ? color.withValues(alpha: 0.45) : on.divider),
            ),
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              ExcludeSemantics(child: Row(mainAxisSize: MainAxisSize.min, children: [
                Icon(icon, size: 18, color: color),
                const SizedBox(width: 8),
                Flexible(
                  child: Text.rich(
                    TextSpan(text: text),
                    textAlign: TextAlign.center,
                    style: TextStyle(color: color, fontSize: 14.5, fontWeight: FontWeight.w500),
                  ),
                ),
              ])),
              const SizedBox(height: 2),
              Text(Pure.whenLabel(sentAt), semanticsLabel: '', style: TextStyle(color: Palette.muted, fontSize: 11.5)),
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
                  label: Text(Pure.chat('message', 'join_call')),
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
      this.card,
      this.flashing = false,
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

  /// Its part of its run's card, on a wallpaper that's as it is.
  final CardRow? card;

  /// Just jumped to: the card shows it (elsewhere the list does).
  final bool flashing;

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
            compact || group == null ? null : () => joinGroupCall(context, store, group, Pure.callPlaceLabel(store.channel?['name'] as String? ?? '')),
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
    final color = webhook != null ? null : roleColor(msg['author_color']) ?? ChatStyles.of(store).nameOf(msg);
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

    void openMember(String aci) => openPerson(context, store, aci);

    void openProfile(String aci) => openMember(aci);

    // What the message's own line says already (Pure.spokenMessage) is left
    // out here for a screen reader; the rest are stops after it.
    final content = <Widget>[
      if (msg['crosspost'] is String && !deleted) ExcludeSemantics(child: CrosspostLine(store: store, source: msg['crosspost'] as String)),
      // A shared contact, payment, gift badge, story reply or reaction (special.dart).
      if (specialOf(msg) case final s?)
        ExcludeSemantics(excluding: s['kind'] != 'contact' && s['story'] == null, child: SpecialPart(store: store, special: s)),
      if (deleted)
        ExcludeSemantics(
            child: Text(Pure.chat('message', 'deleted'), style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic)))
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
              rightToLeft: rightToLeftOf(msg),
              blocks: blocksOf(msg),
              size: onlyEmoji ? 48 : 22,
              edited: msg['edited'] == true,
              onMention: openMember,
              groupMentions: ((msg['group_mentions'] as List?) ?? const []).cast<Json>()),
        )
      else if (spans.isNotEmpty)
        ExcludeSemantics(
          child: SendingFade(
            sending: sending && !Palette.onPaper,
            child: MessageText(
                store: store,
                spans: spans,
                rightToLeft: rightToLeftOf(msg),
                blocks: blocksOf(msg),
                color: sending && Palette.onPaper ? Palette.muted : null,
                size: onlyEmoji ? 48 : 22,
                edited: msg['edited'] == true,
                onMention: openMember,
                groupMentions: ((msg['group_mentions'] as List?) ?? const []).cast<Json>()),
          ),
        ),
      for (final a in files) SendingOver(msg: msg, actions: sendingActions, child: AttachmentView(store: store, a: a, msg: msg)),
      // Ours, opened or played: "Viewed" / "Played by Ada" (viewed.dart).
      if (viewedOf(msg) case final v? when !deleted) ViewedMark(store: store, msg: msg, viewed: v),
      if (sending && files.isEmpty) SendingLine(msg: msg, actions: sendingActions),
      for (final (i, p) in previews.indexed)
        LinkPreviewCard(store: store, p: p, video: i == 0 && msg['card_video'] is Map ? (msg['card_video'] as Map).cast<String, dynamic>() : null),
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
        ExcludeSemantics(
          child: Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Wrap(spacing: 6, runSpacing: 6, children: [
              for (final r in reactions) ReactionChip(store: store, msg: msg, r: r),
            ]),
          ),
        ),
    ];

    // Double-tap: the quick reaction (the actions sheet's first), or ours
    // taken back, where reacting is allowed (as the sheet decides).
    final canQuickReact = !compact && actions.canReact;
    // What it says and no more, in a list of its own (scheduled.dart): no
    // room for a face it hasn't got.
    final bare = compact && grouped;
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
          child: Tooltip(message: Pure.chat('message', 'pinned'), child: Icon(Icons.push_pin_rounded, size: 13, color: Palette.muted)),
        ),
      if (expiresIn != null && !deleted)
        Padding(
            padding: const EdgeInsets.only(left: 6), child: ExpiryCountdown(expiresIn: expiresIn, expiresAt: msg['expires_at'] as int?)),
    ];

    final menu = deleted || compact || sending || msg['ephemeral'] == true ? null : () => _actions(context);
    final (on, card) = (Palette.on(context), this.card);
    // On a card it's as wide as what's in it.
    final fit = card == null ? FlexFit.tight : FlexFit.loose;
    final wide = card == null ? MainAxisSize.max : MainAxisSize.min;
    final mention = on.wash(Palette.mentionBar, 0x1A);
    Widget held(Widget child) => card != null
        ? CardPart(
            row: card,
            color: on.card!,
            tint: flashing ? on.wash(Palette.accent, 0x33) : (mentionsMe ? mention : null),
            bar: mentionsMe ? Palette.mentionBar : null,
            child: Material(type: MaterialType.transparency, child: CardInk(row: card, onLongPress: menu, child: child)),
          )
        : Container(
            decoration: mentionsMe ? BoxDecoration(color: mention, border: Border(left: BorderSide(color: Palette.mentionBar, width: 2))) : null,
            // A keyboard has no way to hold it, and its focus was a second,
            // silent stop.
            child: InkWell(excludeFromSemantics: true, canRequestFocus: false, onLongPress: menu, child: child),
          );
    return SendingState(
      msg: msg,
      builder: (state, child) => MessageStop(
        msg: msg,
        onMenu: menu,
        actions: menu == null
            // Not sent yet: what its strip has.
            ? {
                for (final o in offersOf(state))
                  if (sendingActions.of(context, o) case final does?) o['label'] as String: does,
              }
            : _spokenActions(context, reactions, quote, canQuickReact ? quickReact : null),
        child: child,
      ),
      child: held(
        DoubleTapToReact(onDoubleTap: canQuickReact ? quickReact : null, child: Parts(child: Padding(
          padding: card != null
              ? EdgeInsets.fromLTRB(11, card.first ? 10 : 2, 14, card.last ? 10 : 2)
              : bare
                  ? const EdgeInsets.symmetric(vertical: 2)
                  : EdgeInsets.fromLTRB(mentionsMe ? 14 : 16, grouped ? 2 : 14, 16, 2),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            if (quote != null)
              ExcludeSemantics(child: GestureDetector(
                key: const ValueKey('quote'),
                behavior: HitTestBehavior.opaque,
                onTap: onQuote == null ? null : () => onQuote!(quote),
                child: Padding(
                  padding: EdgeInsets.only(left: bare ? 0 : 20, bottom: 4),
                  child: Row(mainAxisSize: wide, children: [
                    Container(
                      width: 30,
                      height: 12,
                      margin: const EdgeInsets.only(top: 6, right: 6),
                      decoration: BoxDecoration(
                        border: Border(left: BorderSide(color: Palette.line, width: 2), top: BorderSide(color: Palette.line, width: 2)),
                        borderRadius: const BorderRadius.only(topLeft: Radius.circular(6)),
                      ),
                    ),
                    // Spoken: by the message, whose action goes to it.
                    GestureDetector(
                      onLongPress: quote['webhook'] == true || quote['author'] is! String ? null : () => openProfile(quote['author'] as String),
                      child: EmojiText('@${quote['author_name']}',
                          store: store, style: TextStyle(fontSize: 13, fontWeight: FontWeight.w600, color: Palette.muted)),
                    ),
                    ...afterName(quote['tag'], app: false),
                    const SizedBox(width: 4),
                    Flexible(
                      fit: fit,
                      child: EmojiText(quote['text'] as String? ?? '',
                          store: store,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: 13, color: Palette.muted)),
                    ),
                  ]),
                ),
              )),
            Row(mainAxisSize: wide, crossAxisAlignment: CrossAxisAlignment.start, children: [
              if (!bare) ExcludeSemantics(child: SizedBox(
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
                            // Spoken: by the message, whose action opens it.
                            key: const ValueKey('webhook-avatar'),
                            onTap: () => showWebhookCard(context, store, msg, onViewHost: openProfile),
                            child: WebhookAvatar(store: store, name: name, picture: msg['webhook_avatar'] as Json?, radius: 20),
                          )
                        : GestureDetector(
                            // Spoken: by the message, whose action opens it.
                            key: const ValueKey('author-face'),
                            onTap: () => openProfile(msg['author'] as String),
                            onLongPress: () => openProfile(msg['author'] as String),
                            // Their own avatar, coloured by account (core's avatar_index), as
                            // Discord's; the role colour is the name's.
                            child: PersonAvatar(store: store, name: name, seed: msg['author'] as String, radius: 20),
                          ),
              )),
              if (!bare) const SizedBox(width: 10),
              Flexible(
                fit: fit,
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  if (!grouped)
                    ExcludeSemantics(child: Padding(
                      padding: const EdgeInsets.only(bottom: 2),
                      child: MessageHeading(who: [
                        Flexible(
                          child: GestureDetector(
                            onTap: webhook != null
                                ? () => showWebhookCard(context, store, msg, onViewHost: openProfile)
                                : () => openProfile(msg['author'] as String),
                            // A webhook's name isn't a person's: the
                            // message's own sheet there.
                            onLongPress: webhook != null ? null : () => openProfile(msg['author'] as String),
                            child: EmojiText(name,
                                store: store,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(fontWeight: FontWeight.w700, fontSize: 15.5, color: color ?? Palette.header)),
                          ),
                        ),
                        ...afterName(msg['tag']),
                      ], when: [
                        Text(Pure.whenLabel(msg['sent_at'] as int), style: TextStyle(fontSize: 11.5, color: Palette.muted)),
                        ...meta,
                      ]),
                    )),
                  ...content,
                ]),
              ),
            ]),
          ]),
        ))),
      ),
    );
  }

  /// What a screen reader offers beside the menu: all that others reach by
  /// a swipe, two taps, or a tap on one part of the message.
  Map<String, VoidCallback> _spokenActions(BuildContext context, List<Json> reactions, Json? quote, VoidCallback? quickReact) {
    final actions = messageActions(msg);
    void profile(String aci) => openPerson(context, store, aci);
    String named(Json r) => r['custom'] is Map ? Pure.spokenEmoji((r['custom'] as Map)['name'] as String? ?? '') : r['label'] as String? ?? '';
    final quick = quickReactionsOf(store).emoji.first;
    final webhook = msg['webhook'] as String?;
    final spans = spansOf(msg);
    return {
      if (actions.canReply) Pure.chatWords['reply'] as String: () => onReply != null ? onReply!(msg) : store.setReply(msg),
      if (quickReact != null && !reactions.any((r) => r['label'] == quick)) Pure.spokenDoes('react_with', quick): quickReact,
      if (actions.canReact)
        for (final r in reactions.take(5))
          Pure.spokenDoes(r['me'] == true || r['me_burst'] == true ? 'take_back' : 'react_with', named(r)): () => reactAs(store, msg, r),
      if (reactions.isNotEmpty) Pure.chatWords['view_reactions'] as String: () => showReactors(context, store, msg, reactions.first),
      if (quote != null && onQuote != null) Pure.spoken('go_to_quoted'): () => onQuote!(quote),
      for (final s in spans)
        if (s['link'] case final String url) Pure.spokenDoes('open_link', Uri.tryParse(url)?.host ?? url): () => openLink(store, url),
      Pure.spokenDoes('profile_of', webhook ?? msg['author_name'] as String? ?? ''): webhook != null
          ? () => showWebhookCard(context, store, msg, onViewHost: profile)
          : () => profile(msg['author'] as String),
      for (final s in spans)
        if (s['mention'] case final String aci)
          Pure.spokenDoes('profile_of', ((s['segment'] as Map?)?['text'] as String? ?? '').replaceFirst('@', '')): () => profile(aci),
      for (final s in spans)
        if (s['segment'] case final Json seg when seg['t'] == 'custom')
          Pure.spokenDoes('about_emoji', seg['name'] as String? ?? ''): () => showEmojiInfo(context, store, seg),
    };
  }

  Future<void> _actions(BuildContext context) async {
    // Don't let the composer grab focus (and the keyboard) when the sheet closes.
    FocusManager.instance.primaryFocus?.unfocus();
    // What we may do to it is core's (DESIGN.md, The message view).
    final actions = messageActions(msg);
    final canDelete = actions.canDelete;
    final pinned = msg['pinned'] == true;
    // Its rows in core's words (chat_words), the computer's too.
    final words = Pure.chatWords;
    // Overrides (or a timeout) can take reacting away here.
    final canReact = actions.canReact;
    // Copy Text where there's text to copy and, with Developer Mode on, its
    // ids below the rest: core's (copy_ids.dart).
    final copies = await copyItems(store, {'kind': 'message', 'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at']});
    final ids = [for (final c in copies) if (c['id'] == true) c];
    if (!context.mounted) return;
    // Super reactions (Discord's burst) are for server channels.
    final canBurst = canReact && !store.isHome;
    var burst = screenshotFlags.contains('super');
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      // In large text it's as tall as the screen, and stood under the clock.
      useSafeArea: true,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setSheet) => SafeArea(
          // With Developer Mode's ids, more than a short phone holds.
          child: SingleChildScrollView(
              child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 12, 12, 8),
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              if (canBurst)
                Padding(
                  padding: const EdgeInsets.only(bottom: 10),
                  child: Row(children: [
                    Expanded(
                      child: Text(burst ? Pure.chat('message', 'super_note') : Pure.chat('message', 'react'),
                          style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: Palette.muted)),
                    ),
                    FilterChip(
                      avatar: Icon(Icons.auto_awesome_rounded, size: 16, color: burst ? superGlow : Palette.muted),
                      label: Text(Pure.chat('message', 'super_short')),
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
                    Semantics(button: true, label: Pure.spokenDoes('react_with', e), child: InkWell(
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
                          child: ExcludeSemantics(child: EmojiGlyph(e, store: store, size: 24)),
                        ),
                      ),
                    )),
                  Semantics(button: true, label: words['add_reaction'] as String, child: InkWell(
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
                  )),
                ]),
              if (store.emoji.isNotEmpty && canReact) ...[
                Padding(
                  padding: const EdgeInsets.fromLTRB(4, 14, 4, 6),
                  child: Text(Pure.chat('emoji', 'servers'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                ),
                Wrap(spacing: 8, runSpacing: 8, children: [
                  for (final e in store.emoji)
                    Tooltip(
                      message: ':${e['name']}:',
                      excludeFromSemantics: true,
                      child: Semantics(button: true, label: Pure.spokenDoes('react_with', Pure.spokenEmoji(e['name'] as String)), child: InkWell(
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
                      )),
                    ),
                ]),
              ],
              const SizedBox(height: 12),
              const Divider(),
              // Where the composer it goes in is open: core's (not in an
              // archived thread, say).
              if (actions.canReply)
                ListTile(
                  leading: const Icon(Icons.reply_rounded),
                  title: Text(words['reply'] as String),
                  onTap: () {
                    Navigator.pop(ctx);
                    onReply != null ? onReply!(msg) : store.setReply(msg);
                  },
                ),
              if (actions.canForward) forwardMessageTile(context, ctx, store, msg),
              if (!store.isHome && msg['deleted'] != true && store.channel?['can_send'] == true)
                AppsTiles(store: store, kind: 'message', onUse: (name) {
                  Navigator.pop(ctx);
                  store.useOnMessage(msg, name);
                }),
              if (actions.canThread && !inThread)
                ListTile(
                  leading: const Icon(Icons.forum_outlined),
                  title: Text(words['create_thread'] as String),
                  onTap: () {
                    Navigator.pop(ctx);
                    startThread(context, store, msg);
                  },
                ),
              // Each GIF core says may be saved, as the computer stars each.
              for (final (n, i) in actions.saveGifs.indexed)
                ListTile(
                  key: ValueKey('save-gif-$i'),
                  leading: const Icon(Icons.star_outline_rounded),
                  title: Text(Pure.gifSaveLabel(n + 1, actions.saveGifs.length)),
                  subtitle: n == 0 ? Text(Pure.gifWords['save_note'] as String) : null,
                  onTap: () {
                    Navigator.pop(ctx);
                    saveGif(store, msg, index: i);
                  },
                ),
              for (final c in copies)
                if (c['id'] != true) copyTile(ctx, c),
              if (actions.canPin)
                ListTile(
                  leading: Icon(pinned ? Icons.push_pin_outlined : Icons.push_pin_rounded),
                  title: Text((pinned ? words['unpin_message'] : words['pin_message']) as String),
                  subtitle: pinned ? null : Text(words['pin_note'] as String),
                  onTap: () {
                    Navigator.pop(ctx);
                    store.pin(msg, !pinned);
                  },
                ),
              // Core's can_mark_unread (mark_unread.dart).
              if (actions.canMarkUnread) markUnreadMessageTile(ctx, store, msg),
              if (actions.canEdit && onEdit != null)
                ListTile(
                  leading: const Icon(Icons.edit_rounded),
                  title: Text(words['edit_message'] as String),
                  onTap: () {
                    Navigator.pop(ctx);
                    onEdit!(msg);
                  },
                ),
              for (final a in store.attachmentsOf(msg))
                ListTile(
                  leading: const Icon(Icons.ios_share_rounded),
                  title: Text(Pure.chatLine('share_file', {'file': attachmentName(a)}), maxLines: 1, overflow: TextOverflow.ellipsis),
                  onTap: () {
                    Navigator.pop(ctx);
                    store.openAttachment(a, share: true);
                  },
                ),
              if (actions.canReport) reportMessageTile(context, ctx, store, msg),
              if (canDelete)
                ListTile(
                  leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
                  title: Text(words['delete_message'] as String, style: TextStyle(color: Palette.danger)),
                  subtitle: msg['is_me'] == true ? null : Text(words['delete_admin_note'] as String),
                  onTap: () async {
                    Navigator.pop(ctx);
                    // Ours or, as an admin, someone else's: asked of core
                    // either way, as Signal and Discord ask.
                    final ask = Pure.deleteMessageConfirm(msg['author_name'] as String? ?? '', msg['is_me'] == true);
                    if (!await confirmAsk(context, store, ask)) return;
                    store.deleteMessage(msg);
                  },
                ),
              if (ids.isNotEmpty) ...[const Divider(), for (final c in ids) copyTile(ctx, c)],
            ]),
          )),
        ),
      ),
    );
  }
}

/// A reaction's chip, tapped: ours is taken back (a super one if that's all
/// we gave), or a plain one added.
Future<void> reactAs(GuildStore store, Json msg, Json r) => r['me'] != true && r['me_burst'] == true
    ? store.react(msg, r['emoji'] as Json, false, burst: true)
    : store.react(msg, r['emoji'] as Json, r['me'] != true);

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
    final glow = bursts > 0;
    final on = Palette.on(context);
    final still = MediaQuery.disableAnimationsOf(context);
    return Tooltip(
      // Core's words, the computer's too.
      message: Pure.reactionTip(r),
      child: InkWell(
        borderRadius: BorderRadius.circular(8),
        onTap: !messageActions(widget.msg).canReact ? null : () => reactAs(store, widget.msg, r),
        // Spoken: by the message, whose actions add it, take it back and list who.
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
                  color: glow ? const Color(0xFF3B2F4A) : (me ? on.mention : on.sidebar),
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
            ReactionGlyph(store: store, r: r, size: 18),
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
        Flexible(child: Text(Pure.chat('message', 'only_you'), style: TextStyle(fontSize: 12, color: muted))),
        Text(' · ', style: TextStyle(fontSize: 12, color: muted)),
        Semantics(container: true, button: true, child: InkWell(
          onTap: () => store.dismissEphemeral(msg),
          child: Text(Pure.chat('message', 'dismiss'), style: TextStyle(fontSize: 12, color: Palette.link)),
        )),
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
                  backgroundColor: Palette.on(context).rail,
                  side: BorderSide(color: Palette.on(context).sidebar),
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
              _ => (Palette.on(context).rail, Palette.header),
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

/// Above the first message here of a channel that may not begin there:
/// core's [line], and whether we've asked for more.
class HistoryPagingRow extends StatelessWidget {
  const HistoryPagingRow({super.key, required this.line, required this.asking});
  final String line;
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
          Flexible(child: Text(line, style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: Palette.muted))),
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
              Text(Pure.appWords['pinned_messages'] as String, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            ]),
          ),
          const Divider(height: 1),
          Expanded(
            child: pins.isEmpty
                ? Center(
                    child: Padding(
                      padding: const EdgeInsets.all(24),
                      child: Text(Pure.chat('message', 'no_pins'),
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
                        // Jump and Unpin, as the computer's pins have them:
                        // Unpin only where core's can_pin says (a timeout,
                        // or a chat we can't post in, holds pins).
                        Positioned(
                          right: 4,
                          top: 4,
                          child: Row(mainAxisSize: MainAxisSize.min, children: [
                            TextButton(
                              onPressed: () {
                                Navigator.pop(ctx);
                                final m = pins[i];
                                store.jumpToMessage(m['group'] as String? ?? store.group!, m['author'] as String, (m['sent_at'] as num).toInt(),
                                    server: store.isHome ? null : store.serverId);
                              },
                              child: Text(Pure.chat('message', 'jump')),
                            ),
                            if (messageActions(pins[i]).canPin)
                              IconButton(
                                tooltip: Pure.chat('message', 'unpin'),
                                icon: Icon(Icons.close, size: 18, color: Palette.muted),
                                onPressed: () {
                                  Navigator.pop(ctx);
                                  store.pin(pins[i], false);
                                },
                              ),
                          ]),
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
