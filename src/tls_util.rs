//! TLS client config matching Go `buildCredentials` behavior.

use std::fs::File;
use std::io::BufReader;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, ServerName, UnixTime,
};
use rustls::{ClientConfig, DigitallySignedStruct, Error as TlsError, RootCertStore, SignatureScheme};

#[derive(Debug)]
struct NoVerify;

impl ServerCertVerifier for NoVerify {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
            .to_vec()
    }
}

pub struct TlsOptions<'a> {
    pub no_verify: bool,
    pub ca_cert: &'a str,
    pub client_cert: &'a str,
    pub client_key: &'a str,
    pub server_name: &'a str,
    pub alpn_h2: bool,
}

pub fn build_client_config(opts: &TlsOptions<'_>) -> Result<Arc<ClientConfig>, String> {
    let provider = rustls::crypto::ring::default_provider();
    let _ = provider.clone().install_default();

    let builder = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("failed to initialize tls credentials. error={e}"))?;

    let builder = if opts.no_verify {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerify))
    } else {
        let mut roots = RootCertStore::empty();
        if !opts.ca_cert.is_empty() {
            let f = File::open(opts.ca_cert).map_err(|e| {
                format!(
                    "failed to load root CA certificates from file ({}) error={e}",
                    opts.ca_cert
                )
            })?;
            let mut reader = BufReader::new(f);
            let certs: Vec<CertificateDer<'static>> =
                rustls_pemfile::certs(&mut reader)
                    .collect::<Result<_, _>>()
                    .map_err(|e| {
                        format!(
                            "failed to load root CA certificates from file ({}) error={e}",
                            opts.ca_cert
                        )
                    })?;
            if certs.is_empty() {
                return Err(format!("no root CA certs parsed from file {}", opts.ca_cert));
            }
            for c in certs {
                roots
                    .add(c)
                    .map_err(|e| format!("failed to add CA cert: {e}"))?;
            }
        } else {
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        }
        builder.with_root_certificates(roots)
    };

    let mut config = if !opts.client_cert.is_empty() || !opts.client_key.is_empty() {
        if opts.client_cert.is_empty() || opts.client_key.is_empty() {
            return Err(
                "tls client cert/key both required when either is set".to_string(),
            );
        }
        let cert_file = File::open(opts.client_cert).map_err(|e| {
            format!("failed to load tls client cert/key pair. error={e}")
        })?;
        let mut cert_reader = BufReader::new(cert_file);
        let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut cert_reader)
            .collect::<Result<_, _>>()
            .map_err(|e| format!("failed to load tls client cert/key pair. error={e}"))?;

        let key_file = File::open(opts.client_key).map_err(|e| {
            format!("failed to load tls client cert/key pair. error={e}")
        })?;
        let mut key_reader = BufReader::new(key_file);
        let key = rustls_pemfile::private_key(&mut key_reader)
            .map_err(|e| format!("failed to load tls client cert/key pair. error={e}"))?
            .ok_or_else(|| {
                "failed to load tls client cert/key pair. error=no private key".to_string()
            })?;

        builder
            .with_client_auth_cert(certs, PrivateKeyDer::from(key))
            .map_err(|e| format!("failed to load tls client cert/key pair. error={e}"))?
    } else {
        builder.with_no_client_auth()
    };

    if opts.alpn_h2 {
        config.alpn_protocols = vec![b"h2".to_vec()];
    }

    // Silence unused server_name here; caller picks ServerName for the handshake.
    let _ = opts.server_name;

    Ok(Arc::new(config))
}

pub fn server_name_for(
    override_name: &str,
    ipv6: bool,
) -> Result<ServerName<'static>, String> {
    if !override_name.is_empty() {
        return ServerName::try_from(override_name.to_string())
            .map_err(|e| format!("invalid -tls-server-name: {e}"));
    }
    // Loopback dial: prefer IP name so IP SANs work; many local certs use localhost.
    if ipv6 {
        ServerName::try_from("localhost")
            .map_err(|e| format!("invalid server name: {e}"))
    } else {
        ServerName::try_from("localhost")
            .map_err(|e| format!("invalid server name: {e}"))
    }
}
