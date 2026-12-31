// Who wrote a message and when, over it (messages.dart).

import 'package:flutter/widgets.dart';

/// [who] and [when] on one line. In large text [when] goes under [who]:
/// beside it, an older message's date took the whole line and the name was
/// gone.
class MessageHeading extends StatelessWidget {
  const MessageHeading({super.key, required this.who, required this.when});
  final List<Widget> who, when;

  @override
  Widget build(BuildContext context) => MediaQuery.textScalerOf(context).scale(10) < 14
      ? Row(mainAxisSize: MainAxisSize.min, children: [...who, const SizedBox(width: 8), ...when])
      : Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(mainAxisSize: MainAxisSize.min, children: who),
          Wrap(crossAxisAlignment: WrapCrossAlignment.center, children: when),
        ]);
}
