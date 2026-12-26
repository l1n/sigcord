// Enter in a message box (docs/design/composing.md, Enter and new lines).
// The on-screen keyboard's starts a new line and the Send button sends, as
// in Signal's and Discord's phone apps, unless Settings' "Enter key sends"
// is on (Signal's; kept in core). A hardware keyboard's sends, and with
// Shift starts a new line, as on the computer.

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'pure.dart';
import 'store.dart';

class EnterKey {
  EnterKey(this._call, this._changed) {
    _call('enter_sends').then((v) {
      if (v == true) _set(true);
    }).catchError((_) {});
  }
  final Future<dynamic> Function(String method, [Json params]) _call;
  final void Function() _changed;

  bool get sends => _sends;
  bool _sends = false;

  void _set(bool on) {
    _sends = on;
    _changed();
  }

  void setSends(bool on) {
    _set(on);
    _call('set_enter_sends', {'on': on}).catchError((_) {});
  }

  /// What the on-screen Enter is, for a box of several lines.
  TextInputAction get action => _sends ? TextInputAction.send : TextInputAction.newline;

  /// iOS shows us the Enter that takes an input method's text before the
  /// input method has it. Android's has had its turn by now: what it's still
  /// composing is only the word being typed.
  static bool leftToInputMethod(TextEditingController text) =>
      defaultTargetPlatform == TargetPlatform.iOS && text.value.isComposingRangeValid && !text.value.composing.isCollapsed;

  /// For the box's FocusNode: Enter [send]s what's in [text], or is left to
  /// the box, which starts a line.
  FocusOnKeyEventCallback keys(TextEditingController text, void Function() send) => (_, e) {
        const enters = [LogicalKeyboardKey.enter, LogicalKeyboardKey.numpadEnter];
        if (e is KeyUpEvent || !enters.contains(e.logicalKey) || HardwareKeyboard.instance.isShiftPressed) return KeyEventResult.ignored;
        // Many Android keyboards press an Enter "key" for theirs, but with
        // no place on a real keyboard.
        const real = [PhysicalKeyboardKey.enter, PhysicalKeyboardKey.numpadEnter];
        if (!_sends && !real.contains(e.physicalKey)) return KeyEventResult.ignored;
        if (leftToInputMethod(text)) return KeyEventResult.ignored;
        if (e is KeyDownEvent) send();
        return KeyEventResult.handled;
      };
}

/// Settings' switch, in Signal's words from core.
class EnterSendsTile extends StatelessWidget {
  const EnterSendsTile({super.key, required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: store,
        builder: (context, _) => SwitchListTile(
          key: const ValueKey('enter-sends'),
          secondary: const Icon(Icons.keyboard_return_rounded),
          title: Text(Pure.chatWords['enter_sends'] as String),
          subtitle: Text(Pure.chatWords['enter_sends_note'] as String),
          value: store.enterKey.sends,
          onChanged: store.enterKey.setSends,
        ),
      );
}
