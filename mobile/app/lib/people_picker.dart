// Picking someone from a list with a search over it: the one widget for
// New Group, Introduce to… and the friend map's "Share with someone…".
// Whom it offers, and what a search finds, are core's.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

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

class _PickPerson extends StatefulWidget {
  const _PickPerson({required this.title, required this.hint, required this.empty, required this.find, required this.face});
  final String title, hint, empty;
  final Future<List<Json>> Function(String query) find;
  final Widget Function(Json person) face;

  @override
  State<_PickPerson> createState() => _PickPersonState();
}

class _PickPersonState extends State<_PickPerson> {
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

  @override
  Widget build(BuildContext context) {
    final list = people;
    return Padding(
      // Above the keyboard.
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: SafeArea(
        child: SizedBox(
          height: MediaQuery.sizeOf(context).height * 0.6,
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
              child: Text(widget.title, style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: PeopleSearch(field: const ValueKey('people-search'), hint: widget.hint, onSearch: _load),
            ),
            const SizedBox(height: 8),
            Expanded(
              child: list == null
                  ? const SizedBox.shrink()
                  : list.isEmpty
                      ? Padding(
                          padding: const EdgeInsets.all(24),
                          child: Text(widget.empty, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                        )
                      : ListView.builder(
                          itemCount: list.length,
                          itemBuilder: (ctx, i) {
                            final p = list[i];
                            return PersonTile(
                              key: ValueKey('pick-${p['aci']}'),
                              face: widget.face(p),
                              name: Text(p['name'] as String? ?? '', maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header)),
                              line: p['line'] as String?,
                              onTap: () => Navigator.pop(context, p),
                            );
                          },
                        ),
            ),
          ]),
        ),
      ),
    );
  }
}
