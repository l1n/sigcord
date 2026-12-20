import UIKit
import UniformTypeIdentifiers

/// sigcord in iOS's share sheet (DESIGN.md, Sharing in from other apps).
/// It only copies what was shared into the share inbox (ShareInbox.swift)
/// and opens the app, whose share picker asks which chat it goes to, as
/// Android's does. Nothing here touches Signal or the Rust core: the app
/// sends it like anything else it sends.
final class ShareViewController: UIViewController {
  private let status = UILabel()
  private let spinner = UIActivityIndicatorView(style: .large)
  private let button = UIButton(type: .system)
  private var writer: ShareWriter?
  private var finished = false

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .systemBackground
    let title = UILabel()
    title.text = "sigcord"
    title.font = .preferredFont(forTextStyle: .headline)
    status.font = .preferredFont(forTextStyle: .body)
    status.textColor = .secondaryLabel
    status.numberOfLines = 0
    status.textAlignment = .center
    status.text = "Getting it ready for sigcord…"
    spinner.startAnimating()
    button.setTitle("Cancel", for: .normal)
    button.titleLabel?.font = .preferredFont(forTextStyle: .headline)
    button.addTarget(self, action: #selector(tapped), for: .touchUpInside)
    let stack = UIStackView(arrangedSubviews: [title, spinner, status, button])
    stack.axis = .vertical
    stack.alignment = .center
    stack.spacing = 16
    stack.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(stack)
    NSLayoutConstraint.activate([
      stack.centerYAnchor.constraint(equalTo: view.centerYAnchor),
      stack.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor, constant: 16),
      stack.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor, constant: -16),
    ])
    collect()
  }

  // MARK: taking the items

  private func collect() {
    let group = Bundle.main.object(forInfoDictionaryKey: ShareInbox.groupKey) as? String
    // Without the app group (a build signed without it) there's nowhere
    // the app could find the share: say so rather than lose it.
    guard let root = ShareInbox.root(group: group), let w = try? ShareWriter(root: root) else {
      NSLog("SGShare: no app group container")
      return end("This build of sigcord can’t take shares: it was built without its app group.", failed: true)
    }
    writer = w
    let items = extensionContext?.inputItems.compactMap { $0 as? NSExtensionItem } ?? []
    let loads = DispatchGroup()
    var order = 0
    for item in items {
      if let t = item.attributedContentText?.string {
        w.addText(t, order: order)
        order += 1
      }
      for p in item.attachments ?? [] {
        loads.enter()
        ShareViewController.load(p, order: order, into: w) { loads.leave() }
        order += 1
      }
    }
    loads.notify(queue: .main) { [weak self] in self?.commit() }
  }

  /// Copy one item in: a file (photo, video, audio, document) or text (a
  /// link, a note). `done` is called once, on any queue.
  static func load(_ p: NSItemProvider, order: Int, into w: ShareWriter, done: @escaping () -> Void) {
    let types = p.registeredTypeIdentifiers
    func conforms(_ t: UTType) -> Bool { types.contains { UTType($0)?.conforms(to: t) == true } }
    let media = conforms(.image) || conforms(.movie) || conforms(.audio)
    if !media && conforms(.fileURL) {
      p.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
        if let url = item as? URL { addFile(url, order: order, into: w) } else { w.fail() }
        done()
      }
    } else if !media && conforms(.url) {
      // A web link: it goes in the message's text, as on Android.
      p.loadItem(forTypeIdentifier: UTType.url.identifier, options: nil) { item, _ in
        if let url = item as? URL {
          if url.isFileURL { addFile(url, order: order, into: w) } else { w.addText(url.absoluteString, order: order) }
        } else if let s = item as? String {
          w.addText(s, order: order)
        } else {
          w.fail()
        }
        done()
      }
    } else if !media && conforms(.plainText) {
      // Text, or a text file (which comes as a URL or named bytes).
      p.loadItem(forTypeIdentifier: UTType.plainText.identifier, options: nil) { item, _ in
        switch item {
        case let s as String: w.addText(s, order: order)
        case let s as NSAttributedString: w.addText(s.string, order: order)
        case let url as URL where url.isFileURL: addFile(url, order: order, into: w)
        case let d as Data where !(p.suggestedName ?? "").isEmpty:
          w.addData(d, order: order, name: name(p, type: UTType.plainText.identifier, url: nil), mime: "text/plain")
        case let d as Data: w.addText(String(decoding: d, as: UTF8.self), order: order)
        default: w.fail()
        }
        done()
      }
    } else {
      loadFile(p, type: fileType(types), order: order, into: w, done: done)
    }
  }

  /// Formats every Signal client shows, picked first when an item offers
  /// several (Photos offers a HEIC photo as JPEG too), as the app's picker.
  private static let preferred = [
    "public.jpeg", "public.png", "com.compuserve.gif", "org.webmproject.webp", "public.mpeg-4", "com.apple.quicktime-movie",
  ]

  static func fileType(_ types: [String]) -> String {
    if let t = preferred.first(where: types.contains) { return t }
    return types.first { UTType($0)?.conforms(to: .data) == true } ?? types.first ?? UTType.data.identifier
  }

  private static func loadFile(_ p: NSItemProvider, type: String, order: Int, into w: ShareWriter, done: @escaping () -> Void) {
    p.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
      // The file is deleted when this returns: copy it now.
      if let url = url {
        w.addFile(url, order: order, name: name(p, type: type, url: url), mime: mime(type: type, name: url.lastPathComponent))
        return done()
      }
      // Some apps hand over only the item itself: bytes, or a picture.
      p.loadItem(forTypeIdentifier: type, options: nil) { item, _ in
        let n = name(p, type: type, url: item as? URL)
        switch item {
        case let url as URL where url.isFileURL: w.addFile(url, order: order, name: n, mime: mime(type: type, name: n))
        case let d as Data: w.addData(d, order: order, name: n, mime: mime(type: type, name: n))
        case let img as UIImage:
          if let png = img.pngData() {
            w.addData(png, order: order, name: (n as NSString).deletingPathExtension + ".png", mime: "image/png")
          } else {
            w.fail()
          }
        default: w.fail()
        }
        done()
      }
    }
  }

  private static func addFile(_ url: URL, order: Int, into w: ShareWriter) {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    w.addFile(url, order: order, name: url.lastPathComponent, mime: mime(type: nil, name: url.lastPathComponent))
  }

  /// The item's own name if it has one, with an extension for its type.
  static func name(_ p: NSItemProvider, type: String, url: URL?) -> String {
    let ut = UTType(type)
    var n = p.suggestedName ?? url?.lastPathComponent ?? ""
    if n.isEmpty {
      n = ut?.conforms(to: .image) == true ? "photo" : ut?.conforms(to: .movie) == true ? "video" : ut?.conforms(to: .audio) == true ? "audio" : "file"
    }
    if (n as NSString).pathExtension.isEmpty, let e = [url?.pathExtension, ut?.preferredFilenameExtension].compactMap({ $0 }).first(where: { !$0.isEmpty }) {
      n += "." + e
    }
    return n
  }

  static func mime(type: String?, name: String) -> String {
    if let m = type.flatMap({ UTType($0)?.preferredMIMEType }) { return m }
    let ext = (name as NSString).pathExtension
    return ext.isEmpty ? "" : UTType(filenameExtension: ext)?.preferredMIMEType ?? ""
  }

  // MARK: handing over

  private func commit() {
    guard !finished, let w = writer else { return }
    let shared: ShareManifest?
    do { shared = try w.commit() } catch {
      NSLog("SGShare: couldn't save the share: \(error.localizedDescription)")
      return end("Couldn’t save that for sigcord. Try again, or share it from inside sigcord.", failed: true)
    }
    guard let m = shared else {
      return end(w.failed > 0 ? "That couldn’t be shared: files over 100 MB can’t be sent on Signal." : "There was nothing sigcord could take from that.", failed: true)
    }
    NSLog("SGShare: saved \(m.files.count) file(s), text: \(!m.text.isEmpty), failed: \(m.failed)")
    status.text = "Opening sigcord…"
    button.isHidden = true
    openApp { [weak self] ok in
      guard let self = self, !self.finished else { return }
      if ok {
        self.finished = true
        self.extensionContext?.completeRequest(returningItems: nil)
      } else {
        // It waits in the inbox: the app takes it whenever it next comes
        // to the front.
        self.end("Saved for sigcord. Open sigcord to choose the chat: it waits there until you do.", failed: false)
      }
    }
  }

  /// Open the app with `sigcord://share`. An extension has no
  /// UIApplication.shared, but its responder chain ends in its own
  /// UIApplication, and that one's open(_:options:) still reaches other
  /// apps (the older openURL: answers NO since iOS 18). Apple doesn't
  /// promise this for share extensions, so a NO, or no answer within two
  /// seconds, counts as not opened.
  private func openApp(_ done: @escaping (Bool) -> Void) {
    var answered = false
    let answer = { (ok: Bool) in
      DispatchQueue.main.async {
        guard !answered else { return }
        answered = true
        done(ok)
      }
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 2) { answer(false) }
    var r: UIResponder? = self
    while let cur = r {
      if let app = cur as? UIApplication {
        app.open(ShareInbox.openURL, options: [:]) { ok in answer(ok) }
        return
      }
      r = cur.next
    }
    answer(false)
  }

  /// Stop working and show `text`, with Done.
  private func end(_ text: String, failed: Bool) {
    spinner.stopAnimating()
    spinner.isHidden = true
    status.text = text
    button.setTitle("Done", for: .normal)
    button.tag = failed ? 2 : 1
    button.isHidden = false
  }

  @objc private func tapped() {
    guard !finished else { return }
    finished = true
    switch button.tag {
    case 1: extensionContext?.completeRequest(returningItems: nil)
    case 2: extensionContext?.cancelRequest(withError: NSError(domain: NSCocoaErrorDomain, code: NSFileWriteUnknownError))
    default:
      // Cancel while loading: nothing reaches the inbox.
      writer?.discard()
      extensionContext?.cancelRequest(withError: NSError(domain: NSCocoaErrorDomain, code: NSUserCancelledError))
    }
  }
}
