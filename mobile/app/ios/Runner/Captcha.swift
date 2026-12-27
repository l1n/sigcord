import Flutter
import UIKit
import WebKit

/// The "signal_guilds/captcha" channel (lib/captcha.dart; DESIGN.md, Spam
/// checks): Signal's captcha page in a web view of our own, as Signal-iOS's
/// CaptchaView shows it. The page's last step opens
/// `signalcaptcha://<answer>`; the web view cancels that navigation rather
/// than follow it, so no other app (Signal itself) gets the answer, and
/// hands the link back to Dart. Closing it answers nil. The demo passes a
/// page of its own (`html`), never Signal's URL.
final class CaptchaChannel: NSObject {
  private let channel: FlutterMethodChannel
  private let root: () -> UIViewController?

  init(messenger: FlutterBinaryMessenger, root: @escaping () -> UIViewController?) {
    channel = FlutterMethodChannel(name: "signal_guilds/captcha", binaryMessenger: messenger)
    self.root = root
    super.init()
    channel.setMethodCallHandler { [weak self] call, result in
      guard call.method == "open" else { return result(FlutterMethodNotImplemented) }
      let args = call.arguments as? [String: Any] ?? [:]
      let html = args["html"] as? String
      let url = (args["url"] as? String).flatMap(URL.init(string:))
      guard html != nil || url != nil, var top = self?.root() else {
        return result(FlutterError(code: "no_page", message: "no page to show", details: nil))
      }
      while let shown = top.presentedViewController { top = shown }
      let page = CaptchaViewController(url: url, html: html) { link in result(link) }
      let nav = UINavigationController(rootViewController: page)
      nav.presentationController?.delegate = page
      top.present(nav, animated: true)
    }
  }
}

final class CaptchaViewController: UIViewController, WKNavigationDelegate, UIAdaptivePresentationControllerDelegate {
  private let url: URL?
  private let html: String?
  private var done: ((String?) -> Void)?
  private lazy var web: WKWebView = {
    // Nothing kept between checks.
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    return WKWebView(frame: .zero, configuration: config)
  }()

  init(url: URL?, html: String?, done: @escaping (String?) -> Void) {
    self.url = url
    self.html = html
    self.done = done
    super.init(nibName: nil, bundle: nil)
  }

  required init?(coder: NSCoder) { fatalError("not from a storyboard") }

  override func loadView() {
    web.navigationDelegate = self
    view = web
  }

  override func viewDidLoad() {
    super.viewDidLoad()
    title = "Verify you’re human"
    navigationItem.leftBarButtonItem = UIBarButtonItem(barButtonSystemItem: .cancel, target: self, action: #selector(cancel))
    if let html {
      web.loadHTMLString(html, baseURL: nil)
    } else if let url {
      web.load(URLRequest(url: url))
    }
  }

  @objc private func cancel() {
    finish(nil)
    dismiss(animated: true)
  }

  /// Closed for us (AppLock.swift).
  override func viewDidDisappear(_ animated: Bool) {
    super.viewDidDisappear(animated)
    finish(nil)
  }

  /// Swiped down.
  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    finish(nil)
  }

  private func finish(_ link: String?) {
    done?(link)
    done = nil
  }

  // As WebKit declares it (@MainActor), or it's a near miss and never called.
  func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void) {
    let scheme = action.request.url?.scheme?.lowercased() ?? ""
    if scheme == "signalcaptcha", let link = action.request.url?.absoluteString {
      decisionHandler(.cancel)
      finish(link)
      dismiss(animated: true)
      return
    }
    // Web pages load here; other links (another app's) go nowhere.
    decisionHandler(["https", "http", "about"].contains(scheme) ? .allow : .cancel)
  }
}
