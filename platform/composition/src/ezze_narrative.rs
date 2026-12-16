//! Composition-owned HTTP transport for the Ezze narrative port.
//!
//! Mirrors the retired TypeScript `generateEzzeNarrative` fetch: POST to
//! [`EZZE_NARRATIVE_URL`] with `authorization: Bearer <credential>` and
//! `x-opencode-session: <session>` headers, a JSON body of model,
//! `max_tokens: 550` and system/user messages, redirect-as-error, a 15s
//! timeout and no caching (reqwest caches nothing). Every failure is
//! `Err(())` per the port; the runtime maps it to `Unavailable`. No
//! fallback text is ever fabricated here.

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use erpx_platform_runtime_server::public::executive_reads::{
    EZZE_NARRATIVE_MODEL, EZZE_NARRATIVE_URL, EzzeNarrativeResponse, EzzeNarrativeTransport,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use reqwest::{
    Client,
    header::{AUTHORIZATION, HeaderName, HeaderValue},
};
use serde_json::json;

const SESSION_HEADER: HeaderName = HeaderName::from_static("x-opencode-session");
const TIMEOUT: Duration = Duration::from_secs(15);

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EZZE_NARRATIVE_TRANSPORT_UNAVAILABLE",
        "Ezze narrative transport is unavailable.",
    )
}

/// reqwest-backed [`EzzeNarrativeTransport`], built like the composition
/// file-object store client: preconfigured rustls TLS, no proxy, redirects
/// never followed.
pub struct EzzeNarrativeHttpTransport {
    client: Client,
}

impl EzzeNarrativeHttpTransport {
    pub fn new() -> Result<Self, BusinessError> {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable())?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let client = Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .https_only(true)
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| unavailable())?;
        Ok(Self { client })
    }
}

impl EzzeNarrativeTransport for EzzeNarrativeHttpTransport {
    fn complete<'a>(
        &'a self,
        credential: &'a str,
        session: &'a str,
        system: &'a str,
        user: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<EzzeNarrativeResponse, ()>> + Send + 'a>> {
        Box::pin(async move {
            if credential.trim().is_empty()
                || session.trim().is_empty()
                || system.is_empty()
                || user.is_empty()
            {
                return Err(());
            }
            let authorization =
                HeaderValue::from_str(&format!("Bearer {credential}")).map_err(|_| ())?;
            let session = HeaderValue::from_str(session).map_err(|_| ())?;
            let body = json!({
                "model": EZZE_NARRATIVE_MODEL,
                "max_tokens": 550,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": user},
                ],
            });
            let response = self
                .client
                .post(EZZE_NARRATIVE_URL)
                .timeout(TIMEOUT)
                .header(AUTHORIZATION, authorization)
                .header(SESSION_HEADER, session)
                .json(&body)
                .send()
                .await
                .map_err(|_| ())?;
            // `redirect: "error"` in the TypeScript carrier.
            if response.status().is_redirection() {
                return Err(());
            }
            let status = response.status().as_u16();
            let body = response.text().await.map_err(|_| ())?;
            Ok(EzzeNarrativeResponse { status, body })
        })
    }
}
