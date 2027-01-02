# The account's settings are the phone's

sigcord is always a linked device. Some of what a device may tell Signal's
server is the whole account's: the registration lock, who can find the person
by phone number, whether strangers may send sealed, and the key that lets
friends do so. Only the phone knows what the person chose there, so sigcord
never sends any of it.

Until 102 it did. On each connection presage sent
`PUT /v1/accounts/attributes`, with no registration lock, "findable by number"
and "not sealed by strangers" as fixed values. The server asks which device it
is only for that device's own fields and applies the rest to the account
(`AccountController.setAccountAttributes`), so a linked sigcord switched the
lock off, and the phone went on showing its own setting as on. The phone sends
its own again after an app update or a change of its PIN or privacy settings,
until sigcord next connected.

Now a connection says one thing of us: what this device can do
(`PUT /v1/devices/capabilities`), as Signal-Desktop does. libsignal-service's
call for the attributes is taken out rather than left unused, so nothing can
make it again, and `connect_tests.rs` runs a whole connection and names every
request in it.

What else the old request carried, and where it comes from now:

- **This device's name**, in the phone's Linked devices: sent encrypted when
  linking. A name the person gives it on the phone now stays; each connection
  used to put the first one back.
- **That it fetches its messages, and its registration ids**: sent when
  linking. The request's own ids were ignored.
- **When it was last seen**: the server notes that on any signed-in request.
- **The access key** that lets friends send to us sealed: the phone's. Ours
  came from the profile key given at linking, which is wrong once the phone
  has made a new one (after blocking somebody), and then sealed messages to
  the whole account were refused.

**What the phone alone answers.** A newly linked device asks the others for
the contacts, the keys and the block list, and takes what comes for the whole
of it. In Signal's apps only the phone answers. presage answered from any
device, so a linked sigcord sent its own list of contacts, and its own copy of
the keys or a message with none. Now a request from our other devices is left
to the phone; `connect_tests.rs` has the phone ask for all three.

**Deleting the account.** libsignal-service's call for it
(`DELETE /v1/accounts/me`) is taken out as well: nothing used it, and the
server takes it from a linked device too. Registering a number is still in the
library, unused: it's a whole flow in both presage and libsignal-service, and
taking it out would have to be carried through every update.

Whoever had registration lock on has to switch it off and on again on the
phone once no older sigcord is linked: only that sends it again for certain.
