// Attachments: picking files to send, showing received ones (images inline,
// anything else as a tile), and opening or sharing them.
//
// Picking, opening and sharing go through a small platform channel
// ("signal_guilds/files": MainActivity.kt on Android, AppDelegate.swift on
// iOS) rather than a plugin. It uses only the system pickers and share
// sheets, so it needs no permissions.

import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_lock.dart';
import 'downloads.dart';
import 'files_again.dart';
import 'image_viewer.dart';
import 'player.dart';
import 'pure.dart';
import 'row_sheet.dart';
import 'screen_reader.dart' show HeldMenu;
import 'steady.dart';
import 'store.dart';
import 'theme.dart';
import 'unreachable.dart';
import 'voice.dart';
import 'waiting_view.dart';

/// Text and files another app shared to us (files already copied in).
class SharedIn {
  const SharedIn({required this.text, required this.files, this.failed = 0});
  final String text;
  final List<PickedFile> files;

  /// Files we couldn't read (or past the first ten).
  final int failed;
}

/// A file the user picked, already copied into the app's cache.
class PickedFile {
  PickedFile({required this.path, required this.name, required this.size, required this.mime, this.voice = false});
  final String path;
  final String name;
  final int size;
  final String mime;

  /// Recorded here (voice.dart), and kept: alone, it goes as a voice message.
  final bool voice;

  /// How big it goes, if that was chosen above the composer ("standard" or
  /// "high"; PhotoQualityRow): it stays with the file in a draft and when a
  /// send comes back.
  String? photos;

  bool get isImage => isImageType(mime);

  /// The form Pure.stageFiles takes.
  Map<String, dynamic> toJson() => {'path': path, 'name': name, 'size': size, 'mime': mime};
}

/// [files] in the form Pure.stageFiles takes.
List<Map<String, dynamic>> filesJson(List<PickedFile> files) => [for (final f in files) f.toJson()];

class NativeFiles {
  static const _ch = MethodChannel('signal_guilds/files');

  /// The system file picker (or photo picker with [images], photos and
  /// videos with [media]); null if cancelled.
  static Future<PickedFile?> pick({bool images = false, bool media = false}) async {
    final r = await _pick({'images': images, 'media': media});
    return r == null ? null : _picked(r);
  }

  /// [pick] for a backup of ours, of any size: what's sent on Signal has a
  /// limit. Whoever asks takes the copy away again ([drop]).
  static Future<PickedFile?> pickBackup() async {
    final r = await _pick({'images': false, 'media': false, 'backup': true});
    return r == null ? null : _picked(r);
  }

  /// Our copy of a picked file goes, with the folder made for it: one that
  /// went with no message. A file anywhere else isn't ours to remove.
  static Future<void> drop(PickedFile f) async {
    final own = File(f.path).parent;
    if (![await outgoingDir(), await _pickerDir()].contains(own.parent.path)) return;
    try {
      await own.delete(recursive: true);
    } on FileSystemException {
      // Gone already, or core clears it at a later start.
    }
  }

  /// [pick], choosing several: up to [max] where the picker takes a limit
  /// (the photo pickers), and how many it couldn't read (over 100 MB, say).
  /// Null if cancelled.
  static Future<({List<PickedFile> files, int failed})?> pickMany({bool images = false, bool media = false, int max = 10}) async {
    final r = await _pick({'images': images, 'media': media, 'multiple': true, 'max': max});
    if (r == null) return null;
    return (
      files: [for (final f in (r['files'] as List? ?? const [])) _picked(f as Map)],
      failed: (r['failed'] as num?)?.toInt() ?? 0,
    );
  }

  /// One that couldn't (no picker, no room for the copy) throws the
  /// system side's own words, which the screens show as they are.
  static Future<Map<String, dynamic>?> _pick(Map<String, dynamic> what) async {
    try {
      return await _ch.invokeMapMethod<String, dynamic>('pick', what);
    } on PlatformException catch (e) {
      throw e.message ?? e.code;
    }
  }

  static PickedFile _picked(Map r) {
    final name = r['name'] as String? ?? 'file';
    var mime = r['mime'] as String? ?? '';
    if (mime.isEmpty || mime == 'application/octet-stream') mime = mimeOf(name);
    return PickedFile(path: r['path'] as String, name: name, size: (r['size'] as num?)?.toInt() ?? 0, mime: mime);
  }

  /// Bumped when something was shared to us from another app (the share
  /// sheet: Android's ShareActivity, iOS's Share extension); [takeShare]
  /// then has it.
  static final shareReady = ValueNotifier<int>(0);

  /// What was shared to us, once (null if nothing, or nothing new).
  static Future<SharedIn?> takeShare() async {
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>('takeShare');
      if (r == null) return null;
      return SharedIn(
        text: r['text'] as String? ?? '',
        files: [for (final f in (r['files'] as List? ?? const [])) _picked(f as Map)],
        failed: (r['failed'] as num?)?.toInt() ?? 0,
      );
    } on MissingPluginException {
      return null;
    }
  }

  /// A folder, to read where it is (backup_import.dart): its path, or on
  /// Android its address. Null if none was chosen.
  static Future<String?> pickFolder() => _ch.invokeMethod<String>('pickFolder');

  static String? _temp;

  /// A cache directory the open and share actions can hand files out from.
  static Future<String> tempDir() async {
    if (_temp != null) return _temp!;
    try {
      _temp = await _ch.invokeMethod<String>('tempDir');
    } on MissingPluginException {
      _temp = null;
    }
    return _temp ??= Directory.systemTemp.path;
  }

  /// Where what's picked, shared or recorded is copied to be sent; null
  /// where the platform has no such folder. Core takes a file from there
  /// with its message, and clears what's left at a start.
  static Future<String?> outgoingDir() async {
    try {
      return await _ch.invokeMethod<String>('outgoingDir');
    } on MissingPluginException {
      return null;
    }
  }

  /// The other folder picked files are copied into: the iPhone's Files
  /// picker leaves copies of its own there (PickerCopies.swift), and on
  /// Android a picked backup waits there (AttachmentProvider.backupDir).
  static Future<String?> _pickerDir() async {
    try {
      return await _ch.invokeMethod<String>('pickerDir');
    } on MissingPluginException {
      return null;
    }
  }

  /// What core is told of it as it starts (Guild.start; guild-ffi's
  /// `Picks`): that folder, where pasted pictures went before, and the
  /// other one.
  static Future<Map<String, dynamic>> picks() async {
    final dir = await outgoingDir();
    if (dir == null) return const {};
    final picker = await _pickerDir();
    return {'picked_dir': dir, 'pasted_before': await tempDir(), if (picker != null) 'picker_dir': picker};
  }

  /// Open in another app (Android) or Quick Look (iOS). False if nothing
  /// could show it. It was fetched first, and sigcord may be locked by now:
  /// then once it's open, as [share].
  static Future<bool> open(String path, String mime) async {
    await AppLock.instance.untilOpen();
    return await _ch.invokeMethod<bool>('open', {'path': path, 'mime': mime}) ?? false;
  }

  /// The system share sheet (send to an app, save to Files, ...).
  static Future<void> share(String path, String mime) async {
    await AppLock.instance.untilOpen();
    await _ch.invokeMethod('share', {'path': path, 'mime': mime});
  }

  /// A copy of [path] to where the person says, in Android's own picker (iOS
  /// has that in its share sheet). Whether all of it got there; null if they
  /// chose nowhere.
  static Future<bool?> saveCopy(String path) => _ch.invokeMethod<bool>('saveCopy', {'path': path});

  static Future<void> shareText(String text) => _ch.invokeMethod('shareText', {'text': text});

  /// A picture into the phone's photos (the image viewer's Save). False
  /// where that can't be done here (Android 9 and older; Photos refused).
  static Future<bool> saveImage(String path, String mime, String name) async {
    try {
      return await _ch.invokeMethod<bool>('saveImage', {'path': path, 'mime': mime, 'name': name}) ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  /// A signal.group link the app was opened with (Android), and later ones.
  static Future<String?> launchLink() async {
    try {
      return await _ch.invokeMethod<String>('launchLink');
    } on MissingPluginException {
      return null;
    }
  }

  static void Function(String url)? _onLink;
  static bool _listening = false;

  /// Hear from the platform side: links we're opened with, shares.
  static void listen() {
    if (_listening) return;
    _listening = true;
    _ch.setMethodCallHandler((call) async {
      if (call.method == 'link' && call.arguments is String) _onLink?.call(call.arguments as String);
      if (call.method == 'shareReady') shareReady.value++;
    });
  }

  static void onLink(void Function(String url) f) {
    _onLink = f;
    listen();
  }

  /// A web link in the browser. False if it isn't http(s) or nothing opened it.
  static Future<bool> openUrl(String url) async {
    try {
      return await _ch.invokeMethod<bool>('openUrl', {'url': url}) ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  /// A cached video's first frame as PNG, or null.
  static Future<Uint8List?> thumbnail(String path) async {
    try {
      return await _ch.invokeMethod<Uint8List>('thumbnail', {'path': path});
    } on PlatformException {
      return null;
    }
  }
}

bool isImageType(String? mime) {
  final m = (mime ?? '').toLowerCase();
  // Formats Flutter can decode; SVG and HEIC aren't among them everywhere.
  return const ['image/png', 'image/jpeg', 'image/jpg', 'image/gif', 'image/webp', 'image/bmp'].contains(m);
}

String _extOf(String s) {
  final base = s.split('/').last;
  return base.contains('.') ? base.split('.').last.toLowerCase() : '';
}

/// The extension [f] goes view-once with, asked of core (Pure.viewOnceExt):
/// null if it can't go view-once.
String? viewOnceExtOf(PickedFile f) => Pure.viewOnceExt(f.path, f.name, f.mime);

/// [f]'s path, renamed to end in [ext] if it doesn't (picked files can
/// arrive without one).
Future<String> pathWithExtension(PickedFile f, String ext) async {
  if (_extOf(f.path) == ext) return f.path;
  return (await File(f.path).rename('${f.path}.$ext')).path;
}

/// A file extension for a MIME type, or null, asked of core
/// (guild_core::file_types: the table it sends files by).
String? mimeExtension(String mime) => Pure.extOfType(mime);

/// A MIME type from a file name, for files that arrive without one, as
/// core sends a file with that name (an .m4v is video/mp4).
String mimeOf(String name) => Pure.typeOfName(name);

IconData fileIcon(String mime) {
  if (mime.startsWith('image/')) return Icons.image_outlined;
  if (mime.startsWith('video/')) return Icons.movie_outlined;
  if (mime.startsWith('audio/')) return Icons.audiotrack_rounded;
  if (mime == 'application/pdf') return Icons.picture_as_pdf_outlined;
  if (mime.startsWith('text/')) return Icons.description_outlined;
  if (mime.contains('zip') || mime.contains('compressed')) return Icons.folder_zip_outlined;
  return Icons.insert_drive_file_outlined;
}

/// Images up to this size load inline; bigger ones show as a file tile.
const inlineImageLimit = 20 * 1024 * 1024;

/// One attachment of a message: an inline image or a file tile.
class AttachmentView extends StatelessWidget {
  const AttachmentView({super.key, required this.store, required this.a, this.msg});
  final GuildStore store;
  final Json a;

  /// The message it's in: the viewer pages through the chat from it.
  final Json? msg;

  @override
  Widget build(BuildContext context) => Comes(
        // The message's, not the file's: sent, ours gets another id.
        key: ValueKey(msg == null ? a['id'] : (msg!['author'], msg!['sent_at'])),
        store: store,
        a: a,
        group: msg?['group'] as String?,
        builder: (context, comes, ask) {
          final gone = Downloads.of(store).gone(a);
          if (gone != null && (a['kind'] == 'voice' || !drawnInline(a))) return GoneFile(store: store, a: a, gone: gone);
          if (gone == null && comes == true) return _shown(context);
          if (a['kind'] == 'voice') return comes == null ? VoicePlayer(store: store, a: a, msg: msg) : WaitingVoice(a: a, ask: ask);
          if (!drawnInline(a)) return _FileTile(store: store, a: a, waits: comes == false);
          final w = (a['width'] as num?)?.toDouble() ?? 0, h = (a['height'] as num?)?.toDouble() ?? 0;
          final said = w > 0 && h > 0 ? Size(w, h) : null;
          final max = Size((MediaQuery.sizeOf(context).width - 90).clamp(120.0, 320.0), 320);
          final known = playsHere(a) ? chatBox(context, said) : PictureSizes.of(a['id'] as String? ?? '', said, max);
          final box = known == null || known.isEmpty ? const Size(220, 160) : known;
          if (gone != null) return GoneFile(store: store, a: a, gone: gone, box: box);
          return WaitingPicture(a: a, box: box, ask: comes == null ? null : ask);
        },
      );

  Widget _shown(BuildContext context) {
    final size = (a['size'] as num?)?.toInt() ?? 0;
    // What it is comes from core, by its type alone, as the desktop draws
    // it (DESIGN.md, The message view).
    final kind = a['kind'] as String?;
    if (kind == 'voice') return VoicePlayer(store: store, a: a, msg: msg);
    // Flutter plays GIF images itself (looping, silent, while on screen:
    // player.dart's GifImageSlot); Signal's GIF (a silent video) and videos
    // play in our own player (player.dart).
    final gif = a['gif'] == true || attachmentMime(a) == 'image/gif';
    if (kind == 'picture' && size <= inlineImageLimit) return _InlineImage(store: store, a: a, gif: gif, msg: msg);
    if (kind == 'gif' && playsHere(a) && size <= inlineImageLimit) {
      return InlineGifVideo(key: ValueKey(a['id']), store: store, a: a, msg: msg, fallback: _FileTile(store: store, a: a));
    }
    // By its file: they load it once, and a list may reuse them (the pins).
    if (playsHere(a)) return InlineVideo(key: ValueKey(a['id']), store: store, a: a, msg: msg, fallback: _FileTile(store: store, a: a));
    return _FileTile(store: store, a: a);
  }
}

/// A file of one of our messages still on its way (or failed): its id is
/// the core's local one until it's uploaded.
bool isSendingFile(Json a) => (a['id'] as String? ?? '').startsWith('sending:');

/// "GIF" in the corner of an animation: at the top while it's sending, as
/// the sending strip covers its foot (sending.dart). None where it doesn't
/// fit on one of [size] (null: not known yet).
class _GifBadge extends StatelessWidget {
  const _GifBadge({required this.child, this.size, this.sending = false});
  final Widget child;
  final Size? size;
  final bool sending;
  @override
  Widget build(BuildContext context) => Stack(children: [
        child,
        if (gifLabelOn(context, size))
          Positioned(
            left: 6,
            top: sending ? 6 : null,
            bottom: sending ? null : 6,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
              decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.65), borderRadius: BorderRadius.circular(4)),
              child: const Text('GIF', style: TextStyle(fontSize: 11, fontWeight: FontWeight.w800, color: Colors.white)),
            ),
          ),
      ]);
}

/// Asks core whether the label goes on a GIF of [size], its 11 points as
/// high as the phone's text size makes them.
bool gifLabelOn(BuildContext context, Size? size) =>
    size == null || Pure.gifLabelFits(size.width, size.height, MediaQuery.textScalerOf(context).scale(11));

String attachmentMime(Json a) {
  final t = a['content_type'] as String? ?? '';
  if (t.isNotEmpty && t != 'application/octet-stream') return t;
  return mimeOf(attachmentName(a));
}

String attachmentName(Json a) {
  final n = (a['file_name'] as String? ?? '').trim();
  return n.isNotEmpty ? n : Pure.plainName(a['content_type'] as String? ?? '');
}

class _InlineImage extends StatelessWidget {
  const _InlineImage({required this.store, required this.a, this.gif = false, this.msg});
  final GuildStore store;
  final Json a;
  final bool gif;
  final Json? msg;

  @override
  Widget build(BuildContext context) {
    final w = (a['width'] as num?)?.toDouble() ?? 0;
    final h = (a['height'] as num?)?.toDouble() ?? 0;
    final maxW = (MediaQuery.sizeOf(context).width - 90).clamp(120.0, 320.0);
    final max = Size(maxW, 320);
    final id = a['local_path'] as String? ?? a['id'] as String? ?? '';
    final said = w > 0 && h > 0 ? Size(w, h) : null;
    // A tiny GIF (pixel art, a reaction) shows at least 128 across, crisp.
    bool tiny(Size? s) => gif && s != null && s.longestSide > 0 && s.longestSide < _minGif;
    // Its box, the same while it loads and once it's drawn, if its size is
    // known: its sender said, or it was drawn before (steady.dart).
    const unknown = Size(220, 160);
    final known = PictureSizes.of(id, said, max);
    final box = known == null || known.isEmpty ? unknown : (tiny(known) ? known * (_minGif / known.longestSide) : known);

    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Loaded<Uint8List>(
        // The message's, not the file's: sent, a picture gets another id, and
        // the one we had stays until the sent copy loads.
        key: ValueKey(msg == null ? a['id'] : (msg!['author'], msg!['sent_at'])),
        future: store.attachmentBytes(a),
        builder: (context, snap) {
          final b = snap.data;
          if (b == null) {
            final done = snap.connectionState == ConnectionState.done;
            if (done && store.filesUnreachable) return CantLoadHere(store: store, width: box.width, height: box.height);
            if (done) PictureSizes.none(id);
            // One that failed before keeps its note while it's asked for again.
            if (done || known == Size.zero) return _FileTile(store: store, a: a, note: Pure.chat('media', 'not_image'));
            return PictureBox(
              size: box,
              child: DecoratedBox(
                decoration: BoxDecoration(color: Palette.on(context).sidebar, borderRadius: BorderRadius.circular(8)),
                child: const Center(child: SizedBox(width: 22, height: 22, child: CircularProgressIndicator(strokeWidth: 2))),
              ),
            );
          }
          final px = (maxW * MediaQuery.devicePixelRatioOf(context)).ceil();
          Widget error(BuildContext _) => _FileTile(store: store, a: a, note: Pure.chat('media', 'cant_show'));
          // A GIF's size is in its header if the sender didn't say.
          final header = known == null && gif ? gifHeaderSize(b) : null;
          final size = known ?? (header == null ? null : PictureSizes.drew(id, header, said, max));
          final shown = size == null || size.isEmpty ? null : (tiny(size) ? size * (_minGif / size.longestSide) : size);
          final Widget img;
          if (tiny(size)) {
            img = Image.memory(b,
                width: shown!.width,
                height: shown.height,
                fit: BoxFit.contain,
                filterQuality: FilterQuality.none,
                gaplessPlayback: true,
                errorBuilder: (context, _, __) => error(context));
          } else {
            img = SteadyImage(b, id: id, said: said, max: max, unknown: unknown, cacheWidth: px, error: error);
          }
          return Semantics(button: true, child: GestureDetector(
            onTap: () => viewAttachment(context, store, a, msg: msg, thumb: b),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(8),
              child: Semantics(
                label: Pure.chatLine('picture', {'name': attachmentName(a)}),
                image: true,
                child: gif ? GifImageSlot(child: _GifBadge(size: shown, sending: isSendingFile(a), child: img)) : img,
              ),
            ),
          ));
        },
      ),
    );
  }
}

/// The smallest a GIF shows in the chat, across its longer side.
const _minGif = 128.0;

/// A GIF's size from its header ("GIF87a"/"GIF89a", then width and height
/// as little-endian 16-bit numbers), or null if it isn't one.
Size? gifHeaderSize(List<int> b) {
  if (b.length < 10 || b[0] != 0x47 || b[1] != 0x49 || b[2] != 0x46 || b[3] != 0x38) return null;
  final w = b[6] | (b[7] << 8);
  final h = b[8] | (b[9] << 8);
  return w > 0 && h > 0 ? Size(w.toDouble(), h.toDouble()) : null;
}

class _FileTile extends StatelessWidget {
  const _FileTile({required this.store, required this.a, this.note, this.waits = false});
  final GuildStore store;
  final Json a;
  final String? note;

  /// Not here, and it doesn't come by itself: a button that fetches it.
  final bool waits;

  @override
  Widget build(BuildContext context) {
    final mime = attachmentMime(a);
    final name = attachmentName(a);
    // No size known (0): none shown.
    final bytes = (a['size'] as num?)?.toInt() ?? 0;
    final size = bytes > 0 ? Pure.sizeText(bytes) : '';
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Material(
        color: Palette.on(context).sidebar,
        borderRadius: BorderRadius.circular(8),
        child: Semantics(button: true, child: HeldMenu(open: () => store.openAttachment(a, share: true), name: Pure.chat('media', 'share'), child: InkWell(
          borderRadius: BorderRadius.circular(8),
          onTap: () => store.openAttachment(a),
          onLongPress: () => store.openAttachment(a, share: true),
          child: Container(
            constraints: const BoxConstraints(maxWidth: 340),
            padding: const EdgeInsets.fromLTRB(12, 10, 4, 10),
            decoration: BoxDecoration(borderRadius: BorderRadius.circular(8), border: Border.all(color: Palette.on(context).rail)),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(fileIcon(mime), size: 34, color: Palette.blurple),
              const SizedBox(width: 10),
              Flexible(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                  Text(name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(color: Palette.link, fontWeight: FontWeight.w600)),
                  Text(note ?? Pure.facts([size, mime]),
                      maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: Palette.muted)),
                ]),
              ),
              if (waits)
                FetchButton(store: store, a: a)
              else ...[
                IconButton(
                  tooltip: Pure.chat('media', 'open'),
                  icon: Icon(Icons.open_in_new_rounded, size: 20, color: Palette.muted),
                  onPressed: () => store.openAttachment(a),
                ),
                IconButton(
                  tooltip: Pure.chatLine('share_file', {'file': attachmentName(a)}),
                  icon: Icon(Platform.isIOS ? Icons.ios_share_rounded : Icons.share_rounded, size: 20, color: Palette.muted),
                  onPressed: () => store.openAttachment(a, share: true),
                ),
              ],
            ]),
          ),
        ))),
      ),
    );
  }
}

/// A composer's +, the channel's or a [thread]'s: photos or any files,
/// picked to wait above it, as many as may wait after [waiting] (asked of
/// core: Pure.stageFiles' room); empty if none were, and [failed] says why
/// the picker couldn't, or how many it couldn't read. Or [poll] or [contact]
/// is started. The rows are Pure.attachMenu's: what's off there says why,
/// and a poll and a contact, which go at once, are offered only while we can
/// send [now].
Future<List<PickedFile>> pickAttachments(BuildContext context,
    {required List<PickedFile> waiting,
    bool thread = false,
    required bool now,
    Future<void> Function()? poll,
    required Future<void> Function() contact,
    required void Function(String) failed}) async {
  FocusManager.instance.primaryFocus?.unfocus();
  final menu = Pure.attachMenu(thread: thread, now: now);
  final pick = await showRows<String>(context, (ctx) => [
    Padding(
      padding: const EdgeInsets.all(16),
      child: Text(menu['title'] as String, textAlign: TextAlign.center, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
    ),
    for (final r in (menu['rows'] as List).cast<Map>())
      ListTile(
        key: ValueKey('attach-${r['id']}'),
        enabled: r['off'] != true,
        leading: Icon(switch (r['id']) {
          'photo' => Icons.photo_library_outlined,
          'poll' => Icons.poll_outlined,
          'contact' => Icons.contact_page_outlined,
          _ => Icons.attach_file_rounded,
        }),
        title: Text(r['label'] as String),
        subtitle: Text(r['note'] as String),
        onTap: () => Navigator.pop(ctx, r['id'] as String),
      ),
  ]);
  if (pick == 'poll') await poll?.call();
  if (pick == 'contact') await contact();
  if (pick != 'photo' && pick != 'upload') return const [];
  final images = pick == 'photo';
  try {
    // At least one: with none left, core says why the pick can't wait.
    final room = Pure.stageFiles(filesJson(waiting), const []).room;
    final r = await NativeFiles.pickMany(images: images, max: room < 1 ? 1 : room);
    if (r == null) return const [];
    final unread = Pure.filesUnread(r.failed);
    if (unread != null) failed(unread);
    return r.files;
  } catch (e) {
    failed('$e');
    return const [];
  }
}

/// What's about to be sent, above the composer.
class PendingAttachment extends StatelessWidget {
  const PendingAttachment(
      {super.key, required this.file, required this.onRemove, this.onOpen, this.viewOnce = false, this.onViewOnce, this.captionHint = true});
  final PickedFile file;
  final VoidCallback onRemove;

  /// A tap on its picture (waiting_view.dart).
  final VoidCallback? onOpen;

  /// Says a caption can be typed below: not while the box below holds an
  /// edit, which this waits for.
  final bool captionHint;

  /// Signal's "1": send it to be opened once, without a caption. Null
  /// when [file] isn't a photo or video.
  final bool viewOnce;
  final ValueChanged<bool>? onViewOnce;

  @override
  Widget build(BuildContext context) {
    return Container(
      color: Palette.on(context).sidebar,
      padding: const EdgeInsets.fromLTRB(16, 8, 4, 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
        _row(context),
        // Across the whole width: beside the picture its choices don't fit.
        PhotoQualityRow(files: [file]),
      ]),
    );
  }

  Widget _row(BuildContext context) => Row(children: [
        OpensWaiting(
          file: file,
          onOpen: onOpen,
          child: ClipRRect(
            borderRadius: BorderRadius.circular(6),
            child: file.isImage
                ? Image(image: waitingThumb(file), width: 56, height: 56, fit: BoxFit.cover, errorBuilder: (_, __, ___) => _icon(context, file.mime))
                : _icon(context, file.mime),
          ),
        ),
        const SizedBox(width: 10),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(file.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w600)),
            // Core's line, the computer's too.
            Text(Pure.waitingLine([file.size], viewOnce: viewOnce, caption: captionHint),
                style: TextStyle(fontSize: 12, color: viewOnce ? Palette.blurple : Palette.muted)),
          ]),
        ),
        if (onViewOnce != null)
          Tooltip(
            message: Pure.chat('media', viewOnce ? 'view_once_on' : 'view_once_off'),
            excludeFromSemantics: true,
            child: Semantics(label: Pure.chatWords['view_once'] as String, toggled: viewOnce, enabled: true, child: InkWell(
              customBorder: const CircleBorder(),
              onTap: () => onViewOnce!(!viewOnce),
              child: Container(
                width: 32,
                height: 32,
                margin: const EdgeInsets.symmetric(horizontal: 6),
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: viewOnce ? Palette.blurple : Colors.transparent,
                  border: Border.all(color: viewOnce ? Palette.blurple : Palette.muted, width: 1.6),
                ),
                child:
                    Text('1', semanticsLabel: '', style: TextStyle(fontWeight: FontWeight.w800, fontSize: 14, color: viewOnce ? Palette.onAccent : Palette.muted)),
              ),
            )),
          ),
        IconButton(tooltip: Pure.chatWords['remove_attachment'] as String, icon: const Icon(Icons.close, size: 18), onPressed: onRemove),
      ]);

  Widget _icon(BuildContext context, String mime) =>
      Container(width: 56, height: 56, color: Palette.on(context).input, child: Icon(fileIcon(mime), color: Palette.blurple, size: 30));
}
