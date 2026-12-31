"""What the stores' pictures say: two to six words each, true of the
released app, never "Signal" (docs/release/play-listing/README.md, The
name). In the stores' order; the first three say what sigcord is."""

from people import CORAL, CREAM, INK, YELLOW

# name: caption's lines, the board, the ink on it, who looks over the phone
PICTURES = {
    "1-place": (["More than", "a group chat"], CORAL, INK, "Marge"),
    "2-chat": (["Show, tell", "and react"], YELLOW, INK, "Kevin"),
    "3-voice": (["Drop in,", "say hello"], "#3D2C5E", CREAM, "Juno"),
    "4-roles": (["Your rules,", "your roles"], "#8ECDB4", INK, "Oskar"),
    "5-map": (["A map just", "for friends"], "#A9D8EA", INK, "Priya"),
    "6-events": (["Get everyone", "together"], CORAL, INK, "Femi"),
    "7-looks": (["Make it", "yours"], CREAM, INK, "Wen"),
    "8-private": (["End-to-end", "encrypted"], INK, YELLOW, "Gus"),
}
BANNER = ["More than", "a group chat"]
# The looks in 7-looks from the top, each down to the message with these words
# on a phone of either store (mobile/app/listing/shots.dart draws them).
LOOKS = [("dark-aqua", {"play": "slugs. bring a torch", "iphone": "what does it look like"}), ("light-evening", {})]
