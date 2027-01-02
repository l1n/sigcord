// About › Source code. sigcord is AGPL-3.0: every copy we hand out has to
// offer its source, so About links to it.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart' show NativeFiles;
import 'copied.dart';
import 'pure.dart';

/// Where sigcord's source is published. Empty:
/// About shows no link then. apps/desktop/src/about.rs holds
/// the same URL; its test checks the two match.
const sourceCodeUrl = 'https://github.com/l1n/sigcord';

/// The licence line About shows, with or without a source link.
String get licenceNotice => Pure.independence['licence'] as String;

/// About's source-code row: opens [url] in the browser, or copies it when
/// nothing opens it. Nothing while [url] is empty.
List<Widget> sourceCodeRows(String url) => [
      if (url.isNotEmpty)
        Builder(
          builder: (context) => ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.code_rounded),
            title: Text(Pure.independence['source'] as String),
            subtitle: Text(url),
            onTap: () async {
              if (await NativeFiles.openUrl(url)) return;
              // Said where the system doesn't say it (copied.dart).
              await copyText(url, Pure.independence['link_copied'] as String, (words) {
                if (context.mounted) ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text(words)));
              }, what: Copying.link);
            },
          ),
        ),
    ];
