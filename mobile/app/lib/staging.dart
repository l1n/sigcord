// Files waiting above a composer, the channel's or a thread's (see
// DESIGN.md, Sending files: Several files at once). Which may wait is
// core's (paste.dart's takeFiles: Pure.stageFiles), as on the computer,
// which staged several where the phone took one; they go as Signal sends
// several, a message each, the text with the first (store.sendAttachments,
// the thread's start_attachments_in_thread).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'downloads.dart' show PhotoQualityRow;
import 'pure.dart';
import 'theme.dart';
import 'waiting_view.dart';

/// What waits: one file as it always showed, with its view-once switch
/// ([PendingAttachment]); several in a row of their own, each with its ✕
/// ([onRemove] gets its place). A tap on a photo or video opens it full size
/// (waiting_view.dart).
class WaitingFiles extends StatelessWidget {
  const WaitingFiles(
      {super.key, required this.files, required this.onRemove, this.viewOnce = false, this.onViewOnce, this.captionHint = true});
  final List<PickedFile> files;
  final ValueChanged<int> onRemove;

  /// The one file's view-once switch: null where core says it can't go so
  /// (Pure.viewOnceOk: several never can).
  final bool viewOnce;
  final ValueChanged<bool>? onViewOnce;

  /// Says a caption can be typed below: not while the box holds an edit.
  final bool captionHint;

  /// Open [f] in the viewer, whose Remove goes by what waits by then: the
  /// widget may have been rebuilt under it.
  void _open(BuildContext context, PickedFile f) => viewWaiting(context, files, f, onRemove: (gone) {
        if (!context.mounted) return;
        final now = context.widget as WaitingFiles;
        final i = now.files.indexWhere((x) => x.path == gone.path);
        if (i >= 0) now.onRemove(i);
      });

  @override
  Widget build(BuildContext context) {
    if (files.length == 1) {
      return PendingAttachment(
          file: files.single,
          onRemove: () => onRemove(0),
          onOpen: () => _open(context, files.single),
          viewOnce: viewOnce,
          onViewOnce: onViewOnce,
          captionHint: captionHint);
    }
    return Container(
      key: const ValueKey('waiting-files'),
      color: Palette.on(context).sidebar,
      padding: const EdgeInsets.fromLTRB(16, 8, 8, 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
        SizedBox(
          height: 64,
          child: ListView.separated(
            scrollDirection: Axis.horizontal,
            itemCount: files.length,
            separatorBuilder: (_, __) => const SizedBox(width: 8),
            itemBuilder: (_, i) =>
                WaitingTile(key: ValueKey('waiting-file-$i'), file: files[i], onRemove: () => onRemove(i), onOpen: () => _open(context, files[i])),
          ),
        ),
        const SizedBox(height: 6),
        // Core's line, the computer's too.
        Text(Pure.waitingLine([for (final f in files) f.size], caption: captionHint), style: TextStyle(fontSize: 12, color: Palette.muted)),
        PhotoQualityRow(files: files),
      ]),
    );
  }
}

/// One of several: its thumbnail, with its ✕ where it can be taken away.
class WaitingTile extends StatelessWidget {
  const WaitingTile({super.key, required this.file, this.onRemove, required this.onOpen});
  final PickedFile file;
  final VoidCallback? onRemove;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final icon = Container(
      width: 64,
      height: 64,
      color: Palette.on(context).input,
      alignment: Alignment.center,
      child: Icon(fileIcon(file.mime), color: Palette.blurple, size: 28),
    );
    return Tooltip(
      message: file.name,
      child: Stack(clipBehavior: Clip.none, children: [
        OpensWaiting(
          file: file,
          onOpen: onOpen,
          child: ClipRRect(
            borderRadius: BorderRadius.circular(6),
            child: file.isImage
                ? Image(image: waitingThumb(file), width: 64, height: 64, fit: BoxFit.cover, errorBuilder: (_, __, ___) => icon)
                : icon,
          ),
        ),
        if (onRemove != null)
          Positioned(
            top: -6,
            right: -6,
            child: Semantics(
              button: true,
              label: Pure.spokenDoes('remove', file.name),
              child: InkWell(
                customBorder: const CircleBorder(),
                onTap: onRemove,
                // Room for a finger: a near miss would open the picture.
                child: Padding(
                  padding: const EdgeInsets.only(left: 8, bottom: 8),
                  child: Container(
                    width: 22,
                    height: 22,
                    decoration: BoxDecoration(shape: BoxShape.circle, color: Palette.header, border: Border.all(color: Palette.sidebar, width: 2)),
                    child: Icon(Icons.close, size: 13, color: Palette.sidebar),
                  ),
                ),
              ),
            ),
          ),
      ]),
    );
  }
}
