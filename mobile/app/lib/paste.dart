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

/// Pictures a keyboard inserts, staged through [stage]; [failed] says why
/// one couldn't be.
ContentInsertionConfiguration keyboardPictures(void Function(PickedFile) stage, {void Function(String)? failed}) =>
    ContentInsertionConfiguration(onContentInserted: (c) async {
      final data = c.data;
      if (data == null || data.isEmpty) {
        failed?.call('Couldn’t paste that picture.');
        return;
      }
      stage(await savePasted(data, c.mimeType));
    });

/// The types Signal's apps show as pictures, kept as they are; others
/// (BMP, HEIC, TIFF) go as PNG where they can be decoded.
const _kept = {'image/png': 'png', 'image/jpeg': 'jpg', 'image/jpg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp'};

/// A pasted picture saved as `pasted-<time>.<ext>`, to send like a file.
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
  final f = File('${dir ?? await NativeFiles.tempDir()}/$name');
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
/// there's none). Without [onPicture], the usual menu.
Widget pasteMenu(BuildContext context, EditableTextState state, {void Function(PickedFile)? onPicture, void Function(String)? failed}) {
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
            label: 'Paste image',
            onPressed: () {
              state.hideToolbar();
              ClipboardPictures.take().then((f) {
                if (f != null) onPicture(f);
              }, onError: (Object e) => failed?.call('Couldn’t paste that picture.'));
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
/// in an [Actions].
class PastePictureAction extends ContextAction<PasteTextIntent> {
  PastePictureAction(this.onPicture);
  final void Function(PickedFile) onPicture;

  @override
  Object? invoke(PasteTextIntent intent, [BuildContext? context]) {
    // Only set while this runs.
    final own = callingAction;
    () async {
      try {
        if (!await Clipboard.hasStrings() && await ClipboardPictures.has()) {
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
