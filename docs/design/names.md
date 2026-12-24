## Names of people we've just met (guild-presage `names.rs`, `engine/names.rs`)

Signal gives someone's name only to those who have their profile key, so it
always comes after they do. The key comes with their first message, or with
a group they're in (or ask to join). Until there's a name they're
"User ab12cd".

**From a first message.** presage takes the key from the message, fetches the
profile in the background and saves the contact, seconds after the message
was handed to us. It told nobody: the name showed after the next restart,
reconnect or sync from the phone. Our presage says so now
(`Manager::contact_saved`, `third_party/presage/SIGCORD-PATCH.md`), and
guild-presage passes on the contact, and `ProfileChanged`: their photo and
About can be fetched, whatever was said before we had the key.

**From a group.** Members and people asking to join are looked up as the
group changes, not only when a connection starts. Each person is asked about
once per profile key:

- Signal has no such profile (404): not asked again this run. A start with
  many groups has hundreds of these.
- The lookup failed on the way: again after a minute, 5, 30 and two hours,
  and at once on the next connection (a failure is nearly always the
  connection's). After the last, when they write, their group changes or
  the phone syncs.
- No key yet: nothing is asked, so nothing is remembered either
  (`profile_misses.rs`). The key may come any moment.

**A new profile key** (Signal makes one when someone blocks a person) used to
replace the whole contact by the new profile. That lost their phone number,
which is what makes them someone from our address book, so their chat became
a message request again; and their name in our address book, until the next
sync. Now only the key changes, and the name if it was the profile's. (The
safety number's check was never lost: presage keeps it in a table of its
own, which a contact saved without one leaves alone.) And the first message
in a *group* gave the 1:1 chat the group's disappearing messages timer; it
gives none now.

**A new profile name** is announced to nobody on Signal; its apps see it when
they fetch the profile again. So do we: a person shown anywhere has their
profile fetched again after a day, and a new name in it becomes theirs,
unless we call them something else. The phone's own fetches reach us too,
through the storage service.

**What hears of a name.** Core tells of `Members` for Home and every server:
their lists, and the open chat with them (header, banner, messages, quotes),
are read again on every app. A notification that's up is put right in place,
without alerting again (`Notification::renamed`, `Shown::quiet`). A contact
told again unchanged, as every sync does, says nothing; and one told without
a name keeps the name we found.
