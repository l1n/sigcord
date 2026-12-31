// "My profile": our own Signal profile (name, About, its emoji, photo), as
// Discord's profile settings. Core checks Signal's rules and readies the
// photo (guild-ffi's my_profile.rs): cropped square, at most 640 px, saved
// again as JPEG without metadata. This is the form, and the photo's crop.

import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart' show NativeFiles;
import 'own_username.dart';
import 'pictures.dart';
import 'pure.dart';
import 'store.dart' show GuildStore, Json;
import 'system_bars.dart' show BehindBars;
import 'theme.dart';

/// Core's JSON API, as `guild.call` (tests pass a fake).
typedef CoreCall = Future<dynamic> Function(String method, [Map<String, dynamic> params]);

/// Signal's limits, in characters as people see them (Flutter's counter
/// counts the same way). Core checks them, and the byte limits, again.
int get nameMax => Pure.limits['profile_name'] as int;
int get aboutMax => Pure.limits['profile_about'] as int;

Future<void> showMyProfile(BuildContext context, GuildStore store) => Navigator.of(context).push(MaterialPageRoute(
      builder: (_) => MyProfileScreen(
        call: store.guild.call,
        me: store.me,
        changes: store.guild.changes,
        say: store.showNotice,
        onSaved: () => store.showNotice('Profile saved. Your phone and other devices will update too.'),
      ),
    ));

/// The square a crop view shows, as core takes it: `x` and `y` are its left
/// and top as shares of the picture's width and height, `size` its side as
/// a share of the shorter side. The picture is drawn to cover a [viewport]
/// square (its shorter side fits), then zoomed by [scale] and moved by
/// ([tx], [ty]): an InteractiveViewer's transform.
Map<String, double> cropOf({
  required int width,
  required int height,
  required double viewport,
  required double scale,
  required double tx,
  required double ty,
}) {
  final short = math.min(width, height).toDouble();
  final s0 = viewport / short;
  final size = (1 / scale).clamp(0.05, 1.0).toDouble();
  final roomX = math.max(0.0, 1 - size * short / width);
  final roomY = math.max(0.0, 1 - size * short / height);
  return {
    'x': (-tx / (scale * s0 * width)).clamp(0.0, roomX).toDouble(),
    'y': (-ty / (scale * s0 * height)).clamp(0.0, roomY).toDouble(),
    'size': size,
  };
}

/// Choose the square of a picked picture: drag to move, pinch to zoom. The
/// circle is how Signal shows a profile photo ([round]; a sticker's square
/// is outlined instead). Pops the crop, or null.
class PhotoCropScreen extends StatefulWidget {
  const PhotoCropScreen({
    super.key,
    required this.preview,
    required this.width,
    required this.height,
    this.round = true,
    this.title = 'Move and scale',
    this.use = 'Use photo',
  });

  /// The whole picture, the right way up (core's `photo_open`).
  final Uint8List preview;
  final int width;
  final int height;
  final bool round;
  final String title;
  final String use;

  @override
  State<PhotoCropScreen> createState() => _PhotoCropScreenState();
}

class _PhotoCropScreenState extends State<PhotoCropScreen> {
  final view = TransformationController();
  double viewport = 0;

  @override
  void dispose() {
    view.dispose();
    super.dispose();
  }

  /// The picture's size when it just covers the square.
  Size _covering(double side) {
    final s0 = side / math.min(widget.width, widget.height);
    return Size(widget.width * s0, widget.height * s0);
  }

  void _use() {
    final m = view.value;
    final t = m.getTranslation();
    Navigator.pop(
      context,
      cropOf(width: widget.width, height: widget.height, viewport: viewport, scale: m.getMaxScaleOnAxis(), tx: t.x, ty: t.y),
    );
  }

  @override
  Widget build(BuildContext context) {
    return BehindBars(color: Colors.black, child: Scaffold(
      backgroundColor: Colors.black,
      appBar: AppBar(
        backgroundColor: Colors.black,
        title: Text(widget.title),
        actions: [TextButton(onPressed: viewport > 0 ? _use : null, child: Text(widget.use))],
      ),
      body: LayoutBuilder(builder: (context, box) {
        final side = math.max(80.0, math.min(box.maxWidth, box.maxHeight) - 32);
        if (side != viewport) {
          // Start centred, zoomed out.
          final c = _covering(side);
          view.value = Matrix4.translationValues(-(c.width - side) / 2, -(c.height - side) / 2, 0);
          if (viewport == 0) WidgetsBinding.instance.addPostFrameCallback((_) => mounted ? setState(() {}) : null);
          viewport = side;
        }
        final c = _covering(side);
        return Center(
          child: SizedBox.square(
            dimension: side,
            child: Stack(children: [
              ClipRect(
                child: InteractiveViewer(
                  transformationController: view,
                  constrained: false,
                  minScale: 1,
                  maxScale: 4,
                  child: SizedBox(width: c.width, height: c.height, child: Image.memory(widget.preview, fit: BoxFit.fill)),
                ),
              ),
              IgnorePointer(
                child: Container(
                  decoration: BoxDecoration(shape: widget.round ? BoxShape.circle : BoxShape.rectangle, border: Border.all(color: Colors.white, width: 2)),
                ),
              ),
            ]),
          ),
        );
      }),
    ));
  }
}

class MyProfileScreen extends StatefulWidget {
  const MyProfileScreen({super.key, required this.call, required this.me, this.changes = const Stream.empty(), this.say, this.onSaved, this.pickPhoto});
  final CoreCall call;

  /// Core's changes, for the username under the form (own_username.dart).
  final Stream<Map<String, dynamic>> changes;

  /// Says that something was copied, where the system doesn't.
  final void Function(String)? say;

  /// Our ACI (for our current photo).
  final String me;
  final VoidCallback? onSaved;

  /// The system photo picker; tests pass their own. Returns a path.
  final Future<String?> Function()? pickPhoto;

  @override
  State<MyProfileScreen> createState() => _MyProfileScreenState();
}

class _MyProfileScreenState extends State<MyProfileScreen> {
  final given = TextEditingController();
  final family = TextEditingController();
  final about = TextEditingController();
  final emoji = TextEditingController();
  bool loaded = false;
  bool busy = false;
  String? error;
  Uint8List? currentPhoto;

  /// The photo change: "keep", "remove" or "set" (with [photoPath] and
  /// [crop]); [newPhoto] is what Signal would get.
  String photo = 'keep';
  String? photoPath;
  Map<String, double>? crop;
  Uint8List? newPhoto;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    for (final c in [given, family, about, emoji]) {
      c.dispose();
    }
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final p = await widget.call('my_profile') as Json;
      given.text = p['given_name'] as String? ?? '';
      family.text = p['family_name'] as String? ?? '';
      about.text = p['about'] as String? ?? '';
      emoji.text = p['about_emoji'] as String? ?? '';
      if (p['has_avatar'] == true) {
        final b = await widget.call('avatar', {'member': widget.me}) as String?;
        currentPhoto = b == null ? null : base64Decode(b);
      }
      if (mounted) setState(() => loaded = true);
    } catch (e) {
      if (mounted) setState(() => error = 'Couldn’t load your profile: $e');
    }
  }

  Future<void> _pick() async {
    final String? path;
    try {
      path = await (widget.pickPhoto ?? () async => (await NativeFiles.pick(images: true))?.path)();
    } catch (e) {
      if (mounted) setState(() => error = '$e');
      return;
    }
    if (path == null || !mounted) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final src = await widget.call('photo_open', {'path': path}) as Json;
      if (!mounted) return;
      final picked = await Navigator.of(context).push<Map<String, double>>(MaterialPageRoute(
        builder: (_) => PhotoCropScreen(
          preview: base64Decode(src['preview'] as String),
          width: src['width'] as int,
          height: src['height'] as int,
        ),
      ));
      if (picked == null) return;
      final out = await widget.call('photo_prepare', {'path': path, 'crop': picked}) as String;
      if (!mounted) return;
      setState(() {
        photo = 'set';
        photoPath = path;
        crop = picked;
        newPhoto = base64Decode(out);
      });
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  void _remove() => setState(() {
        photo = currentPhoto == null ? 'keep' : 'remove';
        photoPath = null;
        crop = null;
        newPhoto = null;
      });

  Future<void> _save() async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await widget.call('set_my_profile', {
        'given_name': given.text,
        'family_name': family.text,
        'about': about.text,
        'about_emoji': emoji.text,
        'photo': {'kind': photo, if (photo == 'set') 'path': photoPath, if (photo == 'set') 'crop': crop},
      });
      widget.onSaved?.call();
      if (mounted) Navigator.of(context).maybePop();
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final shown = photo == 'set' ? newPhoto : (photo == 'remove' ? null : currentPhoto);
    final name = given.text.trim();
    final hasPhoto = shown != null;
    final ready = loaded && !busy;
    return Scaffold(
      appBar: AppBar(
        title: const Text('My profile'),
        actions: [TextButton(onPressed: ready && name.isNotEmpty ? _save : null, child: const Text('Save'))],
      ),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        Center(
          child: CircleAvatar(
            radius: 48,
            backgroundColor: avatarColor(widget.me),
            backgroundImage: shown == null ? null : filling(MemoryImage(shown), 96, context),
            child: shown != null
                ? null
                : Text(name.isEmpty ? '?' : name.characters.first.toUpperCase(),
                    style: const TextStyle(color: Colors.white, fontSize: 40, fontWeight: FontWeight.w700)),
          ),
        ),
        const SizedBox(height: 8),
        Row(mainAxisAlignment: MainAxisAlignment.center, children: [
          TextButton.icon(
            onPressed: ready ? _pick : null,
            icon: const Icon(Icons.photo_outlined),
            label: Text(hasPhoto ? 'Change photo' : 'Add photo'),
          ),
          if (hasPhoto)
            TextButton(
              onPressed: ready ? _remove : null,
              child: Text('Remove photo', style: TextStyle(color: Palette.danger)),
            ),
        ]),
        Text(
          photo == 'remove'
              ? 'The photo will be removed when you save.'
              : 'Your photo is cropped square and saved again at most 640 px, so location and camera details in the file aren’t sent.',
          textAlign: TextAlign.center,
          style: TextStyle(fontSize: 12, color: Palette.muted),
        ),
        const SizedBox(height: 16),
        TextField(
          controller: given,
          enabled: loaded,
          maxLength: nameMax,
          textCapitalization: TextCapitalization.words,
          decoration: const InputDecoration(labelText: 'First name (required)'),
          onChanged: (_) => setState(() {}),
        ),
        TextField(
          controller: family,
          enabled: loaded,
          maxLength: nameMax,
          textCapitalization: TextCapitalization.words,
          decoration: const InputDecoration(labelText: 'Last name (optional)'),
        ),
        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          SizedBox(
            width: 64,
            child: TextField(
              controller: emoji,
              enabled: loaded,
              textAlign: TextAlign.center,
              decoration: const InputDecoration(labelText: 'Emoji', hintText: '🙂'),
            ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: TextField(
              controller: about,
              enabled: loaded,
              maxLength: aboutMax,
              decoration: const InputDecoration(labelText: 'About'),
            ),
          ),
        ]),
        if (error != null)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Text(error!, style: TextStyle(color: Palette.danger)),
          ),
        if (!loaded && error == null) const Padding(padding: EdgeInsets.only(top: 16), child: Center(child: CircularProgressIndicator())),
        const SizedBox(height: 16),
        Text(
          'Everyone you chat with on Signal sees your profile, in these apps and in Signal’s. '
          'Your phone and other linked devices are told to update.',
          style: TextStyle(fontSize: 12, color: Palette.muted),
        ),
        OwnUsername(
          // Kept as the spinner above goes, not read again.
          key: const ValueKey('own-username'),
          call: widget.call,
          changes: widget.changes,
          builder: (_, view) => Padding(
            padding: const EdgeInsets.only(top: 24, bottom: 16),
            child: OwnUsernameSection(view: view, say: widget.say ?? (_) {}),
          ),
        ),
      ]),
    );
  }
}
