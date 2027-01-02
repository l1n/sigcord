// Groups in common: what we share with someone, as Discord's Mutual
// Servers and Signal's "groups in common" (the core's groups_in_common;
// see DESIGN.md, Groups in common). The friend map's card and the profile
// sheets show one line, "1 server and 1 group in common", that opens into
// the list; a 1:1 chat's details show the list; its start shows Signal's
// "Member of A, B and C". Each server, channel and group opens there. They
// draw core's few, then "Show all 71", which opens them all with a search.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'core_icons.dart';
import 'emoji.dart' show EmojiText;
import 'people_picker.dart' show PeopleSearch;
import 'store.dart';
import 'theme.dart';
import 'pure.dart';

/// How to ask the core: the store's `guild.call`, or the map's source.
typedef InCommonCaller = Future<dynamic> Function(String method, Map<String, dynamic> params);

/// Open a chat ([group]) in [server] (null: under Signal). A null group
/// opens the server itself.
typedef OpenPlace = void Function(String? group, String? server);

enum InCommonLook {
  /// One line with the count; a tap opens the list (the map card, profiles).
  compact,

  /// The list, under a heading (a 1:1 chat's details).
  list,

  /// Signal's line at the top of a 1:1 chat; a tap opens the list.
  memberOf,
}

class InCommonView extends StatefulWidget {
  const InCommonView({
    super.key,
    required this.call,
    required this.aci,
    required this.onOpen,
    this.look = InCommonLook.compact,
    this.me,
    this.request = false,
    this.store,
  });

  final InCommonCaller call;
  final String aci;
  final OpenPlace onOpen;
  final InCommonLook look;

  /// Our own account: nothing is shown for it (nor for Note to Self).
  final String? me;

  /// The chat is a message request: with nothing in common, Signal's
  /// caution goes with it (core's `caution`, asked with `request`).
  final bool request;

  /// Draws a server's emoji as Twemoji, as everywhere else in the app (and
  /// on the desktop); without one, the system's font, which on the iOS
  /// simulator drew 🦉 as a missing glyph.
  final GuildStore? store;

  @override
  State<InCommonView> createState() => _InCommonViewState();
}

class _InCommonViewState extends State<InCommonView> {
  Json? data;
  bool open = false;

  @override
  void initState() {
    super.initState();
    open = widget.look == InCommonLook.list;
    _load();
  }

  @override
  void didUpdateWidget(InCommonView old) {
    super.didUpdateWidget(old);
    if (old.aci != widget.aci || old.request != widget.request) {
      data = null;
      open = widget.look == InCommonLook.list;
      _load();
    }
  }

  Future<void> _load() async {
    final aci = widget.aci;
    if (aci.isEmpty || aci == widget.me) return;
    try {
      final r = await widget.call('groups_in_common', {'member': aci, if (widget.request) 'request': true});
      if (!mounted || aci != widget.aci || r is! Map) return;
      setState(() => data = r.cast<String, dynamic>());
    } catch (_) {
      // Nothing to show: the rest of the card stands without it.
    }
  }

  List<Json> get servers => ((data?['servers'] as List?) ?? const []).cast<Json>();
  List<Json> get groups => ((data?['groups'] as List?) ?? const []).cast<Json>();

  @override
  Widget build(BuildContext context) {
    final d = data;
    if (d == null || widget.aci == widget.me) return const SizedBox.shrink();
    final any = servers.isNotEmpty || groups.isNotEmpty;
    final summary = d['summary'] as String? ?? '';
    // Signal's "Review requests carefully.", where core says (a request
    // from someone we share nothing with).
    final caution = d['caution'] as String?;
    Widget cautionLine({EdgeInsets padding = const EdgeInsets.only(top: 2)}) => Padding(
          key: const ValueKey('in-common-caution'),
          padding: padding,
          child: Row(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.info_outline, size: 16, color: Palette.warning),
            const SizedBox(width: 6),
            Flexible(child: Text(caution!, style: TextStyle(color: Palette.warning))),
          ]),
        );
    switch (widget.look) {
      case InCommonLook.list:
        return Column(key: const ValueKey('in-common'), crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Text(summary.toUpperCase(),
                style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
          ),
          if (caution != null) cautionLine(padding: const EdgeInsets.fromLTRB(16, 0, 16, 4)),
          if (any) _few(indent: 16),
        ]);
      case InCommonLook.memberOf:
        final line = d['member_of'] as String?;
        return Column(key: const ValueKey('in-common'), crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
          Semantics(button: any, expanded: any ? open : null, child: InkWell(
            key: const ValueKey('in-common-row'),
            onTap: any ? () => setState(() => open = !open) : null,
            borderRadius: BorderRadius.circular(6),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 4),
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                Icon(Icons.groups_outlined, size: 16, color: Palette.muted),
                const SizedBox(width: 6),
                Flexible(child: Text(line ?? summary, style: TextStyle(color: Palette.muted))),
                if (any) Icon(open ? Icons.expand_less : Icons.expand_more, size: 18, color: Palette.muted),
              ]),
            ),
          )),
          if (caution != null) cautionLine(),
          if (open) _few(indent: 0),
        ]);
      case InCommonLook.compact:
        return Column(key: const ValueKey('in-common'), crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          Semantics(button: any, expanded: any ? open : null, child: InkWell(
            key: const ValueKey('in-common-row'),
            onTap: any ? () => setState(() => open = !open) : null,
            borderRadius: BorderRadius.circular(6),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 4),
              child: Row(children: [
                Icon(Icons.groups_outlined, size: 16, color: Palette.muted),
                const SizedBox(width: 8),
                Expanded(child: Text(summary, style: TextStyle(color: Palette.text, fontSize: 13))),
                if (any) Icon(open ? Icons.expand_less : Icons.expand_more, size: 18, color: Palette.muted),
              ]),
            ),
          )),
          // Kept short on the map's card: servers with many channels
          // scroll, over the way to all of it, which always shows.
          if (open) ...[
            ConstrainedBox(constraints: const BoxConstraints(maxHeight: 260), child: SingleChildScrollView(child: _few(indent: 0, showAll: false))),
            if (_showAllRow(d, indent: 0, onAll: _showAll) case final row?) row,
          ],
        ]);
    }
  }

  /// As many as core says a card shows, and the ways to the rest.
  Widget _few({required double indent, bool showAll = true}) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        ..._places(data!, store: widget.store, indent: indent, onOpen: widget.onOpen, onAll: _showAll),
        if (showAll)
          if (_showAllRow(data!, indent: indent, onAll: _showAll) case final row?) row,
      ]);

  /// The whole list, with a search. A tap on a place closes it first.
  void _showAll() => showModalBottomSheet<void>(
        context: context,
        isScrollControlled: true,
        builder: (ctx) => _AllInCommon(
          call: widget.call,
          aci: widget.aci,
          first: data!,
          store: widget.store,
          onOpen: (group, server) {
            Navigator.pop(ctx);
            widget.onOpen(group, server);
          },
        ),
      );
}

/// The places in [d], a row each. With [onAll], a card's: as many as core
/// says (`few_…`), each server's "+9 more" opening the rest.
List<Widget> _places(Json d, {GuildStore? store, required double indent, required OpenPlace onOpen, VoidCallback? onAll}) {
  Iterable<Json> few(Json of, String what) {
    final all = ((of[what] as List?) ?? const []).cast<Json>();
    return onAll == null ? all : all.take(of['few_$what'] as int? ?? all.length);
  }

  Widget row(Key key, Widget lead, String text, VoidCallback onTap, {double pad = 0, String? sub, bool strong = false, Color? color}) =>
      _row(key, lead, text, onTap, indent: indent, pad: pad, sub: sub, strong: strong, color: color);
  return [
    for (final s in few(d, 'servers')) ...[
      row(
        ValueKey('in-common-server-${s['id']}'),
        switch ((s['icon_emoji'] as String?, store)) {
          (final String e, final GuildStore store) when e.isNotEmpty =>
            ListenableBuilder(listenable: store, builder: (_, __) => EmojiText(e, store: store, maxLines: 1, emojiSize: 18)),
          (final String e, null) when e.isNotEmpty => Text(e, style: const TextStyle(fontSize: 16)),
          _ => Icon(Icons.dns_outlined, size: 18, color: Palette.muted),
        },
        s['name'] as String? ?? '',
        () {
          // The server: its first channel we share, or the server itself.
          final first = ((s['channels'] as List?) ?? const []).cast<Json>().firstOrNull;
          onOpen(first?['group'] as String?, s['id'] as String?);
        },
        strong: true,
        sub: s['nickname'] == null ? null : Pure.chatLine('named_there', {'name': s['nickname']}),
      ),
      for (final c in few(s, 'channels'))
        row(
          ValueKey('in-common-channel-${c['group']}'),
          Icon(channelIcon(c['kind'] as String?), size: 16, color: Palette.muted),
          c['name'] as String? ?? '',
          () => onOpen(c['group'] as String?, s['id'] as String?),
          pad: 18,
        ),
      if (onAll != null && s['more_channels'] != null)
        row(ValueKey('in-common-more-${s['id']}'), const SizedBox.shrink(), s['more_channels'] as String, onAll, pad: 18, color: Palette.link),
    ],
    for (final g in few(d, 'groups'))
      row(
        ValueKey('in-common-group-${g['group']}'),
        Icon(Icons.group_outlined, size: 18, color: Palette.muted),
        g['name'] as String? ?? '',
        () => onOpen(g['group'] as String?, null),
        strong: true,
      ),
  ];
}

/// "Show all 71", when a card doesn't show it all.
Widget? _showAllRow(Json d, {required double indent, required VoidCallback onAll}) => d['show_all'] == null
    ? null
    : _row(const ValueKey('in-common-show-all'), Icon(Icons.expand_more, size: 18, color: Palette.link), d['show_all'] as String, onAll,
        indent: indent, color: Palette.link);

Widget _row(Key key, Widget lead, String text, VoidCallback onTap,
    {required double indent, double pad = 0, String? sub, bool strong = false, Color? color}) =>
    Semantics(button: true, child: InkWell(
      key: key,
      onTap: onTap,
      borderRadius: BorderRadius.circular(6),
      child: Padding(
        padding: EdgeInsets.fromLTRB(indent + pad, 6, indent, 6),
        child: Row(children: [
          SizedBox(width: 22, child: Center(child: ExcludeSemantics(child: lead))),
          const SizedBox(width: 8),
          Flexible(
            child: Text(text,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: color ?? (strong ? Palette.header : Palette.text), fontWeight: strong ? FontWeight.w700 : null)),
          ),
          if (sub != null) ...[
            const SizedBox(width: 8),
            Flexible(child: Text(sub, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted, fontSize: 12.5))),
          ],
        ]),
      ),
    ));

/// Everything in common, with a search over it.
class _AllInCommon extends StatefulWidget {
  const _AllInCommon({required this.call, required this.aci, required this.first, required this.store, required this.onOpen});
  final InCommonCaller call;
  final String aci;

  /// All of it, as the card has it.
  final Json first;
  final GuildStore? store;
  final OpenPlace onOpen;

  @override
  State<_AllInCommon> createState() => _AllInCommonState();
}

class _AllInCommonState extends State<_AllInCommon> {
  late Json found = widget.first;
  int _ask = 0;

  Future<void> _find(String query) async {
    final ask = ++_ask;
    try {
      final r = await widget.call('groups_in_common', {'member': widget.aci, 'query': query});
      // Unless they've typed on since.
      if (mounted && ask == _ask && r is Map) setState(() => found = r.cast<String, dynamic>());
    } catch (_) {
      // The last answer stays.
    }
  }

  @override
  Widget build(BuildContext context) {
    final words = (widget.first['search'] as Map?) ?? const {};
    final rows = _places(found, store: widget.store, indent: 16, onOpen: widget.onOpen);
    return Padding(
      // Above the keyboard.
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: SafeArea(
        child: SizedBox(
          height: MediaQuery.sizeOf(context).height * 0.6,
          child: Column(key: const ValueKey('in-common-all'), crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
              child: Text(widget.first['summary'] as String? ?? '', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: PeopleSearch(field: const ValueKey('in-common-search'), hint: words['placeholder'] as String? ?? '', onSearch: _find),
            ),
            Expanded(
              child: rows.isEmpty
                  ? Padding(
                      padding: const EdgeInsets.all(24),
                      child: Text(words['empty'] as String? ?? '', textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                    )
                  : ListView.builder(itemCount: rows.length, itemBuilder: (_, i) => rows[i]),
            ),
          ]),
        ),
      ),
    );
  }
}

/// A channel kind's icon, the one core names, as the channel list draws
/// it (core_icons.dart).
IconData channelIcon(String? kind) => chatIcon(kind);


/// Open what was tapped: a chat (Back returns to where we were), or a
/// server's first channel.
Future<void> openInCommon(GuildStore store, String? group, String? server) =>
    group == null ? store.selectServer(server ?? 'home', openFirst: true) : store.jumpToChat(group, server: server);

/// [InCommonView] for someone, in a sheet over the app: a tap closes
/// [sheet] and opens the place.
Widget inCommonFor(GuildStore store, String aci, {required BuildContext sheet, InCommonLook look = InCommonLook.compact, bool request = false}) =>
    InCommonView(
      key: ValueKey('in-common-$aci'),
      call: store.guild.call,
      aci: aci,
      me: store.me,
      look: look,
      request: request,
      store: store,
      onOpen: (group, server) {
        Navigator.pop(sheet);
        openInCommon(store, group, server);
      },
    );
