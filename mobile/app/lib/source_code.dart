// About › Source code. sigcord is AGPL-3.0: every copy we hand out has to
// offer its source, so About links to it.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart' show NativeFiles;

/// Where sigcord's source is published. Empty until the repository is
/// public, and About shows no link then. apps/desktop/src/about.rs holds
/// the same URL; its test checks the two match.
const sourceCodeUrl = '';

/// The licence line About shows, with or without a source link.
const licenceNotice = 'Free software under the GNU Affero General Public License, version 3.';

/// About's source-code row: opens [url] in the browser, or copies it when
/// nothing opens it. Nothing while [url] is empty.
List<Widget> sourceCodeRows(String url) => [
      if (url.isNotEmpty)
        Builder(
          builder: (context) => ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.code_rounded),
            title: const Text('Source code'),
            subtitle: Text(url),
            onTap: () async {
              if (await NativeFiles.openUrl(url)) return;
              await Clipboard.setData(ClipboardData(text: url));
              if (context.mounted) {
                ScaffoldMessenger.maybeOf(context)?.showSnackBar(const SnackBar(content: Text('Link copied')));
              }
            },
          ),
        ),
    ];
