// GIFs: favourites (Discord's starred GIFs, kept on this device) and
// GIPHY search with the user's own API key, from the composer's GIF sheet.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show SynchronousFuture;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'native.dart' show Guild;
import 'message_view.dart' show messageActions;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// The place of [msg]'s first GIF that may be saved, or null: read from
/// the view's `save_gifs` (a GIF file, or an MP4/WebP that Signal marks
/// to loop), which core fills.
int? gifAttachmentIndex(Json msg) => messageActions(msg).saveGifs.firstOrNull;

/// Save [msg]'s GIF (its [index]th attachment; the first that may be,
/// without) to the favourites.
Future<void> saveGif(GuildStore store, Json msg, {int? index}) async {
  final i = index ?? gifAttachmentIndex(msg);
  if (i == null) return;
  await store.run(() async {
    await store.guild.call('save_gif', {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at'], 'index': i});
    store.showNotice(Pure.gifWords['saved_notice'] as String);
  });
}

/// The composer's GIF sheet: Favourites (tap to send, long-press to
/// remove) and Search (GIPHY; tap to send, long-press to save).
Future<void> showGifPicker(BuildContext context, GuildStore store, {bool search = false, String query = ''}) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      backgroundColor: Palette.sidebar,
      builder: (ctx) => FractionallySizedBox(
        heightFactor: 0.7,
        child: DefaultTabController(
          length: 2,
          initialIndex: search ? 1 : 0,
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            TabBar(
              dividerColor: Palette.divider,
              tabs: [
                Tab(
                    height: 48,
                    child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [const Icon(Icons.star_rounded, size: 18), const SizedBox(width: 6), Text(Pure.gifWords['favourites'] as String)])),
                const Tab(
                    height: 48,
                    child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [Icon(Icons.search_rounded, size: 18), SizedBox(width: 6), Text('Search')])),
              ],
            ),
            Expanded(child: TabBarView(children: [GifPicker(store: store), GifSearch(store: store, query: query)])),
          ]),
        ),
      ),
    );

/// The Favourites tab.
class GifPicker extends StatefulWidget {
  const GifPicker({super.key, required this.store});
  final GuildStore store;
  @override
  State<GifPicker> createState() => _GifPickerState();
}

// Not kept alive: it loads again each time it shows, so a GIF saved from
// Search is there.
class _GifPickerState extends State<GifPicker> {
  GuildStore get store => widget.store;
  List<Json>? gifs;
  String? error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final l = ((await store.guild.call('gifs')) as List).cast<Json>();
      if (mounted) setState(() => gifs = l);
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    }
  }

  Future<void> _send(Json g) async {
    Navigator.pop(context);
    await store.sendGif(g['id'] as String);
  }

  Future<void> _remove(Json g) async {
    final ok = await showModalBottomSheet<bool>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          ListTile(
            leading: Icon(Icons.star_outline_rounded, color: Palette.danger),
            title: Text(Pure.gifWords['remove'] as String, style: TextStyle(color: Palette.danger)),
            onTap: () => Navigator.pop(ctx, true),
          ),
        ]),
      ),
    );
    if (ok != true) return;
    try {
      await store.guild.call('remove_gif', {'id': g['id']});
    } catch (e) {
      store.showNotice('$e');
    }
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final list = gifs;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (list != null && list.isNotEmpty)
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 10, 16, 8),
          child: Row(children: [
            Expanded(child: Text('Tap to send. Long-press to remove.', style: TextStyle(color: Palette.muted, fontSize: 12.5))),
            Text('${list.length} saved', style: TextStyle(color: Palette.muted, fontSize: 12.5)),
          ]),
        ),
      Expanded(
        child: error != null
            ? Center(child: Text(error!, style: TextStyle(color: Palette.danger)))
            : list == null
                ? const Center(child: CircularProgressIndicator())
                : list.isEmpty
                    ? const _Empty()
                    : GridView.builder(
                        padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
                        gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
                            maxCrossAxisExtent: 160, mainAxisSpacing: 8, crossAxisSpacing: 8),
                        itemCount: list.length,
                        itemBuilder: (context, i) =>
                            _GifTile(guild: store.guild, gif: list[i], onTap: () => _send(list[i]), onLongPress: () => _remove(list[i])),
                      ),
      ),
    ]);
  }
}

/// A saved GIF whose file is encrypted: core has its bytes.
@immutable
class _SealedGif extends ImageProvider<_SealedGif> {
  const _SealedGif(this.guild, this.id);
  final Guild guild;
  final String id;

  @override
  Future<_SealedGif> obtainKey(ImageConfiguration configuration) => SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(_SealedGif key, ImageDecoderCallback decode) => MultiFrameImageStreamCompleter(
        codec: guild.call('gif_file', {'id': id}).then((b) => ui.ImmutableBuffer.fromUint8List(base64Decode(b as String))).then(decode),
        scale: 1,
      );

  @override
  bool operator ==(Object other) => other is _SealedGif && other.id == id;
  @override
  int get hashCode => id.hashCode;
}

class _GifTile extends StatelessWidget {
  const _GifTile({required this.guild, required this.gif, required this.onTap, required this.onLongPress});
  final Guild guild;
  final Json gif;
  final VoidCallback onTap;
  final VoidCallback onLongPress;

  @override
  Widget build(BuildContext context) {
    final path = gif['path'] as String? ?? '';
    final video = (gif['content_type'] as String? ?? '').startsWith('video/');
    return Semantics(
      button: true,
      label: 'Favourite GIF',
      hint: 'Tap to send, long-press to remove',
      child: Material(
        color: Palette.rail,
        borderRadius: BorderRadius.circular(8),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          onLongPress: onLongPress,
          child: Stack(fit: StackFit.expand, children: [
            if (video)
              Center(child: Icon(Icons.movie_outlined, size: 40, color: Palette.muted))
            else
              Image(
                  image: gif['sealed'] == true ? _SealedGif(guild, gif['id'] as String) : FileImage(File(path)),
                  fit: BoxFit.cover,
                  // Small GIFs are often pixel art: keep them crisp.
                  filterQuality: (gif['width'] as int? ?? 0) < 128 ? FilterQuality.none : FilterQuality.medium,
                  gaplessPlayback: true,
                  errorBuilder: (_, __, ___) => Center(child: Icon(Icons.broken_image_outlined, color: Palette.muted))),
            Positioned(
              left: 6,
              bottom: 6,
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                decoration: BoxDecoration(color: Colors.black54, borderRadius: BorderRadius.circular(4)),
                child: const Text('GIF', style: TextStyle(color: Colors.white, fontSize: 10.5, fontWeight: FontWeight.w800)),
              ),
            ),
          ]),
        ),
      ),
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty();
  @override
  Widget build(BuildContext context) => Center(
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 32),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.gif_box_outlined, size: 48, color: Palette.muted),
            const SizedBox(height: 10),
            // Core's words, the computer's too (its own way to save).
            Text(Pure.gifWords['none_yet'] as String, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 6),
            Text(
              Pure.gifsNoneYetNote(),
              textAlign: TextAlign.center,
              style: TextStyle(color: Palette.muted),
            ),
          ]),
        ),
      );
}

/// GIPHY's previews, by address, for this run (the newest 160).
final _previews = <String, Future<Uint8List?>>{};

Future<Uint8List?> gifPreviewBytes(GuildStore store, String url) {
  final hit = _previews.remove(url);
  if (hit != null) return _previews[url] = hit;
  if (_previews.length >= 160) _previews.remove(_previews.keys.first);
  return _previews[url] = () async {
    try {
      // Fetching can take a moment: off the worker the other calls use.
      return base64Decode(await store.guild.callApart('gif_bytes', {'url': url}) as String);
    } catch (_) {
      _previews.remove(url);
      return null;
    }
  }();
}

/// The Search tab: GIPHY with the user's own key (trending when the box is
/// empty), 24 at a time as the grid scrolls.
class GifSearch extends StatefulWidget {
  const GifSearch({super.key, required this.store, this.query = ''});
  final GuildStore store;

  /// What to search for at once (/giphy's words).
  final String query;
  @override
  State<GifSearch> createState() => _GifSearchState();
}

class _GifSearchState extends State<GifSearch> with AutomaticKeepAliveClientMixin {
  @override
  bool get wantKeepAlive => true;

  GuildStore get store => widget.store;
  final query = TextEditingController();
  final scroll = ScrollController();
  bool? on;
  List<Json> found = [];
  bool loading = false;
  bool done = false;
  String? error;
  Timer? _debounce;

  /// Which search the results are for: an older search's late answer is
  /// dropped.
  int _generation = 0;

  @override
  void initState() {
    super.initState();
    query.text = widget.query;
    scroll.addListener(() {
      if (scroll.position.extentAfter < 400) _more();
    });
    _check();
  }

  @override
  void dispose() {
    _debounce?.cancel();
    query.dispose();
    scroll.dispose();
    super.dispose();
  }

  Future<void> _check() async {
    bool v;
    try {
      v = await store.guild.call('gif_search_on') == true;
    } catch (_) {
      v = false;
    }
    if (!mounted) return;
    setState(() => on = v);
    if (v) _restart();
  }

  void _changed(String _) {
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 450), _restart);
  }

  void _restart() {
    _generation++;
    setState(() {
      found = [];
      done = false;
      error = null;
      loading = false;
    });
    _more();
  }

  Future<void> _more() async {
    if (loading || done || on != true) return;
    final gen = _generation;
    setState(() => loading = true);
    try {
      final page =
          ((await store.guild.callApart('search_gifs', {'query': query.text.trim(), 'offset': found.length})) as List).cast<Json>();
      if (!mounted || gen != _generation) return;
      setState(() {
        final seen = {for (final g in found) g['id']};
        found.addAll(page.where((g) => !seen.contains(g['id'])));
        // A page shorter than core asks for is the last.
        done = page.length < (Pure.limits['gif_page'] as int);
        loading = false;
      });
    } catch (e) {
      if (!mounted || gen != _generation) return;
      setState(() {
        error = '$e';
        loading = false;
      });
    }
  }

  Future<void> _send(Json g) async {
    Navigator.pop(context);
    await store.sendFoundGif(g);
  }

  Future<void> _menu(Json g) async {
    final pick = await showModalBottomSheet<String>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          if ((g['title'] as String? ?? '').isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 14, 16, 4),
              child: Text(g['title'] as String, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted)),
            ),
          ListTile(
            leading: const Icon(Icons.star_outline_rounded),
            title: Text(Pure.gifWords['save'] as String),
            onTap: () => Navigator.pop(ctx, 'save'),
          ),
          ListTile(
            leading: const Icon(Icons.send_rounded),
            title: const Text('Send'),
            onTap: () => Navigator.pop(ctx, 'send'),
          ),
        ]),
      ),
    );
    if (pick == 'send') return _send(g);
    if (pick != 'save') return;
    try {
      await store.guild.callApart('save_found_gif', {'gif': g});
      store.showNotice(Pure.gifWords['saved_notice'] as String);
    } catch (e) {
      store.showNotice('$e');
    }
  }

  Future<void> _openSettings() async {
    await showGifSearchSettings(context, store);
    if (mounted) _check();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    if (on == null) return const Center(child: CircularProgressIndicator());
    if (on == false) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 32),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.manage_search_rounded, size: 48, color: Palette.muted),
            const SizedBox(height: 10),
            // Core's words, the computer's too.
            Text(Pure.gifWords['search_off'] as String, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 6),
            Text(
              Pure.gifWords['search_off_note'] as String,
              textAlign: TextAlign.center,
              style: TextStyle(color: Palette.muted),
            ),
            const SizedBox(height: 14),
            FilledButton.icon(
                onPressed: _openSettings, icon: const Icon(Icons.settings_rounded), label: Text(Pure.gifWords['open_settings'] as String)),
          ]),
        ),
      );
    }
    final empty = query.text.trim().isEmpty;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(12, 10, 12, 6),
        child: TextField(
          controller: query,
          textInputAction: TextInputAction.search,
          decoration: InputDecoration(
            isDense: true,
            hintText: 'Search GIPHY',
            prefixIcon: const Icon(Icons.search_rounded),
            suffixIcon: empty
                ? null
                : IconButton(
                    tooltip: 'Clear',
                    icon: const Icon(Icons.close_rounded),
                    onPressed: () {
                      query.clear();
                      _restart();
                    },
                  ),
          ),
          onChanged: _changed,
          onSubmitted: (_) {
            _debounce?.cancel();
            _restart();
          },
        ),
      ),
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 6),
        child: Row(children: [
          Expanded(
            child: Text(empty ? 'Trending · tap to send, long-press to save' : 'Tap to send. Long-press to save.',
                style: TextStyle(color: Palette.muted, fontSize: 12.5, fontWeight: FontWeight.w600)),
          ),
          const PoweredByGiphy(),
        ]),
      ),
      Expanded(
        child: error != null && found.isEmpty
            ? Center(
                child: Padding(
                  padding: const EdgeInsets.all(24),
                  child: Column(mainAxisSize: MainAxisSize.min, children: [
                    Text(error!, textAlign: TextAlign.center, style: TextStyle(color: Palette.danger)),
                    const SizedBox(height: 10),
                    TextButton(onPressed: _restart, child: const Text('Try again')),
                  ]),
                ),
              )
            : found.isEmpty && loading
                ? const Center(child: CircularProgressIndicator())
                : found.isEmpty
                    ? Center(child: Text('No GIFs found.', style: TextStyle(color: Palette.muted)))
                    : GridView.builder(
                        controller: scroll,
                        padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
                        gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
                            maxCrossAxisExtent: 140, mainAxisSpacing: 6, crossAxisSpacing: 6),
                        itemCount: found.length + (loading || error != null ? 1 : 0),
                        itemBuilder: (context, i) {
                          if (i == found.length) {
                            return error != null
                                ? IconButton(tooltip: 'Load more', icon: const Icon(Icons.refresh_rounded), onPressed: _more)
                                : const Center(child: SizedBox(width: 22, height: 22, child: CircularProgressIndicator(strokeWidth: 2)));
                          }
                          final g = found[i];
                          return _FoundGifTile(
                              key: ValueKey(g['id']), store: store, gif: g, onTap: () => _send(g), onLongPress: () => _menu(g));
                        },
                      ),
      ),
    ]);
  }
}

/// GIPHY's attribution, which its terms ask for.
class PoweredByGiphy extends StatelessWidget {
  const PoweredByGiphy({super.key});
  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
        decoration: BoxDecoration(color: Colors.black, borderRadius: BorderRadius.circular(4)),
        child: const Text('Powered by GIPHY',
            style: TextStyle(color: Colors.white, fontSize: 10.5, fontWeight: FontWeight.w800, letterSpacing: 0.2)),
      );
}

class _FoundGifTile extends StatefulWidget {
  const _FoundGifTile({super.key, required this.store, required this.gif, required this.onTap, required this.onLongPress});
  final GuildStore store;
  final Json gif;
  final VoidCallback onTap;
  final VoidCallback onLongPress;
  @override
  State<_FoundGifTile> createState() => _FoundGifTileState();
}

class _FoundGifTileState extends State<_FoundGifTile> {
  late final Future<Uint8List?> bytes = gifPreviewBytes(widget.store, widget.gif['preview_url'] as String? ?? '');

  @override
  Widget build(BuildContext context) {
    final title = widget.gif['title'] as String? ?? '';
    return Semantics(
      button: true,
      label: title.isEmpty ? 'GIF' : 'GIF: $title',
      hint: 'Tap to send, long-press to save',
      child: Material(
        color: Palette.rail,
        borderRadius: BorderRadius.circular(6),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: widget.onTap,
          onLongPress: widget.onLongPress,
          child: FutureBuilder<Uint8List?>(
            future: bytes,
            builder: (context, snap) {
              final b = snap.data;
              if (b == null) {
                return snap.connectionState == ConnectionState.done
                    ? Center(child: Icon(Icons.broken_image_outlined, color: Palette.muted))
                    : const SizedBox.expand();
              }
              final w = (widget.gif['width'] as int?) ?? 0;
              return Image.memory(b,
                  fit: BoxFit.cover,
                  gaplessPlayback: true,
                  filterQuality: w > 0 && w < 128 ? FilterQuality.none : FilterQuality.medium,
                  errorBuilder: (_, __, ___) => Center(child: Icon(Icons.broken_image_outlined, color: Palette.muted)));
            },
          ),
        ),
      ),
    );
  }
}

Future<void> showGifSearchSettings(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => GifSearchSettingsScreen(store: store)));

/// App settings: GIF search with the user's own GIPHY API key.
class GifSearchSettingsScreen extends StatefulWidget {
  const GifSearchSettingsScreen({super.key, required this.store});
  final GuildStore store;
  @override
  State<GifSearchSettingsScreen> createState() => _GifSearchSettingsScreenState();
}

class _GifSearchSettingsScreenState extends State<GifSearchSettingsScreen> {
  GuildStore get store => widget.store;
  final key = TextEditingController();
  bool? on;
  bool hidden = true;
  bool busy = false;
  String? error;

  @override
  void initState() {
    super.initState();
    store.guild.call('gif_search_on').then((v) {
      if (mounted) setState(() => on = v == true);
    }, onError: (_) {
      if (mounted) setState(() => on = false);
    });
  }

  @override
  void dispose() {
    key.dispose();
    super.dispose();
  }

  Future<void> _set(String? value) async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final v = await store.guild.call('set_gif_search_key', {'key': value});
      if (!mounted) return;
      setState(() => on = v == true);
      key.clear();
      store.showNotice(value == null ? 'GIF search is off.' : 'GIF search is on.');
    } catch (e) {
      final m = '$e';
      if (mounted) setState(() => error = m.isEmpty ? m : m[0].toUpperCase() + m.substring(1));
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('GIF search')),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        Row(children: [
          Icon(on == true ? Icons.check_circle_rounded : Icons.do_not_disturb_on_outlined,
              color: on == true ? Palette.green : Palette.muted, size: 20),
          const SizedBox(width: 8),
          Text(on == null ? '…' : (on! ? 'On, with your GIPHY API key' : 'Off'),
              style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
        ]),
        const SizedBox(height: 12),
        Text(
          'GIF search uses your own free GIPHY API key. Make one at developers.giphy.com and paste its key here. '
          'It stays on this device.',
          style: TextStyle(color: Palette.text),
        ),
        const SizedBox(height: 12),
        Container(
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Icon(Icons.privacy_tip_outlined, size: 20, color: Palette.warning),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                'Searches go straight to GIPHY, which sees your IP address and what you search for. '
                'Signal’s apps send them through Signal’s proxy instead.',
                style: TextStyle(color: Palette.text),
              ),
            ),
          ]),
        ),
        const SizedBox(height: 16),
        TextField(
          controller: key,
          enabled: !busy,
          obscureText: hidden,
          autocorrect: false,
          enableSuggestions: false,
          keyboardType: TextInputType.visiblePassword,
          decoration: InputDecoration(
            labelText: on == true ? 'Replace the key' : 'GIPHY API key',
            errorText: error,
            errorMaxLines: 3,
            suffixIcon: IconButton(
              tooltip: hidden ? 'Show key' : 'Hide key',
              icon: Icon(hidden ? Icons.visibility_outlined : Icons.visibility_off_outlined),
              onPressed: () => setState(() => hidden = !hidden),
            ),
          ),
          onChanged: (_) => setState(() {}),
          onSubmitted: (t) => t.trim().isEmpty ? null : _set(t.trim()),
        ),
        const SizedBox(height: 10),
        Row(mainAxisAlignment: MainAxisAlignment.end, children: [
          if (on == true)
            TextButton(
              onPressed: busy ? null : () => _set(null),
              child: Text('Remove key', style: TextStyle(color: Palette.danger)),
            ),
          const SizedBox(width: 8),
          FilledButton(
            onPressed: busy || key.text.trim().isEmpty ? null : () => _set(key.text.trim()),
            child: const Text('Save'),
          ),
        ]),
      ]),
    );
  }
}
