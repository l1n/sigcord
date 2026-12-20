// A server's scheduled events: the list (with Interested), and the form to
// schedule or edit one for people with Manage Events.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'pure.dart';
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
          return Scaffold(
            appBar: AppBar(title: Text('${store.upcomingEvents} ${store.upcomingEvents == 1 ? 'Event' : 'Events'}')),
            floatingActionButton: canCreate
                ? FloatingActionButton.extended(
                    onPressed: () => showEventForm(context, store),
                    icon: const Icon(Icons.add),
                    label: const Text('Create event'),
                  )
                : null,
            body: events.isEmpty
                ? Center(
                    child: Padding(
                      padding: const EdgeInsets.all(24),
                      child: Text(
                        canCreate ? 'No events yet. Schedule one so people can plan to be there.' : 'No upcoming events.',
                        textAlign: TextAlign.center,
                        style: TextStyle(color: Palette.muted),
                      ),
                    ),
                  )
                : ListView(padding: const EdgeInsets.fromLTRB(12, 12, 12, 96), children: [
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
    final interested = (e['interested'] as int?) ?? 0;
    final mine = e['me_interested'] == true;
    final where = e['channel_name'] != null ? '#${e['channel_name']}' : (e['location'] as String? ?? '');
    final when = switch (status) {
      'live' => 'Happening now',
      'cancelled' => 'Cancelled',
      'ended' => 'Ended',
      _ => Pure.whenLabel(start),
    };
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
              Expanded(
                child: Text(when,
                    style: TextStyle(
                        fontSize: 13, fontWeight: FontWeight.w700, color: live ? Palette.green : (over ? Palette.muted : Palette.blurple))),
              ),
              if (interested > 0) ...[
                Icon(Icons.people_alt_rounded, size: 14, color: Palette.muted),
                const SizedBox(width: 3),
                Text('$interested', style: TextStyle(fontSize: 12.5, color: Palette.muted)),
              ],
              if (e['can_manage'] == true)
                IconButton(
                  tooltip: 'Event options',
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
              Icon(e['channel_name'] != null ? Icons.tag : Icons.place_outlined, size: 16, color: Palette.muted),
              const SizedBox(width: 4),
              Expanded(
                child: EmojiText(
                  [where, if (end != null && !over) 'until ${Pure.whenShort(end)}']
                      .where((s) => s.isNotEmpty)
                      .join(' · '),
                  store: store,
                  maxLines: 2,
                  style: TextStyle(fontSize: 13, color: Palette.muted),
                ),
              ),
            ]),
            Row(children: [
              Expanded(
                child: EmojiText('By ${e['creator_name']}', store: store, style: TextStyle(fontSize: 12, color: Palette.muted)),
              ),
              if (!over)
                mine
                    ? FilledButton.icon(
                        style: FilledButton.styleFrom(visualDensity: VisualDensity.compact, backgroundColor: Palette.green),
                        onPressed: () => _interest(false),
                        icon: const Icon(Icons.check_rounded, size: 18),
                        label: const Text('Interested'),
                      )
                    : OutlinedButton.icon(
                        style: OutlinedButton.styleFrom(
                            visualDensity: VisualDensity.compact,
                            foregroundColor: Palette.text,
                            side: BorderSide(color: Palette.divider)),
                        onPressed: () => _interest(true),
                        icon: const Icon(Icons.star_outline_rounded, size: 18),
                        label: const Text('Interested'),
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
    final pick = await showModalBottomSheet<String>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          if (!over)
            ListTile(leading: const Icon(Icons.edit_rounded), title: const Text('Edit event'), onTap: () => Navigator.pop(ctx, 'edit')),
          if (!over)
            ListTile(
                leading: const Icon(Icons.event_busy_rounded),
                title: const Text('Cancel event'),
                onTap: () => Navigator.pop(ctx, 'cancel')),
          ListTile(
            leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
            title: Text('Delete event', style: TextStyle(color: Palette.danger)),
            onTap: () => Navigator.pop(ctx, 'delete'),
          ),
        ]),
      ),
    );
    if (pick == null || !context.mounted) return;
    if (pick == 'edit') return showEventForm(context, store, event: e);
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
  var start = event != null
      ? DateTime.fromMillisecondsSinceEpoch(event['start'] as int)
      : DateTime(now.year, now.month, now.day, now.hour + 1).add(const Duration(days: 1));
  DateTime? end = event?['end'] == null ? null : DateTime.fromMillisecondsSinceEpoch(event!['end'] as int);
  final channels = store.allChannels.where((c) => c['locked'] != true).toList();
  String? channel = event?['channel'] as String? ?? (event == null && channels.isNotEmpty ? channels.first['id'] as String : null);
  var inChannel = event == null ? true : event['channel'] != null;
  String? error;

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
    builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
      Widget whenTile(String label, DateTime? v, void Function(DateTime?) onPick, {bool clearable = false}) => ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.schedule_rounded),
            title: Text(label),
            subtitle: Text(v == null ? 'Not set' : Pure.whenLabel(v.millisecondsSinceEpoch)),
            trailing: clearable && v != null
                ? IconButton(tooltip: 'Clear', icon: const Icon(Icons.close), onPressed: () => set(() => onPick(null)))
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
              Text(event == null ? 'Create an event' : 'Edit event',
                  style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              const SizedBox(height: 14),
              TextField(
                  controller: name,
                  maxLength: 100,
                  decoration: const InputDecoration(labelText: 'Event name', counterText: ''),
                  onChanged: (_) => set(() {})),
              const SizedBox(height: 10),
              TextField(
                  controller: desc,
                  minLines: 2,
                  maxLines: 4,
                  maxLength: 1000,
                  decoration: const InputDecoration(labelText: 'Description', counterText: '')),
              const SizedBox(height: 6),
              whenTile('Starts', start, (v) => start = v ?? start),
              whenTile('Ends (optional)', end, (v) => end = v, clearable: true),
              const SizedBox(height: 4),
              SegmentedButton<bool>(
                segments: const [
                  ButtonSegment(value: true, icon: Icon(Icons.tag), label: Text('In a channel')),
                  ButtonSegment(value: false, icon: Icon(Icons.place_outlined), label: Text('Somewhere else')),
                ],
                selected: {inChannel},
                onSelectionChanged: (s) => set(() => inChannel = s.first),
              ),
              const SizedBox(height: 10),
              if (inChannel)
                DropdownButtonFormField<String>(
                  initialValue: channels.any((c) => c['id'] == channel) ? channel : null,
                  decoration: const InputDecoration(labelText: 'Channel'),
                  items: [
                    for (final c in channels) DropdownMenuItem(value: c['id'] as String, child: EmojiText('#${c['name']}', store: store)),
                  ],
                  onChanged: (v) => set(() => channel = v),
                )
              else
                TextField(controller: location, maxLength: 100, decoration: const InputDecoration(labelText: 'Location', counterText: '')),
              if (error != null)
                Padding(padding: const EdgeInsets.only(top: 8), child: Text(error!, style: TextStyle(color: Palette.danger))),
              const SizedBox(height: 14),
              FilledButton(
                onPressed: name.text.trim().isEmpty
                    ? null
                    : () {
                        if (end != null && end!.isBefore(start)) {
                          set(() => error = 'The event can’t end before it starts.');
                          return;
                        }
                        if (inChannel ? channel == null : location.text.trim().isEmpty) {
                          set(() => error = inChannel ? 'Pick a channel.' : 'Say where it is.');
                          return;
                        }
                        Navigator.pop(ctx, true);
                      },
                child: Text(event == null ? 'Create event' : 'Save'),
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
