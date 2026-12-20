// Which worker isolate a native call runs on (see DESIGN.md, Slow networks).
// Every native call blocks its isolate until it returns, so one download
// stalled on a blocked file server (an airplane's messaging-only Wi-Fi) would
// hold up every call queued behind it: opening a chat, paging, sending.
// guild-ffi's `lanes` names the calls that wait on the network: `files`
// (Signal's file servers and other hosts such a network blocks) and `net`
// (Signal's messages and services, which it lets through). Those go to a
// small pool of network workers; every other call is local and quick, and
// keeps the shared worker, in order.

enum Lane { local, net, files }

class Lanes {
  const Lanes({this.net = const {}, this.files = const {}});

  /// From `lanes`' answer; anything else (an older library) keeps every
  /// call on the shared worker.
  factory Lanes.fromJson(Object? j) {
    if (j is! Map) return const Lanes();
    Set<String> names(Object? l) => l is List ? l.whereType<String>().toSet() : <String>{};
    return Lanes(net: names(j['net']), files: names(j['files']));
  }

  final Set<String> net;
  final Set<String> files;

  Lane of(String method) {
    // Some calls are spelled with dots ("demo.attachments").
    final m = method.replaceAll('.', '_');
    if (files.contains(m)) return Lane.files;
    if (net.contains(m)) return Lane.net;
    return Lane.local;
  }
}

/// The network workers. A download goes to whichever of 1.. has the fewest
/// calls in flight; any other network call to whichever of all of them
/// has (0 on a tie), so stalled downloads never hold up a send while worker
/// 0 is free of them.
class NetPool {
  NetPool([this.size = 3]) : busy = List.filled(size, 0);

  final int size;
  final List<int> busy;

  /// A worker for a call in [lane]; give it back with [done].
  int take(Lane lane) {
    final from = lane == Lane.files && size > 1 ? 1 : 0;
    var best = from;
    for (var i = from + 1; i < size; i++) {
      if (busy[i] < busy[best]) best = i;
    }
    busy[best]++;
    return best;
  }

  void done(int worker) => busy[worker]--;
}
