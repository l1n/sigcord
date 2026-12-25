import AppIntents
import SwiftUI
import WidgetKit

/// The friend map's home screen widgets: one friend with a small map, and
/// several. Everything they say comes from the app's copy (WidgetCopy).
/// iOS 17 lets each be given a friend and buzz; before it, a widget shows
/// whoever is closest and a tap opens the map.
@main
struct MapWidgetMain {
  static func main() {
    if #available(iOS 17, *) { MapWidgets17.main() } else { MapWidgets15.main() }
  }
}

struct MapWidgets15: WidgetBundle {
  var body: some Widget {
    FriendWidget15()
    FriendsWidget()
  }
}

@available(iOS 17, *)
struct MapWidgets17: WidgetBundle {
  var body: some Widget {
    FriendWidget17()
    FriendsWidget()
  }
}

// MARK: - The copy

enum Shared {
  static let group = Bundle.main.object(forInfoDictionaryKey: WidgetCopy.groupKey) as? String
  static var root: URL? { WidgetCopy.root(group: group) }
  static var defaults: UserDefaults? { group.flatMap { UserDefaults(suiteName: $0) } }
  static var copy: WidgetCopy? { root.flatMap(WidgetCopy.read) }
  static var showLocked: Bool { defaults?.bool(forKey: WidgetCopy.lockedKey) ?? false }

  static func picture(_ aci: String, _ kind: String) -> UIImage? {
    guard let root = root, let i = UIImage(contentsOfFile: WidgetCopy.file(root, aci, kind).path) else { return nil }
    // A widget gets about 30 MB; a profile photo can be a thousand across.
    guard kind == "face", max(i.size.width, i.size.height) > 200 else { return i }
    let k = 200 / max(i.size.width, i.size.height)
    return i.preparingThumbnail(of: CGSize(width: i.size.width * k, height: i.size.height * k)) ?? i
  }
}

struct Moment: TimelineEntry {
  var date: Date
  /// When the next one comes: the age it says is that one's.
  var until: Date
  var copy: WidgetCopy?
  var friend: String?
  var showLocked: Bool
  /// For the gallery, before the app has left a copy.
  var sample = false

  /// Nobody's: what a widget will look like.
  static var shape: Moment { Moment(date: Date(), until: Date(), copy: nil, friend: nil, showLocked: false, sample: true) }

  static func now(_ friend: String?) -> Moment {
    Moment(date: Date(), until: Date(), copy: Shared.copy, friend: friend, showLocked: Shared.showLocked)
  }

  /// Nothing left yet: the app hears of a new widget only when it's opened.
  static let empty = "Open the app to show your friends here"

  /// Asks for no refresh of its own: the app has one done when there's news.
  static func timeline(_ friend: String?) -> Timeline<Moment> {
    let at = WidgetCopy.moments(from: Date())
    let first = now(friend)
    let all = at.enumerated().map { i, d -> Moment in
      var m = first
      m.date = d
      m.until = i + 1 < at.count ? at[i + 1] : d.addingTimeInterval(86400)
      return m
    }
    return Timeline(entries: all, policy: .never)
  }
}

struct Closest: TimelineProvider {
  func placeholder(in context: Context) -> Moment { .shape }
  func getSnapshot(in context: Context, completion: @escaping (Moment) -> Void) { completion(context.isPreview && Shared.copy == nil ? .shape : .now(nil)) }
  func getTimeline(in context: Context, completion: @escaping (Timeline<Moment>) -> Void) { completion(Moment.timeline(nil)) }
}

// MARK: - The widgets

struct FriendWidget15: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: "friend", provider: Closest()) { OneFriend(moment: $0) }
      .configurationDisplayName("Friend")
      .description("One friend: where they are and what they're up to")
      .supportedFamilies([.systemSmall, .systemMedium])
  }
}

struct FriendsWidget: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: "friends", provider: Closest()) { SeveralFriends(moment: $0) }
      .configurationDisplayName("Friends")
      .description("Your friends on the map, closest first")
      .supportedFamilies([.systemMedium, .systemLarge])
  }
}

@available(iOS 17, *)
struct FriendWidget17: Widget {
  var body: some WidgetConfiguration {
    AppIntentConfiguration(kind: "friend", intent: ChooseFriend.self, provider: Chosen()) { OneFriend(moment: $0) }
      .configurationDisplayName("Friend")
      .description("One friend: where they are and what they're up to")
      .supportedFamilies([.systemSmall, .systemMedium])
  }
}

@available(iOS 17, *)
struct Chosen: AppIntentTimelineProvider {
  func placeholder(in context: Context) -> Moment { .shape }
  func snapshot(for i: ChooseFriend, in context: Context) async -> Moment { context.isPreview && Shared.copy == nil ? .shape : .now(i.friend?.id) }
  func timeline(for i: ChooseFriend, in context: Context) async -> Timeline<Moment> { Moment.timeline(i.friend?.id) }
}

@available(iOS 17, *)
struct ChooseFriend: WidgetConfigurationIntent {
  static var title: LocalizedStringResource = "Friend"
  static var description = IntentDescription("Whose widget it is. Without one, whoever is closest.")
  @Parameter(title: "Friend") var friend: FriendEntity?
}

@available(iOS 17, *)
struct FriendEntity: AppEntity {
  var id: String
  var name: String
  static var typeDisplayRepresentation: TypeDisplayRepresentation = "Friend"
  static var defaultQuery = FriendQuery()
  var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }
}

@available(iOS 17, *)
struct FriendQuery: EntityQuery {
  private var all: [FriendEntity] { (Shared.copy?.friends ?? []).map { FriendEntity(id: $0.aci, name: $0.name) } }
  // One who's gone from the map stays chosen: they may come back.
  func entities(for ids: [String]) async throws -> [FriendEntity] {
    ids.map { id in all.first { $0.id == id } ?? FriendEntity(id: id, name: "Not on your map now") }
  }
  func suggestedEntities() async throws -> [FriendEntity] { all }
}

/// Buzz: only the app can send one, so it opens and does it.
@available(iOS 17, *)
struct BuzzIntent: AppIntent {
  static var title: LocalizedStringResource = "Buzz"
  static var openAppWhenRun = true
  static var isDiscoverable = false
  @Parameter(title: "Friend") var friend: String
  init() {}
  init(friend: String) { self.friend = friend }
  func perform() async throws -> some IntentResult {
    if let d = Shared.defaults { WidgetCopy.leaveBuzz(d, friend) }
    return .result()
  }
}

// MARK: - Drawing

private let coral = Color(red: 0xE8 / 255, green: 0x50 / 255, blue: 0x3A / 255)

extension View {
  /// iOS 17 draws a widget's background itself.
  @ViewBuilder func backed<B: View>(@ViewBuilder _ b: () -> B) -> some View {
    if #available(iOS 17, *) { containerBackground(for: .widget, content: b) } else { background(b()) }
  }

  /// Names and places are blanked while the phone is locked, unless chosen.
  @ViewBuilder func kept(_ m: Moment) -> some View {
    if m.showLocked { self } else { privacySensitive() }
  }
}

private func argb(_ c: UInt32) -> Color {
  Color(red: Double(c >> 16 & 255) / 255, green: Double(c >> 8 & 255) / 255, blue: Double(c & 255) / 255)
}

struct Face: View {
  var friend: WidgetCopy.Friend
  var side: CGFloat
  var body: some View {
    ZStack {
      Circle().fill(.white)
      if let i = Shared.picture(friend.aci, "face") {
        Image(uiImage: i).resizable().scaledToFill().frame(width: side - 4, height: side - 4).clipShape(Circle())
      } else {
        Circle().fill(friend.color.map(argb) ?? coral).padding(2)
        Text(friend.name.prefix(1).uppercased()).font(.system(size: side * 0.42, weight: .bold)).foregroundColor(.white)
      }
    }.frame(width: side, height: side)
  }
}

struct Buzz: View {
  var moment: Moment
  var friend: WidgetCopy.Friend
  var body: some View {
    if #available(iOS 17, *), friend.canBuzz {
      Button(intent: BuzzIntent(friend: friend.aci)) {
        Text(moment.copy?.words["buzz"] ?? "").font(.caption.bold()).foregroundColor(.white)
          .padding(.horizontal, 12).padding(.vertical, 7).background(Capsule().fill(coral))
      }.buttonStyle(.plain).dynamicTypeSize(...DynamicTypeSize.xxLarge)
    }
  }
}

struct Words: View {
  var moment: Moment
  var friend: WidgetCopy.Friend
  /// Room for a whole line, and what they're listening to.
  var wide = true
  var listens = false
  @Environment(\.dynamicTypeSize) private var size

  /// How far, and how old that is: first where large text cuts the end.
  private var away: String {
    let said = [friend.distance, moment.copy?.age(friend, at: moment.until)].compactMap { $0 }.filter { !$0.isEmpty }
    return (size > .xLarge ? said.reversed() : said).joined(separator: " · ")
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Text(friend.name).font(.subheadline.bold()).lineLimit(1)
      Text(wide ? friend.line : friend.short ?? friend.line).font(.caption).lineLimit(1)
      if wide && listens, let said = friend.aside { Text(said).font(.caption).lineLimit(1) }
      Text(away)
        .font(.caption2).foregroundColor(.secondary).lineLimit(1).minimumScaleFactor(0.8)
    }.kept(moment).dynamicTypeSize(...DynamicTypeSize.xxLarge) // three lines larger than this don't fit
  }
}

/// Words alone: off, nobody yet, or a friend who's gone.
struct Plain: View {
  var title: String
  var text = ""
  var body: some View {
    VStack(spacing: 4) {
      Text(title).font(.subheadline.bold())
      if !text.isEmpty { Text(text).font(.caption).foregroundColor(.secondary) }
    }
    .multilineTextAlignment(.center).padding(12).frame(maxWidth: .infinity, maxHeight: .infinity)
    .backed { Color(.systemBackground) }
    .widgetURL(WidgetCopy.link(""))
  }
}

/// The widgets' shape, with nobody's name or place.
struct Shape: View {
  var several: Bool
  @Environment(\.colorScheme) private var scheme
  @Environment(\.widgetFamily) private var family

  private var land: Color { scheme == .dark ? argb(0x235238) : argb(0xC9E6B3) }
  private func bar(_ w: CGFloat, _ strong: Bool) -> some View {
    Capsule().fill(Color.primary.opacity(strong ? 0.5 : 0.25)).frame(width: w, height: 7)
  }

  var body: some View {
    Group {
      if several {
        VStack(alignment: .leading, spacing: 0) {
          ForEach(0..<(family == .systemLarge ? 6 : 2), id: \.self) { i in
            HStack(spacing: 10) {
              Circle().fill(coral).frame(width: 38, height: 38)
              VStack(alignment: .leading, spacing: 7) { bar(i % 2 == 0 ? 56 : 72, true); bar(i % 2 == 0 ? 130 : 104, false) }
              Spacer(minLength: 0)
            }.frame(maxHeight: .infinity)
          }
        }.padding(12)
      } else {
        VStack(spacing: 0) {
          ZStack {
            land
            Circle().fill(coral).overlay(Circle().stroke(.white, lineWidth: 2)).frame(width: 44, height: 44)
          }
          HStack {
            VStack(alignment: .leading, spacing: 7) { bar(56, true); bar(104, false) }
            Spacer(minLength: 0)
          }.padding(.horizontal, 12).padding(.vertical, 14)
        }
      }
    }
    .backed { Color(.systemBackground) }
    .modifier(EdgeToEdge())
  }
}

struct OneFriend: View {
  var moment: Moment
  @Environment(\.colorScheme) private var scheme
  @Environment(\.widgetFamily) private var family

  var body: some View {
    if let c = moment.copy {
      if c.friends.isEmpty {
        Plain(title: c.title, text: c.body)
      } else if let f = c.friend(moment.friend) {
        card(c, f)
      } else {
        Plain(title: c.words["gone"] ?? "")
      }
    } else if moment.sample {
      Shape(several: false)
    } else {
      Plain(title: "sigcord", text: Moment.empty)
    }
  }

  private func card(_ c: WidgetCopy, _ f: WidgetCopy.Friend) -> some View {
    let map = Shared.picture(f.aci, scheme == .dark ? "night" : "day")
    return VStack(spacing: 0) {
      ZStack {
        if let map = map {
          GeometryReader { g in
            Image(uiImage: map).resizable().scaledToFill().frame(width: g.size.width, height: g.size.height).clipped()
          }
        } else {
          Color(.secondarySystemBackground)
        }
        Face(friend: f, side: 44)
        if map != nil {
          Text(c.words["credit"] ?? "").font(.system(size: 8)).foregroundColor(.secondary)
            .padding(.horizontal, 5).background(Color(.systemBackground).opacity(0.8))
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing).padding(.top, 6).padding(.trailing, 12)
        }
      }.kept(moment)
      HStack {
        Words(moment: moment, friend: f, wide: family != .systemSmall, listens: true)
        Spacer(minLength: 0)
        if family != .systemSmall { Buzz(moment: moment, friend: f) }
      }.padding(.horizontal, 12).padding(.vertical, 8)
    }
    .backed { Color(.systemBackground) }
    .modifier(EdgeToEdge())
    .widgetURL(WidgetCopy.link(f.aci))
  }
}

/// iOS 17 keeps a margin round a widget, which the map should fill.
struct EdgeToEdge: ViewModifier {
  func body(content: Content) -> some View {
    if #available(iOS 17, *) { Margins(content: content) } else { content }
  }
  @available(iOS 17, *)
  private struct Margins<C: View>: View {
    var content: C
    @Environment(\.widgetContentMargins) private var m
    var body: some View {
      content.padding(EdgeInsets(top: -m.top, leading: -m.leading, bottom: -m.bottom, trailing: -m.trailing))
    }
  }
}

struct SeveralFriends: View {
  var moment: Moment
  @Environment(\.widgetFamily) private var family

  var body: some View {
    if let c = moment.copy {
      if c.friends.isEmpty {
        Plain(title: c.title, text: c.body)
      } else {
        VStack(spacing: 0) {
          ForEach(c.friends.prefix(family == .systemLarge ? 6 : 2), id: \.aci) { f in
            HStack(spacing: 10) {
              Link(destination: WidgetCopy.link(f.aci)) {
                HStack(spacing: 10) {
                  Face(friend: f, side: 38).kept(moment)
                  Words(moment: moment, friend: f)
                  Spacer(minLength: 0)
                }
              }
              Buzz(moment: moment, friend: f)
            }.frame(maxHeight: .infinity)
          }
        }
        .padding(12)
        .backed { Color(.systemBackground) }
        .modifier(EdgeToEdge())
        .widgetURL(WidgetCopy.link(""))
      }
    } else if moment.sample {
      Shape(several: true)
    } else {
      Plain(title: "sigcord", text: Moment.empty)
    }
  }
}
