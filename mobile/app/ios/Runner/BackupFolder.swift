import Flutter
import UIKit

/// The folder with Signal's own backup, chosen in the system's document
/// picker: read where it is (not copied in), so its access is held until
/// the next one is chosen or the app ends. Rust reads it by its path
/// (guild_core::backup_import).
final class BackupFolder: NSObject, UIDocumentPickerDelegate {
  static let shared = BackupFolder()

  private var pending: FlutterResult?
  private var open: URL?

  /// Answers the folder's path, or nil if none was chosen.
  func pick(on top: UIViewController, _ result: @escaping FlutterResult) {
    guard pending == nil else {
      result(FlutterError(code: "busy", message: "A picker is already open", details: nil))
      return
    }
    pending = result
    let picker = UIDocumentPickerViewController(documentTypes: ["public.folder"], in: .open)
    picker.delegate = self
    picker.allowsMultipleSelection = false
    top.present(picker, animated: true)
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    guard let url = urls.first else { return finish(nil) }
    open?.stopAccessingSecurityScopedResource()
    open = url.startAccessingSecurityScopedResource() ? url : nil
    finish(url.path)
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    finish(nil)
  }

  /// The picker's being closed for us (AppLock.swift).
  func giveUp() { finish(nil) }

  private func finish(_ path: String?) {
    pending?(path)
    pending = nil
  }
}
