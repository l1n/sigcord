// Onboarding questions. Members answer them step by step when they arrive
// (before posting, when a question is required), and change their answers
// later under "Channels & Roles". An answer can give roles (ones with no
// powers) and follow opt-in channels. Admins write the questions in server
// settings.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'admin.dart' show EmojiField, confirm, roleLabel;
import 'emoji.dart';
import 'fit_title.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// A word of these screens, asked of core (guild_core::server_words::onboarding).
String _w(String key) => Pure.serverWords('onboarding')[key] as String;

/// Question id → picked option ids, from a member's view.
Map<String, Set<String>> _picked(Json view) => {
      for (final q in ((view['questions'] as List?) ?? []).cast<Json>())
        q['id'] as String: {
          for (final o in ((q['options'] as List?) ?? []).cast<Json>())
            if (o['selected'] == true) o['id'] as String,
        },
    };

Map<String, Set<String>> _clone(Map<String, Set<String>> m) => {
      for (final e in m.entries) e.key: {...e.value}
    };

bool _answered(Json q, Map<String, Set<String>> picks) => q['required'] != true || (picks[q['id']] ?? {}).isNotEmpty;

Future<bool> _save(GuildStore store, String server, Map<String, Set<String>> picks) async {
  var ok = false;
  await store.run(() async {
    await store.guild.call('answer_onboarding', {
      'server': server,
      'answers': {for (final e in picks.entries) e.key: e.value.toList()},
    });
    ok = true;
    await store.reload();
  });
  return ok;
}

/// The questions, one at a time: on arriving in a server, or from the bar
/// that stands in for the composer until required ones are answered.
Future<void> showOnboarding(BuildContext context, GuildStore store) async {
  final server = store.serverId;
  if (server == null || store.isHome) return;
  Json view;
  try {
    view = await store.guild.call('onboarding', {'server': server}) as Json;
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  if (((view['questions'] as List?) ?? []).isEmpty || !context.mounted) return;
  await Navigator.of(context).push(MaterialPageRoute<void>(
    fullscreenDialog: true,
    builder: (_) => OnboardingFlow(store: store, server: server, view: view),
  ));
}

class OnboardingFlow extends StatefulWidget {
  const OnboardingFlow({super.key, required this.store, required this.server, required this.view});
  final GuildStore store;
  final String server;
  final Json view;
  @override
  State<OnboardingFlow> createState() => _OnboardingFlowState();
}

class _OnboardingFlowState extends State<OnboardingFlow> {
  late final questions = ((widget.view['questions'] as List?) ?? []).cast<Json>();
  late final picks = _picked(widget.view);
  bool get required => widget.view['required'] == true;
  int step = 0;
  bool busy = false;

  Future<void> _finish({bool skip = false}) async {
    setState(() => busy = true);
    final ok = await _save(widget.store, widget.server, skip ? {} : picks);
    if (!mounted) return;
    setState(() => busy = false);
    if (ok) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final q = questions[step];
    final last = step == questions.length - 1;
    final name = store.tree?['name'] as String? ?? '';
    return Scaffold(
      backgroundColor: Palette.chat,
      appBar: AppBar(
        backgroundColor: Palette.chat,
        leading: IconButton(
          tooltip: required ? _w('later') : Pure.button('close'),
          icon: const Icon(Icons.close),
          onPressed: () => Navigator.pop(context),
        ),
        title: Text(Pure.serverLine('step', {'n': step + 1, 'total': questions.length}), style: TextStyle(fontSize: 15, color: Palette.muted)),
        actions: [
          if (!required) TextButton(onPressed: busy ? null : () => _finish(skip: true), child: Text(_w('skip'))),
        ],
        bottom: PreferredSize(
          preferredSize: const Size.fromHeight(3),
          child: LinearProgressIndicator(
            value: (step + 1) / questions.length,
            minHeight: 3,
            backgroundColor: Palette.rail,
          ),
        ),
      ),
      body: ListView(padding: const EdgeInsets.fromLTRB(20, 20, 20, 20), children: [
        if (step == 0) ...[
          EmojiText(Pure.serverLine('welcome', {'server': name}),
              store: store, ours: true, style: TextStyle(fontSize: 14, fontWeight: FontWeight.w700, color: Palette.blurple)),
          const SizedBox(height: 6),
        ],
        EmojiText(q['title'] as String? ?? '',
            store: store, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
        const SizedBox(height: 6),
        Text(_pickNow(q), style: TextStyle(color: Palette.muted)),
        const SizedBox(height: 18),
        OptionChips(
            store: store, question: q, picked: picks[q['id']] ?? {}, onChanged: (v) => setState(() => picks[q['id'] as String] = v)),
        if (step == 0) ...[
          const SizedBox(height: 18),
          EmojiText(Pure.serverLine('what_for', {'server': name}),
              store: store, ours: true, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
        ],
      ]),
      bottomNavigationBar: SafeArea(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
          child: Row(children: [
            if (step > 0) OutlinedButton(onPressed: busy ? null : () => setState(() => step--), child: Text(Pure.button('back'))),
            const Spacer(),
            FilledButton(
              onPressed: busy || !_answered(q, picks)
                  ? null
                  : last
                      ? _finish
                      : () => setState(() => step++),
              child: busy
                  ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2))
                  : Text(last ? _w('finish') : _w('next')),
            ),
          ]),
        ),
      ),
    );
  }
}

Map<String, bool> _kind(Json q) => {'multiple': q['multiple'] == true, 'required': q['required'] == true};

/// How a question is answered, where it's being answered.
String _pickNow(Json q) => Pure.serverLine('pick_now', _kind(q));

/// A question's options as large chips: emoji, label, description, and what
/// picking it gives.
class OptionChips extends StatelessWidget {
  const OptionChips({super.key, required this.store, required this.question, required this.picked, required this.onChanged});
  final GuildStore store;
  final Json question;
  final Set<String> picked;
  final void Function(Set<String>) onChanged;

  @override
  Widget build(BuildContext context) {
    final multiple = question['multiple'] == true;
    return Wrap(spacing: 10, runSpacing: 10, children: [
      for (final o in ((question['options'] as List?) ?? []).cast<Json>())
        _OptionChip(
          store: store,
          option: o,
          selected: picked.contains(o['id']),
          onTap: () {
            final id = o['id'] as String;
            if (picked.contains(id)) {
              onChanged({...picked}..remove(id));
            } else {
              onChanged(multiple ? {...picked, id} : {id});
            }
          },
        ),
    ]);
  }
}

class _OptionChip extends StatelessWidget {
  const _OptionChip({required this.store, required this.option, required this.selected, required this.onTap});
  final GuildStore store;
  final Json option;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final emoji = option['emoji'] as String?;
    final desc = (option['description'] as String? ?? '').trim();
    final roles = ((option['roles'] as List?) ?? []).cast<String>();
    final chans = ((option['channels'] as List?) ?? []).cast<String>();
    final gives = [for (final r in roles) '@$r', for (final c in chans) '#$c'];
    return Semantics(
      selected: selected,
      button: true,
      child: Material(
        color: selected ? Palette.blurple.withValues(alpha: 0.18) : Palette.sidebar,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(14),
          side: BorderSide(color: selected ? Palette.blurple : Palette.divider, width: selected ? 2 : 1),
        ),
        // Spoken: a button, above, with its words below.
        child: InkWell(
          borderRadius: BorderRadius.circular(14),
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 10, 14, 10),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              if (emoji != null && emoji.isNotEmpty) ...[EmojiGlyph(emoji, store: store, size: 24), const SizedBox(width: 10)],
              Flexible(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                  EmojiText(option['label'] as String? ?? '',
                      store: store, style: TextStyle(fontSize: 15, fontWeight: FontWeight.w700, color: Palette.header)),
                  if (desc.isNotEmpty)
                    Padding(
                      padding: const EdgeInsets.only(top: 2),
                      child: EmojiText(desc, store: store, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
                    ),
                  if (gives.isNotEmpty)
                    Padding(
                      padding: const EdgeInsets.only(top: 3),
                      child: EmojiText(gives.join('  '),
                          store: store, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: Palette.blurple)),
                    ),
                ]),
              ),
              const SizedBox(width: 8),
              Icon(selected ? Icons.check_circle_rounded : Icons.circle_outlined,
                  size: 20, color: selected ? Palette.blurple : Palette.muted),
            ]),
          ),
        ),
      ),
    );
  }
}

/// Stands in for the composer until the required questions are answered.
class OnboardBar extends StatelessWidget {
  const OnboardBar({super.key, required this.store});
  final GuildStore store;
  @override
  Widget build(BuildContext context) => SafeArea(
        top: false,
        child: Container(
          color: Palette.on(context).sidebar,
          padding: const EdgeInsets.fromLTRB(16, 10, 12, 10),
          child: Row(children: [
            Icon(Icons.checklist_rounded, color: Palette.muted),
            const SizedBox(width: 10),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                Text(_w('bar_title'), style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
                EmojiText(Pure.serverLine('onboarding_bar', {'server': store.tree?['name'] as String? ?? ''}),
                    store: store, ours: true, style: TextStyle(color: Palette.text)),
              ]),
            ),
            const SizedBox(width: 8),
            FilledButton(onPressed: () => showOnboarding(context, store), child: Text(_w('get_started'))),
          ]),
        ),
      );
}

/// "Channels & Roles": every question on one page, to change answers.
Future<void> showChannelsAndRoles(BuildContext context, GuildStore store) async {
  final server = store.serverId;
  if (server == null) return;
  await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => ChannelsAndRolesScreen(store: store, server: server)));
}

class ChannelsAndRolesScreen extends StatefulWidget {
  const ChannelsAndRolesScreen({super.key, required this.store, required this.server});
  final GuildStore store;
  final String server;
  @override
  State<ChannelsAndRolesScreen> createState() => _ChannelsAndRolesScreenState();
}

class _ChannelsAndRolesScreenState extends State<ChannelsAndRolesScreen> {
  Json? view;
  Map<String, Set<String>> picks = {};
  Map<String, Set<String>> saved = {};
  bool busy = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final v = await widget.store.guild.call('onboarding', {'server': widget.server}) as Json;
      if (!mounted) return;
      setState(() {
        view = v;
        picks = _picked(v);
        saved = _picked(v);
      });
    } catch (e) {
      widget.store.showNotice('$e');
    }
  }

  bool get _dirty =>
      picks.length != saved.length ||
      picks.entries.any((e) => !(saved[e.key]?.length == e.value.length && saved[e.key]!.containsAll(e.value)));

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final v = view;
    final questions = ((v?['questions'] as List?) ?? []).cast<Json>();
    final complete = questions.every((q) => _answered(q, picks));
    return Scaffold(
      appBar: AppBar(title: FitTitle(_w('title'))),
      body: v == null
          ? const Center(child: CircularProgressIndicator())
          : questions.isEmpty
              ? Center(
                  child: Padding(
                  padding: const EdgeInsets.all(32),
                  child: Text(_w('no_questions'), style: TextStyle(color: Palette.muted)),
                ))
              : ListView(padding: const EdgeInsets.fromLTRB(16, 12, 16, 24), children: [
                  Text(_w('yours'),
                      style: TextStyle(color: Palette.muted)),
                  for (final q in questions) ...[
                    const SizedBox(height: 22),
                    EmojiText(q['title'] as String? ?? '',
                        store: store, style: TextStyle(fontSize: 17, fontWeight: FontWeight.w800, color: Palette.header)),
                    const SizedBox(height: 2),
                    Text(_pickNow(q), style: TextStyle(fontSize: 12.5, color: Palette.muted)),
                    const SizedBox(height: 10),
                    OptionChips(
                      store: store,
                      question: q,
                      picked: picks[q['id']] ?? {},
                      onChanged: (s) => setState(() => picks[q['id'] as String] = s),
                    ),
                  ],
                ]),
      bottomNavigationBar: v == null || questions.isEmpty
          ? null
          : SafeArea(
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
                child: FilledButton(
                  onPressed: busy || !_dirty || !complete
                      ? null
                      : () async {
                          setState(() => busy = true);
                          final ok = await _save(store, widget.server, picks);
                          if (!mounted) return;
                          setState(() {
                            busy = false;
                            if (ok) saved = _clone(picks);
                          });
                          if (ok) store.showNotice(_w('answers_saved'));
                        },
                  child: Text(complete ? Pure.button('save') : _w('answer_required')),
                ),
              ),
            ),
    );
  }
}

// ---- Admin side ------------------------------------------------------------

/// Server settings → Onboarding: the questions new members answer.
Future<void> showOnboardingSettings(BuildContext context, GuildStore store) async {
  final server = store.serverId;
  if (server == null) return;
  await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => OnboardingSettingsScreen(store: store, server: server)));
}

class OnboardingSettingsScreen extends StatefulWidget {
  const OnboardingSettingsScreen({super.key, required this.store, required this.server});
  final GuildStore store;
  final String server;
  @override
  State<OnboardingSettingsScreen> createState() => _OnboardingSettingsScreenState();
}

class _OnboardingSettingsScreenState extends State<OnboardingSettingsScreen> {
  Json? settings;
  List<Json> questions = [];
  bool dirty = false;
  bool busy = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final s = await widget.store.guild.call('onboarding_settings', {'server': widget.server}) as Json;
      if (!mounted) return;
      setState(() {
        settings = s;
        questions = [for (final q in ((s['questions'] as List?) ?? []).cast<Json>()) _copy(q)];
        dirty = false;
      });
      // Screenshots: the first question's editor (roles and channels).
      if (screenshotFlags.remove('onboarding-question') && questions.isNotEmpty) _edit(index: 0);
    } catch (e) {
      widget.store.showNotice('$e');
    }
  }

  Future<void> _save() async {
    setState(() => busy = true);
    var ok = false;
    await widget.store.run(() async {
      await widget.store.guild.call('set_onboarding', {'server': widget.server, 'questions': questions});
      ok = true;
      await widget.store.reload();
    });
    if (!mounted) return;
    setState(() => busy = false);
    if (ok) {
      widget.store.showNotice(_w('saved'));
      await _load();
    }
  }

  Future<void> _edit({int? index}) async {
    final q = await Navigator.of(context).push<Json>(MaterialPageRoute(
      fullscreenDialog: true,
      builder: (_) => _QuestionEditor(store: widget.store, settings: settings!, question: index == null ? null : _copy(questions[index])),
    ));
    if (q == null || !mounted) return;
    setState(() {
      if (index == null) {
        questions.add(q);
      } else {
        questions[index] = q;
      }
      dirty = true;
    });
  }

  String _gives(Json o) {
    final roles = {for (final r in ((settings?['roles'] as List?) ?? []).cast<Json>()) r['id']: r['name']};
    final chans = {for (final c in ((settings?['channels'] as List?) ?? []).cast<Json>()) c['id']: c['name']};
    return [
      for (final r in ((o['roles'] as List?) ?? [])) '@${roles[r] ?? '?'}',
      for (final c in ((o['channels'] as List?) ?? [])) '#${chans[c] ?? '?'}',
    ].join(' ');
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final s = settings;
    final max = (s?['max_questions'] as int?) ?? 15;
    return PopScope(
      canPop: !dirty,
      onPopInvokedWithResult: (didPop, _) async {
        if (didPop) return;
        if (await confirm(context, _w('discard_title'), _w('discard_body'), _w('discard')) && context.mounted) {
          setState(() => dirty = false);
          Navigator.pop(context);
        }
      },
      child: Scaffold(
        appBar: AppBar(
          title: FitTitle(Pure.page('onboarding')),
          actions: [
            TextButton(onPressed: busy || !dirty ? null : _save, child: Text(Pure.button('save'))),
          ],
        ),
        floatingActionButton: s == null || questions.length >= max
            ? null
            : FloatingActionButton.extended(
                onPressed: () => _edit(), icon: const Icon(Icons.add_rounded), label: Text(_w('add'))),
        body: s == null
            ? const Center(child: CircularProgressIndicator())
            : ListView(padding: const EdgeInsets.fromLTRB(16, 12, 16, 96), children: [
                Text(_w('intro'), style: TextStyle(color: Palette.muted)),
                const SizedBox(height: 6),
                if (questions.isNotEmpty) ...[
                  Text(Pure.serverLine('required_note', {'n': questions.where((q) => q['required'] == true).length}),
                      style: TextStyle(color: Palette.muted)),
                  const SizedBox(height: 6),
                ],
                Text(Pure.serverLine('questions_of', {'have': questions.length, 'most': max}), style: TextStyle(fontSize: 12, color: Palette.muted)),
                const SizedBox(height: 12),
                if (questions.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(24),
                    child: Center(child: Text(_w('none'), style: TextStyle(color: Palette.muted))),
                  ),
                for (var i = 0; i < questions.length; i++)
                  Card(
                    color: Palette.sidebar,
                    margin: const EdgeInsets.only(bottom: 10),
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(14, 6, 4, 12),
                      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                        Row(children: [
                          Expanded(
                            child: EmojiText(questions[i]['title'] as String? ?? '',
                                store: store, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
                          ),
                          IconButton(
                            tooltip: _w('move_up'),
                            icon: const Icon(Icons.arrow_upward_rounded, size: 20),
                            onPressed: i == 0
                                ? null
                                : () => setState(() {
                                      questions.insert(i - 1, questions.removeAt(i));
                                      dirty = true;
                                    }),
                          ),
                          IconButton(
                              tooltip: _w('edit'), icon: const Icon(Icons.edit_outlined, size: 20), onPressed: () => _edit(index: i)),
                          IconButton(
                            tooltip: _w('remove'),
                            icon: Icon(Icons.delete_outline_rounded, size: 20, color: Palette.danger),
                            onPressed: () => setState(() {
                              questions.removeAt(i);
                              dirty = true;
                            }),
                          ),
                        ]),
                        Text(Pure.serverLine('pick', _kind(questions[i])), style: TextStyle(fontSize: 12.5, color: Palette.muted)),
                        const SizedBox(height: 8),
                        Wrap(spacing: 6, runSpacing: 6, children: [
                          for (final o in ((questions[i]['options'] as List?) ?? []).cast<Json>())
                            Chip(
                              avatar:
                                  (o['emoji'] as String? ?? '').isEmpty ? null : EmojiGlyph(o['emoji'] as String, store: store, size: 16),
                              label: EmojiText([o['label'] ?? '', if (_gives(o).isNotEmpty) '→ ${_gives(o)}'].join('  '), store: store, ours: true),
                            ),
                        ]),
                      ]),
                    ),
                  ),
              ]),
      ),
    );
  }
}

Json _copy(Json q) => {
      ...q,
      'options': [
        for (final o in ((q['options'] as List?) ?? []).cast<Json>())
          {
            ...o,
            'roles': [...((o['roles'] as List?) ?? [])],
            'channels': [...((o['channels'] as List?) ?? [])]
          },
      ],
    };

/// One question: its title, one or many answers, required or not, and its
/// options (label, emoji, description, roles, opt-in channels).
class _QuestionEditor extends StatefulWidget {
  const _QuestionEditor({required this.store, required this.settings, this.question});
  final GuildStore store;
  final Json settings;
  final Json? question;
  @override
  State<_QuestionEditor> createState() => _QuestionEditorState();
}

class _Opt {
  _Opt(Json o)
      : id = o['id'] as String? ?? '',
        label = TextEditingController(text: o['label'] as String? ?? ''),
        description = TextEditingController(text: o['description'] as String? ?? ''),
        emoji = TextEditingController(text: o['emoji'] as String? ?? ''),
        roles = {...((o['roles'] as List?) ?? []).cast<String>()},
        channels = {...((o['channels'] as List?) ?? []).cast<String>()};
  final String id;
  final TextEditingController label, description, emoji;
  final Set<String> roles, channels;

  Json toJson() => {
        'id': id,
        'label': label.text.trim(),
        if (description.text.trim().isNotEmpty) 'description': description.text.trim(),
        if (emoji.text.trim().isNotEmpty) 'emoji': emoji.text.trim(),
        'roles': roles.toList(),
        'channels': channels.toList(),
      };
}

class _QuestionEditorState extends State<_QuestionEditor> {
  late final title = TextEditingController(text: widget.question?['title'] as String? ?? '');
  late bool multiple = widget.question?['multiple'] == true;
  late bool required = widget.question?['required'] == true;
  late final options = [for (final o in ((widget.question?['options'] as List?) ?? []).cast<Json>()) _Opt(o)];

  @override
  void initState() {
    super.initState();
    if (options.isEmpty) options.add(_Opt({}));
  }

  bool get _valid => title.text.trim().isNotEmpty && options.isNotEmpty && options.every((o) => o.label.text.trim().isNotEmpty);

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final roles = ((widget.settings['roles'] as List?) ?? []).cast<Json>();
    final channels = ((widget.settings['channels'] as List?) ?? []).cast<Json>().where((c) => c['opt_in'] == true).toList();
    final maxOptions = (widget.settings['max_options'] as int?) ?? 50;
    return Scaffold(
      appBar: AppBar(
        title: FitTitle(widget.question == null ? _w('new') : _w('edit')),
        actions: [
          TextButton(
            onPressed: !_valid
                ? null
                : () => Navigator.pop(context, <String, dynamic>{
                      'id': widget.question?['id'] ?? '',
                      'title': title.text.trim(),
                      'multiple': multiple,
                      'required': required,
                      'options': [for (final o in options) o.toJson()],
                    }),
            child: Text(Pure.button('done')),
          ),
        ],
      ),
      body: ListView(padding: const EdgeInsets.fromLTRB(16, 12, 16, 32), children: [
        TextField(
          controller: title,
          maxLength: 100,
          decoration: InputDecoration(labelText: _w('question'), hintText: _w('question_hint'), counterText: ''),
          onChanged: (_) => setState(() {}),
        ),
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: Text(_w('multiple')),
          value: multiple,
          onChanged: (v) => setState(() => multiple = v),
        ),
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: Text(_w('required')),
          value: required,
          onChanged: (v) => setState(() => required = v),
        ),
        const SizedBox(height: 8),
        Text(Pure.serverLine('answers_heading', {'n': options.length}),
            style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        for (var i = 0; i < options.length; i++)
          Card(
            color: Palette.sidebar,
            margin: const EdgeInsets.only(top: 10),
            child: Padding(
              padding: const EdgeInsets.fromLTRB(12, 4, 4, 12),
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Row(children: [
                  Expanded(
                    child: TextField(
                      controller: options[i].label,
                      maxLength: 50,
                      decoration: InputDecoration(labelText: _w('answer'), counterText: ''),
                      onChanged: (_) => setState(() {}),
                    ),
                  ),
                  IconButton(
                    tooltip: _w('remove_answer'),
                    icon: const Icon(Icons.close_rounded),
                    onPressed: options.length == 1 ? null : () => setState(() => options.removeAt(i)),
                  ),
                ]),
                Padding(
                  padding: const EdgeInsets.only(right: 8),
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    const SizedBox(height: 6),
                    EmojiField(controller: options[i].emoji, store: store, label: _w('answer_emoji')),
                    const SizedBox(height: 6),
                    TextField(
                      controller: options[i].description,
                      maxLength: 100,
                      decoration: InputDecoration(labelText: _w('answer_description'), counterText: ''),
                    ),
                    const SizedBox(height: 10),
                    Text(_w('gives_roles'), style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w700, color: Palette.muted)),
                    const SizedBox(height: 4),
                    if (roles.isEmpty)
                      Text(_w('no_roles'),
                          style: TextStyle(fontSize: 12.5, color: Palette.muted))
                    else
                      Wrap(spacing: 6, runSpacing: 4, children: [
                        for (final r in roles)
                          FilterChip(
                            label: roleLabel(store, r),
                            selected: options[i].roles.contains(r['id']),
                            selectedColor: roleColor(r['color'])?.withValues(alpha: 0.35),
                            onSelected: (v) =>
                                setState(() => v ? options[i].roles.add(r['id'] as String) : options[i].roles.remove(r['id'])),
                          ),
                      ]),
                    const SizedBox(height: 10),
                    Text(_w('follows_channels'), style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w700, color: Palette.muted)),
                    const SizedBox(height: 4),
                    if (channels.isEmpty)
                      Text(_w('no_channels'), style: TextStyle(fontSize: 12.5, color: Palette.muted))
                    else
                      Wrap(spacing: 6, runSpacing: 4, children: [
                        for (final c in channels)
                          FilterChip(
                            avatar: const Icon(Icons.tag, size: 16),
                            label: EmojiText(c['name'] as String, store: store),
                            selected: options[i].channels.contains(c['id']),
                            onSelected: (v) =>
                                setState(() => v ? options[i].channels.add(c['id'] as String) : options[i].channels.remove(c['id'])),
                          ),
                      ]),
                  ]),
                ),
              ]),
            ),
          ),
        const SizedBox(height: 10),
        if (options.length < maxOptions)
          OutlinedButton.icon(
            onPressed: () => setState(() => options.add(_Opt({}))),
            icon: const Icon(Icons.add_rounded),
            label: Text(_w('add_answer')),
          ),
      ]),
    );
  }
}
