// Files that come by themselves and those that wait for a tap (docs/design/
// storage-and-downloads.md, Automatic downloads). Core decides which
// (`file_comes`), from the settings and the connection we tell it of; here
// one that waits shows its size and a button in the place it'll have, as
// Signal's do. Also how big the photos waiting above a composer go.

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart';
import 'native.dart' show NativeError;
import 'player.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// What core said of each file, one for each session.
class Downloads extends ChangeNotifier {
  Downloads._(this._store);
  static final _of = Expando<Downloads>('downloads');
  static Downloads of(GuildStore store) => _of[store] ??= Downloads._(store);

  static const _connection = MethodChannel('signal_guilds/connection');

  final GuildStore _store;
  final _says = <String, bool>{};
  final _asking = <String, Future<bool>>{};
  final _tapped = <String>{};

  /// Of files that Signal has deleted, what their boxes say
  /// (guild_core::files_again::AgainView; files_again.dart).
  final _gone = <String, Json>{};

  /// Once core knows the connection. No file is asked about before: core
  /// would take it for Wi-Fi.
  Future<void> _told = Future.value();

  /// Tell core what connection the phone has ("wifi", "mobile" or
  /// "roaming"), now and whenever it changes (Connection.kt,
  /// Connection.swift).
  Future<void> start() => _told = _start();

  Future<void> _start() async {
    Future<void> tell(Object? on) async {
      if (on is! String) return;
      try {
        await _store.guild.call('set_connection', {'on': on});
      } catch (_) {
        // The session is going.
      }
    }

    _connection.setMethodCallHandler((c) async {
      if (c.method == 'on') await tell(c.arguments);
    });
    try {
      await tell(await _connection.invokeMethod<String>('now'));
    } on MissingPluginException {
      // Tests.
    } on PlatformException {
      // As on Wi-Fi.
    }
    try {
      if (await _store.guild.call('data_settings') case final Map page) PhotoQualityRow.read(page);
    } catch (_) {
      // Standard, as core has it till it's changed.
    }
  }

  /// Whether [a] may be fetched to be drawn, as far as is known: null until
  /// core has said.
  bool? said(Json a) {
    final id = a['id'] as String?;
    if (id == null || a['local_path'] != null || isSendingFile(a) || _tapped.contains(id)) return true;
    return _says[id];
  }

  /// The same, asked of core if it hasn't said. [group]: the chat it's in.
  /// One shown by its name alone is fetched then too, for when it's opened.
  Future<bool> comes(Json a, String? group) async {
    final known = said(a);
    if (known != null) return known;
    final id = a['id'] as String;
    if (_asking[id] case final Future<bool> asking) return asking;
    final done = Completer<bool>();
    _asking[id] = done.future;
    var yes = true;
    try {
      await _told;
      yes = await _store.guild.call('file_comes', {'attachment': a, if (group != null) 'group': group}) != false;
      await look(id);
    } catch (_) {
      // Nobody to ask: fetching it says what's wrong.
    }
    // Unless something changed while it was asked: then it's asked again.
    if (identical(_asking[id], done.future)) {
      unawaited(_asking.remove(id));
      if (_says.length >= 4096) _says.clear();
      _says[id] = yes;
      if (yes && !drawnInline(a)) unawaited(_ahead(a, group));
    }
    done.complete(yes);
    return yes;
  }

  Future<void> _ahead(Json a, String? group) async {
    try {
      await _store.guild.call('fetch_ahead', {'attachment': a, if (group != null) 'group': group});
    } catch (e) {
      if (e is NativeError && e.code == 'gone') await look(a['id'] as String?);
      // Fetched when it's opened, which says why it can't be.
    }
  }

  /// What [a]'s box says, if Signal has deleted it and it isn't here.
  Json? gone(Json a) => _gone[a['id']];

  /// Asks how a file that Signal has deleted stands: at the `file` event, or
  /// once a fetch has found it gone. Here at last, it's drawn as any other.
  Future<void> look(String? id) async {
    if (id == null) return;
    final Object? now;
    try {
      now = await _store.guild.call('file_again', {'id': id});
    } catch (_) {
      return;
    }
    final was = _gone.remove(id);
    if (now is Map) {
      _gone[id] = now.cast<String, dynamic>();
    } else if (was == null) {
      return;
    } else {
      _says.remove(id);
    }
    notifyListeners();
  }

  /// Its button: our phone is asked, and a server's members. The `file`
  /// event says so.
  void askAgain(Json a) => unawaited(_store.guild.call('ask_for_file', {'id': a['id']}).catchError((_) => null));

  /// Someone wants to see it.
  void ask(Json a) {
    if (a['id'] case final String id when _tapped.add(id)) notifyListeners();
  }

  /// It was fetched, whoever asked: it's here to be drawn.
  void here(Json a) {
    final id = a['id'] as String?;
    if (id == null || _says[id] != false) return;
    _says[id] = true;
    notifyListeners();
  }

  /// Core's `downloads` event: the connection, a setting or what's here
  /// changed.
  void changed() {
    _says.clear();
    _asking.clear();
    notifyListeners();
  }

  /// Deleted from this phone (core's `delete_files`): what was made of them
  /// goes too, copies handed to other apps included.
  Future<void> deleted(List<String> ids) async {
    _tapped.removeAll(ids);
    for (final id in ids) {
      _says[id] = false;
    }
    Videos.gone(ids);
    await _store.forgetFiles(ids);
    notifyListeners();
  }
}

/// Whether the chat draws [a] itself, not its name and size alone.
bool drawnInline(Json a) => playsHere(a) || (a['kind'] == 'picture' && ((a['size'] as num?)?.toInt() ?? 0) <= inlineImageLimit);

/// Asks whether [a] may be drawn, and again whenever that may have changed.
/// [builder] gets the answer (null while core is asked: nothing may fetch
/// it yet) and what a tap on its button does.
class Comes extends StatefulWidget {
  const Comes({super.key, required this.store, required this.a, this.group, required this.builder});
  final GuildStore store;
  final Json a;
  final String? group;
  final Widget Function(BuildContext context, bool? comes, VoidCallback ask) builder;
  @override
  State<Comes> createState() => _ComesState();
}

class _ComesState extends State<Comes> {
  bool? _comes;
  Json? _gone;
  Downloads get _downloads => Downloads.of(widget.store);

  @override
  void initState() {
    super.initState();
    _downloads.addListener(_look);
    _look();
  }

  @override
  void didUpdateWidget(Comes old) {
    super.didUpdateWidget(old);
    if (old.store != widget.store) {
      Downloads.of(old.store).removeListener(_look);
      _downloads.addListener(_look);
    }
    if (old.a['id'] == widget.a['id']) return;
    // Ours, sent: another id for what's here, and it stays drawn. Another
    // file's answer is no use.
    if (!isSendingFile(old.a)) _comes = _gone = null;
    _look();
  }

  @override
  void dispose() {
    _downloads.removeListener(_look);
    super.dispose();
  }

  void _look() {
    final gone = _downloads.gone(widget.a);
    if (!identical(gone, _gone)) setState(() => _gone = gone);
    final said = _downloads.said(widget.a);
    // Until core says otherwise, as it was.
    if (said == null) {
      final a = widget.a;
      unawaited(_downloads.comes(a, widget.group).then((_) {
        if (mounted && identical(a, widget.a)) _look();
      }));
    } else if (said != _comes) {
      setState(() => _comes = said);
    }
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _comes, () => _downloads.ask(widget.a));
}

/// "Download · 2.5 MB".
class DownloadPill extends StatelessWidget {
  const DownloadPill({super.key, required this.a, required this.onTap});
  final Json a;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Material(
        color: Palette.chat,
        shape: StadiumBorder(side: BorderSide(color: Palette.rail)),
        clipBehavior: Clip.antiAlias,
        child: Semantics(button: true, child: InkWell(
          key: ValueKey('download-${a['id']}'),
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(Icons.arrow_downward_rounded, size: 18, color: Palette.header),
              const SizedBox(width: 6),
              Flexible(
                child: Text(Pure.downloadLabel((a['size'] as num?)?.toInt() ?? 0),
                    maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 13, fontWeight: FontWeight.w600, color: Palette.header)),
              ),
            ]),
          ),
        )),
      );
}

/// A picture, GIF or video that waits, in the [box] it has once it's in, so
/// the chat doesn't move; with [ask] null, core is still being asked.
class WaitingPicture extends StatelessWidget {
  const WaitingPicture({super.key, required this.a, required this.box, this.ask});
  final Json a;
  final Size box;
  final VoidCallback? ask;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(top: 6),
        child: Container(
          width: box.width < 180 ? 180 : box.width,
          // Without a button, the picture's own: it mayn't jump when it comes.
          height: ask != null && box.height < 56 ? 56 : box.height,
          decoration: BoxDecoration(color: Palette.on(context).sidebar, borderRadius: BorderRadius.circular(8)),
          child: ask == null
              ? null
              : Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                  if (box.height > 110) ...[
                    Icon(fileIcon(attachmentMime(a)), size: 34, color: Palette.muted),
                    const SizedBox(height: 10),
                  ],
                  DownloadPill(a: a, onTap: ask!),
                ]),
        ),
      );
}

/// A voice message that waits: its button instead of its ▶.
class WaitingVoice extends StatelessWidget {
  const WaitingVoice({super.key, required this.a, required this.ask});
  final Json a;
  final VoidCallback ask;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(top: 6),
        child: Container(
          constraints: const BoxConstraints(maxWidth: 340),
          padding: const EdgeInsets.fromLTRB(12, 8, 8, 8),
          decoration: BoxDecoration(color: Palette.on(context).sidebar, borderRadius: BorderRadius.circular(8)),
          child: Row(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.mic_none_rounded, size: 22, color: Palette.muted),
            const SizedBox(width: 8),
            Flexible(child: Text(attachmentName(a), maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header))),
            const SizedBox(width: 10),
            DownloadPill(a: a, onTap: ask),
          ]),
        ),
      );
}

/// A file's download button on its tile, busy while it's fetched.
class FetchButton extends StatefulWidget {
  const FetchButton({super.key, required this.store, required this.a});
  final GuildStore store;
  final Json a;
  @override
  State<FetchButton> createState() => _FetchButtonState();
}

class _FetchButtonState extends State<FetchButton> {
  bool _busy = false;

  Future<void> _fetch() async {
    setState(() => _busy = true);
    // Fetched, it's told of (Downloads.here), and the tile opens it.
    final got = await widget.store.attachmentBytes(widget.a);
    if (!mounted) return;
    setState(() => _busy = false);
    // Deleted by Signal: its tile says so.
    if (got == null && Downloads.of(widget.store).gone(widget.a) == null) widget.store.showNotice(Pure.notDownloaded(attachmentName(widget.a)));
  }

  @override
  Widget build(BuildContext context) => _busy
      ? const SizedBox(width: 48, height: 48, child: Center(child: SizedBox(width: 20, height: 20, child: CircularProgressIndicator(strokeWidth: 2))))
      : IconButton(
          key: ValueKey('download-${widget.a['id']}'),
          tooltip: Pure.downloadLabel((widget.a['size'] as num?)?.toInt() ?? 0),
          icon: Icon(Icons.download_rounded, size: 22, color: Palette.blurple),
          onPressed: _fetch,
        );
}

/// How big the photos among [files] go, chosen above the composer they wait
/// over: Standard or High, the setting's until one is picked. It's kept on
/// the files, so it goes where they go. Nothing where it changes nothing.
class PhotoQualityRow extends StatefulWidget {
  const PhotoQualityRow({super.key, required this.files});
  final List<PickedFile> files;

  /// The setting's, as last read from core (data_storage.dart sets it when
  /// it's changed): "standard" or "high".
  static final ValueNotifier<String> setting = ValueNotifier('standard');

  /// From [page] (guild_core::data_settings::Page).
  static void read(Map page) {
    for (final c in ((page['photos'] as Map?)?['choices'] as List? ?? const []).cast<Map>()) {
      if (c['on'] == true) setting.value = c['id'] as String;
    }
  }

  /// What was picked for these, if anything was.
  static String? picked(List<PickedFile> files) => files.map((f) => f.photos).nonNulls.firstOrNull;

  @override
  State<PhotoQualityRow> createState() => _PhotoQualityRowState();
}

class _PhotoQualityRowState extends State<PhotoQualityRow> {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
        valueListenable: PhotoQualityRow.setting,
        builder: (context, setting, _) {
          final choice = Pure.qualityChoice(filesJson(widget.files), PhotoQualityRow.picked(widget.files) ?? setting);
          if (choice == null) return const SizedBox.shrink();
          return Padding(
            key: const ValueKey('photo-quality'),
            padding: const EdgeInsets.only(top: 6),
            child: Wrap(spacing: 8, runSpacing: 4, crossAxisAlignment: WrapCrossAlignment.center, children: [
              Text(choice['title'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
              for (final c in (choice['choices'] as List).cast<Json>())
                ChoiceChip(
                  key: ValueKey('quality-${c['id']}'),
                  label: Text(c['label'] as String),
                  tooltip: c['note'] as String?,
                  labelStyle: const TextStyle(fontSize: 12),
                  visualDensity: VisualDensity.compact,
                  selected: c['on'] == true,
                  onSelected: (_) => setState(() {
                    for (final f in widget.files) {
                      f.photos = c['id'] as String;
                    }
                  }),
                ),
            ]),
          );
        },
      );
}

/// A file's copies in [dir] for other apps, by its id (GuildStore.localFile).
Future<void> dropCopies(String dir, Iterable<String> ids) async {
  for (final id in ids) {
    try {
      await Directory('$dir/${copyFolder(id)}').delete(recursive: true);
    } on FileSystemException {
      // None was made.
    }
  }
}

/// The folder a file's copy is in.
String copyFolder(String id) {
  final safe = id.replaceAll(RegExp(r'[^A-Za-z0-9_-]'), '_');
  return safe.length > 64 ? safe.substring(0, 64) : safe;
}
