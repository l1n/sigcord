import AVFoundation
import Flutter
import Photos
import PhotosUI
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate {
  private var files: FilesChannel?
  private var notify: NotifyChannel?
  private var later: LaterChannel?
  private var connection: ConnectionChannel?
  private var audio: AudioChannel?
  private var calls: CallsChannel?
  private var location: LocationChannel?
  private var feel: FeelChannel?
  private var linking: LinkingChannel?
  private var captcha: CaptchaChannel?
  private var shareIn: ShareInChannel?
  private var viewOnce: ViewOnceChannel?
  private var player: PlayerChannel?
  private var shake: ShakeChannel?
  private var widgets: MapWidgetsChannel?

  // A ShakeWindow, for iOS's shake (below). With Main.storyboard, UIKit
  // takes the delegate's window when it has one.
  override var window: UIWindow? {
    get {
      if super.window == nil { super.window = ShakeWindow(frame: UIScreen.main.bounds) }
      return super.window
    }
    set { super.window = newValue }
  }

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    // The debug log first, so everything after is in it.
    DebugLog.start()
    // Before Dart writes anything.
    keepOutOfBackups()
    // Before anything has words.
    Words.start()
    // Before anything's drawn, or Dart runs: locked, if it's on.
    AppLock.shared.start()
    // Normally Main.storyboard has filled the window by now. Builds made
    // without storyboards (Xcode without the matching iOS platform component
    // can't compile them; see mobile/build.sh ios-sim-app) fill it here.
    if let w = window, w.rootViewController == nil {
      w.rootViewController = FlutterViewController(project: nil, nibName: nil, bundle: nil)
      w.makeKeyAndVisible()
    }
    GeneratedPluginRegistrant.register(with: self)
    if let registrar = self.registrar(forPlugin: "SignalGuildsFiles") {
      AppLock.shared.attach(messenger: registrar.messenger()) { [weak self] in self?.window?.rootViewController }
      files = FilesChannel(messenger: registrar.messenger()) { [weak self] in self?.window?.rootViewController }
      AppLock.shared.closing = [{ [weak self] in self?.files?.giveUp() }, { BackupFolder.shared.giveUp() }, { ContactPicker.shared.giveUp() }]
      // A notification's Mark read or Reply can launch us in the background:
      // loading the Flutter view starts Dart, which opens the account.
      notify = NotifyChannel(messenger: registrar.messenger()) { [weak self] in
        self?.window?.rootViewController?.loadViewIfNeeded()
      }
      // Reminders of scheduled messages (Later.swift).
      later = LaterChannel(messenger: registrar.messenger())
      // Wi-Fi or mobile data, for automatic downloads (Connection.swift).
      connection = ConnectionChannel(messenger: registrar.messenger())
      audio = AudioChannel(messenger: registrar.messenger())
      calls = CallsChannel(messenger: registrar.messenger(), textures: registrar.textures()) { [weak self] in
        self?.window?.rootViewController
      }
      location = LocationChannel(messenger: registrar.messenger())
      // The friend map's taps and hums (Feel.swift).
      feel = FeelChannel(messenger: registrar.messenger())
      // Signal's app, and staying awake while a code is out (Linking.swift).
      linking = LinkingChannel(messenger: registrar.messenger()) { [weak self] in self?.window?.rootViewController }
      // Signal's spam check, in a web view of our own (Captcha.swift).
      captcha = CaptchaChannel(messenger: registrar.messenger()) { [weak self] in self?.window?.rootViewController }
      // View-once media: covered while the screen is captured, and its video player (ViewOnce.swift).
      viewOnce = ViewOnceChannel(messenger: registrar.messenger()) { [weak self] in self?.window?.rootViewController }
      // Videos and GIFs in the chat and the viewer (Player.swift).
      player = PlayerChannel(messenger: registrar.messenger(), textures: registrar.textures())
      // Shares from the Share extension's inbox (ShareIn.swift).
      shareIn = ShareInChannel(messenger: registrar.messenger())
      // The friend map's home screen widgets (MapWidgets.swift).
      widgets = MapWidgetsChannel(messenger: registrar.messenger())
      // Shake to open the debug log (ShakeChannel, below).
      let shake = ShakeChannel(messenger: registrar.messenger()) { [weak self] in self?.window?.rootViewController }
      (window as? ShakeWindow)?.shaken = { [weak shake] in shake?.shaken() }
      self.shake = shake
      // Screenshot hook (lib/home.dart): Dart sees no environment on iOS,
      // so hand it SG_OPEN from `SIMCTL_CHILD_SG_OPEN=... simctl launch`.
      FlutterMethodChannel(name: "signal_guilds/debug", binaryMessenger: registrar.messenger())
        .setMethodCallHandler { call, result in
          result(call.method == "sgOpen" ? ProcessInfo.processInfo.environment["SG_OPEN"] : FlutterMethodNotImplemented)
        }
    }
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  /// A widget's tap. (sigcord://share needs nothing done: ShareIn.swift.)
  override func application(_ app: UIApplication, open url: URL, options: [UIApplication.OpenURLOptionsKey: Any] = [:]) -> Bool {
    if widgets?.opened(url) == true { return true }
    return super.application(app, open: url, options: options)
  }

  /// All we keep: our data folder (lib/main.dart, appDataDir) and the app
  /// group's share inbox. (Caches and tmp aren't backed up.)
  private func keepOutOfBackups() {
    let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
    let inbox = ShareInbox.root(group: Bundle.main.object(forInfoDictionaryKey: ShareInbox.groupKey) as? String)
    for dir in [support?.appendingPathComponent("signal-guilds", isDirectory: true), inbox].compactMap({ $0 }) {
      if ShareInbox.noBackup(dir) {
        DebugLog.i("SGBackup", "\(dir.lastPathComponent) stays out of backups")
      } else {
        DebugLog.e("SGBackup", "\(dir.lastPathComponent) couldn't be kept out of backups")
      }
    }
  }
}

/// Which language core's words are in (docs/design/languages.md), started
/// with the app: a notification's buttons are registered before Dart runs.
/// iOS's languages for us come in order, the app's own (Settings, sigcord,
/// Language) first; changing that one starts us again. A choice in sigcord's
/// own Settings goes before them (core keeps it).
enum Words {
  static func start() {
    let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
    let request: [String: Any] = [
      "method": "language_start", "dir": support?.appendingPathComponent("signal-guilds", isDirectory: true).path ?? "",
      "system": Locale.preferredLanguages,
    ]
    guard let data = try? JSONSerialization.data(withJSONObject: request), let text = String(data: data, encoding: .utf8) else { return }
    if let out = sg_pure(text) { sg_free(out) }
  }
}

/// The app's window, to catch iOS's shake gesture. Motion events go up the
/// responder chain from the first responder (or the root view controller)
/// to the window and then the application, which keeps them for shake to
/// undo: they never reach the app delegate, so the window is the last stop.
final class ShakeWindow: UIWindow {
  var shaken: (() -> Void)?

  override func motionEnded(_ motion: UIEvent.EventSubtype, with event: UIEvent?) {
    if motion == .motionShake { shaken?() }
    super.motionEnded(motion, with: event)
  }
}

/// The "signal_guilds/shake" channel (lib/shake.dart; docs/design/debug-log.md,
/// Shake to open): iOS's own shake, said to Dart as "shake" while Dart
/// listens (the setting is on). Not while anything of the system's is over
/// the app (a share sheet, a picker, Quick Look, Signal's spam check, an
/// alert): the debug log would open under it.
final class ShakeChannel {
  private let channel: FlutterMethodChannel
  private let root: () -> UIViewController?
  private var listening = false

  init(messenger: FlutterBinaryMessenger, root: @escaping () -> UIViewController?) {
    channel = FlutterMethodChannel(name: "signal_guilds/shake", binaryMessenger: messenger)
    self.root = root
    channel.setMethodCallHandler { [weak self] call, result in
      guard call.method == "listen" else { return result(FlutterMethodNotImplemented) }
      self?.listening = (call.arguments as? [String: Any])?["on"] as? Bool ?? false
      // Every iPhone can tell.
      result(true)
    }
  }

  func shaken() {
    guard listening, UIApplication.shared.applicationState == .active,
      let root = root(), root.presentedViewController == nil
    else { return }
    channel.invokeMethod("shake", arguments: nil)
  }
}

/// The "signal_guilds/files" channel (see lib/attachments.dart): pick a photo
/// or file with the system pickers, and preview or share a file from the
/// cache. The pickers run out of process, so no photo-library permission.
final class FilesChannel: NSObject, UIDocumentPickerDelegate, UIDocumentInteractionControllerDelegate {
  private static let maxBytes: Int64 = 100 * 1024 * 1024

  private let channel: FlutterMethodChannel
  private let root: () -> UIViewController?
  private var pending: FlutterResult?
  /// The open picker chooses several (the composers' +): its answer is
  /// {files, failed}.
  private var pickMany = false
  /// It's for our own backup, which may be any size.
  private var pickBackup = false
  private var preview: UIDocumentInteractionController?

  init(messenger: FlutterBinaryMessenger, root: @escaping () -> UIViewController?) {
    channel = FlutterMethodChannel(name: "signal_guilds/files", binaryMessenger: messenger)
    self.root = root
    super.init()
    channel.setMethodCallHandler { [weak self] call, result in self?.handle(call, result) }
  }

  /// Where open/share hand files out from (Dart writes downloads here).
  static var sharedDir: URL {
    let dir = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("shared", isDirectory: true)
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
  }

  /// Where what's to be sent waits, picked, shared or recorded, each in a
  /// folder of its own. Core takes it from there once it's sent, and clears
  /// what's left at a start (client/picked.rs).
  static var outgoingDir: URL {
    URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("outgoing", isDirectory: true)
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    switch call.method {
    case "tempDir":
      result(FilesChannel.sharedDir.path)
    case "outgoingDir":
      result(FilesChannel.outgoingDir.path)
    case "pickerDir":
      result(PickerCopies.dir.path)
    case "pick":
      pick(
        images: args["images"] as? Bool ?? false, media: args["media"] as? Bool ?? false,
        multiple: args["multiple"] as? Bool ?? false, max: args["max"] as? Int ?? 1,
        backup: args["backup"] as? Bool ?? false, result)
    case "pickFolder":
      guard let top = top else { return result(nil) }
      BackupFolder.shared.pick(on: top, result)
    case "pickContact":
      guard let top = top else { return result(nil) }
      ContactPicker.shared.pick(on: top, result)
    case "open", "share":
      guard let path = args["path"] as? String, let url = shared(path) else {
        result(FlutterError(code: "not_shared", message: "Only files in the app's shared cache can be opened", details: nil))
        return
      }
      if call.method == "open" { open(url, result) } else { share(url, result) }
    case "saveImage":
      // The image viewer's Save (lib/image_viewer.dart): into Photos.
      guard let path = args["path"] as? String, let url = shared(path) else {
        result(false)
        return
      }
      saveImage(url, result)
    case "shareText":
      // Text (an invite link) to the share sheet.
      guard let text = args["text"] as? String, let top = top else {
        result(nil)
        return
      }
      let sheet = UIActivityViewController(activityItems: [text], applicationActivities: nil)
      if let pop = sheet.popoverPresentationController {
        pop.sourceView = top.view
        pop.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY, width: 0, height: 0)
        pop.permittedArrowDirections = []
      }
      top.present(sheet, animated: true)
      result(nil)
    case "openUrl":
      // Web links only (a message's link preview), in the browser.
      guard let s = args["url"] as? String, let url = URL(string: s), ["http", "https"].contains(url.scheme ?? "") else {
        result(false)
        return
      }
      UIApplication.shared.open(url, options: [:]) { ok in result(ok) }
    case "takeShare":
      // Something shared from another app (the Share extension; ShareIn.swift).
      ShareInChannel.take(result)
    case "copySecret":
      // A secret (core's copied.rs: the backup's recovery key, a webhook's
      // address; lib/copied.dart): kept off the person's other devices
      // (no Universal Clipboard), and gone from the pasteboard after core's
      // minute, as Signal-iOS copies a recovery key
      // (SaveAccountEntropyPoolViewController). The expiry takes our item
      // only: anything copied since replaced it already.
      let text = args["text"] as? String ?? ""
      var options: [UIPasteboard.OptionsKey: Any] = [.localOnly: true]
      if let secs = args["clearAfterSecs"] as? Int {
        options[.expirationDate] = Date().addingTimeInterval(TimeInterval(secs))
      }
      UIPasteboard.general.setItems([[UIPasteboard.typeAutomatic: text]], options: options)
      result(nil)
    case "clipboardHasImage":
      // Asks without reading it, so no paste prompt yet (lib/paste.dart).
      result(UIPasteboard.general.hasImages)
    case "clipboardImage":
      // Off the main thread: iOS's paste question holds the reading
      // thread until it's answered, and on the main one nothing drew
      // meanwhile (and XCUITest couldn't reach the question).
      DispatchQueue.global(qos: .userInitiated).async {
        let image = self.clipboardImage()
        DispatchQueue.main.async { result(image) }
      }
    case "thumbnail":
      // A video's first frame (a GIF sent as video), from the cache.
      guard let path = args["path"] as? String, path.hasPrefix(NSTemporaryDirectory()) || path.hasPrefix(FilesChannel.sharedDir.path) else {
        result(nil)
        return
      }
      DispatchQueue.global(qos: .userInitiated).async {
        let gen = AVAssetImageGenerator(asset: AVURLAsset(url: URL(fileURLWithPath: path)))
        gen.appliesPreferredTrackTransform = true
        let png = (try? gen.copyCGImage(at: .zero, actualTime: nil)).flatMap { UIImage(cgImage: $0).pngData() }
        DispatchQueue.main.async { result(png.map { FlutterStandardTypedData(bytes: $0) }) }
      }
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  /// A picture copied in another app, for the composer's Paste image
  /// (lib/paste.dart; Flutter's clipboard is text only): {mime, data}.
  /// PNG, JPEG, GIF and WebP keep their bytes; others (HEIC, TIFF) go as PNG.
  private func clipboardImage() -> [String: Any]? {
    let pb = UIPasteboard.general
    let kept = [("public.png", "image/png"), ("public.jpeg", "image/jpeg"), ("com.compuserve.gif", "image/gif"), ("org.webmproject.webp", "image/webp")]
    // Which type is there doesn't prompt; reading it does, once.
    if let k = kept.first(where: { pb.contains(pasteboardTypes: [$0.0]) }), let data = pb.data(forPasteboardType: k.0) {
      return ["mime": k.1, "data": FlutterStandardTypedData(bytes: data)]
    }
    guard let png = pb.image?.pngData() else { return nil }
    return ["mime": "image/png", "data": FlutterStandardTypedData(bytes: png)]
  }

  private var top: UIViewController? {
    var vc = root()
    while let next = vc?.presentedViewController { vc = next }
    return vc
  }

  // MARK: picking

  /// `images`: photos only; `media`: photos and videos; else any file.
  /// `multiple`: several, up to `max` in the photo picker (core says how
  /// many may still wait); the documents picker has no limit, and past
  /// what may wait core says so. `backup`: one of ours, of any size.
  private func pick(
    images: Bool, media: Bool = false, multiple: Bool = false, max: Int = 1, backup: Bool = false, _ result: @escaping FlutterResult
  ) {
    guard pending == nil else {
      result(FlutterError(code: "busy", message: "A picker is already open", details: nil))
      return
    }
    guard let top = top else {
      result(FlutterError(code: "no_window", message: "Nothing to show the picker on", details: nil))
      return
    }
    pending = result
    pickMany = multiple
    pickBackup = backup
    if images || media, #available(iOS 14, *) {
      var config = PHPickerConfiguration()
      config.filter = media ? .any(of: [.images, .videos]) : .images
      config.selectionLimit = multiple ? Swift.max(1, max) : 1
      // HEIC becomes JPEG, which every Signal client can show.
      config.preferredAssetRepresentationMode = .compatible
      let picker = PHPickerViewController(configuration: config)
      picker.delegate = self
      top.present(picker, animated: true)
      return
    }
    let types = media ? ["public.image", "public.movie"] : [images ? "public.image" : "public.item"]
    let picker = UIDocumentPickerViewController(documentTypes: types, in: .import)
    picker.delegate = self
    picker.allowsMultipleSelection = multiple
    top.present(picker, animated: true)
  }

  /// The picker's being closed for us (AppLock.swift): nothing was picked.
  func giveUp() { finish(nil) }

  private func finish(_ value: Any?) {
    DispatchQueue.main.async {
      let result = self.pending
      self.pending = nil
      self.pickMany = false
      result?(value)
    }
  }

  /// Several picked, each copied in (in the order chosen): those that
  /// couldn't be (over 100 MB, say) are counted, not stopping the rest.
  private func finishMany(_ copies: [Result<[String: Any], Error>]) {
    var files: [[String: Any]] = []
    var failed = 0
    for c in copies {
      if case .success(let f) = c { files.append(f) } else { failed += 1 }
    }
    finish(["files": files, "failed": failed])
  }

  private func fail(_ error: Error) {
    finish(FlutterError(code: "read_failed", message: error.localizedDescription, details: nil))
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    if pickMany {
      if urls.isEmpty { return finish(nil) }
      DispatchQueue.global(qos: .userInitiated).async {
        self.finishMany(urls.map { url in Result { try FilesChannel.takeIn(url) } })
      }
      return
    }
    guard let url = urls.first else { return finish(nil) }
    let backup = pickBackup
    DispatchQueue.global(qos: .userInitiated).async {
      do { self.finish(try FilesChannel.takeIn(url, backup: backup)) } catch { self.fail(error) }
    }
  }

  /// A file chosen in Files, taken in. What the picker gives us is a copy it
  /// made for us, which it never removes (PickerCopies.swift): it's moved,
  /// and gone from there even if we can't take it.
  private static func takeIn(_ url: URL, backup: Bool = false) throws -> [String: Any] {
    let scoped = url.startAccessingSecurityScopedResource()
    defer {
      PickerCopies.drop(url)
      if scoped { url.stopAccessingSecurityScopedResource() }
    }
    return try copyIn(url, name: url.lastPathComponent, mime: "", move: PickerCopies.has(url), limit: backup ? nil : maxBytes)
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    finish(nil)
  }

  /// Copy a picked file into tmp/outgoing/<uuid>/, or `move` it there if
  /// it's ours. The photo picker's temporary file goes away by itself, so
  /// it's copied; the Files picker's doesn't (`takeIn`). Nothing is left of
  /// one that couldn't be taken whole.
  static func copyIn(
    _ url: URL, name: String, mime: String, move: Bool = false, limit: Int64? = maxBytes
  ) throws -> [String: Any] {
    let fm = FileManager.default
    let size = (try fm.attributesOfItem(atPath: url.path)[.size] as? NSNumber)?.int64Value ?? 0
    if let limit = limit, size > limit {
      throw NSError(domain: "SignalGuilds", code: 1, userInfo: [NSLocalizedDescriptionKey: "Files over 100 MB can't be sent on Signal"])
    }
    let dir = outgoingDir.appendingPathComponent(UUID().uuidString, isDirectory: true)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    let out = dir.appendingPathComponent(safeName(name))
    do {
      if move { try fm.moveItem(at: url, to: out) } else { try fm.copyItem(at: url, to: out) }
    } catch {
      try? fm.removeItem(at: dir)
      guard case CocoaError.fileWriteOutOfSpace = error else { throw error }
      throw NSError(domain: "SignalGuilds", code: 3,
                    userInfo: [NSLocalizedDescriptionKey: "There isn't enough free space on this phone for a copy of it"])
    }
    return ["path": out.path, "name": out.lastPathComponent, "size": size, "mime": mime]
  }

  static func safeName(_ name: String) -> String {
    var n = name.replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "\0", with: "_")
      .trimmingCharacters(in: .whitespacesAndNewlines)
    while n.hasPrefix(".") { n.removeFirst() }
    return n.isEmpty ? "file" : String(n.prefix(120))
  }

  // MARK: open / share

  /// The file, if it's inside the shared cache directory.
  private func shared(_ path: String) -> URL? {
    let base = FilesChannel.sharedDir.resolvingSymlinksInPath().standardizedFileURL.path + "/"
    let url = URL(fileURLWithPath: path).resolvingSymlinksInPath().standardizedFileURL
    // And the backups made here (lib/backups.dart, backupsDir): the rest of
    // that folder is the account.
    let made = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
      .appendingPathComponent("signal-guilds/backups").resolvingSymlinksInPath().standardizedFileURL.path
    let backup = url.pathExtension == "sgbackup" && url.deletingLastPathComponent().path == made
    var isDir: ObjCBool = false
    guard backup || url.path.hasPrefix(base), FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir), !isDir.boolValue
    else { return nil }
    return url
  }

  /// Quick Look; false if it can't show this type (the caller shares instead).
  private func open(_ url: URL, _ result: @escaping FlutterResult) {
    let dic = UIDocumentInteractionController(url: url)
    dic.delegate = self
    preview = dic
    result(dic.presentPreview(animated: true))
  }

  func documentInteractionControllerViewControllerForPreview(_ controller: UIDocumentInteractionController) -> UIViewController {
    return top ?? UIViewController()
  }

  func documentInteractionControllerDidEndPreview(_ controller: UIDocumentInteractionController) {
    preview = nil
  }

  /// A picture into Photos (asking for add-only access the first time).
  /// False if that's refused: the caller offers the share sheet instead.
  private func saveImage(_ url: URL, _ result: @escaping FlutterResult) {
    PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
      guard status == .authorized || status == .limited else {
        DispatchQueue.main.async { result(false) }
        return
      }
      PHPhotoLibrary.shared().performChanges({
        // The file as it is, so a GIF keeps moving.
        PHAssetCreationRequest.forAsset().addResource(with: .photo, fileURL: url, options: nil)
      }) { ok, _ in
        DispatchQueue.main.async { result(ok) }
      }
    }
  }

  private func share(_ url: URL, _ result: @escaping FlutterResult) {
    guard let top = top else {
      result(FlutterError(code: "no_window", message: "Nothing to show the share sheet on", details: nil))
      return
    }
    let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
    if let pop = sheet.popoverPresentationController {
      pop.sourceView = top.view
      pop.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY, width: 0, height: 0)
      pop.permittedArrowDirections = []
    }
    top.present(sheet, animated: true)
    result(nil)
  }
}

@available(iOS 14, *)
extension FilesChannel: PHPickerViewControllerDelegate {
  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    if pickMany {
      if results.isEmpty { return finish(nil) }
      // Each photo's copy, kept in the order chosen.
      let group = DispatchGroup()
      var copies = [Result<[String: Any], Error>?](repeating: nil, count: results.count)
      for (i, r) in results.enumerated() {
        group.enter()
        FilesChannel.loadPhoto(r.itemProvider) { copied in
          DispatchQueue.main.async {
            copies[i] = copied
            group.leave()
          }
        }
      }
      group.notify(queue: .main) { self.finishMany(copies.compactMap { $0 }) }
      return
    }
    guard let provider = results.first?.itemProvider else { return finish(nil) }
    FilesChannel.loadPhoto(provider) { copied in
      switch copied {
      case .success(let f): self.finish(f)
      case .failure(let e): self.fail(e)
      }
    }
  }

  /// A picked photo or video copied in, in a format every Signal client
  /// shows.
  static func loadPhoto(_ provider: NSItemProvider, _ done: @escaping (Result<[String: Any], Error>) -> Void) {
    // Formats Flutter (and Signal's other clients) can show, best first.
    let known: [(type: String, ext: String, mime: String)] = [
      ("public.png", "png", "image/png"),
      ("public.jpeg", "jpg", "image/jpeg"),
      ("com.compuserve.gif", "gif", "image/gif"),
      ("org.webmproject.webp", "webp", "image/webp"),
      ("public.mpeg-4", "mp4", "video/mp4"),
      ("com.apple.quicktime-movie", "mov", "video/quicktime"),
    ]
    // A video that's neither of those still comes out as an MP4 (the
    // compatible representation), and a photo as JPEG.
    let movie = provider.hasItemConformingToTypeIdentifier("public.movie")
    let pick = known.first { provider.hasItemConformingToTypeIdentifier($0.type) } ?? (movie ? known[4] : known[1])
    provider.loadFileRepresentation(forTypeIdentifier: pick.type) { url, error in
      // The temporary file is deleted once this returns: copy it now.
      guard let url = url else {
        return done(.failure(error ?? NSError(domain: "SignalGuilds", code: 2,
                                              userInfo: [NSLocalizedDescriptionKey: "Couldn't read the photo"])))
      }
      let stem = (provider.suggestedName ?? "").isEmpty ? "photo" : provider.suggestedName!
      done(Result { try FilesChannel.copyIn(url, name: "\(stem).\(pick.ext)", mime: pick.mime) })
    }
  }
}

/// The "signal_guilds/audio" channel (see lib/voice.dart): record a voice
/// message as AAC in an .m4a (what Signal's apps send) and play one back.
/// The microphone is asked for the first time recording starts.
final class AudioChannel: NSObject {
  private let channel: FlutterMethodChannel
  private var recorder: AVAudioRecorder?
  private var player: AVAudioPlayer?
  private var playing: String?

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "signal_guilds/audio", binaryMessenger: messenger)
    super.init()
    channel.setMethodCallHandler { [weak self] call, result in self?.handle(call, result) }
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    do {
      switch call.method {
      case "record": record(result)
      case "stopRecord": result(stopRecord())
      case "cancelRecord":
        if let r = recorder {
          r.stop()
          r.deleteRecording()
          recorder = nil
        }
        result(nil)
      case "play": result(try play(args["path"] as? String ?? ""))
      case "pause":
        player?.pause()
        result(nil)
      case "seek":
        player?.currentTime = TimeInterval(args["ms"] as? Int ?? 0) / 1000
        result(nil)
      case "status": result(status())
      case "stop":
        player?.stop()
        player = nil
        playing = nil
        result(nil)
      default: result(FlutterMethodNotImplemented)
      }
    } catch {
      result(FlutterError(code: "audio", message: error.localizedDescription, details: nil))
    }
  }

  private func record(_ result: @escaping FlutterResult) {
    let session = AVAudioSession.sharedInstance()
    switch session.recordPermission {
    case .granted:
      do { result(try startRecording()) } catch {
        result(FlutterError(code: "audio", message: error.localizedDescription, details: nil))
      }
    case .denied:
      result(FlutterError(code: "denied", message: "Microphone access is off for sigcord", details: nil))
    default:
      // The press that asked is over by now: report, don't record.
      session.requestRecordPermission { granted in
        DispatchQueue.main.async {
          result(granted ? nil : FlutterError(code: "denied", message: "Microphone access is off for sigcord", details: nil))
        }
      }
    }
  }

  private func startRecording() throws -> String {
    player?.stop()
    player = nil
    playing = nil
    let session = AVAudioSession.sharedInstance()
    try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetooth])
    try session.setActive(true)
    let dir = FilesChannel.outgoingDir.appendingPathComponent(UUID().uuidString, isDirectory: true)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let url = dir.appendingPathComponent("voice-message.m4a")
    let settings: [String: Any] = [
      AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
      AVSampleRateKey: 44100,
      AVNumberOfChannelsKey: 1,
      AVEncoderBitRateKey: 64000,
    ]
    let r = try AVAudioRecorder(url: url, settings: settings)
    guard r.record() else { throw NSError(domain: "audio", code: 1, userInfo: [NSLocalizedDescriptionKey: "Couldn't start recording"]) }
    recorder = r
    return url.path
  }

  private func stopRecord() -> [String: Any]? {
    guard let r = recorder else { return nil }
    let ms = Int(r.currentTime * 1000)
    r.stop()
    recorder = nil
    // A call stops it before we do (the file is closed, whole), and its time
    // is 0 then, as if the hold had been too short to send.
    return ["path": r.url.path, "ms": ms > 0 ? ms : Self.length(of: r.url)]
  }

  /// How long the recording at [url] is, in ms: 0 without one.
  static func length(of url: URL) -> Int {
    guard let f = try? AVAudioFile(forReading: url) else { return 0 }
    return Int(Double(f.length) / f.fileFormat.sampleRate * 1000)
  }

  private func play(_ path: String) throws -> [String: Any] {
    if let p = player, playing == path {
      p.play()
      return status()
    }
    guard path.hasPrefix(NSTemporaryDirectory()) || path.hasPrefix(FilesChannel.sharedDir.path),
      FileManager.default.fileExists(atPath: path)
    else { throw NSError(domain: "audio", code: 2, userInfo: [NSLocalizedDescriptionKey: "not a cached file"]) }
    try AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio)
    try AVAudioSession.sharedInstance().setActive(true)
    let p = try AVAudioPlayer(contentsOf: URL(fileURLWithPath: path))
    p.prepareToPlay()
    p.play()
    player = p
    playing = path
    return status()
  }

  private func status() -> [String: Any] {
    guard let p = player else { return ["playing": false, "position": 0, "duration": 0, "path": ""] }
    return ["playing": p.isPlaying, "position": Int(p.currentTime * 1000), "duration": Int(p.duration * 1000), "path": playing ?? ""]
  }
}

// The "signal_guilds/notify" channel is NotifyChannel, in Notify.swift, and
// "signal_guilds/calls" is CallsChannel, in Calls.swift.
