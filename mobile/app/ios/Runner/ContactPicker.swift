import Contacts
import ContactsUI
import Flutter

/// Someone from the phone's own contacts, for a contact card
/// (lib/share_contact.dart, docs/design/contact-cards.md). iOS's own list
/// runs outside the app and hands over the one picked: no permission, and
/// nothing of the others reaches us.
final class ContactPicker: NSObject, CNContactPickerDelegate {
  static let shared = ContactPicker()

  private var pending: FlutterResult?

  /// Answers {name, organization, numbers, emails, addresses}, each of the
  /// last three [{value, label}], or nil if none was picked.
  func pick(on top: UIViewController, _ result: @escaping FlutterResult) {
    guard pending == nil else {
      result(FlutterError(code: "busy", message: "A picker is already open", details: nil))
      return
    }
    pending = result
    let picker = CNContactPickerViewController()
    picker.delegate = self
    top.present(picker, animated: true)
  }

  func contactPicker(_ picker: CNContactPickerViewController, didSelect contact: CNContact) {
    finish(ContactPicker.card(contact))
  }

  func contactPickerDidCancel(_ picker: CNContactPickerViewController) {
    finish(nil)
  }

  /// The picker's being closed for us (AppLock.swift).
  func giveUp() { finish(nil) }

  private func finish(_ card: [String: Any]?) {
    pending?(card)
    pending = nil
  }

  private static func card(_ c: CNContact) -> [String: Any] {
    [
      "name": CNContactFormatter.string(from: c, style: .fullName) ?? "",
      "organization": c.organizationName,
      "numbers": c.phoneNumbers.map { ["value": $0.value.stringValue, "label": label($0.label)] },
      "emails": c.emailAddresses.map { ["value": $0.value as String, "label": label($0.label)] },
      "addresses": c.postalAddresses.map { a in
        // Its lines, as one.
        let lines = CNPostalAddressFormatter.string(from: a.value, style: .mailingAddress).split(whereSeparator: \.isNewline)
        return ["value": lines.joined(separator: ", "), "label": label(a.label)]
      },
    ]
  }

  /// Signal's three kinds by the names core knows them by, else the
  /// phone's.
  private static func label(_ l: String?) -> String {
    switch l {
    case nil: return ""
    case CNLabelHome: return "Home"
    case CNLabelWork: return "Work"
    case CNLabelPhoneNumberMobile, CNLabelPhoneNumberiPhone: return "Mobile"
    case let l?: return CNLabeledValue<NSString>.localizedString(forLabel: l)
    }
  }
}
