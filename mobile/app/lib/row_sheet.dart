// A sheet of rows (a chat's, a channel's or a thread's menu): as tall as
// they are, and it scrolls when that's more than the phone has. A plain
// sheet ends at 9/16 of the screen, and what a Column put past that was cut
// off and took no taps: with an admin's rows or large text, the last ones.
// Every menu opens through here; sheets_fit_test.dart holds them to it.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

/// [rows], given the sheet's own context to close it by.
Future<T?> showRows<T>(BuildContext context, List<Widget> Function(BuildContext sheet) rows, {Color? color}) => showModalBottomSheet<T>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      backgroundColor: color,
      builder: (ctx) => SafeArea(
        child: ConstrainedBox(
          // Some of the screen stays above it, to tap it away: once it
          // scrolls, a drag down no longer closes it.
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.85),
          child: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: rows(ctx)),
          ),
        ),
      ),
    );
