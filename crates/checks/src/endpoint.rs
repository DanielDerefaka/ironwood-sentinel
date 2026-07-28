//! Endpoint checks: read-only probes of a lightwalletd / Zaino gRPC endpoint.
//!
//! Implemented now:
//!   endpoint.reach — TCP connect
//!   endpoint.tls   — TLS handshake + ALPN h2 (gRPC requires HTTP/2)
//!
//! Next (needs the lightwalletd service proto via tonic):
//!   endpoint.lightd_info      — GetLightdInfo: version, chain, consensus branch id
//!   endpoint.branch_nu63      — branch id matches NU6.3 post-activation
//!   endpoint.tip_lag          — block height vs public chain tip
//!   endpoint.compact_ironwood — compact block at post-activation height has Ironwood fields
//!   endpoint.subtree_roots    — subtree roots served for the Ironwood pool
//!   endpoint.v6_roundtrip     — fetch + decode a v6 transaction
//!   endpoint.version_floor    — server version vs known-good list

use std::net::ToSocketAddrs;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::TlsConnector;

use crate::CheckResult;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Parse "host:port" (default port 443 if missing).
fn host_port(target: &str) -> (String, u16) {
    let t = target
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/');
    match t.rsplit_once(':') {
        Some((h, p)) => match p.parse() {
            Ok(port) => (h.to_string(), port),
            Err(_) => (t.to_string(), 443),
        },
        None => (t.to_string(), 443),
    }
}

/// endpoint.reach — can we open a TCP connection at all?
pub async fn check_reach(target: &str) -> CheckResult {
    const ID: &str = "endpoint.reach";
    const TITLE: &str = "TCP reachability";

    let (host, port) = host_port(target);
    let addr = format!("{host}:{port}");
    let resolved = match addr.to_socket_addrs() {
        Ok(mut it) => it.next(),
        Err(e) => return CheckResult::fail(ID, TITLE, format!("DNS resolution failed: {e}")),
    };
    let Some(sockaddr) = resolved else {
        return CheckResult::fail(ID, TITLE, "DNS returned no addresses");
    };

    match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(sockaddr)).await {
        Ok(Ok(_)) => CheckResult::pass(ID, TITLE, format!("connected to {sockaddr}")),
        Ok(Err(e)) => CheckResult::fail(ID, TITLE, format!("connect error: {e}")),
        Err(_) => CheckResult::fail(ID, TITLE, format!("timeout after {CONNECT_TIMEOUT:?}")),
    }
}

/// Install the ring CryptoProvider exactly once (rustls requires an explicit
/// choice when more than one provider feature is present in the dep graph).
fn init_crypto() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// endpoint.tls — TLS handshake succeeds and the server speaks HTTP/2 (gRPC).
pub async fn check_tls(target: &str) -> CheckResult {
    const ID: &str = "endpoint.tls";
    const TITLE: &str = "TLS handshake (ALPN h2)";
    init_crypto();

    let (host, port) = host_port(target);

    let mut roots = tokio_rustls::rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut config = tokio_rustls::rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    // gRPC requires HTTP/2; advertise h2 and check the server selects it.
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let connector = TlsConnector::from(Arc::new(config));

    let server_name = match ServerName::try_from(host.clone()) {
        Ok(n) => n,
        Err(e) => return CheckResult::fail(ID, TITLE, format!("invalid server name: {e}")),
    };

    let tcp = match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host.as_str(), port))).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return CheckResult::skip(ID, TITLE, format!("TCP failed first: {e}")),
        Err(_) => return CheckResult::skip(ID, TITLE, "TCP timeout before TLS"),
    };

    match tokio::time::timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp)).await {
        Ok(Ok(stream)) => {
            let (_, session) = stream.get_ref();
            let alpn = session
                .alpn_protocol()
                .map(|p| String::from_utf8_lossy(p).to_string());
            drop(stream); // closing the connection is enough; no bytes were written
            match alpn.as_deref() {
                Some("h2") => CheckResult::pass(ID, TITLE, "TLS OK, ALPN negotiated h2"),
                Some(other) => CheckResult::warn(
                    ID,
                    TITLE,
                    format!("TLS OK but ALPN selected {other} — gRPC needs h2"),
                ),
                None => CheckResult::warn(ID, TITLE, "TLS OK but no ALPN protocol negotiated"),
            }
        }
        Ok(Err(e)) => CheckResult::fail(ID, TITLE, format!("TLS handshake failed: {e}")),
        Err(_) => CheckResult::fail(ID, TITLE, "TLS handshake timeout"),
    }
}

/// Run all implemented endpoint checks in order.
pub async fn run_all(target: &str) -> Vec<CheckResult> {
    let mut out = Vec::new();
    out.push(check_reach(target).await);
    out.push(check_tls(target).await);

    // If transport is down, skip the gRPC layer with a clear reason.
    if out.iter().any(|r| r.status == crate::Status::Fail) {
        for (id, title) in [
            ("endpoint.lightd_info", "GetLightdInfo (vendor, version, chain)"),
            ("endpoint.sync", "Synced to chain tip"),
            ("endpoint.version_floor", "Server version meets Ironwood floor"),
            ("endpoint.ironwood_tree", "Ironwood commitment tree served"),
            ("endpoint.compact_ironwood", "Compact blocks carry Ironwood metadata"),
        ] {
            out.push(CheckResult::skip(id, title, "transport checks failed"));
        }
        return out;
    }

    let (host, port) = host_port(target);
    let mut probe = match crate::grpc::GrpcProbe::connect(&host, port).await {
        Ok(p) => p,
        Err(e) => {
            out.push(CheckResult::fail(
                "endpoint.grpc_connect",
                "gRPC channel established",
                e,
            ));
            return out;
        }
    };

    let (info_result, info) = probe.check_lightd_info().await;
    out.push(info_result);
    let activation = crate::grpc::GrpcProbe::activation_height(info.as_ref());
    if let Some(info) = &info {
        out.push(crate::grpc::GrpcProbe::check_sync(info));
        out.push(crate::grpc::GrpcProbe::check_version_floor(info));
        out.push(crate::grpc::GrpcProbe::check_branch_nu63(info, activation));
    }
    out.push(probe.check_ironwood_tree(activation).await);
    out.push(probe.check_compact_ironwood(activation).await);
    out
}
