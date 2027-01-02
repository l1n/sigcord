// A page's title where it may be longer than its bar: in another language,
// or with large text. It's drawn smaller, where a cut would take its end.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

class FitTitle extends StatelessWidget {
  const FitTitle(this.text, {super.key, this.style});
  final String text;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) =>
      FittedBox(fit: BoxFit.scaleDown, alignment: AlignmentDirectional.centerStart, child: Text(text, maxLines: 1, style: style));
}
