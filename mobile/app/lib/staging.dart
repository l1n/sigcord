// Files waiting above a composer, the channel's or a thread's (see
// DESIGN.md, Sending files: Several files at once). Which may wait is
// core's (paste.dart's takeFiles: Pure.stageFiles), as on the computer,
// which staged several where the phone took one; they go as Signal sends
// several, a message each, the text with the first (store.sendAttachments,
// the thread's start_attachments_in_thread).

import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'pure.dart';
import 'theme.dart';

/// What waits: one file as it always showed, with its view-once switch
/// ([PendingAttachment]); several in a row of their own, each with its ✕
/// ([onRemove] gets its place).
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

  @override
  Widget build(BuildContext context) {
    if (files.length == 1) {
      return PendingAttachment(
          file: files.single, onRemove: () => onRemove(0), viewOnce: viewOnce, onViewOnce: onViewOnce, captionHint: captionHint);
    }
    return Container(
      key: const ValueKey('waiting-files'),
      color: Palette.sidebar,
      padding: const EdgeInsets.fromLTRB(16, 8, 8, 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
        SizedBox(
          height: 64,
          child: ListView.separated(
            scrollDirection: Axis.horizontal,
            itemCount: files.length,
            separatorBuilder: (_, __) => const SizedBox(width: 8),
            itemBuilder: (_, i) => _Tile(key: ValueKey('waiting-file-$i'), file: files[i], onRemove: () => onRemove(i)),
          ),
        ),
        const SizedBox(height: 6),
        // Core's line, the computer's too.
        Text(Pure.waitingLine([for (final f in files) f.size], caption: captionHint), style: TextStyle(fontSize: 12, color: Palette.muted)),
      ]),
    );
  }
}

class _Tile extends StatelessWidget {
  const _Tile({super.key, required this.file, required this.onRemove});
  final PickedFile file;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) {
    final icon = Container(
      width: 64,
      height: 64,
      color: Palette.input,
      alignment: Alignment.center,
      child: Icon(fileIcon(file.mime), color: Palette.blurple, size: 28),
    );
    return Tooltip(
      message: file.name,
      child: Stack(clipBehavior: Clip.none, children: [
        ClipRRect(
          borderRadius: BorderRadius.circular(6),
          child: file.isImage
              ? Image.file(File(file.path), width: 64, height: 64, fit: BoxFit.cover, cacheWidth: 192, errorBuilder: (_, __, ___) => icon)
              : icon,
        ),
        Positioned(
          top: -6,
          right: -6,
          child: Semantics(
            button: true,
            label: 'Remove ${file.name}',
            child: InkWell(
              customBorder: const CircleBorder(),
              onTap: onRemove,
              child: Container(
                width: 22,
                height: 22,
                decoration: BoxDecoration(shape: BoxShape.circle, color: Palette.header, border: Border.all(color: Palette.sidebar, width: 2)),
                child: Icon(Icons.close, size: 13, color: Palette.sidebar),
              ),
            ),
          ),
        ),
      ]),
    );
  }
}
