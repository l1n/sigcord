// Bots' forms (Discord's modals): a bot answers a command or a button
// with a few boxes to fill in; the answers go only to the bot.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// The most characters a box takes when the bot sets no limit
/// (modal::MAX_VALUE, asked of core, which checks it).
int get formMaxChars => Pure.limits['form_value'] as int;

/// Show [form] (a ModalView) as a full-screen sheet. Submit sends the
/// answers; Cancel (or closing it) puts the form away.
Future<void> showBotForm(BuildContext context, GuildStore store, Json form) async {
  final sent = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    enableDrag: false,
    backgroundColor: Palette.chat,
    shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(12))),
    builder: (_) => BotFormSheet(store: store, form: form),
  );
  if (sent != true) {
    try {
      await store.guild.call('submit_modal', {'id': form['id'], 'values': null});
    } catch (_) {
      // Already gone (answered elsewhere, or expired).
    }
  }
}

class BotFormSheet extends StatefulWidget {
  const BotFormSheet({super.key, required this.store, required this.form});
  final GuildStore store;
  final Json form;
  @override
  State<BotFormSheet> createState() => _BotFormSheetState();
}

class _BotFormSheetState extends State<BotFormSheet> {
  late final fields = ((widget.form['fields'] as List?) ?? const []).cast<Json>();
  late final boxes = {for (final f in fields) f['id'] as String: TextEditingController()};
  String? _error;
  bool _sending = false;

  @override
  void initState() {
    super.initState();
    // Screenshots: show what a rejected answer looks like, or a filled-in form.
    if (screenshotFlags.remove('form-submit-empty')) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _submit());
    } else if (screenshotFlags.remove('form-fill')) {
      // Not translated: for the screenshots.
      boxes['what']?.text = 'Someone keeps posting the same link in every channel.';
      boxes['where']?.text = '#general';
      if (screenshotFlags.remove('form-submit')) WidgetsBinding.instance.addPostFrameCallback((_) => _submit());
    }
  }

  @override
  void dispose() {
    for (final b in boxes.values) {
      b.dispose();
    }
    super.dispose();
  }

  Future<void> _submit() async {
    if (_sending) return;
    setState(() {
      _sending = true;
      _error = null;
    });
    try {
      await widget.store.guild.call('submit_modal', {
        'id': widget.form['id'],
        'values': {for (final e in boxes.entries) e.key: e.value.text},
      });
      if (mounted) Navigator.pop(context, true);
    } catch (e) {
      if (mounted) {
        setState(() {
          _sending = false;
          _error = Pure.begun('$e');
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final f = widget.form;
    return SizedBox.expand(
      child: Scaffold(
        backgroundColor: Colors.transparent,
        appBar: AppBar(
          backgroundColor: Colors.transparent,
          automaticallyImplyLeading: false,
          leading: IconButton(tooltip: Pure.button('cancel'), icon: const Icon(Icons.close_rounded), onPressed: () => Navigator.pop(context, false)),
          title: Text(f['title'] as String? ?? Pure.chat('bots', 'form')),
        ),
        body: ListView(padding: const EdgeInsets.fromLTRB(16, 4, 16, 24), children: [
          Container(
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(8)),
            child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Icon(Icons.smart_toy_outlined, size: 20, color: Palette.muted),
              const SizedBox(width: 10),
              Expanded(
                child: Text(
                  Pure.chatLine('form_from', {'bot': f['bot_name'] ?? '', 'server': f['server_name'] ?? ''}),
                  style: TextStyle(color: Palette.text, fontSize: 13.5),
                ),
              ),
            ]),
          ),
          if ((f['channel'] as String? ?? '').isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(Pure.chatLine('form_in', {'channel': f['channel']}), style: TextStyle(color: Palette.muted, fontSize: 12.5)),
            ),
          const SizedBox(height: 12),
          for (final field in fields) _box(field),
          if (_error != null)
            Container(
              margin: const EdgeInsets.only(top: 4, bottom: 8),
              padding: const EdgeInsets.all(10),
              decoration: BoxDecoration(color: Palette.danger.withValues(alpha: 0.15), borderRadius: BorderRadius.circular(6)),
              child: Row(children: [
                Icon(Icons.error_outline_rounded, color: Palette.danger, size: 18),
                const SizedBox(width: 8),
                Expanded(child: Text(_error!, style: TextStyle(color: Palette.header))),
              ]),
            ),
          const SizedBox(height: 8),
          Row(children: [
            Expanded(
              child: OutlinedButton(
                onPressed: _sending ? null : () => Navigator.pop(context, false),
                child: Text(Pure.button('cancel')),
              ),
            ),
            const SizedBox(width: 12),
            Expanded(
              child: FilledButton(
                style: FilledButton.styleFrom(backgroundColor: Palette.accent, foregroundColor: Palette.onAccent),
                onPressed: _sending ? null : _submit,
                child: _sending
                    ? SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2, color: Palette.onAccent))
                    : Text(Pure.chat('bots', 'submit')),
              ),
            ),
          ]),
        ]),
      ),
    );
  }

  Widget _box(Json field) {
    final id = field['id'] as String;
    final long = field['long'] == true;
    final required = field['required'] == true;
    final max = (field['max'] as int?) ?? 0;
    final placeholder = field['placeholder'] as String? ?? '';
    // A form of one short box is submitted from the keyboard.
    final only = !long && fields.length == 1;
    return Padding(
      padding: const EdgeInsets.only(bottom: 14),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text.rich(
          TextSpan(children: [
            TextSpan(text: (field['label'] as String? ?? id).toUpperCase()),
            if (required) TextSpan(text: ' *', style: TextStyle(color: Palette.danger)),
          ]),
          style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted),
        ),
        const SizedBox(height: 6),
        TextField(
          controller: boxes[id],
          minLines: long ? 4 : 1,
          maxLines: long ? 10 : 1,
          maxLength: max > 0 ? max : null,
          inputFormatters: [if (max == 0) LengthLimitingTextInputFormatter(formMaxChars)],
          keyboardType: long ? TextInputType.multiline : TextInputType.text,
          textInputAction: long
              ? TextInputAction.newline
              : only
                  ? TextInputAction.send
                  : TextInputAction.next,
          onSubmitted: only ? (_) => _submit() : null,
          decoration: InputDecoration(
            hintText: placeholder.isEmpty ? null : placeholder,
            filled: true,
            fillColor: Palette.input,
            border: OutlineInputBorder(borderRadius: BorderRadius.circular(6), borderSide: BorderSide.none),
          ),
        ),
      ]),
    );
  }
}
