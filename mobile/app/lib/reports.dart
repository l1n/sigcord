// Reporting (see DESIGN.md, Reporting). Report message (the message sheet)
// and Report (a member's sheet) go to the server's moderators, and say who
// will see them; moderators read and act on them in Reports (the server
// menu). Report spam (a request's bar, a 1:1 chat's or group's menu) tells
// Signal, as Signal's own apps do.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'fit_title.dart';
import 'mod_reason.dart';
import 'native.dart' show NativeError;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// A word of these screens, asked of core (guild_core::server_words::reports).
String _w(String key) => Pure.serverWords('reports')[key] as String;

/// The message sheet's tile.
Widget reportMessageTile(BuildContext context, BuildContext sheet, GuildStore store, Json msg) => ListTile(
      key: const ValueKey('report-message'),
      leading: Icon(Icons.flag_outlined, color: Palette.danger),
      // Core's words (chat_words), the computer's too.
      title: Text(Pure.chatWords['report_message'] as String, style: TextStyle(color: Palette.danger)),
      subtitle: Text(Pure.chatWords['report_note'] as String),
      onTap: () {
        Navigator.pop(sheet);
        showReportMessage(context, store, msg);
      },
    );

/// The member sheet's tile, Report (report_words), as Block: the form names them.
Widget reportMemberTile(BuildContext context, BuildContext sheet, GuildStore store, String aci) => ListTile(
      key: const ValueKey('report-member'),
      leading: Icon(Icons.flag_outlined, color: Palette.danger),
      title: Text(Pure.reportWords['report'] as String, style: TextStyle(color: Palette.danger)),
      subtitle: Text(_w('to_moderators')),
      onTap: () {
        Navigator.pop(sheet);
        showReportMember(context, store, aci);
      },
    );

/// What the form gives back.
typedef ReportChoice = ({String reason, String note});

Future<void> showReportMessage(BuildContext context, GuildStore store, Json msg) async {
  final about = {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at']};
  await _report(context, store, 'report_message_audience', about, 'report_message', about);
}

Future<void> showReportMember(BuildContext context, GuildStore store, String aci) async {
  final about = {'server': store.serverId, 'member': aci};
  await _report(context, store, 'report_member_audience', about, 'report_member', about);
}

Future<void> _report(BuildContext context, GuildStore store, String ask, Json askParams, String send, Json sendParams) async {
  final Json audience;
  try {
    audience = await store.guild.call(ask, askParams) as Json;
  } on NativeError catch (e) {
    store.showNotice('$e');
    return;
  }
  if (!context.mounted) return;
  final choice = await showModalBottomSheet<ReportChoice>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => ReportForm(store: store, audience: audience),
  );
  if (choice == null) return;
  await store.run(() async {
    final sent = await store.guild.call(send, {...sendParams, 'reason': choice.reason, 'note': choice.note}) as Json;
    store.showNotice(sent['text'] as String);
  });
}

/// The form: why, an optional note, and who will see it. Its title comes
/// on the audience ("Report Message", "Report Ada").
class ReportForm extends StatefulWidget {
  const ReportForm({super.key, required this.store, required this.audience, this.reason});
  final GuildStore store;
  final Json audience;

  /// Picked already (the screenshots).
  final String? reason;

  @override
  State<ReportForm> createState() => _ReportFormState();
}

class _ReportFormState extends State<ReportForm> {
  late String? reason = widget.reason;
  final note = TextEditingController();

  // Emoji in the quote are drawn once the store has segmented them.
  void _redraw() => setState(() {});

  @override
  void initState() {
    super.initState();
    widget.store.addListener(_redraw);
  }

  @override
  void dispose() {
    widget.store.removeListener(_redraw);
    note.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final a = widget.audience;
    final words = Pure.reportWords;
    final quote = a['quote'] as String? ?? '';
    final canSend = a['can_send'] == true;
    final help = switch (reason) {
      'minor_safety' => a['minor_safety'] as String?,
      'self_harm' => a['self_harm'] as String?,
      _ => null,
    };
    return SafeArea(
      child: Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.9),
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              // It may hold their name: EmojiText, as names are drawn.
              EmojiText(a['title'] as String? ?? '', store: widget.store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              if (quote.isNotEmpty) ...[
                const SizedBox(height: 10),
                Container(
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    EmojiText(a['member_name'] as String? ?? '', store: widget.store, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
                    const SizedBox(height: 2),
                    EmojiText(quote, store: widget.store, maxLines: 4),
                  ]),
                ),
              ],
              const SizedBox(height: 12),
              Text((words['why'] as String).toUpperCase(), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              for (final r in ((a['reasons'] as List?) ?? []).cast<Json>())
                ListTile(
                  key: ValueKey('reason-${r['id']}'),
                  dense: true,
                  contentPadding: EdgeInsets.zero,
                  leading: Icon(reason == r['id'] ? Icons.radio_button_checked_rounded : Icons.radio_button_unchecked_rounded,
                      color: reason == r['id'] ? Palette.accent : Palette.muted),
                  title: Text(r['label'] as String? ?? ''),
                  onTap: () => setState(() => reason = r['id'] as String?),
                ),
              if (help != null)
                Container(
                  key: const ValueKey('report-help'),
                  margin: const EdgeInsets.only(top: 6),
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(
                    color: Palette.warning.withValues(alpha: 0.12),
                    border: Border.all(color: Palette.warning),
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Text(help, style: const TextStyle(fontSize: 13.5)),
                ),
              const SizedBox(height: 10),
              TextField(
                key: const ValueKey('report-note'),
                controller: note,
                maxLength: Pure.limits['report_note'] as int,
                minLines: 1,
                maxLines: 4,
                decoration: InputDecoration(labelText: words['note_label'] as String, hintText: words['note_hint'] as String),
              ),
              Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Icon(Icons.shield_outlined, size: 16, color: canSend ? Palette.muted : Palette.danger),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(a['text'] as String? ?? '',
                      key: const ValueKey('report-audience'), style: TextStyle(fontSize: 12.5, color: canSend ? Palette.muted : Palette.danger)),
                ),
              ]),
              const SizedBox(height: 10),
              OverflowBar(alignment: MainAxisAlignment.end, overflowAlignment: OverflowBarAlignment.end, spacing: 8, overflowSpacing: 4, children: [
                TextButton(onPressed: () => Navigator.pop(context), child: Text(Pure.button('cancel'))),
                FilledButton(
                  key: const ValueKey('report-send'),
                  style: FilledButton.styleFrom(backgroundColor: Palette.dangerFill),
                  onPressed: reason != null && canSend ? () => Navigator.pop(context, (reason: reason!, note: note.text.trim())) : null,
                  child: Text(words['send'] as String),
                ),
              ]),
            ]),
          ),
        ),
      ),
    );
  }
}

/// The server menu's Reports, for its moderators, with how many wait.
class ReportsTile extends StatefulWidget {
  const ReportsTile({super.key, required this.store, required this.onTap});
  final GuildStore store;
  final VoidCallback onTap;
  @override
  State<ReportsTile> createState() => _ReportsTileState();
}

class _ReportsTileState extends State<ReportsTile> {
  late final Future<dynamic> _reports = widget.store.guild.call('reports', {'server': widget.store.serverId}).catchError((_) => null);

  @override
  Widget build(BuildContext context) => FutureBuilder<dynamic>(
        future: _reports,
        builder: (context, snap) {
          final r = snap.data;
          if (r is! Json || r['moderator'] != true) return const SizedBox.shrink();
          final open = (r['open'] as int?) ?? 0;
          return ListTile(
            key: const ValueKey('menu-reports'),
            leading: Badge(isLabelVisible: open > 0, label: Text('$open'), child: const Icon(Icons.flag_outlined)),
            title: Text(_w('title')),
            subtitle: Text(_w('title_note')),
            onTap: widget.onTap,
          );
        },
      );
}

Future<void> showReports(BuildContext context, GuildStore store) async {
  await Navigator.of(context).push(MaterialPageRoute(builder: (_) => ReportsScreen(store: store, server: store.serverId!)));
}

/// The moderators' Reports: newest open first, each with what they may do.
class ReportsScreen extends StatefulWidget {
  const ReportsScreen({super.key, required this.store, required this.server});
  final GuildStore store;
  final String server;
  @override
  State<ReportsScreen> createState() => _ReportsScreenState();
}

class _ReportsScreenState extends State<ReportsScreen> {
  Json? data;
  StreamSubscription<Json>? _sub;

  // Emoji in quotes and notes are drawn once the store has segmented them.
  void _redraw() => setState(() {});

  @override
  void initState() {
    super.initState();
    _load();
    _sub = widget.store.guild.changes.where((c) => c['type'] == 'reports' && c['server'] == widget.server).listen((_) => _load());
    widget.store.addListener(_redraw);
  }

  @override
  void dispose() {
    widget.store.removeListener(_redraw);
    _sub?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final r = await widget.store.guild.call('reports', {'server': widget.server}) as Json;
      if (mounted) setState(() => data = r);
    } catch (_) {
      if (mounted) setState(() => data = {'moderator': false, 'reports': []});
    }
  }

  /// An action on a report, as core lists it ([a]: its id, label and
  /// question): asked first when it has a question, with its Reason box
  /// for a time out, kick or ban (to the audit log, as from a member's
  /// sheet).
  Future<void> _act(Json v, Json a) async {
    final ask = a['confirm'] as Json?;
    final why = ask == null ? '' : await confirmModeration(context, widget.store, ask);
    if (why == null || !mounted) return;
    await widget.store.run(() => widget.store.guild.call('act_on_report', {
          'server': widget.server,
          'id': v['id'],
          'action': a['id'],
          if (why.isNotEmpty) 'reason': why,
        }));
    await _load();
  }

  void _jump(Json v) {
    Navigator.of(context).pop();
    widget.store.jumpToMessage(v['group'] as String, v['member'] as String, v['sent_at'] as int, server: v['server'] as String?);
  }

  Widget _card(Json v) {
    final open = v['status'] == null;
    final store = widget.store;
    final quote = v['quote'] as String? ?? '';
    final files = (v['files'] as int?) ?? 0;
    final note = v['note'] as String? ?? '';
    final help = v['help'] as String? ?? '';
    final what = Pure.serverLine('report_what', {'name': v['member_name'] as String? ?? '', 'channel': v['channel'] as String?});
    return Opacity(
      key: ValueKey('report-${v['id']}'),
      opacity: open ? 1 : 0.7,
      child: Container(
        margin: const EdgeInsets.fromLTRB(12, 6, 12, 6),
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(10), border: Border.all(color: Palette.divider)),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            Icon(Icons.flag_outlined, size: 18, color: open ? Palette.danger : Palette.muted),
            const SizedBox(width: 8),
            // When goes under what for, where both don't fit: large text.
            Expanded(
              child: Wrap(alignment: WrapAlignment.spaceBetween, crossAxisAlignment: WrapCrossAlignment.center, spacing: 8, children: [
                Text(v['reason_label'] as String? ?? '', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
                Text(Pure.whenLabel(v['at'] as int), style: TextStyle(fontSize: 12, color: Palette.muted)),
              ]),
            ),
          ]),
          const SizedBox(height: 4),
          EmojiText(what, store: store, ours: true),
          EmojiText(Pure.serverLine('reported_by', {'name': v['reporter_name'] as String? ?? ''}), store: store, ours: true, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
          if (quote.isNotEmpty || files > 0)
            Container(
              margin: const EdgeInsets.only(top: 8),
              padding: const EdgeInsets.all(8),
              width: double.infinity,
              decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(6)),
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                if (quote.isNotEmpty) EmojiText(quote, store: store, maxLines: 6),
                if (files > 0)
                  Text(Pure.serverLine('reported_files', {'n': files}), style: TextStyle(fontSize: 12, color: Palette.muted)),
              ]),
            ),
          if (note.isNotEmpty) ...[
            const SizedBox(height: 6),
            EmojiText(Pure.serverLine('report_note', {'text': note}), store: store, style: const TextStyle(fontStyle: FontStyle.italic)),
          ],
          if (open && help.isNotEmpty)
            Container(
              margin: const EdgeInsets.only(top: 8),
              padding: const EdgeInsets.all(8),
              decoration: BoxDecoration(
                  color: Palette.warning.withValues(alpha: 0.12), border: Border.all(color: Palette.warning), borderRadius: BorderRadius.circular(6)),
              child: Text(help, style: const TextStyle(fontSize: 12.5)),
            ),
          const SizedBox(height: 8),
          if (!open)
            Text(v['status'] as String, style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w700, color: Palette.green))
          else
            Wrap(spacing: 6, runSpacing: 4, children: [
              if (v['message_here'] == true && v['group'] is String)
                OutlinedButton(key: ValueKey('jump-${v['id']}'), onPressed: () => _jump(v), child: Text(_w('jump'))),
              for (final a in ((v['actions'] as List?) ?? []).cast<Json>())
                a['id'] == 'dismissed'
                    ? TextButton(key: ValueKey('${a['id']}-${v['id']}'), onPressed: () => _act(v, a), child: Text(a['label'] as String, semanticsLabel: a['spoken'] as String?))
                    : FilledButton(
                        key: ValueKey('${a['id']}-${v['id']}'),
                        // Red where its question is (Delete, Kick, Ban): Confirm.danger.
                        style: FilledButton.styleFrom(
                            visualDensity: VisualDensity.compact,
                            backgroundColor: (a['confirm'] as Map?)?['danger'] == true ? Palette.dangerFill : Palette.accent),
                        onPressed: () => _act(v, a),
                        child: Text(a['label'] as String, semanticsLabel: a['spoken'] as String?)),
            ]),
        ]),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final d = data;
    final reports = ((d?['reports'] as List?) ?? []).cast<Json>();
    final name = widget.store.tree?['name'] as String? ?? '';
    return Scaffold(
      appBar: AppBar(title: FitTitle(_w('title'))),
      body: d == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                child: EmojiText(
                  Pure.reportsAbout(moderator: d['moderator'] == true, server: name),
                  store: widget.store,
                  style: TextStyle(fontSize: 12.5, color: Palette.muted),
                ),
              ),
              if (reports.isEmpty)
                Padding(
                  padding: const EdgeInsets.all(32),
                  child: Text(_w('none'), textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                ),
              for (final v in reports) _card(v),
            ]),
    );
  }
}

Widget reportSpamTile(BuildContext context, BuildContext sheet, GuildStore store, Json ch) => ListTile(
      key: const ValueKey('report-spam'),
      leading: Icon(Icons.report_outlined, color: Palette.danger),
      title: Text(_w('spam'), style: TextStyle(color: Palette.danger)),
      subtitle: Text(_w('spam_note')),
      onTap: () {
        Navigator.pop(sheet);
        showReportSpam(context, store, ch['group'] as String);
      },
    );

/// Signal's Report spam: who it reports comes from core (in a group,
/// whoever added us), then the question asked of core, with Report Spam
/// and Block beside it.
Future<void> showReportSpam(BuildContext context, GuildStore store, String group) async {
  Json? t;
  try {
    t = await store.guild.call('spam_target', {'group': group}) as Json?;
  } on NativeError catch (e) {
    store.showNotice('$e');
    return;
  }
  if (t == null) {
    store.showNotice(_w('nobody'));
    return;
  }
  if (!context.mounted) return;
  final ask = Pure.reportSpamConfirm(t);
  final block = await showDialog<bool>(
    context: context,
    builder: (d) => AlertDialog(
      scrollable: true,
      title: EmojiText(ask['title'] as String, store: store, ours: true),
      content: EmojiText(ask['body'] as String, store: store, ours: true),
      actions: [
        TextButton(onPressed: () => Navigator.pop(d), child: Text(Pure.button('cancel'))),
        TextButton(key: const ValueKey('spam-report'), onPressed: () => Navigator.pop(d, false), child: Text(ask['report'] as String)),
        FilledButton(
            key: const ValueKey('spam-block'),
            style: ask['danger'] == true ? FilledButton.styleFrom(backgroundColor: Palette.dangerFill, foregroundColor: Colors.white) : null,
            onPressed: () => Navigator.pop(d, true),
            child: Text(ask['report_and_block'] as String)),
      ],
    ),
  );
  if (block == null) return;
  await store.run(() async {
    final done = await store.guild.call('report_spam', {'group': group, 'block': block}) as Json;
    store.showNotice(done['text'] as String);
  });
}
