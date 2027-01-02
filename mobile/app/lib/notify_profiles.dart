// Notification profiles (docs/design/notification-profiles.md): the list in
// Settings, one's page, the sheet that turns one on, and the sign by our
// name while one is. Which is on and what it holds back are core's
// (notify_profiles.rs), and so are the words; what's pressed gives core
// back its `op`.

import 'dart:async';
import 'dart:ui' show PlatformDispatcher;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'core_icons.dart' show chatIcon;
import 'dms.dart' show PersonAvatar;
import 'emoji.dart';
import 'people_picker.dart';
import 'pure.dart';
import 'row_sheet.dart';
import 'screen_reader.dart' show Ticked;
import 'store.dart';
import 'theme.dart';

/// The store's part: which one is on, read again whenever core says.
class NotifyProfiles extends ChangeNotifier {
  NotifyProfiles(this._call, Stream<Json> changes, {this.say}) {
    _sub = changes.where((c) => c['type'] == 'notify_profiles').listen((_) => load());
  }
  final Future<dynamic> Function(String method, [Map<String, dynamic> params]) _call;
  late final StreamSubscription<Json> _sub;

  /// Why something didn't go.
  final void Function(String text)? say;

  /// The one that's on: {id, name, emoji, color, line, spoken}.
  Json? on;
  bool _gone = false;

  static bool get _clock24 => PlatformDispatcher.instance.alwaysUse24HourFormat;

  Future<void> load() async {
    try {
      on = await _call('notify_profile_on', {'clock24': _clock24}) as Json?;
    } catch (_) {
      return;
    }
    // Whoever shows a list or a page reads its own again.
    if (!_gone) notifyListeners();
  }

  Future<Json> list() async => await _call('notify_profiles', {'clock24': _clock24}) as Json;
  Future<Json?> page(String id) async => await _call('notify_profile', {'id': id, 'clock24': _clock24}) as Json?;
  Future<Json> naming(String? id) async => await _call('notify_profile_naming', {if (id != null) 'id': id}) as Json;
  Future<List<Json>> places(String id, String query) async => (await _call('notify_profile_places', {'id': id, 'query': query}) as List).cast<Json>();

  /// Do [op]. The profile it made, if it made one.
  Future<String?> change(Json op) async => await _call('change_notify_profile', {'op': op}) as String?;

  /// The same, saying why if it couldn't.
  Future<void> press(Json op) async {
    try {
      await change(op);
    } catch (e) {
      say?.call('$e');
    }
  }

  /// Whether a call from [group] rings now.
  Future<bool> rings(String group) async {
    try {
      return await _call('call_rings', {'group': group}) != false;
    } catch (_) {
      return true;
    }
  }

  @override
  void dispose() {
    _gone = true;
    _sub.cancel();
    super.dispose();
  }
}

/// What [load] answers, again at every change of the profiles, or of what
/// it's [about]: the last answer stays until the next is there.
class _Fresh<T> extends StatefulWidget {
  const _Fresh({super.key, required this.profiles, this.about, required this.load, required this.builder});
  final NotifyProfiles profiles;
  final Object? about;
  final Future<T> Function() load;

  /// With `loaded` false until the first answer.
  final Widget Function(BuildContext context, T? value, bool loaded) builder;

  @override
  State<_Fresh<T>> createState() => _FreshState<T>();
}

class _FreshState<T> extends State<_Fresh<T>> {
  T? _value;
  bool _loaded = false;
  int _ask = 0;

  @override
  void initState() {
    super.initState();
    widget.profiles.addListener(_load);
    _load();
  }

  @override
  void didUpdateWidget(_Fresh<T> old) {
    super.didUpdateWidget(old);
    if (old.about != widget.about) _load();
  }

  @override
  void dispose() {
    widget.profiles.removeListener(_load);
    super.dispose();
  }

  Future<void> _load() async {
    final ask = ++_ask;
    final T v;
    try {
      v = await widget.load();
    } catch (_) {
      return;
    }
    if (mounted && ask == _ask) {
      setState(() {
        _value = v;
        _loaded = true;
      });
    }
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _value, _loaded);
}

/// A profile's emoji on its colour, as Signal draws it.
class _Badge extends StatelessWidget {
  const _Badge(this.store, this.profile, {this.size = 40});
  final GuildStore store;
  final Json profile;
  final double size;

  @override
  Widget build(BuildContext context) => Container(
        width: size,
        height: size,
        alignment: Alignment.center,
        decoration: BoxDecoration(color: Color(0xFF000000 | (profile['color'] as int)).withValues(alpha: 0.3), shape: BoxShape.circle),
        child: EmojiGlyph(profile['emoji'] as String, store: store, size: size * 0.55),
      );
}

/// When it's on, and whose it is if Signal's.
Widget _line(Json row) =>
    Text(Pure.facts([row['from'] as String?, row['line'] as String?]), style: TextStyle(fontSize: 13, color: row['on'] == true ? Palette.green : Palette.muted));

Widget _name(GuildStore store, Json row) => EmojiText(row['name'] as String, store: store, maxLines: 1, overflow: TextOverflow.ellipsis);

Widget _heading(String t) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 20, 16, 4),
      child: Text(t, style: TextStyle(fontSize: 13, fontWeight: FontWeight.w700, color: Palette.muted)),
    );

Widget _note(String t) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
      child: Text(t, style: TextStyle(fontSize: 13, color: Palette.muted)),
    );

/// On our own row while one is on; a tap goes to where it's turned off.
class NotifyProfileSign extends StatelessWidget {
  const NotifyProfileSign({super.key, required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: store.notifyProfiles,
        builder: (context, _) {
          final on = store.notifyProfiles.on;
          if (on == null) return const SizedBox.shrink();
          return IconButton(
            key: const ValueKey('profile-sign'),
            tooltip: on['spoken'] as String,
            onPressed: () => showNotifyProfiles(context, store),
            icon: _Badge(store, on, size: 28),
          );
        },
      );
}

/// The row that leads to them, in our status's sheet and in Settings: which
/// is on, if one is.
class NotifyProfilesTile extends StatelessWidget {
  const NotifyProfilesTile({super.key, required this.store, required this.onTap});
  final GuildStore store;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => _Fresh<Json>(
        profiles: store.notifyProfiles,
        load: store.notifyProfiles.list,
        builder: (context, list, _) {
          final on = store.notifyProfiles.on;
          return list == null
              ? const SizedBox.shrink()
              : ListTile(
                  key: const ValueKey('notify-profiles'),
                  leading: const Icon(Icons.bedtime_outlined),
                  title: Text(list['title'] as String),
                  subtitle: on == null ? null : Text(Pure.facts([on['name'] as String?, on['line'] as String?])),
                  trailing: const Icon(Icons.chevron_right),
                  onTap: onTap,
                );
        },
      );
}

/// The sheet that turns one on, as Signal's: a tap till it's turned off (or
/// off), and under a row's arrow for how long.
Future<void> showNotifyProfiles(BuildContext context, GuildStore store) => showRows<void>(context, (ctx) => [_Quick(store: store, outer: context)]);

class _Quick extends StatefulWidget {
  const _Quick({required this.store, required this.outer});
  final GuildStore store;

  /// What the sheet was opened from: the pages go over that.
  final BuildContext outer;

  @override
  State<_Quick> createState() => _QuickState();
}

class _QuickState extends State<_Quick> {
  /// Whose times show.
  String? _open;

  NotifyProfiles get _profiles => widget.store.notifyProfiles;

  void _leave(void Function(BuildContext outer) to) {
    Navigator.pop(context);
    if (widget.outer.mounted) to(widget.outer);
  }

  @override
  Widget build(BuildContext context) => _Fresh<Json>(
        profiles: _profiles,
        load: _profiles.list,
        builder: (context, list, _) => list == null
            ? const SizedBox(height: 120)
            : Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
                  child: Text(list['title'] as String, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
                ),
                if ((list['rows'] as List).isEmpty) _note(list['intro'] as String),
                for (final r in (list['rows'] as List).cast<Json>()) ..._row(list, r),
                ListTile(
                  key: const ValueKey('profile-new'),
                  leading: const SizedBox(width: 40, child: Icon(Icons.add_rounded)),
                  title: Text(list['new'] as String),
                  onTap: () => _leave((outer) => newNotifyProfile(outer, widget.store)),
                ),
                const SizedBox(height: 8),
              ]),
      );

  List<Widget> _row(Json list, Json r) {
    final id = r['id'] as String;
    final open = _open == id;
    return [
      ListTile(
        key: ValueKey('profile-${r['name']}'),
        leading: _Badge(widget.store, r),
        title: _name(widget.store, r),
        subtitle: _line(r),
        selected: r['on'] == true,
        trailing: Row(mainAxisSize: MainAxisSize.min, children: [
          if (r['on'] == true) Icon(Icons.check_rounded, color: Palette.accent),
          IconButton(
            key: ValueKey('profile-times-${r['name']}'),
            tooltip: MaterialLocalizations.of(context).moreButtonTooltip,
            icon: Icon(open ? Icons.expand_less_rounded : Icons.expand_more_rounded),
            onPressed: () => setState(() => _open = open ? null : id),
          ),
        ]),
        onTap: () => _profiles.press(r['toggle'] as Json),
      ),
      if (open) ...[
        for (final q in (r['quick'] as List).cast<Json>())
          ListTile(
            contentPadding: const EdgeInsets.only(left: 72, right: 16),
            title: Text(q['label'] as String),
            onTap: () {
              _profiles.press(q['op'] as Json);
              setState(() => _open = null);
            },
          ),
        ListTile(
          contentPadding: const EdgeInsets.only(left: 72, right: 16),
          title: Text(list['view'] as String),
          onTap: () => _leave((outer) => showNotifyProfile(outer, widget.store, id)),
        ),
      ],
    ];
  }
}

/// In Settings: every profile, and what they are.
Future<void> showNotifyProfilesPage(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => NotifyProfilesPage(store: store)));

class NotifyProfilesPage extends StatelessWidget {
  const NotifyProfilesPage({super.key, required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) => _Fresh<Json>(
        profiles: store.notifyProfiles,
        load: store.notifyProfiles.list,
        builder: (context, list, _) => Scaffold(
          appBar: AppBar(title: Text(list?['title'] as String? ?? '')),
          body: list == null
              ? null
              : ListView(children: [
                  _note(list['intro'] as String),
                  for (final r in (list['rows'] as List).cast<Json>())
                    ListTile(
                      key: ValueKey('profile-row-${r['name']}'),
                      leading: _Badge(store, r),
                      title: _name(store, r),
                      subtitle: _line(r),
                      trailing: Semantics(
                        label: r['name'] as String,
                        child: Switch(value: r['on'] == true, onChanged: (_) => store.notifyProfiles.press(r['toggle'] as Json)),
                      ),
                      onTap: () => showNotifyProfile(context, store, r['id'] as String),
                    ),
                  ListTile(
                    key: const ValueKey('profile-new'),
                    leading: const SizedBox(width: 40, child: Icon(Icons.add_rounded)),
                    title: Text(list['new'] as String),
                    onTap: () => newNotifyProfile(context, store),
                  ),
                  for (final n in (list['notes'] as List).cast<String>()) _note(n),
                ]),
        ),
      );
}

/// Name a new one, then on to its page.
Future<void> newNotifyProfile(BuildContext context, GuildStore store) async {
  final id = await _nameProfile(context, store, null);
  if (id != null && context.mounted) await showNotifyProfile(context, store, id);
}

Future<String?> _nameProfile(BuildContext context, GuildStore store, String? id) async {
  final naming = await store.notifyProfiles.naming(id);
  if (!context.mounted) return null;
  return showModalBottomSheet<String>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (_) => _Naming(store: store, id: id, naming: naming),
  );
}

/// A profile's name, emoji and colour.
class _Naming extends StatefulWidget {
  const _Naming({required this.store, required this.id, required this.naming});
  final GuildStore store;
  final String? id;
  final Json naming;

  @override
  State<_Naming> createState() => _NamingState();
}

class _NamingState extends State<_Naming> {
  Json get s => widget.naming;
  late final _name = TextEditingController(text: s['name'] as String);
  late String _emoji = s['emoji'] as String;
  late int _color = s['color'] as int;
  String? _error;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _pickEmoji() async {
    final picked = await showEmojiPicker(context, widget.store);
    final v = picked?.reaction['v'];
    if (mounted && picked?.reaction['t'] == 'unicode' && v is String) setState(() => _emoji = v);
  }

  Future<void> _save() async {
    try {
      final id = await widget.store.notifyProfiles.change({'op': 'look', if (widget.id != null) 'id': widget.id, 'name': _name.text, 'emoji': _emoji, 'color': _color});
      if (mounted) Navigator.pop(context, id);
    } catch (e) {
      if (mounted) setState(() => _error = '$e');
    }
  }

  @override
  Widget build(BuildContext context) => Padding(
        padding: EdgeInsets.fromLTRB(16, 16, 16, 16 + MediaQuery.viewInsetsOf(context).bottom),
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Text(s['title'] as String, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            const SizedBox(height: 12),
            Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Semantics(
                button: true,
                label: s['emoji_label'] as String,
                child: InkWell(
                  key: const ValueKey('profile-emoji'),
                  customBorder: const CircleBorder(),
                  onTap: _pickEmoji,
                  child: _emoji.isEmpty
                      ? CircleAvatar(radius: 24, backgroundColor: Palette.rail, child: Icon(Icons.add_reaction_outlined, color: Palette.muted))
                      : _Badge(widget.store, {'emoji': _emoji, 'color': _color}, size: 48),
                ),
              ),
              const SizedBox(width: 10),
              Expanded(
                child: TextField(
                  key: const ValueKey('profile-name'),
                  controller: _name,
                  autofocus: widget.id == null,
                  maxLength: s['max_name'] as int,
                  textCapitalization: TextCapitalization.sentences,
                  decoration: InputDecoration(labelText: s['name_label'] as String, errorText: _error, errorMaxLines: 3),
                  onChanged: (_) => _error == null ? null : setState(() => _error = null),
                  onSubmitted: (_) => _save(),
                ),
              ),
            ]),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final x in (s['suggested'] as List).cast<Json>())
                ActionChip(
                  key: ValueKey('profile-suggested-${x['name']}'),
                  avatar: EmojiGlyph(x['emoji'] as String, store: widget.store, size: 18),
                  label: Text(x['name'] as String),
                  onPressed: () => setState(() {
                    _name.text = x['name'] as String;
                    _emoji = x['emoji'] as String;
                    _error = null;
                  }),
                ),
            ]),
            const SizedBox(height: 12),
            Text(s['color_label'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
            const SizedBox(height: 8),
            Wrap(spacing: 8, runSpacing: 8, children: [
              for (final c in (s['colors'] as List).cast<int>())
                Semantics(
                  selected: c == _color,
                  button: true,
                  child: InkWell(
                    key: ValueKey('profile-color-$c'),
                    customBorder: const CircleBorder(),
                    onTap: () => setState(() => _color = c),
                    child: CircleAvatar(radius: 18, backgroundColor: Color(0xFF000000 | c), child: c == _color ? const Icon(Icons.check, size: 18, color: Colors.white) : null),
                  ),
                ),
            ]),
            const SizedBox(height: 16),
            FilledButton(key: const ValueKey('profile-save'), onPressed: _save, child: Text(s['save'] as String)),
          ]),
        ),
      );
}

/// One's page: who's allowed, the exceptions and the schedule. What's
/// changed is so at once, here and on our other devices.
Future<void> showNotifyProfile(BuildContext context, GuildStore store, String id) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => NotifyProfilePage(store: store, id: id)));

class NotifyProfilePage extends StatelessWidget {
  const NotifyProfilePage({super.key, required this.store, required this.id});
  final GuildStore store;
  final String id;

  NotifyProfiles get _profiles => store.notifyProfiles;

  Future<void> _delete(BuildContext context, Json q) async {
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        scrollable: true,
        title: Text(q['title'] as String),
        content: Text(q['body'] as String),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: Text(Pure.button('cancel'))),
          FilledButton(
            key: const ValueKey('profile-delete-ok'),
            style: FilledButton.styleFrom(backgroundColor: Palette.dangerFill),
            onPressed: () => Navigator.pop(ctx, true),
            child: Text(q['action'] as String),
          ),
        ],
      ),
    );
    if (ok != true || !context.mounted) return;
    Navigator.pop(context);
    await _profiles.press({'op': 'delete', 'id': id});
  }

  Future<void> _pickTime(BuildContext context, Json times, String which) async {
    final was = (times[which] as Json)['minute'] as int;
    final at = await showTimePicker(context: context, initialTime: TimeOfDay(hour: was ~/ 60, minute: was % 60), helpText: (times[which] as Json)['label'] as String);
    if (at == null) return;
    await _profiles.press({'op': 'schedule', 'id': id, 'schedule': {...times['schedule'] as Json, which: at.hour * 60 + at.minute}});
  }

  Widget _switch(Json s, bool can, String key) => SwitchListTile(
        key: ValueKey(key),
        title: Text(s['label'] as String),
        value: s['on'] == true,
        onChanged: can ? (_) => _profiles.press(s['op'] as Json) : null,
      );

  @override
  Widget build(BuildContext context) => _Fresh<Json?>(
        profiles: _profiles,
        load: () => _profiles.page(id),
        builder: (context, v, loaded) => Scaffold(
          appBar: AppBar(title: Text(v?['title'] as String? ?? '')),
          // Deleted on another of our devices: nothing to say about it.
          body: v == null ? null : ListView(padding: const EdgeInsets.only(bottom: 24), children: _rows(context, v)),
        ),
      );

  List<Widget> _rows(BuildContext context, Json v) {
    final can = v['can_edit'] == true;
    final row = v['row'] as Json;
    final times = v['times'] as Json;
    final scheduled = (times['on'] as Json)['on'] == true;
    final allowed = (v['allowed'] as List).cast<Json>();
    return [
      SwitchListTile(
        key: const ValueKey('profile-on'),
        secondary: _Badge(store, row),
        title: _name(store, row),
        subtitle: _line(row),
        value: row['on'] == true,
        onChanged: (_) => _profiles.press(row['toggle'] as Json),
      ),
      if (v['note'] case final String note) _note(note),
      if (can)
        ListTile(
          key: const ValueKey('profile-edit'),
          leading: const Icon(Icons.edit_outlined),
          title: Text(v['edit'] as String),
          onTap: () => _nameProfile(context, store, id),
        ),
      _heading(v['allowed_title'] as String),
      if (allowed.isEmpty) _note(v['nobody'] as String),
      for (final a in allowed)
        _PlaceTile(
          key: ValueKey('allowed-${(a['place'] as Json)['name']}'),
          store: store,
          place: a['place'] as Json,
          trailing: a['op'] == null
              ? null
              : IconButton(
                  tooltip: MaterialLocalizations.of(context).deleteButtonTooltip,
                  icon: const Icon(Icons.remove_circle_outline_rounded),
                  onPressed: () => _profiles.press(a['op'] as Json),
                ),
        ),
      if (can)
        ListTile(
          key: const ValueKey('profile-allow'),
          leading: const SizedBox(width: 32, child: Icon(Icons.add_rounded)),
          title: Text(v['add'] as String),
          onTap: () => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => _Places(store: store, id: id, page: v))),
        ),
      _heading(v['exceptions'] as String),
      _switch(v['calls'] as Json, can, 'profile-calls'),
      _switch(v['mentions'] as Json, can, 'profile-mentions'),
      _heading(times['title'] as String),
      _switch(times['on'] as Json, can, 'profile-automatic'),
      _note((scheduled ? times['line'] : times['note']) as String),
      if (scheduled) ...[
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: Wrap(spacing: 4, runSpacing: 4, children: [
            for (final (i, d) in (times['days'] as List).cast<Json>().indexed)
              FilterChip(
                key: ValueKey('profile-day-$i'),
                label: Text(d['label'] as String, semanticsLabel: d['spoken'] as String),
                selected: d['on'] == true,
                showCheckmark: false,
                // All seven in a row.
                padding: const EdgeInsets.symmetric(horizontal: 2, vertical: 8),
                labelPadding: const EdgeInsets.symmetric(horizontal: 4),
                onSelected: can ? (_) => _profiles.press(d['op'] as Json) : null,
              ),
          ]),
        ),
        for (final which in const ['start', 'end'])
          ListTile(
            key: ValueKey('profile-$which'),
            title: Text((times[which] as Json)['label'] as String),
            trailing: Text((times[which] as Json)['text'] as String, style: const TextStyle(fontSize: 15)),
            onTap: can ? () => _pickTime(context, times, which) : null,
          ),
      ],
      if (can)
        ListTile(
          key: const ValueKey('profile-delete'),
          leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
          title: Text(v['delete'] as String, style: TextStyle(color: Palette.danger)),
          onTap: () => _delete(context, v['delete_confirm'] as Json),
        ),
    ];
  }
}

/// A chat or a server: its picture, its name, and whose it is.
class _PlaceTile extends StatelessWidget {
  const _PlaceTile({super.key, required this.store, required this.place, this.trailing, this.onTap});
  final GuildStore store;
  final Json place;
  final Widget? trailing;
  final VoidCallback? onTap;

  String? _icon(String server) => store.servers.where((s) => s['id'] == server).firstOrNull?['icon_emoji'] as String?;

  @override
  Widget build(BuildContext context) {
    final name = place['name'] as String;
    final under = place['under'] as String? ?? '';
    return ListTile(
      leading: switch (place) {
        {'peer': final String peer} => PersonAvatar(store: store, name: name, seed: peer, radius: 16),
        // The rail's icon for it.
        {'kind': 'server', 'server': final String id} when _icon(id) != null => SizedBox(width: 32, child: Center(child: EmojiGlyph(_icon(id)!, store: store, size: 24))),
        _ => SizedBox(
            width: 32,
            child: Icon(
                switch (place['kind']) {
                  'server' => Icons.dns_rounded,
                  'group' => Icons.group_rounded,
                  final String kind => chatIcon(kind),
                  _ => Icons.group_rounded,
                },
                color: Palette.muted)),
      },
      title: EmojiText(name, store: store, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: under.isEmpty ? null : Text(under, maxLines: 1, overflow: TextOverflow.ellipsis),
      trailing: trailing,
      onTap: onTap,
    );
  }
}

/// Picking who's allowed: a tap puts one in or takes it out.
class _Places extends StatefulWidget {
  const _Places({required this.store, required this.id, required this.page});
  final GuildStore store;
  final String id;
  final Json page;

  @override
  State<_Places> createState() => _PlacesState();
}

class _PlacesState extends State<_Places> {
  String _query = '';

  @override
  Widget build(BuildContext context) => Scaffold(
        appBar: AppBar(title: Text(widget.page['add'] as String)),
        body: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
            child: PeopleSearch(field: const ValueKey('profile-search'), hint: widget.page['search'] as String, onSearch: (q) => setState(() => _query = q)),
          ),
          Expanded(
            child: _Fresh<List<Json>>(
              profiles: widget.store.notifyProfiles,
              about: _query,
              load: () => widget.store.notifyProfiles.places(widget.id, _query),
              builder: (context, places, _) => places == null
                  ? const SizedBox.shrink()
                  : places.isEmpty
                      ? _note(widget.page['no_results'] as String)
                      : ListView.builder(
                          itemCount: places.length,
                          itemBuilder: (_, i) {
                            final a = places[i];
                            return Ticked(
                              a['on'] == true,
                              child: _PlaceTile(
                                key: ValueKey('place-${(a['place'] as Json)['name']}'),
                                store: widget.store,
                                place: a['place'] as Json,
                                trailing: PickedMark(a['on'] == true),
                                onTap: () => widget.store.notifyProfiles.press(a['op'] as Json),
                              ),
                            );
                          },
                        ),
            ),
          ),
        ]),
      );
}
