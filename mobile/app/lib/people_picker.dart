// Picking someone from a list with a search over it: the one widget for
// New Group, Introduce to… and the friend map's "Share with someone…",
// On My Way and stickers.
// Whom it offers, and what a search finds, are core's.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'screen_reader.dart' show Ticked;
import 'store.dart' show Json;
import 'theme.dart';

/// The search box: [onSearch] once the typing pauses.
class PeopleSearch extends StatefulWidget {
  const PeopleSearch({super.key, this.controller, required this.hint, required this.onSearch, this.field, this.autofocus = false});
  final TextEditingController? controller;
  final String hint;
  final ValueChanged<String> onSearch;

  /// The text field's own key.
  final Key? field;
  final bool autofocus;

  @override
  State<PeopleSearch> createState() => _PeopleSearchState();
}

class _PeopleSearchState extends State<PeopleSearch> {
  Timer? _debounce;

  @override
  void dispose() {
    _debounce?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => TextField(
        key: widget.field,
        controller: widget.controller,
        autofocus: widget.autofocus,
        autocorrect: false,
        decoration: InputDecoration(hintText: widget.hint, prefixIcon: const Icon(Icons.search), isDense: true),
        onChanged: (q) {
          _debounce?.cancel();
          _debounce = Timer(const Duration(milliseconds: 150), () => widget.onSearch(q));
        },
      );
}

/// One person: their picture, their name, and under it what tells them
/// from someone of the same name, where core gives one.
class PersonTile extends StatelessWidget {
  const PersonTile({super.key, required this.face, required this.name, this.line, this.trailing, required this.onTap});
  final Widget face;
  final Widget name;
  final String? line;
  final Widget? trailing;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => ListTile(
        leading: face,
        title: name,
        subtitle: line == null ? null : Text(line!, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted, fontSize: 12)),
        trailing: trailing,
        onTap: onTap,
      );
}

/// A sheet under [title] that asks core whom [find] offers for what's
/// typed; whom was tapped, or null.
Future<Json?> pickPerson(
  BuildContext context, {
  required String title,
  required String hint,
  required String empty,
  required Future<List<Json>> Function(String query) find,
  required Widget Function(Json person) face,
}) =>
    showModalBottomSheet<Json>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => _PickPerson(title: title, hint: hint, empty: empty, find: find, face: face),
    );

class _PickPerson extends StatelessWidget {
  const _PickPerson({required this.title, required this.hint, required this.empty, required this.find, required this.face});
  final String title, hint, empty;
  final Future<List<Json>> Function(String query) find;
  final Widget Function(Json person) face;

  @override
  Widget build(BuildContext context) => Padding(
        // Above the keyboard.
        padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
        child: SafeArea(
          child: SizedBox(
            height: MediaQuery.sizeOf(context).height * 0.6,
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
                child: Text(title, style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
              ),
              Expanded(child: PeoplePicker(hint: hint, empty: empty, find: find, face: face, onTap: (p) => Navigator.pop(context, p))),
            ]),
          ),
        ),
      );
}

/// The search and under it whom core [find]s for what's typed. Where
/// several can be picked, [picked] says who is, by a tick at each row's end.
class PeoplePicker extends StatefulWidget {
  const PeoplePicker({super.key, required this.hint, required this.empty, required this.find, required this.face, this.picked, this.maxHeight, required this.onTap});
  final String hint, empty;
  final Future<List<Json>> Function(String query) find;
  final Widget Function(Json person) face;
  final Set<String>? picked;

  /// In a form of other things the list is this tall, then scrolls; else
  /// it fills its place.
  final double? maxHeight;
  final void Function(Json person) onTap;

  @override
  State<PeoplePicker> createState() => _PeoplePickerState();
}

class _PeoplePickerState extends State<PeoplePicker> {
  List<Json>? people;
  int _ask = 0;

  @override
  void initState() {
    super.initState();
    _load('');
  }

  Future<void> _load(String query) async {
    final ask = ++_ask;
    List<Json> found;
    try {
      found = await widget.find(query);
    } catch (_) {
      found = const [];
    }
    // Unless they've typed on since.
    if (mounted && ask == _ask) setState(() => people = found);
  }

  Widget _row(Json p) {
    final picked = widget.picked;
    final on = picked?.contains(p['aci']) ?? false;
    final row = PersonTile(
      key: ValueKey('pick-${p['aci']}'),
      face: widget.face(p),
      name: Text(p['name'] as String? ?? '', maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header)),
      line: p['line'] as String?,
      trailing: picked == null ? null : PickedMark(on),
      onTap: () => widget.onTap(p),
    );
    return picked == null ? row : Ticked(on, child: row);
  }

  @override
  Widget build(BuildContext context) {
    final list = people;
    final max = widget.maxHeight;
    final shown = list == null
        ? const SizedBox.shrink()
        : list.isEmpty
            ? Padding(
                padding: const EdgeInsets.all(24),
                child: Text(widget.empty, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
              )
            : ListView.builder(shrinkWrap: max != null, itemCount: list.length, itemBuilder: (_, i) => _row(list[i]));
    return Column(mainAxisSize: max == null ? MainAxisSize.max : MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
        child: PeopleSearch(field: const ValueKey('people-search'), hint: widget.hint, onSearch: _load),
      ),
      if (max == null) Expanded(child: shown) else ConstrainedBox(constraints: BoxConstraints(maxHeight: max), child: shown),
    ]);
  }
}

/// At a row's end, where several can be picked: whether this one is.
class PickedMark extends StatelessWidget {
  const PickedMark(this.on, {super.key});
  final bool on;
  @override
  Widget build(BuildContext context) =>
      on ? Icon(Icons.check_circle_rounded, color: Palette.accent) : Icon(Icons.circle_outlined, color: Palette.muted);
}
