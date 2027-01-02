// Pasting a picture into the composer: it waits above it like an attached
// file, then goes the same way, with the same progress (DESIGN.md, Sending
// files). Flutter's text field takes only text: a keyboard's picture
// (Gboard's clipboard, stickers, GIFs) needs [keyboardPictures], and a
// picture copied in another app needs the platform's clipboard
// ([ClipboardPictures], on the "signal_guilds/files" channel), offered as
// Paste image in the field's menu and taken by a hardware keyboard's paste.

import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart';
import 'pure.dart';

/// Picked, pasted or shared files ([adding]) for a composer, the one of
/// [chat] (its channel view) or, in a thread, of [thread] (its thread
/// view): which of them wait above it, after those [waiting]. Whether
/// files may wait there at all is asked of core (Pure.uploadRefusal), and
/// so is which do (Pure.stageFiles: not one already there, none over
/// Signal's 100 MB, ten at most), as the computer asks. While the box holds
/// an edit ([editing]), which carries text only, they wait all the same,
/// to go as new messages once the edit's done, and the edit stays as it
/// was (Pure.editPaste). [say] gets what to tell the person: why they
/// can't wait, or, into an edit, where they went. Both composers ask here.
List<PickedFile> takeFiles(List<PickedFile> adding,
    {required List<PickedFile> waiting,
    required Map<String, dynamic>? chat,
    Map<String, dynamic>? thread,
    bool editing = false,
    required void Function(String) say}) {
  if (adding.isEmpty) return const [];
  String? went;
  if (editing) {
    // A picture, as pasted; a file or several, as picked or shared.
    final one = adding.length == 1 && adding.first.isImage;
    final e = Pure.editPaste(chat, thread: thread, files: one ? null : adding.length);
    if (!e.stage) {
      say(e.notice);
      return const [];
    }
    went = e.notice;
  } else {
    final why = Pure.uploadRefusal(chat, thread: thread);
    if (why != null) {
      say(why);
      return const [];
    }
  }
  final s = Pure.stageFiles(filesJson(waiting), filesJson(adding));
  final words = [if (went != null && s.take.isNotEmpty) went, if (s.notice != null) s.notice!];
  if (words.isNotEmpty) say(Pure.sentences(words));
  return [for (final i in s.take) adding[i]];
}

/// Why a paste into that composer can't wait there, asked before the
/// picture is read or saved (Pure.pasteRefusal: it never depends on the
/// picture); null if it can. Android says "pasted from your clipboard" on
/// every read, and a paste core was going to refuse read it for nothing.
typedef PasteRefusal = String? Function();

/// Pictures a keyboard inserts, staged through [stage]; [failed] says why
/// one couldn't be, or why it can't wait here ([refused]).
ContentInsertionConfiguration keyboardPictures(void Function(PickedFile) stage, {void Function(String)? failed, PasteRefusal? refused}) =>
    ContentInsertionConfiguration(onContentInserted: (c) async {
      final why = refused?.call();
      if (why != null) {
        failed?.call(why);
        return;
      }
      final data = c.data;
      if (data == null || data.isEmpty) {
        failed?.call(Pure.chatLine('not_pasted'));
        return;
      }
      stage(await savePasted(data, c.mimeType));
    });

/// The types Signal's apps show as pictures, kept as they are; others
/// (BMP, HEIC, TIFF) go as PNG where they can be decoded.
const _kept = {'image/png': 'png', 'image/jpeg': 'jpg', 'image/jpg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp'};

/// A pasted picture saved as `pasted-<time>.<ext>`, to send like a file,
/// where picked ones are.
Future<PickedFile> savePasted(Uint8List data, String mime, {String? dir, DateTime? now}) async {
  var bytes = data;
  var type = mime.toLowerCase();
  var ext = _kept[type];
  if (ext == null) {
    final png = await _asPng(data);
    if (png != null) {
      bytes = png;
      type = 'image/png';
      ext = 'png';
    } else {
      final dot = type.lastIndexOf('/');
      ext = dot < 0 ? 'bin' : type.substring(dot + 1).replaceAll(RegExp('[^a-z0-9]'), '');
    }
  }
  if (type == 'image/jpg') type = 'image/jpeg';
  final name = 'pasted-${Pure.fileStamp(now ?? DateTime.now())}.$ext';
  final f = File('${dir ?? await NativeFiles.outgoingDir() ?? await NativeFiles.tempDir()}/$name');
  await f.parent.create(recursive: true);
  await f.writeAsBytes(bytes, flush: true);
  return PickedFile(path: f.path, name: name, size: bytes.length, mime: type);
}

Future<Uint8List?> _asPng(Uint8List data) async {
  try {
    final codec = await ui.instantiateImageCodec(data);
    final frame = await codec.getNextFrame();
    final png = await frame.image.toByteData(format: ui.ImageByteFormat.png);
    frame.image.dispose();
    codec.dispose();
    return png?.buffer.asUint8List();
  } catch (_) {
    return null;
  }
}

/// A picture copied in another app, through the platform's clipboard.
/// Asking whether there is one doesn't read it, so Android shows no
/// "pasted" notice and iOS no paste prompt until Paste image is chosen.
class ClipboardPictures {
  static const _ch = MethodChannel('signal_guilds/files');

  /// Whether the clipboard holds a picture, as last asked.
  static final available = ValueNotifier<bool>(false);

  static Future<bool> has() async {
    try {
      available.value = await _ch.invokeMethod<bool>('clipboardHasImage') ?? false;
    } on MissingPluginException {
      available.value = false;
    } on PlatformException {
      available.value = false;
    }
    return available.value;
  }

  /// The clipboard's picture, saved to send; null if there's none.
  static Future<PickedFile?> take() async {
    final r = await _ch.invokeMapMethod<String, dynamic>('clipboardImage');
    final data = r?['data'];
    if (data is! Uint8List || data.isEmpty) return null;
    return savePasted(data, r!['mime'] as String? ?? 'image/png');
  }
}

/// The text field's menu, with Paste image after Paste when the clipboard
/// holds a picture (Flutter's own Paste is text only, and hidden when
/// there's none). Without [onPicture], the usual menu. Where core would
/// refuse it ([refused]), Paste image says why without reading it.
Widget pasteMenu(BuildContext context, EditableTextState state,
    {void Function(PickedFile)? onPicture, void Function(String)? failed, PasteRefusal? refused}) {
  if (onPicture == null) return AdaptiveTextSelectionToolbar.editableText(editableTextState: state);
  unawaited(ClipboardPictures.has());
  return ValueListenableBuilder<bool>(
    valueListenable: ClipboardPictures.available,
    builder: (context, has, _) {
      final items = [...state.contextMenuButtonItems];
      if (has) {
        final at = items.indexWhere((i) => i.type == ContextMenuButtonType.paste);
        items.insert(
          at + 1,
          ContextMenuButtonItem(
            label: Pure.chat('composer', 'paste_image'),
            onPressed: () {
              state.hideToolbar();
              final why = refused?.call();
              if (why != null) {
                failed?.call(why);
                return;
              }
              ClipboardPictures.take().then((f) {
                if (f != null) onPicture(f);
              }, onError: (Object e) => failed?.call(Pure.chatLine('not_pasted')));
            },
          ),
        );
      }
      return AdaptiveTextSelectionToolbar.buttonItems(anchors: state.contextMenuAnchors, buttonItems: items);
    },
  );
}

/// A hardware keyboard's paste (⌘V, Ctrl+V): the clipboard's picture when
/// it holds no text, else the field's own paste. Put over the text field
/// in an [Actions]. Where core would refuse the picture ([refused]),
/// [failed] says why and it isn't read.
class PastePictureAction extends ContextAction<PasteTextIntent> {
  PastePictureAction(this.onPicture, {this.refused, this.failed});
  final void Function(PickedFile) onPicture;
  final PasteRefusal? refused;
  final void Function(String)? failed;

  @override
  Object? invoke(PasteTextIntent intent, [BuildContext? context]) {
    // Only set while this runs.
    final own = callingAction;
    () async {
      try {
        if (!await Clipboard.hasStrings() && await ClipboardPictures.has()) {
          final why = refused?.call();
          if (why != null) {
            failed?.call(why);
            return;
          }
          final f = await ClipboardPictures.take();
          if (f != null) {
            onPicture(f);
            return;
          }
        }
      } catch (_) {}
      own?.invoke(intent);
    }();
    return null;
  }
}
