// A text field a secret is typed or pasted into, in plain sight (a backup's
// recovery key, long enough to have to be read back). What's copied or cut
// out of it again goes as the secret's own Copy does (copied.dart), by its
// menu and by a keyboard's ⌘C. Hidden fields (obscureText) copy nothing.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'copied.dart';

/// Put round the field, with [secretMenu] as its menu.
class SecretField extends StatelessWidget {
  const SecretField({super.key, required this.what, required this.child});
  final Copying what;
  final Widget child;

  @override
  Widget build(BuildContext context) => Actions(actions: {CopySelectionTextIntent: _CopyAs(what)}, child: child);
}

/// The field's menu: Cut, Copy, Paste and Select all. The system's others
/// (Look Up, Search Web, Share, other apps' own) would hand the secret on.
Widget secretMenu(BuildContext context, EditableTextState state, Copying what) => AdaptiveTextSelectionToolbar.buttonItems(
      anchors: state.contextMenuAnchors,
      buttonItems: [
        for (final i in state.contextMenuButtonItems)
          switch (i.type) {
            ContextMenuButtonType.copy || ContextMenuButtonType.cut => i.copyWith(onPressed: () {
                _take(state, what, cut: i.type == ContextMenuButtonType.cut, cause: SelectionChangedCause.toolbar);
                state.hideToolbar();
              }),
            _ => i,
          },
      ].where((i) => _kept.contains(i.type)).toList(),
    );

const _kept = {ContextMenuButtonType.cut, ContextMenuButtonType.copy, ContextMenuButtonType.paste, ContextMenuButtonType.selectAll};

class _CopyAs extends ContextAction<CopySelectionTextIntent> {
  _CopyAs(this.what);
  final Copying what;

  @override
  Object? invoke(CopySelectionTextIntent intent, [BuildContext? context]) {
    final state = context?.findAncestorStateOfType<EditableTextState>();
    if (state != null) _take(state, what, cut: intent.collapseSelection, cause: intent.cause);
    return null;
  }
}

void _take(EditableTextState state, Copying what, {required bool cut, required SelectionChangedCause cause}) {
  final v = state.textEditingValue;
  if (!v.selection.isValid || v.selection.isCollapsed) return;
  unawaited(copyOnly(v.selection.textInside(v.text), what));
  if (!cut || state.widget.readOnly) return;
  state.userUpdateTextEditingValue(v.replaced(v.selection, ''), cause);
}
