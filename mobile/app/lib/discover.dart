// Discovery (Discord's server discovery): servers list themselves in
// directory channels (a description, tags, the invite link), and members
// of those channels' servers browse and join them from Discover. Bots list
// themselves there too (Discord's App Directory), and whoever runs a server
// adds one from Discover → Apps.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'commands.dart' show appNote;
import 'emoji.dart';
import 'invites.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// The most tags a listing has and the longest description, asked of core
/// (MAX_LISTING_TAGS, MAX_LISTING), which checks them.
int get maxListingTags => Pure.limits['listing_tags'] as int;
int get maxListingChars => Pure.limits['listing_chars'] as int;

Future<void> showDiscover(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => DiscoverScreen(store: store)));

/// Servers listed in the directory channels of the servers we're in.
class DiscoverScreen extends StatefulWidget {
  const DiscoverScreen({super.key, required this.store, this.query});
  final GuildStore store;
  final String? query;
  @override
  State<DiscoverScreen> createState() => _DiscoverScreenState();
}

class _DiscoverScreenState extends State<DiscoverScreen> {
  GuildStore get store => widget.store;
  late final search = TextEditingController(text: widget.query ?? '');
  List<Json>? listings;
  String? error;

  /// Showing apps rather than servers.
  bool apps = false;
  List<Json>? appListings;

  /// "bot|server" we've asked an app to join, this time.
  final asked = <String>{};

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    search.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final forApps = apps;
    try {
      final l = ((await store.guild.call(forApps ? 'app_directory' : 'discover', {'query': search.text})) as List).cast<Json>();
      if (mounted) {
        setState(() {
          if (forApps) {
            appListings = l;
          } else {
            listings = l;
          }
          error = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    }
  }

  /// Install an app for ourselves (its commands then work in any chat), or
  /// remove it.
  Future<void> _install(Json app, bool on) async {
    try {
      await store.guild.call(on ? 'install_app' : 'uninstall_app', {'bot': app['bot']});
      store.showNotice(on ? '${app['name']}’s commands now work in any chat. ${appNote('${app['name']}')}' : 'Removed ${app['name']} from your apps.');
      await _load();
    } catch (e) {
      store.showNotice('$e');
    }
  }

  /// Ask an app's account to join `target` (its invite link, 1:1); our app
  /// lets it in and gives it the Apps role when it comes.
  Future<void> _add(Json app, Json target) async {
    try {
      await store.guild.call('add_app', {'server': target['server'], 'bot': app['bot']});
      if (mounted) setState(() => asked.add('${app['bot']}|${target['server']}'));
      store.showNotice('Asked ${app['name']} to join ${target['name']}. It gets the Apps role when it does.');
    } catch (e) {
      store.showNotice('Couldn’t add ${app['name']}: $e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = apps ? appListings : listings;
    return Scaffold(
      appBar: AppBar(title: const Text('Discover')),
      body: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
          child: SegmentedButton<bool>(
            segments: const [
              ButtonSegment(value: false, icon: Icon(Icons.explore_outlined), label: Text('Servers')),
              ButtonSegment(value: true, icon: Icon(Icons.smart_toy_outlined), label: Text('Apps')),
            ],
            selected: {apps},
            showSelectedIcon: false,
            onSelectionChanged: (s) {
              setState(() => apps = s.first);
              _load();
            },
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
          child: TextField(
            controller: search,
            textInputAction: TextInputAction.search,
            decoration: InputDecoration(
              isDense: true,
              hintText: apps ? 'Search names, descriptions and commands' : 'Search names, descriptions and tags',
              prefixIcon: const Icon(Icons.search_rounded),
              suffixIcon: search.text.isEmpty
                  ? null
                  : IconButton(
                      tooltip: 'Clear',
                      icon: const Icon(Icons.close_rounded),
                      onPressed: () {
                        search.clear();
                        _load();
                      },
                    ),
            ),
            onChanged: (_) => _load(),
          ),
        ),
        Expanded(
          child: error != null
              ? Center(child: Text(error!, style: TextStyle(color: Palette.danger)))
              : l == null
                  ? const Center(child: CircularProgressIndicator())
                  : l.isEmpty
                      ? _Empty(searching: search.text.trim().isNotEmpty, apps: apps)
                      : RefreshIndicator(
                          onRefresh: _load,
                          child: ListView.separated(
                            padding: const EdgeInsets.fromLTRB(12, 0, 12, 16),
                            itemCount: l.length,
                            separatorBuilder: (_, __) => const SizedBox(height: 10),
                            itemBuilder: (context, i) => apps
                                ? AppCard(
                                    key: ValueKey(l[i]['bot']),
                                    store: store,
                                    app: l[i],
                                    asked: asked,
                                    onAdd: (t) => _add(l[i], t),
                                    onInstall: (on) => _install(l[i], on),
                                  )
                                : ListingCard(key: ValueKey(l[i]['url']), store: store, listing: l[i]),
                          ),
                        ),
        ),
      ]),
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.searching, this.apps = false});
  final bool searching;
  final bool apps;
  @override
  Widget build(BuildContext context) => Center(
        child: Padding(
          padding: const EdgeInsets.all(32),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(apps ? Icons.smart_toy_outlined : Icons.explore_outlined, size: 48, color: Palette.muted),
            const SizedBox(height: 10),
            Text(searching ? 'Nothing matches that' : (apps ? 'No apps listed yet' : 'No servers listed yet'),
                style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 6),
            Text(
              searching
                  ? (apps ? 'Try another word, or a command.' : 'Try another word, or a tag.')
                  : apps
                      ? 'Apps show here when a bot lists itself in a directory channel of a server you’re in.'
                      : 'Servers show here when they’re posted in a directory channel of a server you’re in.',
              textAlign: TextAlign.center,
              style: TextStyle(color: Palette.muted),
            ),
          ]),
        ),
      );
}

/// One listing: its name, description and tags, where it's listed, and
/// (from the link's preview, fetched lazily) its size and whether we're in.
class ListingCard extends StatefulWidget {
  const ListingCard({super.key, required this.store, required this.listing});
  final GuildStore store;
  final Json listing;

  /// Link previews, per link, for this run.
  static final _previews = <String, Future<Json?>>{};

  @override
  State<ListingCard> createState() => _ListingCardState();
}

class _ListingCardState extends State<ListingCard> {
  Json? preview;
  bool failed = false;

  @override
  void initState() {
    super.initState();
    final url = widget.listing['url'] as String;
    ListingCard._previews.putIfAbsent(url, () async {
      try {
        return await widget.store.guild.call('preview_invite', {'url': url}) as Json;
      } catch (_) {
        return null;
      }
    }).then((p) {
      if (!mounted) return;
      setState(() {
        preview = p;
        failed = p == null;
      });
    });
  }

  @override
  Widget build(BuildContext context) {
    final l = widget.listing;
    final store = widget.store;
    final p = preview;
    var name = l['name'] as String? ?? '';
    if (name.isEmpty) name = p?['title'] as String? ?? '';
    final description = (l['description'] as String? ?? '').isNotEmpty ? l['description'] as String : p?['description'] as String? ?? '';
    final tags = ((l['tags'] as List?) ?? const []).cast<String>();
    final joined = p?['joined'] == true;
    final count = p?['member_count'] as int?;
    return Card(
      color: Palette.sidebar,
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(14),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            CircleAvatar(
              radius: 22,
              backgroundColor: avatarColor(l['url'] as String),
              child: Text(initialOf(name), semanticsLabel: '', style: const TextStyle(fontWeight: FontWeight.w800, color: Colors.white)),
            ),
            const SizedBox(width: 12),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                // Core's words, the computer's too.
                name.isEmpty
                    ? Text(Pure.inviteWords['unnamed'] as String,
                        style: TextStyle(fontSize: 16.5, fontWeight: FontWeight.w800, color: Palette.muted))
                    : EmojiText(name,
                        store: store, style: TextStyle(fontSize: 16.5, fontWeight: FontWeight.w800, color: Palette.header)),
                const SizedBox(height: 2),
                Text(
                  failed
                      ? Pure.inviteWords['lookup_failed'] as String
                      : p == null
                          ? Pure.inviteWords['looking_up'] as String
                          : Pure.inviteFacts(count ?? 0, server: p['server'] == true, approval: p['approval'] == true),
                  style: TextStyle(fontSize: 12.5, color: Palette.muted),
                ),
              ]),
            ),
            if (joined)
              Chip(
                avatar: Icon(Icons.check_circle_rounded, size: 16, color: Palette.green),
                label: const Text('Joined'),
                visualDensity: VisualDensity.compact,
              )
            else
              FilledButton(
                style: FilledButton.styleFrom(backgroundColor: Palette.green, visualDensity: VisualDensity.compact),
                onPressed: () => showJoinServer(context, store, url: l['url'] as String),
                child: Text(p?['approval'] == true ? 'Ask' : 'Join'),
              ),
          ]),
          if (description.isNotEmpty) ...[
            const SizedBox(height: 10),
            EmojiText(description, store: store, style: TextStyle(color: Palette.text)),
          ],
          if (tags.isNotEmpty) ...[
            const SizedBox(height: 8),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final t in tags)
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
                  decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(10)),
                  child: Text(t, style: TextStyle(fontSize: 12, color: Palette.text, fontWeight: FontWeight.w600)),
                ),
            ]),
          ],
          const SizedBox(height: 10),
          Row(children: [
            Icon(Icons.tag_rounded, size: 14, color: Palette.muted),
            const SizedBox(width: 4),
            Expanded(
              child: EmojiText(
                'Listed in ${l['directory']} #${l['channel']}'
                '${(l['vanity'] as String?) != null ? ' · join by name ${l['vanity']}' : ''}',
                store: store,
                style: TextStyle(fontSize: 12, color: Palette.muted),
              ),
            ),
          ]),
        ]),
      ),
    );
  }
}

/// An app listed in a directory: what it does, its commands, where it is,
/// and "Add to …" for each server we run that it isn't in.
class AppCard extends StatelessWidget {
  const AppCard({super.key, this.store, required this.app, required this.asked, required this.onAdd, this.onInstall});

  /// For custom emoji in its name; none in tests.
  final GuildStore? store;
  final Json app;
  final Set<String> asked;
  final void Function(Json target) onAdd;

  /// Install it for ourselves, or remove it (it works anywhere).
  final void Function(bool install)? onInstall;

  static Color get blurple => Palette.accent;

  Widget _text(String s, TextStyle style) => store == null ? Text(s, style: style) : EmojiText(s, store: store!, style: style);

  @override
  Widget build(BuildContext context) {
    final name = app['name'] as String? ?? '';
    final description = app['description'] as String? ?? '';
    final commands = ((app['commands'] as List?) ?? const []).cast<String>();
    final activities = ((app['activities'] as List?) ?? const []).cast<Map>();
    final added = ((app['added'] as List?) ?? const []).cast<String>();
    final addable = ((app['addable'] as List?) ?? const []).cast<Json>();
    final where = 'listed in ${app['directory']} #${app['channel']}';
    return Card(
      color: Palette.sidebar,
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(14),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            CircleAvatar(
              radius: 22,
              backgroundColor: blurple,
              child: Text(initialOf(name), semanticsLabel: '', style: TextStyle(fontWeight: FontWeight.w800, color: Palette.onAccent)),
            ),
            const SizedBox(width: 12),
            Flexible(child: _text(name, TextStyle(fontSize: 16.5, fontWeight: FontWeight.w800, color: Palette.header))),
            const SizedBox(width: 6),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
              decoration: BoxDecoration(color: blurple, borderRadius: BorderRadius.circular(3)),
              child: Text('APP', style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w800, color: Palette.onAccent)),
            ),
          ]),
          if (description.isNotEmpty) ...[
            const SizedBox(height: 10),
            _text(description, TextStyle(color: Palette.text)),
          ],
          if (commands.isNotEmpty) ...[
            const SizedBox(height: 8),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final c in commands)
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                  decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(4)),
                  child: Text('/$c', style: TextStyle(fontSize: 12.5, fontFamily: 'monospace', color: Palette.text)),
                ),
            ]),
          ],
          if (activities.isNotEmpty) ...[
            const SizedBox(height: 8),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final a in activities)
                Chip(
                  visualDensity: VisualDensity.compact,
                  avatar: const Icon(Icons.rocket_launch_rounded, size: 16),
                  label: Text('${a['name']} · activity'),
                ),
            ]),
          ],
          const SizedBox(height: 10),
          Text(added.isEmpty ? 'Listed in ${app['directory']} #${app['channel']}' : 'In ${added.join(', ')} · $where',
              style: TextStyle(fontSize: 12, color: Palette.muted)),
          if (addable.isNotEmpty || app['installable'] == true) ...[
            const SizedBox(height: 8),
            Wrap(spacing: 8, runSpacing: 6, children: [
              if (app['installable'] == true)
                app['installed'] == true
                    ? TextButton.icon(
                        onPressed: onInstall == null ? null : () => onInstall!(false),
                        icon: const Icon(Icons.check_rounded, size: 18),
                        label: const Text('In My Apps · Remove'),
                      )
                    : OutlinedButton.icon(
                        onPressed: onInstall == null ? null : () => onInstall!(true),
                        icon: const Icon(Icons.add_rounded, size: 18),
                        label: const Text('Add to My Apps'),
                      ),
              for (final t in addable)
                asked.contains('${app['bot']}|${t['server']}')
                    ? OutlinedButton(onPressed: null, child: Text('Asked to join ${t['name']}'))
                    : FilledButton.tonal(onPressed: () => onAdd(t), child: Text('Add to ${t['name']}')),
            ]),
          ],
        ]),
      ),
    );
  }
}

Future<void> showDiscoverySettings(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => DiscoverySettingsScreen(store: store)));

/// How the server lists itself: a description and tags, and where to post
/// the listing.
class DiscoverySettingsScreen extends StatefulWidget {
  const DiscoverySettingsScreen({super.key, required this.store});
  final GuildStore store;
  @override
  State<DiscoverySettingsScreen> createState() => _DiscoverySettingsScreenState();
}

class _DiscoverySettingsScreenState extends State<DiscoverySettingsScreen> {
  GuildStore get store => widget.store;
  final description = TextEditingController();
  final tagInput = TextEditingController();
  var tags = <String>[];
  Json? saved;
  List<Json> directories = [];
  String? vanity;
  bool loaded = false;
  bool busy = false;
  String? error;

  /// Directories we posted the listing in this time (group → sent_at).
  final posted = <String>{};

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    description.dispose();
    tagInput.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final st = await store.serverSettings();
      final dirs = ((await store.guild.call('directories')) as List).cast<Json>();
      if (!mounted) return;
      setState(() {
        saved = st['listing'] as Json?;
        vanity = st['vanity'] as String?;
        if (!loaded) {
          description.text = saved?['description'] as String? ?? '';
          tags = ((saved?['tags'] as List?) ?? const []).cast<String>().toList();
        }
        directories = dirs;
        loaded = true;
      });
    } catch (e) {
      if (mounted) {
        setState(() {
          error = '$e';
          loaded = true;
        });
      }
    }
  }

  /// Typed tags added through sg_pure (listing_tags): commas or new lines,
  /// five at most.
  void _addTags() {
    setState(() {
      tags = Pure.listingTags(tags, tagInput.text);
      tagInput.clear();
    });
  }

  bool get _dirty {
    final s = saved;
    if (s == null) return description.text.trim().isNotEmpty;
    return description.text.trim() != s['description'] || tags.join(',') != ((s['tags'] as List?) ?? const []).join(',');
  }

  Future<void> _save({bool unlist = false}) async {
    if (tagInput.text.trim().isNotEmpty) _addTags();
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await store.guild.call('set_listing', {
        'server': store.serverId,
        'description': unlist ? null : description.text.trim(),
        'tags': unlist ? <String>[] : tags,
      });
      store.showNotice(unlist
          ? 'Unlisted. Earlier posts stay where they are until you delete them.'
          : 'Listing saved. Post it to a directory to update it there.');
      await _load();
      if (unlist && mounted) {
        setState(() {
          description.clear();
          tags = [];
        });
      }
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> _post(Json dir) async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      if (_dirty) await _save();
      await store.guild.call('post_listing', {'server': store.serverId, 'group': dir['group']});
      posted.add(dir['group'] as String);
      store.showNotice('Posted to ${dir['server']} #${dir['channel']}.');
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final linkOn = store.tree?['invite_link'] != null;
    final listed = saved != null;
    return Scaffold(
      appBar: AppBar(title: const Text('Discovery'), actions: [
        TextButton(onPressed: busy || !loaded ? null : () => _save(), child: const Text('Save')),
      ]),
      body: !loaded
          ? const Center(child: CircularProgressIndicator())
          : ListView(padding: const EdgeInsets.all(16), children: [
              Text(
                'List the server in directory channels, so people there can find it in Discover and join with its invite link.',
                style: TextStyle(color: Palette.muted),
              ),
              if (!linkOn) ...[
                const SizedBox(height: 10),
                Container(
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
                  child: Row(children: [
                    Icon(Icons.link_off_rounded, size: 18, color: Palette.warning),
                    const SizedBox(width: 8),
                    Expanded(
                        child: Text('Turn on the invite link (Invite people) before posting a listing.',
                            style: TextStyle(color: Palette.text))),
                  ]),
                ),
              ],
              const SizedBox(height: 16),
              TextField(
                controller: description,
                enabled: !busy,
                minLines: 3,
                maxLines: 6,
                maxLength: maxListingChars,
                decoration:
                    const InputDecoration(labelText: 'Description', hintText: 'What the server is about, for people who aren’t in it yet'),
                onChanged: (_) => setState(() {}),
              ),
              const SizedBox(height: 8),
              Text('TAGS · ${tags.length} OF $maxListingTags',
                  style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              const SizedBox(height: 6),
              Wrap(spacing: 6, runSpacing: 4, children: [
                for (final t in tags) InputChip(label: Text(t), deleteButtonTooltipMessage: Pure.spoken('remove', t), onDeleted: busy ? null : () => setState(() => tags.remove(t))),
              ]),
              if (tags.length < maxListingTags)
                TextField(
                  controller: tagInput,
                  enabled: !busy,
                  autocorrect: false,
                  decoration: InputDecoration(
                    isDense: true,
                    hintText: 'Add a tag (letters, digits and -)',
                    suffixIcon: IconButton(tooltip: 'Add tag', icon: const Icon(Icons.add_rounded), onPressed: _addTags),
                  ),
                  onSubmitted: (_) => _addTags(),
                ),
              if (vanity != null) ...[
                const SizedBox(height: 12),
                Row(children: [
                  Icon(Icons.alternate_email_rounded, size: 16, color: Palette.muted),
                  const SizedBox(width: 6),
                  Expanded(
                      child:
                          Text('Listings include the vanity name $vanity.', style: TextStyle(color: Palette.muted, fontSize: 12.5))),
                ]),
              ],
              if (error != null) ...[
                const SizedBox(height: 10),
                Text(error!, style: TextStyle(color: Palette.danger)),
              ],
              const SizedBox(height: 20),
              Text('POST LISTING TO…', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              const SizedBox(height: 4),
              if (directories.isEmpty)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 8),
                  child: Text(
                    'None of your servers has a directory channel yet. Turn on Directory channel in a channel’s settings to make one.',
                    style: TextStyle(color: Palette.muted),
                  ),
                ),
              for (final d in directories)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: const Icon(Icons.explore_outlined),
                  title: EmojiText('${d['server']}', store: store),
                  subtitle: Text('#${d['channel']}${posted.contains(d['group']) ? ' · posted' : ''}'),
                  trailing: OutlinedButton(
                    onPressed: busy || !linkOn || (!listed && description.text.trim().isEmpty) ? null : () => _post(d),
                    child: Text(posted.contains(d['group']) ? 'Post again' : 'Post'),
                  ),
                ),
              const SizedBox(height: 4),
              Text('Posting again replaces your earlier post in that channel.',
                  style: TextStyle(color: Palette.muted, fontSize: 12.5)),
              if (listed) ...[
                const SizedBox(height: 20),
                Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton.icon(
                    onPressed: busy ? null : () => _save(unlist: true),
                    icon: Icon(Icons.visibility_off_outlined, color: Palette.danger),
                    label: Text('Unlist the server', style: TextStyle(color: Palette.danger)),
                  ),
                ),
              ],
            ]),
    );
  }
}
