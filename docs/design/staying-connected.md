# Staying connected

The Mac app lost Signal for up to 17 minutes at a time while the network
was fine, and a fresh start connected at once. Each time, an update was
downloading: the outage began a minute or so into the download, and the
connection came back within a second of the download's end.

## Big downloads

presage's `get_attachment` reads a file with futures' `read_to_end` into a
buffer the file's size. Each time that read is polled again after waiting on
the network, it zero-fills all the room still empty, so each piece that
arrives costs work in proportion to the whole file. Measured as the Mac app
is built, an 82 MB file sent at 4 MB/s took 69 s instead of 20, the thread
was busy for 68 of them, and a TCP connect on the same thread waited up to
2 s for its turn.

Everything presage does runs on that one thread: the websocket's keepalives,
reconnects, and the database's answers. So during an update the socket
closed over late keepalives, each reconnect's handshake waited its turn
again and again and failed ("reqwest error"; the cause under it wasn't
logged), and the database pool ran dry: sqlx's worker hands rows over 50
at a time and waits for the thread to take them, so reading every contact
"took" 80 s and held a connection the whole time, and other queries waited
over a minute for one.

guild-presage now downloads files itself (`download.rs`): the same request
and checks as presage, but read into a fixed 64 KB piece and copied on,
giving way to the thread's other tasks as tokio's budget runs out, and the
hashing and decrypting done off the thread. The history transfer's
downloads read the same way. presage still reads profile photos (into a
10 MB buffer) and long texts its own way; both are small.

## Reconnecting

Waits double from 1 s to 60 s (`reconnect.rs`). After two attempts in a row
that don't get through (no connection, or one that closed before Signal's
queue drained), each next attempt starts from scratch, as a new process
would: presage's state is loaded again from the store, so its HTTP clients
(pooled connections, TLS sessions, the system proxy settings it read once)
and sockets are new, and so are our file servers' client and group admin's
socket. Later commands use the new state; ones already running finish on
the old.

A wait ends early, and the next attempt starts from scratch, when the device
wakes (the wall clock jumps ahead of the monotonic one, which stops in sleep)
or the address it would reach the internet from changes. The check, once a
second while disconnected, looks the route up through a UDP socket without
sending anything. One implementation for the Mac and both phones. While
connected, the keepalive still finds a dead socket within a minute.

## What the log says

An outage's line now spells out the error down to its cause: libsignal-service
keeps a websocket's error where `source()` doesn't reach it, so it showed only
"reqwest error". URLs are cut to their host.
