//! A server on this computer that picks its certificate as Signal's does:
//! whoever offers ML-DSA gets the chain from the ML-DSA root, and others the
//! old one (Signal-Server's `BoringSslServerKeyManager`). Our TLS library
//! offers it unasked, so a list of ours without that root is refused though
//! the server still has the old chain (docs/design/calls.md, Signal's roots).
//!
//! Both roots are made up as the test runs, under one name, as Signal's are.
//! Included by the tests of each crate that trusts Signal's roots.

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose, SignatureAlgorithm};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::{ServerConfig, ServerConnection, SignatureScheme, StreamOwned};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

/// The root a chain comes from, as PEM, and the server's end of it.
struct Chain {
    root: String,
    key: Arc<CertifiedKey>,
}

fn chain(host: &str, root: &'static SignatureAlgorithm, leaf: &'static SignatureAlgorithm) -> Chain {
    let root_key = KeyPair::generate_for(root).unwrap();
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, "sigcord test root (not Signal)");
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    let root = params.self_signed(&root_key).unwrap();
    let leaf_key = KeyPair::generate_for(leaf).unwrap();
    let leaf = CertificateParams::new(vec![host.to_string()]).unwrap().signed_by(&leaf_key, &Issuer::new(params, root_key)).unwrap();
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
    let key = CertifiedKey::new(vec![leaf.der().clone()], aws_lc_rs::sign::any_supported_type(&key).unwrap());
    Chain { root: root.pem(), key: Arc::new(key) }
}

#[derive(Debug)]
struct Pick {
    old: Arc<CertifiedKey>,
    new: Arc<CertifiedKey>,
    gave_new: Arc<AtomicBool>,
}

impl ResolvesServerCert for Pick {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let new = hello.signature_schemes().contains(&SignatureScheme::ML_DSA_87);
        self.gave_new.store(new, Relaxed);
        Some(if new { &self.new } else { &self.old }.clone())
    }
}

pub struct Server {
    pub addr: SocketAddr,
    /// The roots, as the lists have them: the old chain's, and ML-DSA-87's.
    pub old_root: String,
    pub new_root: String,
    gave_new: Arc<AtomicBool>,
    heard: Receiver<Option<String>>,
}

impl Server {
    /// For `host`, answering 204 to an HTTP/1 request.
    pub fn start(host: &str) -> Server {
        let old = chain(host, &rcgen::PKCS_ECDSA_P256_SHA256, &rcgen::PKCS_ECDSA_P256_SHA256);
        let new = chain(host, &rcgen::PKCS_ML_DSA_87, &rcgen::PKCS_ML_DSA_87);
        let gave_new = Arc::new(AtomicBool::new(false));
        let mut config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Pick { old: old.key, new: new.key, gave_new: gave_new.clone() }));
        config.alpn_protocols = vec![b"http/1.1".to_vec(), b"h2".to_vec()];
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tell, heard) = channel();
        std::thread::spawn(move || {
            for tcp in listener.incoming().flatten() {
                let (config, tell) = (config.clone(), tell.clone());
                std::thread::spawn(move || {
                    let mut tls = StreamOwned::new(ServerConnection::new(config).unwrap(), tcp);
                    let mut buf = [0u8; 4096];
                    // A client that refuses the certificate ends it here.
                    let said = tls.read(&mut buf).ok().filter(|n| *n > 0).map(|n| String::from_utf8_lossy(&buf[..n]).into_owned());
                    let _ = tell.send(said);
                    let _ = tls.write_all(b"HTTP/1.1 204 No Content\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                    tls.conn.send_close_notify();
                    let _ = tls.flush();
                });
            }
        });
        Server { addr, old_root: old.root, new_root: new.root, gave_new, heard }
    }

    /// Whether the last one to connect offered ML-DSA, and so got that chain.
    pub fn gave_new(&self) -> bool {
        self.gave_new.load(Relaxed)
    }

    /// The start of what the next one to connect sent once it had taken the
    /// certificate; nothing if it hung up over it.
    pub fn heard(&self) -> Option<String> {
        self.heard.recv_timeout(Duration::from_secs(20)).expect("nobody connected")
    }
}
