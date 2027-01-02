use crate::CaseFiles;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    net::SocketAddr,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

pub(crate) struct TlsListener {
    pub(crate) listener: tokio::net::TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
}
impl axum::serve::Listener for TlsListener {
    type Io = tokio_rustls::server::TlsStream<tokio::net::TcpStream>;
    type Addr = SocketAddr;
    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            match self.listener.accept().await {
                Ok((stream, address)) => match self.acceptor.accept(stream).await {
                    Ok(tls) => return (tls, address),
                    Err(_) => continue,
                },
                Err(_) => continue,
            }
        }
    }
    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}
pub(crate) const ACCOUNT_HOST: &str = "account-dev-erpx.jesadakorn.com";
pub(crate) const H001_HOST: &str = "acme.jesadakorn.com";
pub(crate) const H002_HOST: &str = "northstar.jesadakorn.com";
fn tls_material(
    dir: &Path,
    files: &mut CaseFiles,
    hosts: &[String],
) -> (PathBuf, PathBuf, PathBuf) {
    assert!(!hosts.is_empty(), "native TLS hosts unavailable");
    for host in hosts {
        assert!(
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'),
            "native TLS host invalid"
        );
    }
    let mut alt = String::from("[alt]\n");
    for (index, host) in hosts.iter().enumerate() {
        alt.push_str(&format!("DNS.{}={host}\n", index + 1));
    }
    let config = format!(
        "[req]\ndistinguished_name=dn\nx509_extensions=v3\nprompt=no\n[dn]\nCN={}\n[v3]\nsubjectAltName=@alt\n{alt}",
        hosts[0]
    );
    let config_path = dir.join("native-tls-openssl.cnf");
    let cert_pem_path = dir.join("native-tls-cert.pem");
    let key_pem_path = dir.join("native-tls-key.pem");
    let cert_der_path = dir.join("native-tls-cert.der");
    let key_der_path = dir.join("native-tls-key.der");
    let spki_pub_path = dir.join("native-tls-spki-pub.pem");
    let spki_der_path = dir.join("native-tls-spki.der");
    for path in [
        &config_path,
        &cert_pem_path,
        &key_pem_path,
        &cert_der_path,
        &key_der_path,
        &spki_pub_path,
        &spki_der_path,
    ] {
        files.0.push(path.clone());
    }
    {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&config_path)
            .expect("native TLS openssl config creation failed");
        file.write_all(config.as_bytes())
            .expect("native TLS openssl config write failed");
    }
    let cert_pem = cert_pem_path
        .to_str()
        .expect("native TLS cert path invalid");
    let key_pem = key_pem_path.to_str().expect("native TLS key path invalid");
    let cert_der = cert_der_path
        .to_str()
        .expect("native TLS cert path invalid");
    let key_der = key_der_path.to_str().expect("native TLS key path invalid");
    let spki_pub = spki_pub_path
        .to_str()
        .expect("native TLS spki path invalid");
    let spki_der = spki_der_path
        .to_str()
        .expect("native TLS spki path invalid");
    let config_file = config_path
        .to_str()
        .expect("native TLS config path invalid");
    for args in [
        vec![
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-keyout",
            key_pem,
            "-out",
            cert_pem,
            "-config",
            config_file,
        ],
        vec!["x509", "-in", cert_pem, "-outform", "DER", "-out", cert_der],
        vec![
            "pkcs8", "-topk8", "-nocrypt", "-in", key_pem, "-outform", "DER", "-out", key_der,
        ],
        vec![
            "x509", "-in", cert_pem, "-pubkey", "-noout", "-out", spki_pub,
        ],
        vec![
            "pkey", "-pubin", "-in", spki_pub, "-outform", "DER", "-out", spki_der,
        ],
    ] {
        let status = Command::new("openssl")
            .args(&args)
            .status()
            .expect("native TLS openssl unavailable");
        assert!(status.success(), "native TLS material generation failed");
    }
    fs::set_permissions(Path::new(key_pem), fs::Permissions::from_mode(0o600))
        .expect("native TLS key permissions failed");
    let mode = fs::metadata(Path::new(key_pem))
        .expect("native TLS key metadata unavailable")
        .permissions()
        .mode();
    assert!(mode & 0o077 == 0, "native TLS key permissions too open");
    (cert_der_path, key_der_path, spki_der_path)
}
pub(crate) async fn tls_listener(
    dir: &Path,
    files: &mut CaseFiles,
    hosts: &[String],
    address: SocketAddr,
) -> (TlsListener, String, String) {
    assert!(
        address.ip().is_loopback(),
        "native TLS listener must bind loopback only"
    );
    let (cert_path, key_path, spki_path) = tls_material(dir, files, hosts);
    let cert_der = fs::read(&cert_path).expect("native TLS certificate unavailable");
    let key_der = fs::read(&key_path).expect("native TLS key unavailable");
    let spki_der = fs::read(&spki_path).expect("native TLS public key unavailable");
    let fingerprint = Sha256::digest(&cert_der)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let spki_fingerprint = Sha256::digest(&spki_der)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("native TLS protocol versions unavailable")
    .with_no_client_auth()
    .with_single_cert(
        vec![cert_der.into()],
        rustls::pki_types::PrivateKeyDer::Pkcs8(key_der.into()),
    )
    .expect("native TLS certificate invalid");
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .expect("private case TLS listener unavailable");
    (
        TlsListener {
            listener,
            acceptor: tokio_rustls::TlsAcceptor::from(Arc::new(config)),
        },
        fingerprint,
        spki_fingerprint,
    )
}
