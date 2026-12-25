import Foundation

/// What the app leaves its home screen widgets (docs/design/friend-map.md,
/// On the home screen): core's words for each friend (friend_map/widget.rs),
/// with their photos and small maps, in the app group's container. A
/// widget can't run the app's core, so it draws from this, and says how old
/// it is.
///
///     MapWidgets/widget.json, MapWidgets/<n>-face|day|night
///
/// Foundation only: the extension, the app and `swift test` compile it.
struct WidgetCopy: Decodable, Equatable {
  struct Friend: Decodable, Equatable {
    var aci: String
    var name: String
    var line: String
    /// The same where there's little room.
    var short: String?
    var aside: String?
    var distance: String?
    var at: Double
    var canBuzz: Bool
    /// Behind the letter, without a photo (ARGB).
    var color: UInt32?

    enum CodingKeys: String, CodingKey {
      case aci, name, line, short, aside, distance, at, color
      case canBuzz = "can_buzz"
    }
  }

  var state: String
  var title: String
  var body: String
  var friends: [Friend]
  var words: [String: String]
  var ages: [Age]
  var demo: Bool?

  /// Core writes one as [ms, words].
  struct Age: Decodable, Equatable {
    var from: Double
    var words: String
    init(from decoder: Decoder) throws {
      var c = try decoder.unkeyedContainer()
      from = try c.decode(Double.self)
      words = try c.decode(String.self)
    }
  }

  /// How old a friend's news is at `date`, in core's words.
  func age(_ f: Friend, at date: Date) -> String {
    let ms = max(0, date.timeIntervalSince1970 * 1000 - f.at)
    return ages.last { $0.from <= ms }?.words ?? ""
  }

  /// The friend a widget is for: the one chosen, or whoever is closest. Nil
  /// if the one chosen has gone from the map.
  func friend(_ aci: String?) -> Friend? {
    guard let aci = aci, !aci.isEmpty else { return friends.first }
    return friends.first { $0.aci == aci }
  }

  /// When a widget's words are drawn again: often while they're fresh,
  /// seldom later. Each drawing says the age it will have when the next one
  /// comes, so it's never older than it says.
  static func moments(from now: Date) -> [Date] {
    let minutes = Array(0..<10) + stride(from: 10, to: 60, by: 5) + stride(from: 60, to: 360, by: 30)
      + stride(from: 360, to: 1440, by: 120) + stride(from: 1440, through: 10080, by: 1440)
    return minutes.map { now.addingTimeInterval(Double($0) * 60) }
  }

  // ---------------------------------------------------------------- files

  static let groupKey = "SGAppGroup"
  static let folder = "MapWidgets"
  static let lockedKey = "map widgets shown locked"

  static func root(group: String?) -> URL? {
    guard let g = group, !g.isEmpty, !g.hasPrefix("$("),
      let dir = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: g)
    else { return nil }
    return dir.appendingPathComponent(folder, isDirectory: true)
  }

  static func read(_ root: URL) -> WidgetCopy? {
    guard let d = try? Data(contentsOf: root.appendingPathComponent("widget.json")) else { return nil }
    return try? JSONDecoder().decode(WidgetCopy.self, from: d)
  }

  /// A friend's id isn't put in a file name as it came.
  static func file(_ root: URL, _ aci: String, _ kind: String) -> URL {
    let safe = aci.unicodeScalars.map { CharacterSet.alphanumerics.contains($0) && $0.isASCII ? Character($0) : "-" }
    return root.appendingPathComponent(String(safe.prefix(64)) + "." + kind)
  }

  /// The words last, so they never name a picture that isn't there yet.
  /// What this copy doesn't have goes.
  static func write(_ root: URL, json: Data, pictures: [(aci: String, kind: String, data: Data)]) throws {
    let fm = FileManager.default
    try fm.createDirectory(at: root, withIntermediateDirectories: true)
    var keep: Set<String> = ["widget.json"]
    for p in pictures {
      let f = file(root, p.aci, p.kind)
      keep.insert(f.lastPathComponent)
      try p.data.write(to: f, options: options)
    }
    try json.write(to: root.appendingPathComponent("widget.json"), options: options)
    for old in (try? fm.contentsOfDirectory(atPath: root.path)) ?? [] where !keep.contains(old) {
      try? fm.removeItem(at: root.appendingPathComponent(old))
    }
  }

  private static var options: Data.WritingOptions {
    #if os(iOS)
      // Not .complete: a widget drawn again while the phone is locked
      // would find nothing, and keep that once it's unlocked.
      return [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
    #else
      return [.atomic]
    #endif
  }

  // ----------------------------------------------------------------- taps

  /// Opens the map on a friend. It only ever opens it: any app or page can
  /// open a link, so a buzz doesn't come this way (`leaveBuzz`).
  static func link(_ aci: String) -> URL {
    var c = URLComponents()
    c.scheme = "sigcord"
    c.host = "map"
    c.queryItems = [URLQueryItem(name: "friend", value: aci)]
    return c.url!
  }

  static func friend(of url: URL) -> String? {
    guard url.scheme == "sigcord", url.host == "map" else { return nil }
    return URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "friend" }?.value ?? ""
  }

  static let buzzKey = "map widgets buzz"
  static let buzzAtKey = "map widgets buzz at"

  /// The widget's Buzz, for the app to do as it opens.
  static func leaveBuzz(_ d: UserDefaults, _ aci: String, now: Date = Date()) {
    d.set(aci, forKey: buzzKey)
    d.set(now.timeIntervalSince1970, forKey: buzzAtKey)
  }

  /// Once, and only fresh: an old press mustn't buzz someone hours later.
  static func takeBuzz(_ d: UserDefaults, now: Date = Date()) -> String? {
    guard let aci = d.string(forKey: buzzKey) else { return nil }
    let age = now.timeIntervalSince1970 - d.double(forKey: buzzAtKey)
    d.removeObject(forKey: buzzKey)
    d.removeObject(forKey: buzzAtKey)
    return age >= 0 && age < 60 ? aci : nil
  }
}
