// Forward on the phone (docs/design/forwarding.md): from a message's
// long-press sheet, where core's `can_forward` says, the picker of chats
// with a message of your own. Which chats, whom the search finds, the
// words, what's sent and why it can't be are core's (guild-ffi's
// forward.rs, share_targets), the computer's too.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'share_in.dart' show ShareTargetTile;
import 'store.dart';
import 'theme.dart';

/// The wording for it, by way of pure.dart.
Json get _words => (Pure.chatWords['forward'] as Map).cast<String, dynamic>();

/// How far fetching a forward's files has got, from core's changes.
abstract final class Forwarding {
  static final said = ValueNotifier<String?>(null);
  static void apply(Json change) => said.value = change['text'] as String?;
}

/// Forward, in a message's sheet.
Widget forwardMessageTile(BuildContext context, BuildContext sheet, GuildStore store, Json msg) => ListTile(
      key: const ValueKey('message-forward'),
      leading: const Icon(Icons.forward_rounded),
      title: Text(_words['action'] as String),
      onTap: () {
        Navigator.pop(sheet);
        showForward(context, store, msg);
      },
    );

/// The picker for [msg] (its group, author and sent_at).
Future<void> showForward(BuildContext context, GuildStore store, Json msg) =>
    Navigator.of(context).push<void>(MaterialPageRoute(builder: (_) => ForwardPicker(store: store, message: msg)));

class ForwardPicker extends StatefulWidget {
  const ForwardPicker({super.key, required this.store, required this.message});
  final GuildStore store;
  final Json message;
  @override
  State<ForwardPicker> createState() => _ForwardPickerState();
}

class _ForwardPickerState extends State<ForwardPicker> {
  final search = TextEditingController();
  final note = TextEditingController();

  /// By which closing this stops what it's fetching.
  final key = 'forward-${DateTime.now().microsecondsSinceEpoch}';

  /// Where it can go: core's list, Share's too.
  List<Json>? targets;

  /// Those picked, by their group, in the order they were.
  final picked = <String>[];
  bool busy = false;
  String? error;

  @override
  void initState() {
    super.initState();
    search.addListener(() => setState(() {}));
    unawaited(_load());
  }

  @override
  void dispose() {
    // Closed while its files were being fetched: it doesn't go.
    if (busy) unawaited(widget.store.guild.call('cancel_forward', {'key': key}).catchError((_) => null));
    search.dispose();
    note.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    List<Json> out = const [];
    try {
      out = ((await widget.store.guild.call('share_targets')) as List).cast<Json>();
    } catch (_) {}
    if (mounted) setState(() => targets = out);
  }

  void _toggle(String group) {
    setState(() {
      error = null;
      if (!picked.remove(group) && picked.length < (_words['max'] as int)) picked.add(group);
    });
  }

  Future<void> _send() async {
    final (store, m) = (widget.store, widget.message);
    setState(() {
      busy = true;
      error = null;
    });
    Forwarding.said.value = null;
    try {
      final said = await store.guild.call('forward_message', {
        'group': m['group'],
        'author': m['author'],
        'sent_at': m['sent_at'],
        'to': [...picked],
        'note': note.text,
        'key': key,
      }) as String;
      busy = false;
      if (mounted) Navigator.of(context).pop();
      // Sent as the picker was closing: said all the same.
      store.showNotice(said);
    } catch (e) {
      busy = false;
      if (mounted) setState(() => error = '$e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final shown = Pure.shareMatching(targets ?? const <Json>[], search.text);
    final max = _words['max'] as int;
    return Scaffold(
      appBar: AppBar(title: Text(_words['title'] as String)),
      body: SafeArea(
        top: false,
        child: Column(children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
            child: TextField(
              controller: search,
              decoration: InputDecoration(prefixIcon: const Icon(Icons.search_rounded), hintText: _words['search'] as String, isDense: true),
            ),
          ),
          Expanded(
            child: targets == null
                ? const Center(child: CircularProgressIndicator())
                : shown.isEmpty
                    ? Center(
                        child: Padding(
                            padding: const EdgeInsets.all(24),
                            child: Text(_words['nobody'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted))))
                    : ListView.builder(
                        itemCount: shown.length,
                        itemBuilder: (_, i) {
                          final group = shown[i]['group'] as String;
                          final on = picked.contains(group);
                          final open = !busy && (on || picked.length < max);
                          return ShareTargetTile(
                            key: ValueKey('forward-$group'),
                            store: widget.store,
                            target: shown[i],
                            trailing: Checkbox(value: on, onChanged: open ? (_) => _toggle(group) : null),
                            onTap: open ? () => _toggle(group) : null,
                          );
                        },
                      ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              if (error != null)
                Padding(padding: const EdgeInsets.only(bottom: 8), child: Text(error!, style: TextStyle(color: Palette.danger)))
              else if (busy)
                ValueListenableBuilder(
                  valueListenable: Forwarding.said,
                  builder: (_, said, __) => said == null
                      ? const SizedBox.shrink()
                      : Padding(padding: const EdgeInsets.only(bottom: 8), child: Text(said, style: TextStyle(color: Palette.muted))),
                ),
              TextField(
                key: const ValueKey('forward-note'),
                controller: note,
                enabled: !busy,
                minLines: 1,
                maxLines: 4,
                textCapitalization: TextCapitalization.sentences,
                decoration: InputDecoration(hintText: _words['note'] as String, isDense: true),
              ),
              const SizedBox(height: 8),
              Row(children: [
                Expanded(child: Text(Pure.forwardPicked(picked.length), style: TextStyle(color: Palette.muted))),
                FilledButton(
                  key: const ValueKey('forward-send'),
                  onPressed: busy || picked.isEmpty ? null : _send,
                  child: busy
                      ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2))
                      : Text(_words['send'] as String),
                ),
              ]),
            ]),
          ),
        ]),
      ),
    );
  }
}
