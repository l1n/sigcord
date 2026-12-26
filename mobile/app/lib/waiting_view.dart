// A tap on a photo or video still waiting to be sent opens it full size in
// the image viewer (image_viewer.dart), among those waiting with it (see
// DESIGN.md, Image viewer: Before it's sent). It's a file of ours that
// nobody has been sent, so there's nothing to save, share or go to: the
// viewer zooms, and Remove takes the one shown out of the message. The
// computer's twin is apps/desktop/src/app/viewer/waiting.rs.

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart';
import 'image_viewer.dart';
import 'pure.dart';

/// The most pixels each way the viewer decodes of a waiting photo: all of a
/// 12-megapixel one, and a 200-megapixel one without its 800 MB.
const _decodeMax = 4096;

/// Whether the viewer shows [f]: a picture we draw, or a video.
bool viewableWaiting(PickedFile f) => f.isImage || f.mime.toLowerCase().startsWith('video/');

/// [f]'s thumbnail, [px] pixels wide: from the image cache, the viewer has
/// it at once.
ImageProvider waitingThumb(PickedFile f, {int px = 192}) => ResizeImage(FileImage(File(f.path)), width: px);

ViewerItem _item(PickedFile f, int thumbPx) => ViewerItem(
      name: f.name,
      load: () => File(f.path).readAsBytes(),
      preview: f.isImage ? waitingThumb(f, px: thumbPx) : null,
      size: f.size,
      mime: f.mime,
      decodeMax: _decodeMax,
      videoFile: f.isImage ? null : () async => await File(f.path).exists() ? f.path : null,
    );

/// Open the viewer on [file], with the others of [files] it can show a
/// swipe away. [onRemove], given, offers Remove, and is told which went.
/// The keyboard and what had it are as they were once it closes.
Future<void> viewWaiting(BuildContext context, List<PickedFile> files, PickedFile file,
    {void Function(PickedFile)? onRemove, int thumbPx = 192}) async {
  final shown = [for (final f in files) if (viewableWaiting(f)) f];
  final at = shown.indexWhere((f) => f.path == file.path);
  if (at < 0) return;
  final items = [for (final f in shown) _item(f, thumbPx)];
  // The box takes the focus back as the viewer closes, and with it the
  // on-screen keyboard, even one that had been put away.
  final keyboard = View.of(context).viewInsets.bottom > 0;
  await Navigator.of(context).push(viewerRoute(
    context,
    MediaViewer(items: items, initial: at, onRemove: onRemove == null ? null : (it) => onRemove(shown[items.indexOf(it)])),
  ));
  if (keyboard) return;
  WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(SystemChannels.textInput.invokeMethod<void>('TextInput.hide')));
}

/// A waiting file's thumbnail: a tap opens it, where the viewer can.
class OpensWaiting extends StatelessWidget {
  const OpensWaiting({super.key, required this.file, required this.onOpen, required this.child});
  final PickedFile file;
  final VoidCallback? onOpen;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (onOpen == null || !viewableWaiting(file)) return child;
    // One node: the picture's own is an image too, and wouldn't join it.
    return Semantics(
      container: true,
      excludeSemantics: true,
      button: true,
      image: file.isImage,
      onTap: onOpen,
      label: Pure.openWaiting(file.name),
      child: GestureDetector(key: ValueKey('open-waiting-${file.name}'), behavior: HitTestBehavior.opaque, onTap: onOpen, child: child),
    );
  }
}
