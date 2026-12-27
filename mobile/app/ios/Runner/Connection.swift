import Flutter
import Network

/// The "signal_guilds/connection" channel (lib/downloads.dart): what the
/// iPhone is on, "wifi" or "mobile", as core's automatic downloads go by it
/// (docs/design/storage-and-downloads.md). Asked with "now", and said with
/// "on" whenever it changes; nothing while there's no connection, when
/// nothing downloads anyway. iOS doesn't tell apps when it's roaming.
final class ConnectionChannel {
  private let channel: FlutterMethodChannel
  private let monitor = NWPathMonitor()
  private var said: String?
  /// "now", asked before the monitor's first answer.
  private var asking: [FlutterResult] = []
  private var heard = false

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "signal_guilds/connection", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, result in
      guard call.method == "now" else { return result(FlutterMethodNotImplemented) }
      guard let self else { return result(nil) }
      if self.heard { result(self.said) } else { self.asking.append(result) }
    }
    monitor.pathUpdateHandler = { [weak self] path in self?.changed(ConnectionChannel.of(path)) }
    monitor.start(queue: .main)
  }

  private func changed(_ on: String?) {
    heard = true
    let new = on != nil && on != said
    if let on { said = on }
    if !asking.isEmpty {
      asking.forEach { $0(said) }
      asking = []
    } else if new {
      channel.invokeMethod("on", arguments: said)
    }
  }

  /// A VPN's path may name neither: then by whether it costs.
  static func of(_ path: NWPath) -> String? {
    guard path.status == .satisfied else { return nil }
    if path.usesInterfaceType(.wifi) || path.usesInterfaceType(.wiredEthernet) { return "wifi" }
    return path.usesInterfaceType(.cellular) || path.isExpensive ? "mobile" : "wifi"
  }
}
