//! Signal's call server (SFU) has a certificate from Signal's own root, which
//! no public trust store has, so RingRTC's requests to Signal's hosts trust
//! exactly Signal's roots, as Signal's apps do (docs/design/calls.md,
//! Signal's roots). Other hosts keep the system's trust.

/// Signal's roots (certs/README.md): the one in use, and its successor.
pub(crate) const SIGNAL_ROOTS: [&str; 2] = [
    include_str!("../certs/signal/signal-root-ca-2022-01-26.pem"),
    include_str!("../certs/signal/signal-root-ca-2026-06-16.pem"),
];

/// Whether `url` is on one of Signal's hosts (`*.signal.org`).
pub(crate) fn is_signal_host(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else { return false };
    url.host_str().is_some_and(|h| h.trim_end_matches('.').to_ascii_lowercase().ends_with(".signal.org"))
}

/// A client that trusts only `roots` (PEM): HTTPS only, and no redirects,
/// so it never carries Signal's trust (or headers) to another host.
pub(crate) fn pinned(roots: &[&str]) -> reqwest::Result<reqwest::ClientBuilder> {
    let roots = roots.iter().map(|pem| reqwest::Certificate::from_pem(pem.as_bytes())).collect::<reqwest::Result<Vec<_>>>()?;
    Ok(reqwest::Client::builder().tls_certs_only(roots).https_only(true).redirect(reqwest::redirect::Policy::none()))
}

/// The client for Signal's hosts.
pub(crate) fn signal_client() -> reqwest::Result<reqwest::Client> {
    pinned(&SIGNAL_ROOTS)?.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::SocketAddr;
    use std::sync::Arc;

    // Throwaway fixtures (tests/tls/gen.sh): a CA that isn't Signal's, and
    // the certificate it issued for sfu.voip.signal.org.
    const TEST_CA: &str = include_str!("../tests/tls/test-ca.pem");
    const SFU_CERT: &str = include_str!("../tests/tls/sfu-cert.pem");
    const SFU_KEY: &str = include_str!("../tests/tls/sfu-key.pem");

    #[test]
    fn signal_roots_are_the_ones_libsignal_trusts() {
        let fingerprints: Vec<String> = SIGNAL_ROOTS
            .iter()
            .map(|pem| hex::encode_upper(Sha256::digest(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap())))
            .collect();
        assert_eq!(
            fingerprints,
            [
                "DDB0F92BB95C8D6FD202EA6E8CC5CCD182B544F8CD696F47D580659DDC9DF65A",
                "2642F1F90B389FED2558D7324CA26D70E750B06F87C595C5DE955E2560821657",
            ]
        );
        signal_client().unwrap();
    }

    #[test]
    fn only_signal_hosts_are_pinned() {
        for url in ["https://sfu.voip.signal.org/v2/conference/participants", "https://SFU.voip.Signal.org./", "https://cdn.signal.org/x"] {
            assert!(is_signal_host(url), "{url}");
        }
        for url in ["http://127.0.0.1:8080/", "https://signal.org.example.com/", "https://evilsignal.org/", "https://example.com/?signal.org", "not a url"] {
            assert!(!is_signal_host(url), "{url}");
        }
    }

    /// A TLS server on loopback, as sfu.voip.signal.org with the test CA's
    /// certificate, answering 204 to whoever completes the handshake.
    fn fake_sfu() -> SocketAddr {
        let chain = vec![CertificateDer::from_pem_slice(SFU_CERT.as_bytes()).unwrap()];
        let key = PrivateKeyDer::from_pem_slice(SFU_KEY.as_bytes()).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .unwrap();
        let config = Arc::new(config);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for tcp in listener.incoming().flatten() {
                let config = config.clone();
                std::thread::spawn(move || {
                    let mut tls = rustls::StreamOwned::new(rustls::ServerConnection::new(config).unwrap(), tcp);
                    let mut buf = [0u8; 4096];
                    // A client that refuses the certificate ends it here.
                    if tls.read(&mut buf).is_ok_and(|n| n > 0) {
                        let _ = tls.write_all(b"HTTP/1.1 204 No Content\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                        tls.conn.send_close_notify();
                        let _ = tls.flush();
                    }
                });
            }
        });
        addr
    }

    /// GET `host` with `client`, its name resolving to the fake SFU.
    async fn get(client: reqwest::ClientBuilder, host: &str, sfu: SocketAddr) -> reqwest::Result<u16> {
        let client = client.resolve(host, sfu).build()?;
        Ok(client.get(format!("https://{host}:{}/", sfu.port())).send().await?.status().as_u16())
    }

    #[tokio::test]
    async fn pinned_client_takes_a_chain_from_its_root() {
        let sfu = fake_sfu();
        assert_eq!(get(pinned(&[TEST_CA]).unwrap(), "sfu.voip.signal.org", sfu).await.unwrap(), 204);
    }

    #[tokio::test]
    async fn signal_client_refuses_a_chain_from_any_other_root() {
        let sfu = fake_sfu();
        let err = get(pinned(&SIGNAL_ROOTS).unwrap(), "sfu.voip.signal.org", sfu).await.unwrap_err();
        assert!(format!("{err:?}").contains("UnknownIssuer"), "{err:?}");
    }

    #[tokio::test]
    async fn pinned_client_still_checks_the_name() {
        let sfu = fake_sfu();
        let err = get(pinned(&[TEST_CA]).unwrap(), "cdn.signal.org", sfu).await.unwrap_err();
        assert!(format!("{err:?}").contains("NotValidForName"), "{err:?}");
    }

    /// Live: one unauthenticated GET to Signal's SFU. Any HTTP status means
    /// the TLS handshake against Signal's roots worked.
    /// `cargo nextest run -p guild-calls --run-ignored only live_sfu`
    #[tokio::test]
    #[ignore = "talks to Signal's call server"]
    async fn live_sfu_handshake() {
        let status = signal_client().unwrap().get("https://sfu.voip.signal.org/").send().await.unwrap().status();
        println!("sfu.voip.signal.org answered {status}");
    }
}
