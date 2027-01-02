// The story composer, as Signal's: a text story typed on its card (one of
// Signal's five styles, a text colour, the text's background None /
// Background / Inverse, one of the eight backgrounds core lists), or a
// photo or video from the phone (a photo takes a caption; a video none,
// and at most 30 seconds), then who sees it: My Story and the groups
// we're in (core's `story_destinations`). Core sends it (`story_post`).

import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../attachments.dart';
import '../fit_title.dart';
import '../pictures.dart';
import '../player.dart' show Videos;
import '../pure.dart';
import '../store.dart';
import '../system_bars.dart' show BehindBars;
import '../theme.dart';
import 'stories_model.dart';
import 'story_card.dart';

/// The composer's choices and words, from Pure.storyComposeWords: Signal's
/// styles, the text colours, the longest text, what it says.
Map<String, dynamic> get _w => Pure.storyComposeWords;
List<Json> get _styles => (_w['styles'] as List).cast<Json>();
List<int> get _colors => (_w['colors'] as List).cast<int>();

/// The text background: none; white behind the colour (dark text if the
/// colour is light); or the colour behind white (black on a light colour).
/// Its colours and its name are asked of core (Pure.storyTextColors,
/// storyComposeWords), by name.
enum TextBg { none, background, inverse }

/// Open the composer; true once a story went.
Future<bool> addStory(BuildContext context, GuildStore store) async {
  final sent = await Navigator.of(context).push<bool>(MaterialPageRoute(builder: (_) => StoryComposer(store: store)));
  return sent == true;
}

class StoryComposer extends StatefulWidget {
  const StoryComposer({super.key, required this.store});
  final GuildStore store;

  @override
  State<StoryComposer> createState() => StoryComposerState();
}

class StoryComposerState extends State<StoryComposer> {
  late final StoriesModel model = StoriesModel.of(widget.store);
  final text = TextEditingController();
  final caption = TextEditingController();
  List<Json> backgrounds = const [];
  List<Json> destinations = const [];
  int style = 0, bg = 0, color = 0;
  TextBg textBg = TextBg.none;
  PickedFile? file;
  Duration? videoLength;
  bool choosing = false, sending = false;
  final to = <String>{};

  @override
  void initState() {
    super.initState();
    () async {
      try {
        final b = await model.call('story_backgrounds');
        final d = await model.call('story_destinations');
        if (!mounted) return;
        setState(() {
          backgrounds = [for (final m in (b as List)) (m as Map).cast<String, dynamic>()];
          destinations = [for (final m in (d as List)) (m as Map).cast<String, dynamic>()];
          if (destinations.isNotEmpty) to.add(destinations.first['id'] as String);
        });
      } catch (e) {
        debugPrint('story composer: $e');
      }
    }();
  }

  @override
  void dispose() {
    text.dispose();
    caption.dispose();
    super.dispose();
  }

  bool get video => file?.mime.startsWith('video/') == true;
  bool get tooLong => video && Pure.storyVideo(videoLength ?? Duration.zero).tooLong;
  bool get ready => !sending && to.isNotEmpty && !tooLong && (file != null || text.text.trim().isNotEmpty);

  /// The draft as core takes it.
  Json draft() {
    if (file != null) return {'kind': 'file', 'path': file!.path, 'caption': video ? '' : caption.text.trim()};
    final (text: fg, :fill) = Pure.storyTextColors(textBg.name, _colors[color]);
    return {
      'kind': 'text',
      'text': text.text.characters.take(_w['max_text'] as int).toString(),
      'style': _styles[style]['style'],
      'color': fg,
      if (fill != null) 'text_background': fill,
      'background': backgrounds.isEmpty ? {'kind': 'color', 'color': 0xFF688BD4} : backgrounds[bg],
    };
  }

  Future<void> _choose() async {
    setState(() => choosing = true);
    try {
      final f = await NativeFiles.pick(media: true);
      if (f == null || !mounted) return;
      if (!f.mime.startsWith('image/') && !f.mime.startsWith('video/')) {
        _say(Pure.chat('stories', 'kinds'));
        return;
      }
      setState(() {
        file = f;
        videoLength = null;
      });
      if (f.mime.startsWith('video/')) {
        final i = await Videos.info(f.path);
        if (mounted) setState(() => videoLength = i?.length);
      }
    } catch (e) {
      _say('$e');
    } finally {
      if (mounted) setState(() => choosing = false);
    }
  }

  void _say(String s) => ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text(s), backgroundColor: Palette.input));

  Future<void> send() async {
    if (!ready) return;
    setState(() => sending = true);
    try {
      await model.call('story_post', {'draft': draft(), 'to': to.toList()});
      await model.load();
      if (mounted) Navigator.of(context).pop(true);
    } catch (e) {
      if (mounted) {
        setState(() => sending = false);
        _say(Pure.chatLine('story_not_sent', {'why': '$e'}));
      }
    }
  }

  @override
  Widget build(BuildContext context) => BehindBars(color: Colors.black, child: Scaffold(
        backgroundColor: Colors.black,
        appBar: AppBar(
          backgroundColor: Colors.black,
          foregroundColor: Colors.white,
          title: FitTitle(Pure.chat('stories', 'new')),
          actions: [
            IconButton(
              key: const ValueKey('story-pick-file'),
              tooltip: Pure.chat('stories', 'file'),
              icon: choosing ? const SizedBox(width: 20, height: 20, child: CircularProgressIndicator(strokeWidth: 2)) : const Icon(Icons.photo_library_outlined),
              onPressed: choosing ? null : _choose,
            ),
            if (file != null)
              IconButton(
                key: const ValueKey('story-text-mode'),
                tooltip: Pure.chat('stories', 'text'),
                icon: const Icon(Icons.text_fields_rounded),
                onPressed: () => setState(() => file = null),
              ),
          ],
        ),
        body: SafeArea(
          child: Column(children: [
            Expanded(child: Padding(padding: const EdgeInsets.all(8), child: Center(child: file == null ? _card() : _file()))),
            if (file == null) _tools(),
            _audience(),
          ]),
        ),
      ));

  /// The text card, typed on.
  Widget _card() {
    final (text: fg, :fill) = Pure.storyTextColors(textBg.name, _colors[color]);
    return ListenableBuilder(
      listenable: text,
      builder: (context, _) => StoryCard(
        key: const ValueKey('story-compose-card'),
        background: backgrounds.isEmpty ? null : backgrounds[bg],
        layout: Pure.storyTextLayout({'text': text.text, 'style': _styles[style]['style'], 'color': fg, if (fill != null) 'text_background': fill}),
        editor: (st, align) => TextField(
          key: const ValueKey('story-compose-text'),
          controller: text,
          maxLength: _w['max_text'] as int,
          maxLines: null,
          textCapitalization: TextCapitalization.sentences,
          textAlign: align,
          style: st,
          cursorColor: st.color,
          decoration: InputDecoration(
            isCollapsed: true,
            // On the story's own colour, as it will be.
            filled: false,
            border: InputBorder.none,
            enabledBorder: InputBorder.none,
            focusedBorder: InputBorder.none,
            // Core's count, as the text nears its end.
            counterText: Pure.storyTextCount(text.text.characters.length) ?? '',
            counterStyle: st.copyWith(fontSize: 12, color: st.color?.withValues(alpha: 0.8)),
            hintText: _w['text_hint'] as String,
            hintStyle: st.copyWith(color: st.color?.withValues(alpha: 0.6)),
          ),
          onChanged: (_) => setState(() {}),
        ),
      ),
    );
  }

  Widget _file() {
    final f = file!;
    final Widget picture = video
        ? Column(mainAxisSize: MainAxisSize.min, children: [
            const Icon(Icons.movie_outlined, color: Colors.white70, size: 64),
            const SizedBox(height: 8),
            // Its kind and length ("Video · 0:04"), never its name: Android's
            // photo picker hands over a copy named by its media id. Core's
            // words, the computer's too.
            Text(Pure.storyFileLabel(video: true, length: videoLength),
                key: const ValueKey('story-file-label'), style: const TextStyle(color: Colors.white)),
            if (tooLong)
              Padding(padding: const EdgeInsets.only(top: 8), child: Text(_w['too_long'] as String, style: const TextStyle(color: Colors.redAccent))),
            Padding(padding: const EdgeInsets.only(top: 8), child: Text(_w['video_note'] as String, style: const TextStyle(color: Colors.white54))),
          ])
        : Image(image: within(FileImage(File(f.path)), MediaQuery.sizeOf(context), context), fit: BoxFit.contain, errorBuilder: (_, __, ___) => const Icon(Icons.broken_image_outlined, color: Colors.white54, size: 48));
    return Column(children: [
      Expanded(child: Center(child: picture)),
      if (!video)
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: TextField(
            key: const ValueKey('story-caption'),
            controller: caption,
            minLines: 1,
            maxLines: 4,
            textCapitalization: TextCapitalization.sentences,
            style: const TextStyle(color: Colors.white),
            decoration: InputDecoration(
              hintText: _w['caption_hint'] as String,
              hintStyle: const TextStyle(color: Colors.white60),
              filled: true,
              fillColor: const Color(0x33FFFFFF),
              isDense: true,
              border: OutlineInputBorder(borderRadius: BorderRadius.circular(24), borderSide: BorderSide.none),
            ),
          ),
        ),
    ]);
  }

  /// Style, text background, colour and background.
  Widget _tools() => Padding(
        padding: const EdgeInsets.fromLTRB(8, 0, 8, 4),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          // Longer words take a line each.
          SizedBox(width: double.infinity, child: Wrap(children: [
            TextButton(
              key: const ValueKey('story-style'),
              style: TextButton.styleFrom(foregroundColor: Colors.white),
              onPressed: () => setState(() => style = (style + 1) % _styles.length),
              child: Text(Pure.facts(['Aa', _styles[style]['label'] as String])),
            ),
            TextButton(
              key: const ValueKey('story-text-bg'),
              style: TextButton.styleFrom(foregroundColor: Colors.white),
              onPressed: () => setState(() => textBg = TextBg.values[(textBg.index + 1) % TextBg.values.length]),
              child: Text(Pure.chatLine('story_text_background', {'now': (_w['text_bgs'] as List).cast<Json>().firstWhere((b) => b['mode'] == textBg.name)['label']})),
            ),
          ])),
          SizedBox(
            height: 36,
            child: ListView(scrollDirection: Axis.horizontal, children: [
              for (final (i, c) in _colors.indexed)
                Semantics(button: true, selected: i == color, label: Pure.spokenColor(c), child: GestureDetector(
                  key: ValueKey('story-color-$i'),
                  onTap: () => setState(() => color = i),
                  child: Container(
                    width: 28,
                    height: 28,
                    margin: const EdgeInsets.all(4),
                    decoration: BoxDecoration(color: Color(c), shape: BoxShape.circle, border: Border.all(color: i == color ? Palette.accent : Colors.white38, width: 2)),
                  ),
                )),
              const SizedBox(width: 12),
              for (final (i, b) in backgrounds.indexed)
                Semantics(button: true, selected: i == bg, label: Pure.spokenDoes('background', '${i + 1}'), child: GestureDetector(
                  key: ValueKey('story-bg-$i'),
                  onTap: () => setState(() => bg = i),
                  child: Container(
                    width: 28,
                    height: 28,
                    margin: const EdgeInsets.all(4),
                    decoration: storyBackground(b).copyWith(shape: BoxShape.circle, border: Border.all(color: i == bg ? Colors.white : Colors.white24, width: 2)),
                  ),
                )),
            ]),
          ),
        ]),
      );

  /// Who sees it, and Send.
  Widget _audience() => Container(
        color: Palette.sidebar,
        padding: const EdgeInsets.fromLTRB(8, 4, 8, 4),
        child: Row(children: [
          Expanded(
            child: SizedBox(
              height: 20 + 20 * MediaQuery.textScalerOf(context).scale(14) / 14,
              child: ListView(scrollDirection: Axis.horizontal, children: [
                for (final d in destinations)
                  Padding(
                    padding: const EdgeInsets.only(right: 6),
                    child: FilterChip(
                      key: ValueKey('story-to-${d['name']}'),
                      label: Text(d['name'] as String? ?? ''),
                      selected: to.contains(d['id']),
                      onSelected: (on) => setState(() => on ? to.add(d['id'] as String) : to.remove(d['id'])),
                    ),
                  ),
              ]),
            ),
          ),
          ListenableBuilder(
            listenable: Listenable.merge([text, caption]),
            builder: (context, _) => IconButton.filled(
              key: const ValueKey('story-send'),
              tooltip: Pure.chat('stories', 'send'),
              onPressed: ready ? send : null,
              icon: sending ? const SizedBox(width: 20, height: 20, child: CircularProgressIndicator(strokeWidth: 2)) : const Icon(Icons.send_rounded),
            ),
          ),
        ]),
      );
}
