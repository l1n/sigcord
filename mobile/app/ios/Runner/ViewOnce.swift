import AVFoundation
import Flutter
import UIKit

/// The "signal_guilds/view_once" channel (lib/view_once.dart; DESIGN.md,
/// View-once media). iOS can't stop a screenshot, so while a view-once
/// photo shows we watch for the screen being recorded or mirrored
/// (UIScreen.isCaptured) and tell Dart, which covers it. "playVideo" plays
/// a view-once video once, full screen, with nothing but ✕, covered the
/// same way; it answers when the player closes, and Dart then has the core
/// delete the file.
final class ViewOnceChannel: NSObject {
  private let channel: FlutterMethodChannel
  private let root: () -> UIViewController?
  private var watching: NSObjectProtocol?

  init(messenger: FlutterBinaryMessenger, root: @escaping () -> UIViewController?) {
    channel = FlutterMethodChannel(name: "signal_guilds/view_once", binaryMessenger: messenger)
    self.root = root
    super.init()
    channel.setMethodCallHandler { [weak self] call, result in
      guard let self else { return result(nil) }
      let args = call.arguments as? [String: Any] ?? [:]
      switch call.method {
      case "secure":
        self.watch(args["on"] as? Bool == true)
        result(UIScreen.main.isCaptured)
      case "playVideo":
        guard let path = args["path"] as? String, var top = self.root() else {
          return result(FlutterError(code: "no_path", message: "no video to play", details: nil))
        }
        while let shown = top.presentedViewController { top = shown }
        let player = ViewOnceVideoController(url: URL(fileURLWithPath: path)) { result(nil) }
        player.modalPresentationStyle = .fullScreen
        top.present(player, animated: true)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }

  private func watch(_ on: Bool) {
    if let w = watching {
      NotificationCenter.default.removeObserver(w)
      watching = nil
    }
    guard on else { return }
    watching = NotificationCenter.default.addObserver(
      forName: UIScreen.capturedDidChangeNotification, object: nil, queue: .main
    ) { [weak self] _ in
      self?.channel.invokeMethod("captured", arguments: UIScreen.main.isCaptured)
    }
  }
}

/// A view-once video, played once: no controls, no save or share, covered
/// while the screen is captured. It ends when the video does, on ✕, or when
/// the app goes out of view.
final class ViewOnceVideoController: UIViewController {
  private let player: AVPlayer
  private let layerView = PlayerView()
  private let cover = UILabel()
  private var done: (() -> Void)?
  private var observers: [NSObjectProtocol] = []

  init(url: URL, done: @escaping () -> Void) {
    player = AVPlayer(url: url)
    self.done = done
    super.init(nibName: nil, bundle: nil)
  }

  required init?(coder: NSCoder) { fatalError("not from a storyboard") }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .black
    view.accessibilityLabel = "View-once video"
    layerView.playerLayer.player = player
    layerView.playerLayer.videoGravity = .resizeAspect
    layerView.frame = view.bounds
    layerView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(layerView)

    cover.text = "Hidden while your screen is being recorded or shared"
    cover.textColor = UIColor(white: 1, alpha: 0.8)
    cover.textAlignment = .center
    cover.numberOfLines = 0
    cover.backgroundColor = .black
    cover.frame = view.bounds
    cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(cover)

    let close = UIButton(type: .system)
    close.setImage(UIImage(systemName: "xmark"), for: .normal)
    close.tintColor = .white
    close.accessibilityLabel = "Close"
    close.addTarget(self, action: #selector(closeTapped), for: .touchUpInside)
    close.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(close)
    NSLayoutConstraint.activate([
      close.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
      close.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor, constant: -8),
      close.widthAnchor.constraint(equalToConstant: 44),
      close.heightAnchor.constraint(equalToConstant: 44),
    ])

    let nc = NotificationCenter.default
    observers = [
      nc.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: player.currentItem, queue: .main) { [weak self] _ in self?.close() },
      nc.addObserver(forName: .AVPlayerItemFailedToPlayToEndTime, object: player.currentItem, queue: .main) { [weak self] _ in self?.close() },
      nc.addObserver(forName: UIScreen.capturedDidChangeNotification, object: nil, queue: .main) { [weak self] _ in self?.showCaptured() },
      // Out of view (the app switcher's snapshot comes next): blank, then end.
      nc.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
        self?.layerView.isHidden = true
      },
      nc.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { [weak self] _ in self?.close() },
      nc.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in self?.showCaptured() },
    ]
    showCaptured()
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    player.play()
  }

  private func showCaptured() {
    let captured = UIScreen.main.isCaptured
    cover.isHidden = !captured
    layerView.isHidden = captured
  }

  @objc private func closeTapped() { close() }

  private func close() {
    guard let done else { return }
    self.done = nil
    player.pause()
    player.replaceCurrentItem(with: nil)
    observers.forEach { NotificationCenter.default.removeObserver($0) }
    observers = []
    dismiss(animated: true) { done() }
  }
}

/// A view whose layer plays video.
private final class PlayerView: UIView {
  override class var layerClass: AnyClass { AVPlayerLayer.self }
  var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
}
