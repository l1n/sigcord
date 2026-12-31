---
title: Privacy policy
permalink: /privacy/
---
{% comment %}
The published policy, on GitHub Pages at <pages url>/privacy/ (the URL for
Google Play's listing). docs/_config.yml sets the contact address and the
effective date; the source link comes from GitHub itself. Google Play's
Data safety form must agree with this page: change both together
(docs/release/google-play.md, Data safety form).
{% endcomment %}
{% capture contact %}{% if site.contact_email and site.contact_email != "" %}[{{ site.contact_email }}](mailto:{{ site.contact_email }}){% else %}an issue in [sigcord's repository]({{ site.github.issues_url }}){% endif %}{% endcapture %}

# sigcord privacy policy

*Effective {{ site.privacy_effective | default: "on publication" }}.*

sigcord is an independent, open-source app (AGPL-3.0, source at
<{{ site.github.repository_url }}>) that turns Signal groups into servers
with channels, roles and threads, on Android, iOS and the desktop. Its
developers run no servers and collect nothing about you. This page says
what sigcord does with your information, and the few optional features
that talk to services other than Signal.

sigcord is not made or endorsed by Signal Messenger LLC or the Signal
Technology Foundation.

## How sigcord works

sigcord doesn't create an account. It links to your existing Signal
account as another device, as Signal Desktop does. Your messages, media,
calls, reactions, profile and shared locations travel through Signal's
service, end-to-end encrypted with Signal's protocol: neither Signal nor
we can read them. Signal's own privacy policy covers its service:
<https://signal.org/legal/>.

## What stays on your device

Your servers, messages, settings, attachments and the app's debug log are
kept in sigcord's private storage on your device. Backups you make in
Settings are encrypted with a recovery key that only you are shown; you
choose where to keep them. We never see any of this.

## What we receive

Nothing, unless you send it to us. In Settings › Debug log you can share
the app's log, or send it to the developer as an end-to-end encrypted
Signal message, after confirming each time. The log is scrubbed before it
is written: it holds ids, counts and errors, not names, phone numbers or
message text. Its header has the app's version, the operating system and
its version, and the device model. We use a log only to fix the problem it
shows and delete it when we're done, or sooner if you ask ({{ contact }}).

There are no ads, no analytics, no crash-reporting services and no
advertising identifiers in sigcord.

## Optional features that contact other services

These are off until you use them, and each talks to that service
directly, which sees your device's IP address and what's described:

* **GIF search**, only if you add your own GIPHY API key: your search
  terms go to GIPHY (<https://giphy.com/privacy>).
* **Friend map**, only once you turn it on: map tiles come from
  OpenFreeMap (<https://openfreemap.org>), which sees which areas of the
  map are loaded. Your location goes only to the friends you choose,
  end-to-end encrypted through Signal, for the time you choose.
  With it go your battery level and, if they see your precise location,
  your speed and heading.
* **Weather on the friend map**, only if you turn it on for a friend: a
  point near you, rounded to about 10 km, goes to Open-Meteo
  (<https://open-meteo.com>) about every half hour, and when you move.
* **Link previews**: when you send a link, sigcord fetches that page to
  show a preview, as Signal does, so that website sees the request.

**What you're listening to** goes to no service: on Android, if you turn
it on for a friend who sees your precise location, sigcord sends them the
title and artist of what your music app is playing, end-to-end encrypted
through Signal.

sigcord installed from outside an app store also joins an "updates" group
in Signal, to receive new versions; the versions from Google Play, the App
Store and TestFlight don't.

## Permissions

* **Camera and microphone**: video and voice calls, and voice messages,
  only when you use them.
* **Location**: the friend map, only when you turn it on and share with
  someone or start On My Way. Even when the app is closed or not in use
  only if you allow it ("Allow all the time"), while sharing, with a
  "Sharing your location" notification showing.
* **Notifications**: new messages and calls.
* **Notification access** (Android), only if you share what you're
  listening to: it's how Android lets an app see what's playing. sigcord
  uses it for that alone, and doesn't read your notifications.
* **Running in the background** ("Stay connected", on Android): keeps the
  encrypted connection to Signal so messages and calls arrive; you can
  turn it off.

## Children

sigcord is not directed at children under 13, and Signal requires its
users to meet a minimum age in their country.

## Leaving and deleting your data

Remove sigcord from your Signal account on your phone (Signal › Settings
› Linked devices), then uninstall sigcord: that deletes everything it kept
on your device. Messages you sent stay with the people you sent them to,
as with any messaging app. To have a debug log you sent us deleted,
contact us ({{ contact }}).

## Changes

We'll post any change to this policy at this address, with a new
effective date. Its history is in sigcord's repository.

## Contact

{{ contact }}
