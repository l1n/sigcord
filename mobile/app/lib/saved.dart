// Forms that close once what's in them is saved, and not before: a refused
// save, or one cut off, used to take everything typed with it.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'fit_title.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// Takes [route] away, now that it's saved: also from under what came up
/// over it meanwhile.
void _close(BuildContext context, ModalRoute<Object?> route) =>
    route.isCurrent ? Navigator.pop(context) : Navigator.removeRoute(context, route);

/// A page of settings with a Save. Refused or cut off, it stays with what was
/// typed, and the notice over it says why.
class SavedPage extends StatefulWidget {
  const SavedPage({super.key, required this.title, required this.save, required this.body});
  final String title;

  /// Whether they're saved now.
  final Future<bool> Function() save;
  final Widget Function(StateSetter set) body;

  @override
  State<SavedPage> createState() => _SavedPageState();
}

class _SavedPageState extends State<SavedPage> {
  bool busy = false;

  Future<void> _save() async {
    final route = ModalRoute.of(context);
    setState(() => busy = true);
    final ok = await widget.save();
    if (!mounted) return;
    setState(() => busy = false);
    if (ok && route != null && route.isActive) _close(context, route);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
        appBar: AppBar(title: FitTitle(widget.title), actions: [
          TextButton(onPressed: busy ? null : _save, child: Text(Pure.button('save'))),
        ]),
        body: AbsorbPointer(absorbing: busy, child: widget.body(setState)),
      );
}

/// A dialog with Cancel and Save. Refused or cut off, it stays with what was
/// typed and says why over its buttons: a notice would lie under it.
class SavedDialog extends StatefulWidget {
  const SavedDialog({super.key, required this.store, required this.title, required this.save, required this.ready, required this.body, this.does, this.first});
  final GuildStore store;
  final String title;

  /// Null where there's nothing in it to save: then it only closes.
  final Future<void> Function()? save;

  /// Whether there's enough in it to save (a name).
  final bool Function() ready;
  final Widget Function(BuildContext context, StateSetter set) body;

  /// What Save is called, if not that.
  final String? does;

  /// A button before Cancel.
  final Widget Function(BuildContext context)? first;

  @override
  State<SavedDialog> createState() => _SavedDialogState();
}

class _SavedDialogState extends State<SavedDialog> {
  final _why = GlobalKey();
  bool busy = false;
  String? why;

  Future<void> _save() async {
    final route = ModalRoute.of(context);
    setState(() {
      busy = true;
      why = null;
    });
    final refused = await widget.store.tried(widget.save!);
    if (!mounted || route == null || !route.isActive) {
      // Left meanwhile: there's nowhere else to say it.
      if (refused != null) widget.store.showNotice(refused);
      return;
    }
    if (refused == null) return _close(context, route);
    setState(() {
      busy = false;
      why = refused;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final at = _why.currentContext;
      if (at != null) Scrollable.ensureVisible(at, duration: const Duration(milliseconds: 200));
    });
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
        title: Text(widget.title),
        content: SingleChildScrollView(
          // A box's label stands on its upper edge: the first one's was cut.
          padding: EdgeInsets.only(top: MediaQuery.textScalerOf(context).scale(10)),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            AbsorbPointer(absorbing: busy, child: widget.body(context, setState)),
            if (why != null)
              Padding(
                key: _why,
                padding: const EdgeInsets.only(top: 12),
                child: Semantics(liveRegion: true, child: Text(why!, style: TextStyle(color: Palette.danger))),
              ),
          ]),
        ),
        actions: [
          if (widget.first != null) widget.first!(context),
          if (widget.save == null)
            TextButton(onPressed: () => Navigator.pop(context), child: Text(Pure.button('close')))
          else ...[
            TextButton(onPressed: () => Navigator.pop(context), child: Text(Pure.button('cancel'))),
            FilledButton(onPressed: busy || !widget.ready() ? null : _save, child: Text(widget.does ?? Pure.button('save'))),
          ],
        ],
      );
}
