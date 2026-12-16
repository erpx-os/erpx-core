//! Owner-local axum ingress for the native anonymous public-form presentation.
//!
//! Transport facts only: a registered Host/Holding target and a bounded
//! form id. No session, cookie or work-context header is read. The injected
//! backend owns the read transaction; the default backend fails closed.
//! Route: `GET /api/v1/holdings/{slug}/marketing/public-forms/{formId}/presentation`
//! answering `200 {data:{...}}` with `Cache-Control: no-store`, mirroring
//! the retired Forms GET route (ids validated before any target lookup).
use super::domain;
use crate::adapters::native_public_form::domain::valid_id;
use erpx_platform_runtime_server::public::http_support::{
    header, routing::get as routing_get, serde_json, HeaderMap, HeaderValue, IntoResponse, Json,
    Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type PresentationFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

/// Composition binds the transaction + purchase witness behind this trait.
pub trait Backend: Send + Sync {
    fn presentation<'a>(&'a self, form_id: &'a str) -> PresentationFuture<'a>;
}

pub struct UnmountedBackend;

impl Backend for UnmountedBackend {
    fn presentation<'a>(&'a self, _form_id: &'a str) -> PresentationFuture<'a> {
        Box::pin(async { Err(domain::unavailable()) })
    }
}

pub struct Target {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn Backend>,
}

struct StateInner {
    targets: BTreeMap<(String, String), Target>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PUBLIC_FORM_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}
fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(domain::invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| domain::invalid()))
        .transpose()
}
fn status(error: &BusinessError) -> StatusCode {
    match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
fn error_response(error: BusinessError) -> Response {
    (
        status(&error),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}
fn data_response(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": value}))).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn presentation(
    State(state): State<Arc<StateInner>>,
    Path((slug, form_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    match presentation_inner(&state, &slug, &form_id, request).await {
        Ok(value) => data_response(value),
        Err(error) => error_response(error),
    }
}

async fn presentation_inner(
    state: &StateInner,
    slug: &str,
    form_id: &str,
    request: Request,
) -> Result<Value, BusinessError> {
    if !valid_slug(slug) || !valid_id(form_id) {
        return Err(domain::invalid());
    }
    let headers = request.headers().clone();
    let host = unique_header(&headers, header::HOST.as_str())?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    target.backend.presentation(form_id).await
}

/// Router over one injected backend per registered Holding target.
pub fn router(targets: Vec<Target>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/marketing/public-forms/{form_id}/presentation",
            routing_get(presentation),
        )
        .with_state(Arc::new(StateInner {
            targets: configured,
        })))
}

/// Router whose backends all fail closed until composition binds the real
/// purchase-wrapped backend per Holding.
pub fn router_unmounted(targets: Vec<(String, String)>) -> Result<Router, BusinessError> {
    router(
        targets
            .into_iter()
            .map(|(host, holding_slug)| Target {
                host,
                holding_slug,
                backend: Arc::new(UnmountedBackend),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_public_form::domain::{
        FormRow, MAX_SAFE_VERSION, MAX_TEXT_LEN,
    };
    use crate::adapters::native_public_presentation::application::{
        load, Unit, UnitFuture,
    };
    use crate::adapters::native_public_presentation::domain::{
        form_value, presentation_value, ContentRow, MediaRow,
    };
    use crate::adapters::native_public_submission::domain::Refs;
    use erpx_platform_runtime_server::public::http_support::{to_bytes, Body};
    use serde_json::json;
    use std::task::{Context, Poll, Waker};

    #[test]
    fn router_rejects_empty_duplicate_and_bad_slug_targets() {
        let target = || Target {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend: Arc::new(UnmountedBackend),
        };
        assert!(router(vec![target()]).is_ok());
        assert!(router(vec![]).is_err());
        assert!(router(vec![target(), target()]).is_err());
        let mut bad = target();
        bad.holding_slug = "Acme".into();
        assert!(router(vec![bad]).is_err());
    }

    #[test]
    fn status_pins_changed_not_ready_and_invalid_codes() {
        assert_eq!(status(&domain::changed()), StatusCode::CONFLICT);
        assert_eq!(status(&domain::not_ready()), StatusCode::NOT_FOUND);
        assert_eq!(status(&domain::missing()), StatusCode::NOT_FOUND);
        assert_eq!(status(&domain::invalid()), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            status(&domain::unavailable()),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn respond(response: Response) -> (StatusCode, Option<String>, String) {
        let status = response.status();
        let cache_control = response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let bytes = block_on(to_bytes(response.into_body(), 1 << 20)).expect("response body");
        (
            status,
            cache_control,
            String::from_utf8(bytes.to_vec()).expect("utf8 body"),
        )
    }

    fn request(hosts: &[&str]) -> Request {
        let mut builder = Request::builder();
        for host in hosts {
            builder = builder.header(header::HOST, (*host).to_owned());
        }
        builder.body(Body::empty()).expect("request")
    }

    fn state_with(backend: Arc<dyn Backend>) -> Arc<StateInner> {
        Arc::new(StateInner {
            targets: BTreeMap::from([(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                Target {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    backend,
                },
            )]),
        })
    }

    fn form_row() -> FormRow {
        FormRow {
            id: "form-1".into(),
            company_id: "co-1".into(),
            name: "Contact".into(),
            version: 2,
            preview_json: "{\"headline\":\"Hi\"}".into(),
            configuration_json: "{\"consentRequired\":true,\"contentAssetId\":\"content-1\",\"contentVersion\":2,\"mediaPublicationId\":\"publication-1\"}".into(),
        }
    }

    fn refs() -> Refs {
        Refs {
            consent_required: true,
            content: Some(("content-1".into(), 2)),
            media: Some("publication-1".into()),
        }
    }

    fn content_row() -> ContentRow {
        ContentRow {
            id: "content-1".into(),
            version: 2,
            preview_json: "{\"headline\":\"Hi\",\"summary\":\"Hello\"}".into(),
        }
    }

    fn media_row() -> MediaRow {
        MediaRow {
            id: "publication-1".into(),
            alt_text: "Acme mark".into(),
            revision: 1,
            derivative_media_type: "image/webp".into(),
        }
    }

    struct ValueBackend(Value);

    impl Backend for ValueBackend {
        fn presentation<'a>(&'a self, _: &'a str) -> PresentationFuture<'a> {
            let value = self.0.clone();
            Box::pin(async move { Ok(value) })
        }
    }

    fn ready_value() -> Value {
        let presentation =
            presentation_value(&refs(), Some(&content_row()), Some(&media_row())).unwrap();
        form_value(&form_row(), presentation).unwrap()
    }

    #[test]
    fn http_valid_request_returns_exact_data_body_and_no_store() {
        let state = state_with(Arc::new(ValueBackend(ready_value())));
        let result = block_on(presentation_inner(
            &state,
            "acme",
            "form-1",
            request(&["acme.example.test"]),
        ));
        let (status, cache_control, body) = respond(data_response(result.unwrap()));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache_control.as_deref(), Some("no-store"));
        assert_eq!(
            body,
            "{\"data\":{\"consentRequired\":true,\"id\":\"form-1\",\"name\":\"Contact\",\
             \"presentation\":{\"blockers\":[],\"content\":{\"headline\":\"Hi\",\"id\":\"content-1\",\
             \"summary\":\"Hello\",\"version\":2},\"media\":{\"altText\":\"Acme mark\",\
             \"id\":\"publication-1\",\"mediaType\":\"image/webp\",\"revision\":1},\"ready\":true},\
             \"preview\":{\"headline\":\"Hi\"},\"version\":2}}"
        );
    }

    #[test]
    fn http_invalid_slug_or_form_id_returns_exact_422_before_target_lookup() {
        let state = Arc::new(StateInner {
            targets: BTreeMap::new(),
        });
        let long_slug = "a".repeat(129);
        let long_form = "f".repeat(201);
        let cases: [(&str, &str); 7] = [
            ("Acme", "form-1"),
            ("", "form-1"),
            (long_slug.as_str(), "form-1"),
            ("acme", "bad id"),
            ("acme", long_form.as_str()),
            ("acme", ""),
            ("acme", "bad/slash"),
        ];
        for (slug, form_id) in cases {
            let error = block_on(presentation_inner(
                &state,
                slug,
                form_id,
                request(&["acme.example.test"]),
            ))
            .unwrap_err();
            assert_eq!(
                error.code, "MARKETING_PUBLIC_FORM_INVALID",
                "{slug}/{form_id}"
            );
            let (status, cache_control, body) = respond(error_response(error));
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(cache_control, None);
            assert_eq!(
                body,
                "{\"error\":{\"code\":\"MARKETING_PUBLIC_FORM_INVALID\",\
                 \"message\":\"Use a bounded public form id.\"}}"
            );
        }
    }

    #[test]
    fn http_unknown_target_and_unmounted_backend_fail_closed_exact_bodies() {
        let empty = Arc::new(StateInner {
            targets: BTreeMap::new(),
        });
        let error = block_on(presentation_inner(
            &empty,
            "acme",
            "form-1",
            request(&["acme.example.test"]),
        ))
        .unwrap_err();
        let (status, _, body) = respond(error_response(error));
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}"
        );
        let missing_host = block_on(presentation_inner(&empty, "acme", "form-1", request(&[])))
            .unwrap_err();
        assert_eq!(missing_host.code, "NOT_FOUND");
        let duplicate_host = block_on(presentation_inner(
            &empty,
            "acme",
            "form-1",
            request(&["a.example.test", "b.example.test"]),
        ))
        .unwrap_err();
        assert_eq!(duplicate_host.code, "MARKETING_PUBLIC_FORM_INVALID");

        let state = state_with(Arc::new(UnmountedBackend));
        let error = block_on(presentation_inner(
            &state,
            "acme",
            "form-1",
            request(&["acme.example.test"]),
        ))
        .unwrap_err();
        let (status, _, body) = respond(error_response(error));
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"MARKETING_PUBLIC_FORM_UNAVAILABLE\",\
             \"message\":\"The native Marketing form service is unavailable.\"}}"
        );
    }

    #[test]
    fn domain_pins_exact_valid_data_body_and_blocker_filtering() {
        assert_eq!(
            ready_value(),
            json!({
                "id": "form-1",
                "name": "Contact",
                "version": 2,
                "preview": {"headline": "Hi"},
                "presentation": {
                    "ready": true,
                    "blockers": [],
                    "content": {
                        "id": "content-1",
                        "version": 2,
                        "headline": "Hi",
                        "summary": "Hello"
                    },
                    "media": {
                        "id": "publication-1",
                        "altText": "Acme mark",
                        "revision": 1,
                        "mediaType": "image/webp"
                    }
                },
                "consentRequired": true,
            })
        );
        // Blockers keep only the two producer codes, content-then-media.
        let only_content =
            presentation_value(&refs(), None, Some(&media_row())).unwrap();
        assert_eq!(
            only_content,
            json!({
                "ready": false,
                "blockers": ["reviewed_content_unavailable"],
                "content": null,
                "media": {
                    "id": "publication-1",
                    "altText": "Acme mark",
                    "revision": 1,
                    "mediaType": "image/webp"
                }
            })
        );
        let only_media =
            presentation_value(&refs(), Some(&content_row()), None).unwrap();
        assert_eq!(only_media["ready"], false);
        assert_eq!(
            only_media["blockers"],
            json!(["approved_creative_unavailable"])
        );
        let both = presentation_value(&refs(), None, None).unwrap();
        assert_eq!(
            both["blockers"],
            json!([
                "reviewed_content_unavailable",
                "approved_creative_unavailable"
            ])
        );
        let bare = presentation_value(&Refs::default(), None, None).unwrap();
        assert_eq!(
            bare,
            json!({"ready": true, "blockers": [], "content": null, "media": null})
        );
    }

    #[test]
    fn domain_pins_media_bounds_and_optional_field_omission() {
        let media = |alt_text: &str, revision: i64, media_type: &str| MediaRow {
            id: "publication-1".into(),
            alt_text: alt_text.into(),
            revision,
            derivative_media_type: media_type.into(),
        };
        let render = |row: &MediaRow| {
            presentation_value(&refs(), Some(&content_row()), Some(row)).unwrap()
        };
        // Alt text bounds count UTF-16 units (JS String.length): an astral
        // character counts two, so 250 fit the 500 bound and 251 do not.
        assert!(render(&media(&"a".repeat(500), 1, "image/webp"))["media"]["altText"].is_string());
        assert!(render(&media(&"\u{1F600}".repeat(250), 1, "image/webp"))["media"]["altText"]
            .is_string());
        for bad_alt in [
            media(&"a".repeat(501), 1, "image/webp"),
            media(&"\u{1F600}".repeat(251), 1, "image/webp"),
            media("", 1, "image/webp"),
        ] {
            assert_eq!(
                presentation_value(&refs(), Some(&content_row()), Some(&bad_alt))
                    .unwrap_err()
                    .code,
                "MARKETING_PUBLIC_FORM_UNAVAILABLE"
            );
        }
        // Revision is omitted unless a JS-safe integer of at least 1.
        assert!(render(&media("Mark", 0, "image/webp"))["media"]
            .get("revision")
            .is_none());
        assert_eq!(
            render(&media("Mark", MAX_SAFE_VERSION, "image/webp"))["media"]["revision"],
            MAX_SAFE_VERSION
        );
        assert!(render(&media("Mark", MAX_SAFE_VERSION + 1, "image/webp"))["media"]
            .get("revision")
            .is_none());
        // Media type is omitted when empty, over 200 UTF-16 units, or when
        // it carries Cc control characters (including U+007F..U+009F).
        let omitted_types = [
            String::new(),
            "t".repeat(201),
            "bad\u{0001}type".into(),
            "bad\u{007F}type".into(),
            "bad\u{0085}type".into(),
        ];
        for omitted in &omitted_types {
            assert!(
                render(&media("Mark", 1, omitted))["media"]
                    .get("mediaType")
                    .is_none(),
                "{omitted:?}"
            );
        }
        assert_eq!(
            render(&media("Mark", 1, &"t".repeat(200)))["media"]["mediaType"],
            json!("t".repeat(200))
        );
    }

    #[test]
    fn domain_pins_content_bounds_and_headline_null_coercion() {
        let content = |id: &str, version: i64, preview_json: &str| ContentRow {
            id: id.into(),
            version,
            preview_json: preview_json.into(),
        };
        assert!(presentation_value(
            &refs(),
            Some(&content(&"c".repeat(180), 1, "{}")),
            Some(&media_row())
        )
        .is_ok());
        for bad in [
            content(&"c".repeat(181), 1, "{}"),
            content("content-1", 0, "{}"),
            content("content-1", MAX_SAFE_VERSION + 1, "{}"),
            content("bad id", 1, "{}"),
        ] {
            assert_eq!(
                presentation_value(&refs(), Some(&bad), Some(&media_row()))
                    .unwrap_err()
                    .code,
                "MARKETING_PUBLIC_FORM_UNAVAILABLE"
            );
        }
        let value = presentation_value(
            &refs(),
            Some(&content(
                "content-1",
                MAX_SAFE_VERSION,
                "{\"headline\":7,\"summary\":null}",
            )),
            Some(&media_row()),
        )
        .unwrap();
        assert_eq!(value["content"]["version"], MAX_SAFE_VERSION);
        assert_eq!(value["content"]["headline"], Value::Null);
        assert_eq!(value["content"]["summary"], Value::Null);
    }

    struct OneRow {
        row: Option<FormRow>,
        content: Option<ContentRow>,
        media: Option<MediaRow>,
    }

    impl Unit for OneRow {
        fn form<'a>(&'a mut self, _: &'a str) -> UnitFuture<'a, Option<FormRow>> {
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
        fn content<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> UnitFuture<'a, Option<ContentRow>> {
            let row = self.content.clone();
            Box::pin(async move { Ok(row) })
        }
        fn media<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> UnitFuture<'a, Option<MediaRow>> {
            let row = self.media.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    #[test]
    fn malformed_row_and_bad_preview_json_fail_closed_as_unavailable() {
        let presentation = json!({
            "ready": true, "blockers": [], "content": null, "media": null
        });
        let mut bad_rows = Vec::new();
        let mut row = form_row();
        row.id = "bad id".into();
        bad_rows.push(row);
        let mut row = form_row();
        row.name = String::new();
        bad_rows.push(row);
        let mut row = form_row();
        row.name = "a".repeat(513);
        bad_rows.push(row);
        let mut row = form_row();
        row.version = -1;
        bad_rows.push(row);
        let mut row = form_row();
        row.version = MAX_SAFE_VERSION + 1;
        bad_rows.push(row);
        let mut row = form_row();
        row.preview_json = String::new();
        bad_rows.push(row);
        let mut row = form_row();
        row.preview_json = format!("{{\"headline\":\"Hi\"}}{}", " ".repeat(MAX_TEXT_LEN));
        bad_rows.push(row);
        for preview in ["not-json", "[1,2]", "null", "123", "\"text\""] {
            let mut row = form_row();
            row.preview_json = preview.into();
            bad_rows.push(row);
        }
        for row in &bad_rows {
            assert_eq!(
                form_value(row, presentation.clone()).unwrap_err().code,
                "MARKETING_PUBLIC_FORM_UNAVAILABLE"
            );
        }
        // Through the application load path: the source-row gate upstream of
        // `form_value` rejects the malformed identity row, and a ready
        // presentation over a non-object preview fails in `form_value`.
        let mut row = form_row();
        row.name = String::new();
        assert_eq!(
            block_on(load(
                &mut OneRow {
                    row: Some(row),
                    content: Some(content_row()),
                    media: Some(media_row()),
                },
                "form-1"
            ))
            .unwrap_err()
            .code,
            "MARKETING_PUBLIC_FORM_UNAVAILABLE"
        );
        let mut row = form_row();
        row.preview_json = "[1,2]".into();
        assert_eq!(
            block_on(load(
                &mut OneRow {
                    row: Some(row),
                    content: Some(content_row()),
                    media: Some(media_row()),
                },
                "form-1"
            ))
            .unwrap_err()
            .code,
            "MARKETING_PUBLIC_FORM_UNAVAILABLE"
        );
    }
}
