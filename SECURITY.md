# Security

sigcord handles people's Signal accounts and messages, so we take reports
seriously and would rather hear about a problem twice than not at all.

## Reporting a vulnerability

Please report it privately, through this repository's **Security** tab ›
**Report a vulnerability** (GitHub's private vulnerability reporting), not
in a public issue, pull request or discussion. Include what you found,
the version or commit, and the steps or a proof of concept, if you have
one.

We'll acknowledge it within a week, keep you posted while we fix it, and
credit you when the fix is out, unless you'd rather we didn't. sigcord is a
small volunteer project: there is no bug bounty.

## What's in scope

sigcord's own code in this repository: the core (`crates/`), the desktop
app (`apps/desktop`), the mobile app (`mobile/`), and our patch to RingRTC
(`third_party/ringrtc/sigcord.patch`). For example:

* anything that leaks message contents, keys, contacts or locations off
  the device, or to someone who isn't in the group;
* a member getting round a server's roles and permissions (see
  `docs/design/trust-model.md`), for instance a forged or replayed server
  snapshot that clients accept;
* the update channel accepting a build its publisher didn't sign;
* the debug log keeping something its scrubber should remove.

Each channel is an ordinary Signal group underneath: Signal's own rules
for group admins and members still apply there, and people on the official
Signal app see that group as Signal shows it. That's by design (see
`DESIGN.md`), not a vulnerability.

## Upstream projects

Problems in Signal's service or apps, libsignal, RingRTC or presage belong
with those projects. For Signal's own code, follow Signal's security
policy (security@signal.org). If you're not sure where something belongs,
report it here and we'll pass it on.
