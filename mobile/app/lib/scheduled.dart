// Scheduled messages (docs/design/scheduled-messages.md): a long press on
// Send has times to send at instead, as Signal has on Android; a line over
// the box opens what's waiting there, to send now, put off, edit or delete.
// Core keeps them, sends them at their time and has the words; this draws
// them, as the computer's app/scheduled.rs does. What wakes the phone for
// one, or reminds its person where it can't be woken, is
// scheduled_alarms.dart.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show CustomSemanticsAction;

import 'attachments.dart' show PickedFile;
import 'background.dart' show NativeBackground;
import 'chat_style.dart' show MineIcon;
import 'composer_lists.dart';
import 'copied.dart';
import 'downloads.dart' show PhotoQualityRow;
import 'mention_field.dart';
import 'messages.dart' show MessageTile;
import 'mod_reason.dart' show confirmAsk;
import 'native.dart' show NativeError;
import 'pure.dart';
import 'row_sheet.dart';
import 'scheduled_alarms.dart' show LaterAlarms, laterRuns;
import 'store.dart';
import 'theme.dart';

String _saying(Object e) => e is NativeError ? e.text ?? e.message : '$e';

extension Scheduling on GuildStore {
  /// [text] and [files] go at [due] (ms), in [group] or its [thread].
  /// Whether core took it: refused, its words are said, and the composer
  /// puts back what was typed.
  Future<bool> schedule(int due,
      {required String group, String text = '', List<PickedFile> files = const [], Json? reply, String? thread, bool viewOnce = false}) async {
    var taken = false;
    await run(() async {
      await guild.call('schedule', {
        'group': group,
        'text': text,
        'files': [for (final f in files) f.path],
        if (reply != null) 'reply_to': {'group': reply['group'] ?? group, 'author': reply['author'], 'sent_at': reply['sent_at']},
        if (thread != null) 'thread': thread,
        if (viewOnce) 'view_once': true,
        if (PhotoQualityRow.picked(files) case final String photos) 'photos': photos,
        'due': due,
      });
      taken = true;
    });
    return taken;
  }

  /// Delete Chat's question about [group], a 1:1 chat called [name].
  Future<Json> askDeletingChat(String group, String name) async {
    try {
      if (await guild.call('delete_chat_ask', {'group': group, 'name': name}) case final Map ask) return ask.cast();
    } catch (_) {
      // The session is going: the question alone.
    }
    return Pure.deleteChatConfirm(name);
  }

  /// Before [leaving] ("backup" or "move") what scheduled messages don't
  /// come along with: whether to go on.
  Future<bool> askLeavingScheduled(BuildContext context, String leaving) async {
    final ask = await guild.call('scheduled_leaving', {'leaving': leaving}).catchError((_) => null) as Map?;
    if (ask == null) return true;
    return context.mounted && await confirmAsk(context, this, ask.cast<String, dynamic>());
  }
}

/// Send: a long press on it schedules instead ([onSchedule], where that can
/// be). [onSend] null: it can't go now; it may still be scheduled.
class SendButton extends StatelessWidget {
  const SendButton({super.key, required this.onSend, this.onSchedule, this.mine});
  final VoidCallback? onSend;
  final VoidCallback? onSchedule;

  /// The chat's colour (chat_style.dart), or the theme's.
  final Json? mine;

  @override
  Widget build(BuildContext context) => TooltipTheme(
        // Its long press is ours.
        data: const TooltipThemeData(triggerMode: TooltipTriggerMode.manual),
        child: MergeSemantics(
          child: Semantics(
            onLongPressHint: onSchedule == null ? null : _words['schedule'] as String,
            // (VoiceOver has no way to hold it.)
            customSemanticsActions: onSchedule == null ? null : {CustomSemanticsAction(label: _words['schedule'] as String): onSchedule!},
            // Around the button: a disabled one (slowmode's) takes no long
            // press itself.
            child: GestureDetector(
              onLongPress: onSchedule == null
                  ? null
                  : () {
                      Feedback.forLongPress(context);
                      onSchedule!();
                    },
              child: IconButton(
                tooltip: Pure.chat('composer', 'send'),
                onPressed: onSend,
                icon: switch (mine) {
                  final m? when onSend != null => MineIcon(Icons.send_rounded, mine: m),
                  _ => Icon(Icons.send_rounded, color: onSend != null ? Palette.blurple : Palette.muted),
                },
              ),
            ),
          ),
        ),
      );
}

Map<String, dynamic> get _words => Pure.scheduleWords(laterRuns());

/// What has to be so for one to go from this phone.
class _Note extends StatelessWidget {
  const _Note();

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: Listenable.merge([NativeBackground.stays, LaterAlarms.reminds]),
        builder: (context, _) => Padding(
          padding: const EdgeInsets.fromLTRB(16, 8, 16, 16),
          child: Text(_words['note'] as String, style: TextStyle(fontSize: 12.5, color: Palette.muted, height: 1.35)),
        ),
      );
}

Widget _title(String text) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
      child: Text(text, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
    );

/// The times on offer, and one to pick: when (ms), or null.
Future<int?> showScheduleTimes(BuildContext context) async {
  final w = _words;
  final at = await showRows<int>(context, (ctx) => [
        _title(w['schedule'] as String),
        for (final o in Pure.scheduleOffers())
          ListTile(
            leading: Icon(o['night'] == true ? Icons.nightlight_outlined : Icons.wb_sunny_outlined),
            title: Text(o['label'] as String),
            onTap: () => Navigator.pop(ctx, o['at'] as int),
          ),
        ListTile(
          key: const ValueKey('schedule-pick'),
          leading: const Icon(Icons.edit_calendar_outlined),
          title: Text(w['pick'] as String),
          onTap: () => Navigator.pop(ctx, 0),
        ),
        const _Note(),
      ]);
  if (at != 0) return at;
  return context.mounted ? pickScheduleTime(context, title: w['schedule'] as String) : null;
}

/// A day and a time, as Signal asks for them: [start] (ms) to begin with.
Future<int?> pickScheduleTime(BuildContext context, {required String title, int? start}) =>
    showModalBottomSheet<int>(context: context, isScrollControlled: true, useSafeArea: true, builder: (_) => _PickTime(title: title, start: start ?? Pure.scheduleFirstPick()));

class _PickTime extends StatefulWidget {
  const _PickTime({required this.title, required this.start});
  final String title;
  final int start;

  @override
  State<_PickTime> createState() => _PickTimeState();
}

class _PickTimeState extends State<_PickTime> {
  late var _at = DateTime.fromMillisecondsSinceEpoch(widget.start);

  Future<void> _day() async {
    final now = DateTime.now();
    final d = await showDatePicker(context: context, initialDate: _at, firstDate: DateTime(now.year, now.month, now.day), lastDate: now.add(const Duration(days: 366)));
    if (d != null && mounted) setState(() => _at = DateTime(d.year, d.month, d.day, _at.hour, _at.minute));
  }

  Future<void> _time() async {
    final t = await showTimePicker(context: context, initialTime: TimeOfDay.fromDateTime(_at));
    if (t != null && mounted) setState(() => _at = DateTime(_at.year, _at.month, _at.day, t.hour, t.minute));
  }

  @override
  Widget build(BuildContext context) {
    final due = _at.millisecondsSinceEpoch;
    final no = Pure.scheduleRefusal(due);
    final words = MaterialLocalizations.of(context);
    return SafeArea(
      child: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          _title(widget.title),
          ListTile(key: const ValueKey('schedule-day'), leading: const Icon(Icons.calendar_today_outlined), title: Text(words.formatFullDate(_at)), onTap: _day),
          ListTile(
            key: const ValueKey('schedule-time'),
            leading: const Icon(Icons.schedule_rounded),
            title: Text(words.formatTimeOfDay(TimeOfDay.fromDateTime(_at), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))),
            onTap: _time,
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Text(no ?? Pure.scheduleLabel(due), textAlign: TextAlign.center, style: TextStyle(color: no == null ? Palette.text : Palette.danger)),
              const SizedBox(height: 8),
              FilledButton(key: const ValueKey('schedule-send'), onPressed: no == null ? () => Navigator.pop(context, due) : null, child: Text(_words['schedule_send'] as String)),
            ]),
          ),
          const _Note(),
        ]),
      ),
    );
  }
}

/// What's waiting in a chat (or one thread of it; neither: everywhere), read
/// again as it changes.
class _Waiting extends ChangeNotifier {
  _Waiting(this.store, {this.group, this.thread}) {
    _sub = store.guild.changes.where((c) => c['type'] == 'scheduled').listen((_) => load());
    load();
  }
  final GuildStore store;
  final String? group, thread;
  late final StreamSubscription<Json> _sub;
  bool _gone = false;

  List<Json> items = const [];

  /// Everywhere's: what couldn't be read back, until it's been seen.
  List<String> unreadable = const [];
  String bar = '';
  bool alert = false;

  Future<void> load() async {
    try {
      final v = await store.guild.call('scheduled', {if (group != null) 'chat': group, if (thread != null) 'thread': thread}) as Map?;
      if (_gone || v == null) return;
      items = (v['items'] as List).cast<Json>();
      unreadable = ((v['unreadable'] as List?) ?? const []).cast<String>();
      bar = v['bar'] as String;
      alert = v['alert'] == true;
      notifyListeners();
    } catch (_) {
      // The session has gone; so has this, soon.
    }
  }

  @override
  void dispose() {
    _gone = true;
    _sub.cancel();
    super.dispose();
  }
}

/// Over a composer: how many wait there, or that one wasn't sent.
class ScheduledBar extends StatefulWidget {
  ScheduledBar({required this.store, required this.group, this.thread}) : super(key: ValueKey('scheduled-bar $group $thread'));
  final GuildStore store;
  final String group;
  final String? thread;

  @override
  State<ScheduledBar> createState() => _ScheduledBarState();
}

class _ScheduledBarState extends State<ScheduledBar> {
  late final _waiting = _Waiting(widget.store, group: widget.group, thread: widget.thread);

  @override
  void dispose() {
    _waiting.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: _waiting,
        builder: (context, _) => _waiting.bar.isEmpty
            ? const SizedBox.shrink()
            : ScheduledLine(
                text: _waiting.bar,
                alert: _waiting.alert,
                onTap: () => showScheduled(context, widget.store, group: widget.group, thread: widget.thread),
              ),
      );
}

/// The line that opens the list: over a composer, or on Home for what
/// couldn't be sent.
class ScheduledLine extends StatelessWidget {
  const ScheduledLine({super.key, required this.text, required this.alert, required this.onTap});
  final String text;
  final bool alert;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Material(
        color: alert ? Palette.danger.withValues(alpha: 0.18) : Palette.on(context).sidebar,
        child: Semantics(button: true, child: InkWell(
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 10, 16, 10),
            child: Row(children: [
              Icon(alert ? Icons.error_outline_rounded : Icons.schedule_send_outlined, size: 18, color: alert ? Palette.danger : Palette.muted),
              const SizedBox(width: 10),
              Expanded(child: Text(text, style: TextStyle(color: alert ? Palette.header : Palette.text))),
              const SizedBox(width: 10),
              Text(_words['see_all'] as String, style: TextStyle(color: Palette.link, fontWeight: FontWeight.w600)),
            ]),
          ),
        )),
      );
}

/// What's waiting there (nowhere named: everywhere).
Future<void> showScheduled(BuildContext context, GuildStore store, {String? group, String? thread}) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) => _ScheduledSheet(store: store, group: group, thread: thread),
    );

class _ScheduledSheet extends StatefulWidget {
  const _ScheduledSheet({required this.store, this.group, this.thread});
  final GuildStore store;
  final String? group, thread;

  @override
  State<_ScheduledSheet> createState() => _ScheduledSheetState();
}

class _ScheduledSheetState extends State<_ScheduledSheet> {
  GuildStore get store => widget.store;
  late final _waiting = _Waiting(store, group: widget.group, thread: widget.thread);

  /// What became of the last thing done here.
  String? _said;

  @override
  void dispose() {
    // Closed: what couldn't be read back has been seen.
    if (_waiting.unreadable.isNotEmpty) store.guild.call('unreadable_seen').ignore();
    _waiting.dispose();
    super.dispose();
  }

  /// Whether core did it, and its answer; refused, why is said.
  Future<(bool, dynamic)> _ask(String method, Json args) async {
    try {
      return (true, await store.guild.call(method, args));
    } catch (e) {
      if (mounted) setState(() => _said = _saying(e));
      return (false, null);
    }
  }

  /// Open it to be changed, [change] it, and close it if that didn't: it
  /// doesn't go meanwhile, and if its time came we say so.
  Future<void> _held(int id, Future<bool> Function() change) async {
    if (!(await _ask('open_scheduled', {'id': id})).$1) return;
    var changed = false;
    try {
      changed = await change();
    } finally {
      if (!changed) {
        final (_, told) = await _ask('close_scheduled', {'id': id});
        if (told is String && mounted) setState(() => _said = told);
      }
    }
  }

  Future<void> _do(Json v, String act) async {
    final id = v['id'] as int;
    setState(() => _said = null);
    switch (act) {
      case 'send_now':
        await _ask('send_scheduled_now', {'id': id});
      case 'copy':
        await copyOnly((v['message'] as Json)['body'] as String, Copying.text);
      case 'delete':
        if (await confirmAsk(context, store, (_words['delete'] as Map).cast<String, dynamic>())) await _ask('delete_scheduled', {'id': id});
      case 'reschedule':
        await _held(id, () async {
          final first = Pure.scheduleFirstPick(), was = v['due'] as int;
          final due = await pickScheduleTime(context, title: _words['reschedule'] as String, start: was > first ? was : first);
          return due != null && (await _ask('reschedule', {'id': id, 'due': due})).$1;
        });
      case 'edit':
        await _held(id, () async {
          final done = await showModalBottomSheet<(String?,)>(
            context: context,
            isScrollControlled: true,
            useSafeArea: true,
            builder: (_) => _EditScheduled(store: store, view: v),
          );
          if (done?.$1 case final told? when mounted) setState(() => _said = told);
          return done != null;
        });
    }
  }

  void _menu(Json v) => showRows<void>(context, (ctx) => [
        for (final a in (v['actions'] as List).cast<Json>())
          ListTile(
            leading: Icon(
              switch (a['act']) {
                'reschedule' => Icons.event_repeat_outlined,
                'send_now' => Icons.send_rounded,
                'edit' => Icons.edit_outlined,
                'copy' => Icons.copy_rounded,
                _ => Icons.delete_outline_rounded,
              },
              color: a['danger'] == true ? Palette.danger : null,
            ),
            title: Text(a['label'] as String, style: a['danger'] == true ? TextStyle(color: Palette.danger) : null),
            onTap: () {
              Navigator.pop(ctx);
              _do(v, a['act'] as String);
            },
          ),
      ]);

  @override
  Widget build(BuildContext context) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.85),
          child: ListenableBuilder(
            listenable: _waiting,
            builder: (context, _) => Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              _title(_words['title'] as String),
              if (_said != null)
                Container(
                  key: const ValueKey('scheduled-said'),
                  color: Palette.danger.withValues(alpha: 0.18),
                  padding: const EdgeInsets.fromLTRB(16, 10, 16, 10),
                  child: Semantics(liveRegion: true, child: Text(_said!, style: TextStyle(color: Palette.header))),
                ),
              Flexible(
                child: _waiting.items.isEmpty && _waiting.unreadable.isEmpty
                    ? Padding(
                        padding: const EdgeInsets.all(32),
                        child: Text(_words['none'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                      )
                    : ListView.separated(
                        shrinkWrap: true,
                        itemCount: _waiting.unreadable.length + _waiting.items.length,
                        separatorBuilder: (_, __) => const Divider(height: 1),
                        itemBuilder: (_, i) => switch (i - _waiting.unreadable.length) {
                          // First, as nothing can be done about them but to read it.
                          < 0 => Padding(
                              padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
                              child: Text(_waiting.unreadable[i], style: TextStyle(color: Palette.danger)),
                            ),
                          final at => _row(_waiting.items[at]),
                        },
                      ),
              ),
              const _Note(),
            ]),
          ),
        ),
      );

  Widget _row(Json v) {
    final small = TextStyle(fontSize: 13, color: Palette.muted);
    final missed = v['missed'] as String?;
    return Semantics(button: true, child: InkWell(
      key: ValueKey('scheduled-${v['id']}'),
      onTap: () => _menu(v),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 10, 4, 10),
        child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(Pure.scheduleLabel(v['due'] as int), style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
              if (widget.group == null && (v['title'] as String).isNotEmpty) Text(v['title'] as String, style: small),
              if (v['thread_line'] case final String line) Text(line, style: small),
              if (missed != null) Text(missed, style: TextStyle(fontSize: 13, color: Palette.danger)),
              if (v['view_once'] == true)
                Padding(padding: const EdgeInsets.only(top: 4), child: Icon(Icons.timer_outlined, size: 18, color: Palette.muted))
              else
                // As it will look: not to be pressed yet.
                IgnorePointer(child: MessageTile(store: store, msg: v['message'] as Json, grouped: true, compact: true)),
            ]),
          ),
          IconButton(tooltip: MaterialLocalizations.of(context).showMenuTooltip, icon: const Icon(Icons.more_vert_rounded), onPressed: () => _menu(v)),
        ]),
      ),
    ));
  }
}

/// One's text, to change: gives what to say, once it's saved.
class _EditScheduled extends StatefulWidget {
  const _EditScheduled({required this.store, required this.view});
  final GuildStore store;
  final Json view;

  @override
  State<_EditScheduled> createState() => _EditScheduledState();
}

class _EditScheduledState extends State<_EditScheduled> {
  final _text = MentionController();
  final _focus = FocusNode();
  late final _lists = ComposerLists(store: widget.store, text: _text, focus: _focus, noCommands: () => true, thread: widget.view['group'] as String?);
  String? _error;
  bool _saving = false;

  @override
  void initState() {
    super.initState();
    final (body, picked) = sourceForBox(widget.store, {...widget.view['message'] as Json, 'source': widget.view['source']});
    _text.setWithMentions(body, picked);
  }

  @override
  void dispose() {
    _lists.dispose();
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (_saving) return;
    _saving = true;
    try {
      final text = await encodeMentions(widget.store, _text);
      final told = await widget.store.guild.call('edit_scheduled', {'id': widget.view['id'], 'text': text}) as String?;
      if (mounted) Navigator.pop(context, (told,));
    } catch (e) {
      if (mounted) setState(() => _error = _saying(e));
    } finally {
      _saving = false;
    }
  }

  @override
  Widget build(BuildContext context) => Padding(
        padding: EdgeInsets.fromLTRB(0, 0, 0, MediaQuery.viewInsetsOf(context).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              _title(_words['editing'] as String),
              ComposerListsView(lists: _lists),
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 4, 16, 16),
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  TextField(
                    key: const ValueKey('scheduled-text'),
                    controller: _text,
                    focusNode: _focus,
                    autofocus: true,
                    minLines: 1,
                    maxLines: 8,
                    textCapitalization: TextCapitalization.sentences,
                    decoration: InputDecoration(filled: true, fillColor: Palette.input, errorText: _error, errorMaxLines: 4),
                  ),
                  const SizedBox(height: 12),
                  FilledButton(key: const ValueKey('scheduled-save'), onPressed: _save, child: Text(_words['save'] as String)),
                ]),
              ),
            ]),
          ),
        ),
      );
}
