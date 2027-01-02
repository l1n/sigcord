//! Signal's call server (SFU) has a certificate from Signal's own root, which
//! no public trust store has, so RingRTC's requests to Signal's hosts trust
//! exactly Signal's roots, as Signal's apps do (docs/design/calls.md,
//! Signal's roots). Other hosts keep the system's trust.

/// Who we say we are to the call server, which answers 400 to any request
/// without a User-Agent, whatever its token. Every Signal app's HTTP sends
/// one (Signal-Desktop names itself; Android's, iOS's and RingRTC's own
/// test client send their platform's); reqwest sends none unless told, so
/// every desktop peek and join got 400 (docs/design/calls.md, Signal's call
/// server). Ours, not a Signal app's.
pub const USER_AGENT: &str = concat!("sigcord-desktop/", env!("CARGO_PKG_VERSION"));

/// Signal's roots (certs/README.md): the one in use, and its successors.
pub(crate) const SIGNAL_ROOTS: [&str; 3] = [
    include_str!("../certs/signal/signal-root-ca-2022-01-26.pem"),
    include_str!("../certs/signal/signal-root-ca-2026-06-16.pem"),
    include_str!("../certs/signal/signal-root-ca-2026-12-04.pem"),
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
    Ok(reqwest::Client::builder().tls_certs_only(roots).https_only(true).redirect(reqwest::redirect::Policy::none()).user_agent(USER_AGENT))
}

/// The client for Signal's hosts.
pub(crate) fn signal_client() -> reqwest::Result<reqwest::Client> {
    pinned(&SIGNAL_ROOTS)?.build()
}

/// The client for any other host (a call server of the tests' own): the
/// system's trust, and the same User-Agent.
pub(crate) fn other_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder().user_agent(USER_AGENT).build()
}

#[cfg(test)]
#[path = "../tests/tls/picks_chain.rs"]
mod picks_chain;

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
                "83EF44580D6AC607E839028B49B3777365D7DE7121AA6447A5C3912E05C61BD2",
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
        fake_sfu_hearing().0
    }

    /// The same, saying what it was sent.
    fn fake_sfu_hearing() -> (SocketAddr, std::sync::mpsc::Receiver<String>) {
        let (heard, hear) = std::sync::mpsc::channel();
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
                let (config, heard) = (config.clone(), heard.clone());
                std::thread::spawn(move || {
                    let mut tls = rustls::StreamOwned::new(rustls::ServerConnection::new(config).unwrap(), tcp);
                    let mut buf = [0u8; 4096];
                    // A client that refuses the certificate ends it here.
                    if let Some(n) = tls.read(&mut buf).ok().filter(|n| *n > 0) {
                        let _ = heard.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                        let _ = tls.write_all(b"HTTP/1.1 204 No Content\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                        tls.conn.send_close_notify();
                        let _ = tls.flush();
                    }
                });
            }
        });
        (addr, hear)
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

    /// Signal's servers give whoever offers ML-DSA, as we do, the chain from
    /// that root, once they have one.
    #[tokio::test]
    async fn pinned_client_takes_an_ml_dsa_chain_from_its_root() {
        let host = "sfu.voip.signal.org";
        let sfu = picks_chain::Server::start(host);
        assert_eq!(get(pinned(&[&sfu.old_root, &sfu.new_root]).unwrap(), host, sfu.addr).await.unwrap(), 204);
        assert!(sfu.gave_new() && sfu.heard().is_some());
        let err = get(pinned(&[&sfu.old_root]).unwrap(), host, sfu.addr).await.unwrap_err();
        assert!(sfu.gave_new() && format!("{err:?}").contains("InvalidCertificate"), "{err:?}");
        assert_eq!(sfu.heard(), None);
    }

    /// Signal's call server turns away (400) any request without a
    /// User-Agent, before it looks at the token (see USER_AGENT).
    #[tokio::test]
    async fn signal_hosts_hear_who_we_are() {
        let (sfu, heard) = fake_sfu_hearing();
        assert_eq!(get(pinned(&[TEST_CA]).unwrap(), "sfu.voip.signal.org", sfu).await.unwrap(), 204);
        let request = heard.recv().unwrap().to_ascii_lowercase();
        assert!(request.contains(&format!("\r\nuser-agent: {}\r\n", USER_AGENT.to_ascii_lowercase())), "{request}");
        assert!(USER_AGENT.starts_with("sigcord-desktop/") && !USER_AGENT.contains("Signal"), "ours, not a Signal app's");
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

    /// Live: a peek with a made-up token, as our client sends it. Signal's
    /// call server says 401 (who are you?) once it gets a User-Agent, and
    /// 400 to anything without one, whatever the token: the 400 every
    /// peek and join got before USER_AGENT.
    /// `cargo nextest run -p guild-calls --run-ignored only live_sfu`
    #[tokio::test]
    #[ignore = "talks to Signal's call server"]
    async fn live_sfu_takes_our_peek() {
        use base64::Engine as _;
        let token = base64::engine::general_purpose::STANDARD.encode("2:2:00:00:0:0:00");
        let peek = signal_client().unwrap().get("https://sfu.voip.signal.org/v2/conference/participants").header("authorization", format!("Basic {token}"));
        let status = peek.send().await.unwrap().status().as_u16();
        assert_eq!(status, 401, "a made-up token is refused, not the request");
    }
}
