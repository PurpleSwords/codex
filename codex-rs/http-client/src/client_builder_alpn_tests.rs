use super::HttpClientBuilder;
use super::ProxyRouting;
use codex_utils_rustls_provider::ensure_rustls_crypto_provider;
use pretty_assertions::assert_eq;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn default_tls_prefers_http2() {
    assert_negotiated_protocol(&[b"h2", b"http/1.1"], b"h2").await;
}

#[tokio::test]
async fn default_tls_accepts_http11_only_server() {
    assert_negotiated_protocol(&[b"http/1.1"], b"http/1.1").await;
}

async fn assert_negotiated_protocol(protocols: &[&[u8]], expected: &[u8]) {
    ensure_rustls_crypto_provider();
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let trusted = reqwest::Certificate::from_der(cert.cert.der()).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der());
    let mut config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert.cert.der().clone()], key.into())
        .unwrap();
    config.alpn_protocols = protocols.iter().map(|protocol| protocol.to_vec()).collect();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let deadline = Duration::from_secs(10);
    let client = HttpClientBuilder::new()
        .reqwest_builder(ProxyRouting::Direct)
        .add_root_certificate(trusted)
        .resolve("localhost", address)
        .timeout(deadline)
        .build()
        .unwrap();
    let server = async move {
        let (socket, _) = listener.accept().await.unwrap();
        let stream = socket.into_std().unwrap();
        tokio::task::spawn_blocking(move || {
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(deadline)).unwrap();
            stream.set_write_timeout(Some(deadline)).unwrap();
            let mut tls = rustls::ServerConnection::new(Arc::new(config)).unwrap();
            tls.complete_io(&mut &stream).unwrap();
            tls.alpn_protocol().map(<[u8]>::to_vec)
        })
        .await
        .unwrap()
    };
    let request = client
        .get(format!("https://localhost:{}/", address.port()))
        .send();
    let (negotiated, _) = tokio::time::timeout(deadline, async { tokio::join!(server, request) })
        .await
        .expect("local TLS handshake timed out");
    assert_eq!(negotiated.as_deref(), Some(expected));
}
