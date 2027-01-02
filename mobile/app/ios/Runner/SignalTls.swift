import Foundation
import Security

/// Signal's call server (SFU) has a certificate from Signal's own root, which
/// no public trust store has, so calls' requests to Signal's hosts trust
/// exactly Signal's roots, as Signal's apps do (docs/design/calls.md, Signal's
/// roots). Other hosts keep the system's trust. The roots are the Runner's
/// resources, from crates/guild-calls/certs/signal. Foundation and Security
/// only, so it builds on its own for a check on the Mac.
enum SignalTls {
  /// The root in use, and its successors (crates/guild-calls/certs/README.md).
  static let rootNames = ["signal-root-ca-2022-01-26", "signal-root-ca-2026-06-16", "signal-root-ca-2026-12-04"]

  /// Signal's roots, from the app's resources.
  static let roots: [SecCertificate] = load(from: .main)

  static func load(from bundle: Bundle) -> [SecCertificate] {
    rootNames.compactMap { name in
      guard let url = bundle.url(forResource: name, withExtension: "pem"),
        let pem = try? String(contentsOf: url, encoding: .utf8)
      else { return nil }
      return certificate(pem: pem)
    }
  }

  /// The certificate in a PEM file.
  static func certificate(pem: String) -> SecCertificate? {
    guard let body = pem.components(separatedBy: "-----BEGIN CERTIFICATE-----").dropFirst().first?
      .components(separatedBy: "-----END CERTIFICATE-----").first,
      let der = Data(base64Encoded: body, options: .ignoreUnknownCharacters)
    else { return nil }
    return SecCertificateCreateWithData(nil, der as CFData)
  }

  /// Whether `host` is one of Signal's (`*.signal.org`).
  static func isSignalHost(_ host: String) -> Bool {
    var h = host.lowercased()
    while h.hasSuffix(".") { h.removeLast() }
    return h.hasSuffix(".signal.org")
  }

  struct Untrusted: Error, CustomStringConvertible {
    let description: String
  }

  /// Throws unless `trust` (the server's, as `host`) chains to one of
  /// `anchors` and to nothing else: no system roots. The hostname is checked.
  static func evaluate(_ trust: SecTrust, host: String, anchors: [SecCertificate] = roots) throws {
    guard !anchors.isEmpty else { throw Untrusted(description: "none of Signal's roots loaded") }
    guard SecTrustSetPolicies(trust, SecPolicyCreateSSL(true, host as CFString)) == errSecSuccess,
      SecTrustSetAnchorCertificates(trust, anchors as CFArray) == errSecSuccess,
      SecTrustSetAnchorCertificatesOnly(trust, true) == errSecSuccess
    else { throw Untrusted(description: "couldn't set up the trust check") }
    var error: CFError?
    guard SecTrustEvaluateWithError(trust, &error) else {
      throw Untrusted(description: error.map { CFErrorCopyDescription($0) as String } ?? "not trusted")
    }
  }
}
