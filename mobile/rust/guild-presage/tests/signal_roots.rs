//! The roots we trust Signal's servers by, in both of libsignal-service's
//! connections (our patched copy, third_party/presage/libsignal-service): the
//! web API with its websockets, and gRPC. docs/design/calls.md, Signal's roots.

#[path = "../../../../crates/guild-calls/tests/tls/picks_chain.rs"]
mod picks_chain;

use picks_chain::Server;
use presage::libsignal_service::configuration::{ServiceConfiguration, SignalServers};
use presage::libsignal_service::grpc::proto::chat::account::{accounts_anonymous_client::AccountsAnonymousClient, LookupUsernameHashRequest};
use presage::libsignal_service::grpc::GrpcChannels;
use presage::libsignal_service::push_service::PushService;
use rustls::pki_types::{pem::PemObject, CertificateDer};

fn trusting(roots: &[&str]) -> ServiceConfiguration {
    let mut cfg = ServiceConfiguration::from(SignalServers::Production);
    cfg.certificate_authorities = roots.iter().map(|r| r.to_string()).collect();
    cfg
}

/// Each can be read. The web API's client would end the app over one that
/// can't, and gRPC's would leave it out without a word.
#[test]
fn signal_roots_can_all_be_read() {
    for servers in [SignalServers::Production, SignalServers::Staging] {
        let cfg = ServiceConfiguration::from(servers);
        let mut store = rustls::RootCertStore::empty();
        for pem in &cfg.certificate_authorities {
            store.add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap()).unwrap();
        }
        assert_eq!(store.len(), 3, "{servers:?}");
        PushService::http_client(&cfg, "test");
    }
}

/// We offer ML-DSA, so that root must be in the list (picks_chain.rs).
#[tokio::test]
async fn the_web_api_takes_an_ml_dsa_chain_if_its_root_is_listed() {
    let server = Server::start("127.0.0.1");
    let url = format!("https://{}/", server.addr);
    let get = |roots: &[&str]| PushService::http_client(&trusting(roots), "test").get(&url).send();
    let r = get(&[&server.old_root, &server.new_root]).await.unwrap();
    assert_eq!((r.status().as_u16(), server.gave_new()), (204, true));
    assert!(server.heard().unwrap().starts_with("GET / "));

    let e = get(&[&server.old_root]).await.unwrap_err();
    assert!(server.gave_new() && format!("{e:?}").contains("InvalidCertificate"), "{e:?}");
    assert_eq!(server.heard(), None);
}

#[tokio::test]
async fn grpc_takes_an_ml_dsa_chain_if_its_root_is_listed() {
    // The server speaks no gRPC: what counts is whether we start to. One of
    // its own for each try, as a channel may connect again by itself.
    for listed in [true, false] {
        let server = Server::start("127.0.0.1");
        let mut roots = vec![server.old_root.as_str()];
        if listed {
            roots.push(&server.new_root);
        }
        let mut cfg = trusting(&roots);
        cfg.grpc_url = format!("https://{}", server.addr).parse().unwrap();
        let grpc = GrpcChannels::new(&cfg, None, "test").unwrap();
        AccountsAnonymousClient::new(grpc.unauthenticated()).lookup_username_hash(LookupUsernameHashRequest::default()).await.unwrap_err();
        let said = server.heard();
        assert!(server.gave_new());
        assert_eq!(said.is_some_and(|s| s.starts_with("PRI * HTTP/2.0")), listed);
    }
}
