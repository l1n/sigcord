// Developer Mode on the phone (see DESIGN.md, Developer Mode): what
// copy_items offers for the thing pressed, drawn at the foot of its sheet
// (a server's, a channel's or chat's, a member's, someone's profile, a
// custom emoji's, a sticker pack's), and a sheet of only those where there
// was none (a category, a thread or forum post, a role). The items and
// their words are core's (engine/copy_ids.rs), the computer's menus draw
// the same; each puts its text on the clipboard and closes the sheet.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'copied.dart';
import 'pure.dart';
import 'row_sheet.dart';
import 'screen_reader.dart' show HeldMenu;
import 'store.dart';
import 'theme.dart';

/// What copy_items gives for [target] (a CopyTarget: `{'kind':
/// 'channel', 'group': …}` and so on), each `{label, text, id}`; none if
/// it gives none or can't be asked.
Future<List<Json>> copyItems(GuildStore store, Json target) async {
  try {
    final r = await store.guild.call('copy_items', {'target': target});
    return [for (final i in (r as List?) ?? const []) (i as Map).cast<String, dynamic>()];
  } catch (_) {
    return const [];
  }
}

/// One item: its words, and a tap that copies and closes the sheet.
Widget copyTile(BuildContext context, Json item) => ListTile(
      key: ValueKey('copy-${item['label']}'),
      leading: Icon(item['id'] == true ? Icons.tag_rounded : Icons.copy_rounded),
      title: Text(item['label'] as String? ?? ''),
      onTap: () {
        copyOnly(item['text'] as String? ?? '', Copying.text);
        Navigator.pop(context);
      },
    );

/// The copy_items for [target] at the foot of a sheet, below a divider:
/// nothing while Developer Mode is off.
class CopyTiles extends StatefulWidget {
  const CopyTiles({super.key, required this.store, required this.target});
  final GuildStore store;
  final Json target;
  @override
  State<CopyTiles> createState() => _CopyTilesState();
}

class _CopyTilesState extends State<CopyTiles> {
  List<Json> _items = const [];

  @override
  void initState() {
    super.initState();
    copyItems(widget.store, widget.target).then((items) {
      if (mounted) setState(() => _items = items);
    });
  }

  @override
  Widget build(BuildContext context) => _items.isEmpty
      ? const SizedBox.shrink()
      : Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          const Divider(height: 1),
          for (final i in _items) copyTile(context, i),
        ]);
}

/// A sheet of only the copy_items for [target], under [heading], where
/// the thing pressed has no other sheet; none opens if there are none.
Future<void> showCopySheet(BuildContext context, GuildStore store, Json target, {String? heading}) async {
  final items = await copyItems(store, target);
  if (items.isEmpty || !context.mounted) return;
  await showRows<void>(context, (ctx) => [
    if (heading != null)
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
        child: Text(heading,
            maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
      ),
    for (final i in items) copyTile(ctx, i),
  ]);
}

/// Whether Developer Mode is on, known once it's asked for.
ValueNotifier<bool> _developerMode(GuildStore store) => _modes[store.guild] ??= () {
      final on = ValueNotifier(false);
      store.guild.call('developer_mode').then((v) => on.value = v == true, onError: (_) {});
      return on;
    }();
final _modes = Expando<ValueNotifier<bool>>();

/// Something that only Developer Mode has a use for holding: a thread, a
/// post, a role. [builder] gets what holding it does, null while the mode
/// is off, and a screen reader, which may have no way to hold, an action.
class HeldIds extends StatelessWidget {
  const HeldIds({super.key, required this.store, required this.open, required this.builder});

  /// A thread's or forum post's ([thread] as `threads` lists it): on its
  /// row, chip or card.
  HeldIds.thread(BuildContext context, this.store, Json thread, {super.key, required this.builder})
      : open = (() => showCopySheet(context, store, {'kind': 'thread', 'group': thread['group'], 'thread': thread['id']}, heading: thread['name'] as String?));

  final GuildStore store;
  final VoidCallback open;
  final Widget Function(VoidCallback? held) builder;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<bool>(
        valueListenable: _developerMode(store),
        builder: (_, on, __) => HeldMenu(open: on ? open : null, name: Pure.spoken('ids'), child: builder(on ? open : null)),
      );
}

/// Settings' switch for Developer Mode, read from and kept in core (on
/// this phone only).
class DeveloperModeTile extends StatefulWidget {
  const DeveloperModeTile({super.key, required this.store});
  final GuildStore store;
  @override
  State<DeveloperModeTile> createState() => _DeveloperModeTileState();
}

class _DeveloperModeTileState extends State<DeveloperModeTile> {
  bool? _on;

  @override
  void initState() {
    super.initState();
    widget.store.guild.call('developer_mode').then((v) {
      if (mounted) setState(() => _on = v == true);
    }, onError: (_) {});
  }

  @override
  Widget build(BuildContext context) => SwitchListTile(
        key: const ValueKey('developer-mode'),
        secondary: const Icon(Icons.code_rounded),
        title: const Text('Developer Mode'),
        subtitle: const Text(
            'Adds Copy ID items to long-press menus: servers, categories, channels, threads, messages, people, emoji and sticker packs. IDs only go to your clipboard. Only on this phone.'),
        value: _on ?? false,
        onChanged: _on == null
            ? null
            : (v) {
                setState(() => _on = v);
                _developerMode(widget.store).value = v;
                widget.store.guild.call('set_developer_mode', {'on': v});
              },
      );
}
