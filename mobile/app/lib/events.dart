// A server's scheduled events: the list (with Interested), and the form to
// schedule or edit one for people with Manage Events.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'in_common.dart' show channelIcon;
import 'mod_reason.dart' show confirmAsk;
import 'pure.dart';
import 'row_sheet.dart';
import 'store.dart';
import 'theme.dart';

Future<void> showEvents(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => EventsScreen(store: store)));

class EventsScreen extends StatelessWidget {
  const EventsScreen({super.key, required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: store,
        builder: (context, _) {
          // In core's order: upcoming and live by start, then ended and cancelled.
          final events = store.events;
          final canCreate = store.can('manage_events');
          // Core's words, the computer's too.
          final w = Pure.eventWords;
          final lines = Pure.eventListLines(store.eventsSummary['upcoming'] as int? ?? 0, canCreate: canCreate);
          return Scaffold(
            appBar: AppBar(title: Text(w['events'] as String)),
            floatingActionButton: canCreate
                ? FloatingActionButton.extended(
                    onPressed: () => showEventForm(context, store),
                    icon: const Icon(Icons.add),
                    label: Text(w['create'] as String),
                  )
                : null,
            body: events.isEmpty
                ? Center(
                    child: Padding(
                      padding: const EdgeInsets.all(24),
                      child: Column(mainAxisSize: MainAxisSize.min, children: [
                        Icon(Icons.event_rounded, size: 40, color: Palette.muted),
                        const SizedBox(height: 8),
                        Text(w['empty'] as String,
                            textAlign: TextAlign.center, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
                        const SizedBox(height: 4),
                        Text(lines['empty'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                      ]),
                    ),
                  )
                : ListView(padding: const EdgeInsets.fromLTRB(12, 12, 12, 96), children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(4, 0, 4, 10),
                      child: Text(lines['line'] as String, style: TextStyle(color: Palette.muted)),
                    ),
                    for (final e in events) _EventCard(store: store, e: e),
                  ]),
          );
        },
      );
}

class _EventCard extends StatelessWidget {
  const _EventCard({required this.store, required this.e});
  final GuildStore store;
  final Json e;

  @override
  Widget build(BuildContext context) {
    final status = e['status'] as String? ?? 'scheduled';
    final live = status == 'live';
    final over = status == 'ended' || status == 'cancelled';
    final start = e['start'] as int;
    final end = e['end'] as int?;
    final mine = e['me_interested'] == true;
    // A channel's name beside its kind's icon (no "#" for a voice channel),
    // as the computer's card; else the place.
    final where = (e['channel_name'] ?? e['location'] ?? '') as String;
    // Core's lines, the computer's too.
    final when = Pure.eventStatusLine(status, start, end: end);
    final w = Pure.eventWords;
    final lines = Pure.eventCardLines(
        interested: (e['interested'] as int?) ?? 0, creator: e['creator_name'] as String? ?? '', place: where, end: end, over: over);
    return Opacity(
      opacity: over ? 0.55 : 1,
      child: Card(
        color: Palette.sidebar,
        margin: const EdgeInsets.only(bottom: 12),
        shape:
            RoundedRectangleBorder(borderRadius: BorderRadius.circular(10), side: BorderSide(color: live ? Palette.green : Palette.rail)),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 10, 10),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Row(children: [
              Icon(live ? Icons.sensors_rounded : Icons.event_rounded, size: 16, color: live ? Palette.green : Palette.muted),
              const SizedBox(width: 6),
              // How many are going has a line of its own where both don't fit.
              Expanded(
                child: Wrap(alignment: WrapAlignment.spaceBetween, crossAxisAlignment: WrapCrossAlignment.center, spacing: 8, children: [
                  Text(when,
                      style: TextStyle(
                          fontSize: 13, fontWeight: FontWeight.w700, color: live ? Palette.green : (over ? Palette.muted : Palette.blurple))),
                  if (lines['interested'] != null)
                    Row(mainAxisSize: MainAxisSize.min, children: [
                      Icon(Icons.people_alt_rounded, size: 14, color: Palette.muted),
                      const SizedBox(width: 3),
                      Flexible(child: Text(lines['interested'] as String, style: TextStyle(fontSize: 12.5, color: Palette.muted))),
                    ]),
                ]),
              ),
              if (e['can_manage'] == true)
                IconButton(
                  tooltip: w['options'] as String,
                  visualDensity: VisualDensity.compact,
                  icon: Icon(Icons.more_horiz, color: Palette.muted),
                  onPressed: () => _menu(context),
                ),
            ]),
            const SizedBox(height: 6),
            EmojiText(e['name'] as String? ?? '',
                store: store, style: TextStyle(fontSize: 17, fontWeight: FontWeight.w800, color: Palette.header)),
            if ((e['description'] as String? ?? '').isNotEmpty) ...[
              const SizedBox(height: 4),
              EmojiText(e['description'] as String, store: store, style: TextStyle(color: Palette.text)),
            ],
            const SizedBox(height: 10),
            Row(children: [
              Icon(e['channel_name'] != null ? channelIcon(e['channel_kind'] as String?) : Icons.place_outlined, size: 16, color: Palette.muted),
              const SizedBox(width: 4),
              Expanded(
                child: EmojiText(
                  lines['place'] as String,
                  store: store, ours: true,
                  maxLines: 4,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 13, color: Palette.muted),
                ),
              ),
            ]),
            Row(children: [
              Expanded(
                child: EmojiText(lines['created_by'] as String, store: store, style: TextStyle(fontSize: 12, color: Palette.muted)),
              ),
              if (!over)
                mine
                    ? FilledButton.icon(
                        style: FilledButton.styleFrom(visualDensity: VisualDensity.compact, backgroundColor: Palette.green),
                        onPressed: () => _interest(false),
                        icon: const Icon(Icons.check_rounded, size: 18),
                        label: Text(w['interested'] as String),
                      )
                    : OutlinedButton.icon(
                        style: OutlinedButton.styleFrom(
                            visualDensity: VisualDensity.compact,
                            foregroundColor: Palette.text,
                            side: BorderSide(color: Palette.divider)),
                        onPressed: () => _interest(true),
                        icon: const Icon(Icons.star_outline_rounded, size: 18),
                        label: Text(w['interested'] as String),
                      ),
            ]),
          ]),
        ),
      ),
    );
  }

  Future<void> _interest(bool on) => store.run(() async {
        await store.guild.call('set_interested', {'server': store.serverId, 'id': e['id'], 'interested': on});
        await store.reload();
      });

  Future<void> _menu(BuildContext context) async {
    final over = e['status'] == 'ended' || e['status'] == 'cancelled';
    final w = Pure.eventWords;
    final pick = await showRows<String>(context, (ctx) => [
      if (!over)
        ListTile(leading: const Icon(Icons.edit_rounded), title: Text(w['edit'] as String), onTap: () => Navigator.pop(ctx, 'edit')),
      if (!over)
        ListTile(
            leading: const Icon(Icons.event_busy_rounded),
            title: Text(w['cancel'] as String),
            onTap: () => Navigator.pop(ctx, 'cancel')),
      ListTile(
        leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
        title: Text(w['delete'] as String, style: TextStyle(color: Palette.danger)),
        onTap: () => Navigator.pop(ctx, 'delete'),
      ),
    ]);
    if (pick == null || !context.mounted) return;
    if (pick == 'edit') return showEventForm(context, store, event: e);
    // Core's questions, the desktop's too.
    final name = e['name'] as String? ?? '';
    if (!await confirmAsk(context, store, pick == 'delete' ? Pure.deleteEventConfirm(name) : Pure.cancelEventConfirm(name))) return;
    await store.run(() async {
      await store.guild.call('cancel_event', {'server': store.serverId, 'id': e['id'], 'delete': pick == 'delete'});
      await store.reload();
    });
  }
}

/// Schedule an event, or edit [event]: a name, when, and a channel or a place.
Future<void> showEventForm(BuildContext context, GuildStore store, {Json? event}) async {
  final name = TextEditingController(text: event?['name'] as String? ?? '');
  final desc = TextEditingController(text: event?['description'] as String? ?? '');
  final location = TextEditingController(text: event?['location'] as String? ?? '');
  final now = DateTime.now();
  // Core's: a new event starts at the next whole hour here, in a channel
  // an event may be in, its boxes capped as Discord's are (the computer's too).
  var start = DateTime.fromMillisecondsSinceEpoch(event != null ? event['start'] as int : Pure.eventDefaultStart(now: now));
  DateTime? end = event?['end'] == null ? null : DateTime.fromMillisecondsSinceEpoch(event!['end'] as int);
  // Core's picks, each with core's name for it: "#general", "Lounge".
  final channels = Pure.eventChannels(store.allChannels.where((c) => c['id'] != null).toList());
  final limits = Pure.eventLimits;
  String? channel = event?['channel'] as String? ?? (event == null && channels.isNotEmpty ? channels.first['id'] as String : null);
  var inChannel = event == null ? true : event['channel'] != null;
  String? error;
  // Core's words, the computer's too.
  final w = Pure.eventWords;

  Future<DateTime?> pickWhen(BuildContext ctx, DateTime initial) async {
    final d = await showDatePicker(
        context: ctx,
        initialDate: initial,
        firstDate: DateTime(now.year, now.month, now.day),
        lastDate: now.add(const Duration(days: 730)));
    if (d == null || !ctx.mounted) return null;
    final t = await showTimePicker(context: ctx, initialTime: TimeOfDay.fromDateTime(initial));
    if (t == null) return null;
    return DateTime(d.year, d.month, d.day, t.hour, t.minute);
  }

  final saved = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
      Widget whenTile(String label, DateTime? v, void Function(DateTime?) onPick, {bool clearable = false}) => ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.schedule_rounded),
            title: Text(label),
            subtitle: Text(v == null ? w['not_set'] as String : Pure.whenLabel(v.millisecondsSinceEpoch)),
            trailing: clearable && v != null
                ? IconButton(tooltip: w['clear'] as String, icon: const Icon(Icons.close), onPressed: () => set(() => onPick(null)))
                : null,
            onTap: () async {
              final p = await pickWhen(ctx, v ?? start.add(const Duration(hours: 1)));
              if (p != null) set(() => onPick(p));
            },
          );
      return Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
        child: SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              Text((event == null ? w['create'] : w['edit_title']) as String,
                  style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 14),
              TextField(
                  controller: name,
                  maxLength: limits['name'] as int,
                  decoration: InputDecoration(labelText: w['topic'] as String, hintText: w['topic_hint'] as String, counterText: ''),
                  onChanged: (_) => set(() {})),
              const SizedBox(height: 10),
              TextField(
                  controller: desc,
                  minLines: 2,
                  maxLines: 4,
                  maxLength: limits['description'] as int,
                  decoration: InputDecoration(
                      labelText: w['description'] as String, hintText: w['description_hint'] as String, counterText: '')),
              const SizedBox(height: 6),
              whenTile(w['start'] as String, start, (v) => start = v ?? start),
              whenTile(w['end'] as String, end, (v) => end = v, clearable: true),
              const SizedBox(height: 4),
              SegmentedButton<bool>(
                segments: [
                  ButtonSegment(value: true, icon: const Icon(Icons.tag), label: Text(w['in_channel'] as String)),
                  ButtonSegment(value: false, icon: const Icon(Icons.place_outlined), label: Text(w['elsewhere'] as String)),
                ],
                selected: {inChannel},
                onSelectionChanged: (s) => set(() => inChannel = s.first),
              ),
              const SizedBox(height: 10),
              if (inChannel)
                DropdownButtonFormField<String>(
                  initialValue: channels.any((c) => c['id'] == channel) ? channel : null,
                  // No wider than the form: a long name ends in "…".
                  isExpanded: true,
                  decoration: InputDecoration(labelText: w['channel'] as String),
                  items: [
                    for (final c in channels) DropdownMenuItem(value: c['id'] as String, child: EmojiText(c['label'] as String, store: store, ours: true, maxLines: 1, overflow: TextOverflow.ellipsis)),
                  ],
                  onChanged: (v) => set(() => channel = v),
                )
              else
                TextField(
                    controller: location,
                    maxLength: limits['location'] as int,
                    decoration:
                        InputDecoration(labelText: w['location'] as String, hintText: w['location_hint'] as String, counterText: '')),
              const SizedBox(height: 8),
              Text(w['note'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
              if (error != null)
                Padding(padding: const EdgeInsets.only(top: 8), child: Text(error!, style: TextStyle(color: Palette.danger))),
              const SizedBox(height: 14),
              FilledButton(
                onPressed: name.text.trim().isEmpty
                    ? null
                    : () {
                        // Core's rule and words, the computer's too.
                        final why = Pure.eventProblem(
                          name: name.text.trim(),
                          description: desc.text.trim(),
                          start: start.millisecondsSinceEpoch,
                          end: end?.millisecondsSinceEpoch,
                          channel: inChannel ? channel : null,
                          location: inChannel ? '' : location.text.trim(),
                        );
                        if (why != null) {
                          set(() => error = why);
                          return;
                        }
                        Navigator.pop(ctx, true);
                      },
                child: Text((event == null ? w['create'] : w['save']) as String),
              ),
            ]),
          ),
        ),
      );
    }),
  );
  if (saved != true) return;
  await store.run(() async {
    final spec = {
      'server': store.serverId,
      'name': name.text.trim(),
      'description': desc.text.trim(),
      'start': start.millisecondsSinceEpoch,
      'end': end?.millisecondsSinceEpoch,
      if (inChannel) 'channel': channel else 'location': location.text.trim(),
    };
    if (event == null) {
      await store.guild.call('create_event', spec);
    } else {
      await store.guild.call('edit_event', {...spec, 'id': event['id']});
    }
    await store.reload();
  });
}
