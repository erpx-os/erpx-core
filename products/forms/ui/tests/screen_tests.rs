use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use erpx_client::{Transport, TransportResponse};
use erpx_forms_product_ui::port::{
    Config, Field, FormError, FormPort, HttpFormPort, Receipt, Submission,
};
use erpx_forms_product_ui::screens::{
    Attempt, AttemptPlan, EntryView, Invalid, View, attempt_plan, entry_text, entry_view,
    intro_text, invalid_fields, media_url, route_config, show_approved, view_for,
};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
struct Call {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

struct RecInner {
    calls: Mutex<Vec<Call>>,
    replies: Mutex<VecDeque<Result<(u16, String), String>>>,
}

#[derive(Clone)]
struct Rec {
    inner: Arc<RecInner>,
}

impl Rec {
    fn new(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            inner: Arc::new(RecInner {
                calls: Mutex::new(Vec::new()),
                replies: Mutex::new(replies.into_iter().collect()),
            }),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.inner.calls.lock().unwrap().clone()
    }

    fn next(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.inner.calls.lock().unwrap().push(Call {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: headers.to_vec(),
            body: body.to_owned(),
        });
        self.inner
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .map(|reply| reply.map(|(status, body)| TransportResponse { status, body }))
            .unwrap_or_else(|| Err("no scripted reply".to_owned()))
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.next("GET", url, headers, "")
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("POST", url, headers, body)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("PATCH", url, headers, body)
    }
}

fn config() -> Config {
    Config::new("https://acme.example.test", "acme", "form-1")
        .with_origin("https://acme.example.test")
}

fn submission() -> Submission {
    Submission {
        contact_name: "  Ada Lovelace  ".into(),
        contact_detail: "ada@example.test".into(),
        brief: "Please help with delivery".into(),
        consent: true,
        source: "Direct web form".into(),
        campaign_id: Some("camp-1".into()),
    }
}

fn ready_body() -> String {
    json!({"data":{"id":"form-1","name":"Contact","version":2,"preview":{"headline":"Preview hi","summary":"Preview sum"},"presentation":{"ready":true,"blockers":[],"content":{"id":"content-1","version":3,"headline":"Approved hi","summary":"Approved sum"},"media":{"id":"pub-1","altText":"Acme mark","revision":1}},"consentRequired":true}}).to_string()
}

fn err_body(code: &str, message: &str) -> String {
    json!({"error":{"code":code,"message":message}}).to_string()
}

fn header_names(call: &Call) -> Vec<String> {
    call.headers
        .iter()
        .map(|(name, _)| name.to_lowercase())
        .collect()
}

fn load_with(status: u16, body: &str) -> Result<erpx_forms_product_ui::Presentation, FormError> {
    let rec = Rec::new(vec![Ok((status, body.to_owned()))]);
    let port = HttpFormPort::new(rec.clone());
    port.load(&config())
}

#[test]
fn load_issues_only_the_by_id_get() {
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let port = HttpFormPort::new(rec.clone());
    let loaded = port.load(&config()).unwrap();
    assert_eq!(loaded.id, "form-1");
    assert_eq!(loaded.version, 2);
    assert_eq!(loaded.headline.as_deref(), Some("Approved hi"));
    assert_eq!(loaded.summary.as_deref(), Some("Approved sum"));
    assert_eq!(
        loaded.media.as_ref().map(|media| media.id.as_str()),
        Some("pub-1")
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/public/marketing/acme/form-1"
    );
    let names = header_names(&calls[0]);
    for forbidden in [
        "authorization",
        "cookie",
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-public-ip",
        "cf-connecting-ip",
        "x-forwarded-for",
    ] {
        assert!(!names.iter().any(|name| name == forbidden), "{forbidden}");
    }
    assert!(names.iter().any(|name| name == "host"));
}

#[test]
fn load_falls_back_to_preview_when_approved_content_is_invalid() {
    let body = json!({"data":{"id":"form-1","name":"Contact","version":2,"preview":{"headline":"Preview hi","summary":"Preview sum"},"presentation":{"ready":true,"blockers":[],"content":null,"media":{"id":"pub-1","altText":"Acme mark","revision":1}},"consentRequired":true}}).to_string();
    let loaded = load_with(200, &body).unwrap();
    assert_eq!(loaded.headline.as_deref(), Some("Preview hi"));
    assert_eq!(loaded.summary.as_deref(), Some("Preview sum"));
    assert!(intro_text(&loaded) == "Preview hi");
    assert!(show_approved(&loaded));
}

#[test]
fn load_maps_statuses_to_exact_semantics() {
    let not_found = load_with(404, &err_body("NOT_FOUND", "Not found.")).unwrap_err();
    assert!(matches!(not_found, FormError::NotFound(_)), "{not_found:?}");
    assert!(!not_found.retryable());

    let denied =
        load_with(403, &err_body("ORIGIN_FORBIDDEN", "Use the form website.")).unwrap_err();
    assert!(matches!(denied, FormError::Denied(_)), "{denied:?}");
    assert!(!denied.retryable());
    assert_eq!(denied.message(), "Use the form website.");

    let unauthenticated = load_with(401, &err_body("UNAUTHENTICATED", "Sign in.")).unwrap_err();
    assert!(matches!(unauthenticated, FormError::Denied(_)));
    assert!(!unauthenticated.retryable());

    let conflict = load_with(409, &err_body("FORM_READ_CHANGED", "Reload.")).unwrap_err();
    assert!(matches!(conflict, FormError::Conflict(_)));
    assert!(!conflict.retryable());

    let limited = load_with(429, &err_body("FORM_RATE_LIMIT", "Slow down.")).unwrap_err();
    assert!(matches!(limited, FormError::RateLimited(_)));
    assert!(!limited.retryable());

    for status in [400, 413, 415, 422] {
        let invalid = load_with(status, &err_body("INVALID", "Bad request.")).unwrap_err();
        assert!(
            matches!(invalid, FormError::Invalid(_)),
            "{status} {invalid:?}"
        );
        assert!(!invalid.retryable());
    }

    let unavailable = load_with(503, &err_body("UNAVAILABLE", "Down.")).unwrap_err();
    assert!(matches!(unavailable, FormError::Unavailable(_)));
    assert!(unavailable.retryable());
}

#[test]
fn load_transport_error_is_retryable_unavailable() {
    let rec = Rec::new(vec![Err("connection refused".into())]);
    let port = HttpFormPort::new(rec.clone());
    let error = port.load(&config()).unwrap_err();
    assert!(matches!(error, FormError::Unavailable(_)));
    assert!(error.retryable());
    assert_eq!(error.message(), "Form service is unavailable.");
}

#[test]
fn load_invalid_ids_make_no_call() {
    for (slug, form) in [
        ("Acme", "form-1"),
        ("acme", "bad id"),
        ("", "form-1"),
        ("acme", ""),
    ] {
        let rec = Rec::new(vec![Ok((200, ready_body()))]);
        let port = HttpFormPort::new(rec.clone());
        let bad = Config::new("https://acme.example.test", slug, form)
            .with_origin("https://acme.example.test");
        let error = port.load(&bad).unwrap_err();
        assert!(matches!(error, FormError::Invalid(_)), "{slug} {form}");
        assert!(rec.calls().is_empty(), "{slug} {form}");
    }
}

#[test]
fn load_rejects_wrong_id_unconsented_and_not_ready() {
    let wrong = ready_body().replace("\"id\":\"form-1\"", "\"id\":\"form-2\"");
    let error = load_with(200, &wrong).unwrap_err();
    assert!(matches!(error, FormError::Unavailable(_)), "{error:?}");

    let unconsented = ready_body().replace("\"consentRequired\":true", "\"consentRequired\":false");
    let error = load_with(200, &unconsented).unwrap_err();
    assert!(matches!(error, FormError::NotFound(_)), "{error:?}");

    let not_ready = ready_body().replace("\"ready\":true", "\"ready\":false");
    let error = load_with(200, &not_ready).unwrap_err();
    assert!(matches!(error, FormError::NotFound(_)), "{error:?}");

    let blocked = ready_body().replace(
        "\"blockers\":[]",
        "\"blockers\":[\"reviewed_content_unavailable\"]",
    );
    let error = load_with(200, &blocked).unwrap_err();
    assert!(matches!(error, FormError::NotFound(_)), "{error:?}");
}

#[test]
fn load_counts_name_bounds_in_unicode_scalars() {
    let name = "😀".repeat(512);
    let body = json!({"data":{"id":"form-1","name":name,"version":0,"preview":{},"presentation":{"ready":true,"blockers":[],"content":null,"media":null},"consentRequired":true}}).to_string();
    let loaded = load_with(200, &body).unwrap();
    assert_eq!(loaded.name.chars().count(), 512);

    let name = "😀".repeat(513);
    let body = json!({"data":{"id":"form-1","name":name,"version":0,"preview":{},"presentation":{"ready":true,"blockers":[],"content":null,"media":null},"consentRequired":true}}).to_string();
    let error = load_with(200, &body).unwrap_err();
    assert!(matches!(error, FormError::Unavailable(_)), "{error:?}");
}

#[test]
fn load_omits_malformed_media_but_keeps_form() {
    let body = ready_body().replace("\"altText\":\"Acme mark\"", "\"altText\":\"\"");
    let loaded = load_with(200, &body).unwrap();
    assert!(loaded.media.is_none());
    assert_eq!(
        media_url("https://acme.example.test", "acme", "pub-1"),
        "https://acme.example.test/api/public/holdings/acme/media-publications/pub-1/content"
    );
}

#[test]
fn submit_sends_by_id_post_without_versioned_key() {
    let rec = Rec::new(vec![Ok((
        201,
        json!({"data":{"id":"lead-1","status":"pending"}}).to_string(),
    ))]);
    let port = HttpFormPort::new(rec.clone());
    let receipt = port
        .submit(
            &config(),
            2,
            &submission(),
            "pubform-0123456789abcdef0123456789abcdef",
        )
        .unwrap();
    assert_eq!(receipt.id, "lead-1");
    assert_eq!(receipt.status, "pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "POST");
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/public/marketing/acme/form-1"
    );
    let body: Value = serde_json::from_str(&calls[0].body).unwrap();
    let object = body.as_object().unwrap();
    assert!(!object.contains_key("versioned"), "{body}");
    assert_eq!(object.get("formVersion"), Some(&json!(2)));
    assert_eq!(object.get("contactName"), Some(&json!("Ada Lovelace")));
    assert_eq!(object.get("consentAccepted"), Some(&json!(true)));
    assert_eq!(object.get("campaignId"), Some(&json!("camp-1")));
    let names = header_names(&calls[0]);
    assert!(names.iter().any(|name| name == "idempotency-key"));
    assert!(names.iter().any(|name| name == "origin"));
    assert!(names.iter().any(|name| name == "content-type"));
    assert!(!names.iter().any(|name| name == "authorization"));
    assert!(!names.iter().any(|name| name == "cookie"));
}

#[test]
fn submit_version_zero_omits_form_version() {
    let rec = Rec::new(vec![Ok((
        201,
        json!({"data":{"id":"lead-2","status":"pending"}}).to_string(),
    ))]);
    let port = HttpFormPort::new(rec.clone());
    port.submit(
        &config(),
        0,
        &submission(),
        "pubform-0123456789abcdef0123456789abcdef",
    )
    .unwrap();
    let calls = rec.calls();
    let body: Value = serde_json::from_str(&calls[0].body).unwrap();
    let object = body.as_object().unwrap();
    assert!(!object.contains_key("formVersion"), "{body}");
    assert!(!object.contains_key("versioned"), "{body}");
}

#[test]
fn submit_denied_and_invalid_are_failed_never_uncertain() {
    let attempt = Attempt {
        config: config(),
        form_version: 2,
        submission: submission(),
        key: "pubform-0123456789abcdef0123456789abcdef".into(),
        edits: 1,
    };
    let denied = FormError::Denied("Use the form website.".into());
    assert_eq!(
        view_for(Some(&attempt), Some(&Err(denied.clone())), 1),
        View::Failed(denied)
    );
    let invalid = FormError::Invalid("Bad request.".into());
    assert_eq!(
        view_for(Some(&attempt), Some(&Err(invalid.clone())), 1),
        View::Failed(invalid)
    );
    let down = FormError::Unavailable("Form service is unavailable.".into());
    assert_eq!(
        view_for(Some(&attempt), Some(&Err(down.clone())), 1),
        View::Uncertain(down)
    );
    assert_eq!(view_for(None, None, 0), View::Ready);
    assert_eq!(view_for(Some(&attempt), None, 1), View::Sending);
    let receipt = erpx_forms_product_ui::Receipt {
        id: "lead-1".into(),
        status: "pending".into(),
    };
    assert_eq!(
        view_for(Some(&attempt), Some(&Ok(Some(receipt.clone()))), 1),
        View::Recorded(receipt.clone(), true)
    );
    assert_eq!(
        view_for(Some(&attempt), Some(&Ok(Some(receipt))), 2),
        View::Recorded(
            erpx_forms_product_ui::Receipt {
                id: "lead-1".into(),
                status: "pending".into(),
            },
            false
        )
    );
}

#[test]
fn submit_http_denied_maps_without_retry() {
    let rec = Rec::new(vec![Ok((
        403,
        err_body("ORIGIN_FORBIDDEN", "Use the form website."),
    ))]);
    let port = HttpFormPort::new(rec.clone());
    let error = port
        .submit(
            &config(),
            2,
            &submission(),
            "pubform-0123456789abcdef0123456789abcdef",
        )
        .unwrap_err();
    assert!(matches!(error, FormError::Denied(_)), "{error:?}");
    assert!(!error.retryable());
}

#[test]
fn submit_scalar_bounds_and_bad_key_make_no_call() {
    let mut wide = submission();
    wide.contact_name = "é".repeat(160);
    assert!(wide.normalized().is_ok());
    wide.contact_name = "é".repeat(161);
    let rec = Rec::new(vec![Ok((
        201,
        json!({"data":{"id":"lead-3","status":"pending"}}).to_string(),
    ))]);
    let port = HttpFormPort::new(rec.clone());
    let error = port
        .submit(
            &config(),
            2,
            &wide,
            "pubform-0123456789abcdef0123456789abcdef",
        )
        .unwrap_err();
    assert!(matches!(error, FormError::Invalid(_)), "{error:?}");
    assert!(rec.calls().is_empty());

    let rec = Rec::new(vec![Ok((
        201,
        json!({"data":{"id":"lead-3","status":"pending"}}).to_string(),
    ))]);
    let port = HttpFormPort::new(rec.clone());
    let error = port
        .submit(&config(), 2, &submission(), "short")
        .unwrap_err();
    assert!(matches!(error, FormError::Invalid(_)), "{error:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn preview_fallback_without_media_hides_approved_landmark() {
    let body = json!({"data":{"id":"form-1","name":"Contact","version":2,"preview":{"headline":"Preview hi","summary":"Preview sum"},"presentation":{"ready":true,"blockers":[],"content":null,"media":null},"consentRequired":true}}).to_string();
    let loaded = load_with(200, &body).unwrap();
    assert_eq!(loaded.headline.as_deref(), Some("Preview hi"));
    assert_eq!(loaded.summary.as_deref(), Some("Preview sum"));
    assert!(!loaded.approved_text);
    assert!(!show_approved(&loaded));
}

#[test]
fn approved_text_without_media_shows_approved_landmark() {
    let body = json!({"data":{"id":"form-1","name":"Contact","version":2,"preview":{"headline":"Preview hi","summary":"Preview sum"},"presentation":{"ready":true,"blockers":[],"content":{"id":"content-1","version":3,"headline":"Approved hi","summary":"Approved sum"},"media":null},"consentRequired":true}}).to_string();
    let loaded = load_with(200, &body).unwrap();
    assert_eq!(loaded.headline.as_deref(), Some("Approved hi"));
    assert!(loaded.approved_text);
    assert!(show_approved(&loaded));
}

#[test]
fn preview_fallback_with_media_shows_approved_landmark() {
    let loaded = load_with(200, &ready_body()).unwrap();
    assert!(loaded.approved_text);
    assert!(show_approved(&loaded));
    let body = json!({"data":{"id":"form-1","name":"Contact","version":2,"preview":{"headline":"Preview hi","summary":"Preview sum"},"presentation":{"ready":true,"blockers":[],"content":null,"media":{"id":"pub-1","altText":"Acme mark","revision":1}},"consentRequired":true}}).to_string();
    let loaded = load_with(200, &body).unwrap();
    assert!(!loaded.approved_text);
    assert!(show_approved(&loaded));
}

#[test]
fn invalid_fields_marks_only_the_failed_field() {
    assert_eq!(
        invalid_fields(Some(Field::Name)),
        Invalid {
            name: true,
            ..Default::default()
        }
    );
    assert_eq!(
        invalid_fields(Some(Field::Detail)),
        Invalid {
            detail: true,
            ..Default::default()
        }
    );
    assert_eq!(
        invalid_fields(Some(Field::Brief)),
        Invalid {
            brief: true,
            ..Default::default()
        }
    );
    assert_eq!(
        invalid_fields(Some(Field::Consent)),
        Invalid {
            consent: true,
            ..Default::default()
        }
    );
    assert_eq!(invalid_fields(Some(Field::Source)), Invalid::default());
    assert_eq!(invalid_fields(Some(Field::Campaign)), Invalid::default());
    assert_eq!(invalid_fields(None), Invalid::default());
}

#[test]
fn invalid_field_follows_validation_precedence() {
    assert_eq!(submission().invalid_field(), None);

    let mut draft = submission();
    draft.consent = false;
    assert_eq!(draft.invalid_field(), Some(Field::Consent));
    assert_eq!(
        draft.normalized().unwrap_err().message(),
        "Agree to be contacted about this request."
    );

    let mut draft = submission();
    draft.consent = false;
    draft.contact_name = "A".into();
    assert_eq!(draft.invalid_field(), Some(Field::Consent));

    let mut draft = submission();
    draft.contact_name = " A ".into();
    assert_eq!(draft.invalid_field(), Some(Field::Name));
    assert_eq!(
        draft.normalized().unwrap_err().message(),
        "Name must be between 2 and 160 characters."
    );

    let mut draft = submission();
    draft.contact_detail = "ab".into();
    assert_eq!(draft.invalid_field(), Some(Field::Detail));
    assert_eq!(
        draft.normalized().unwrap_err().message(),
        "Contact detail must be between 3 and 2000 characters."
    );

    let mut draft = submission();
    draft.brief = "ab".into();
    assert_eq!(draft.invalid_field(), Some(Field::Brief));
    assert_eq!(
        draft.normalized().unwrap_err().message(),
        "Brief must be between 3 and 3000 characters."
    );
}

#[test]
fn fields_sit_in_a_real_form_with_a_submit_button() {
    let src = include_str!("../src/screens.rs");
    assert!(src.contains("form {"), "fields must sit in a form element");
    assert!(src.contains("event.prevent_default();"));
    assert!(src.contains("on_submit.call(())"));
    assert!(src.contains("type: \"submit\""));
    assert!(!src.contains("onclick: move |_| on_submit.call(())"));
}

#[test]
fn consent_error_is_associated_with_the_checkbox() {
    let src = include_str!("../src/screens.rs");
    assert!(src.contains("id: \"frm-consent\""));
    assert!(src.contains("aria_invalid: bad.consent"));
    assert!(src.contains("aria_describedby: \"{consent_by}\""));
    assert!(src.contains("aria_invalid: bad.name"));
    assert!(src.contains("aria_invalid: bad.detail"));
    assert!(src.contains("aria_invalid: bad.brief"));
}

#[test]
fn entry_guidance_only_for_the_forms_host() {
    assert_eq!(entry_view(Some("forms")), EntryView::Guidance);
    assert_eq!(
        entry_text(EntryView::Guidance),
        Some((
            "Forms",
            "Use the published form link supplied by the company."
        ))
    );
}

#[test]
fn entry_rejects_unknown_and_other_hosts_without_data() {
    for host in [
        None,
        Some(""),
        Some("portal"),
        Some("legal-portal"),
        Some("booking"),
        Some("account"),
        Some("FORMS"),
        Some("Forms"),
        Some("forms "),
        Some("acme"),
    ] {
        assert_eq!(entry_view(host), EntryView::NotFound, "{host:?}");
        assert_eq!(entry_text(entry_view(host)), None, "{host:?}");
    }
}

#[test]
fn entry_screen_renders_from_the_gate_without_a_port() {
    let src = include_str!("../src/screens.rs");
    assert!(src.contains("pub fn FormsEntry(host_key: Option<String>)"));
    assert!(src.contains("entry_text(entry_view(host_key.as_deref()))"));
    let entry = &src[src.find("pub fn FormsEntry").unwrap()..src.find("pub fn mint_key").unwrap()];
    assert!(!entry.contains("FormPort"));
    assert!(!entry.contains("transport"));
    assert!(!entry.contains("<form"));
    assert!(!entry.contains("form {"));
}

#[test]
fn route_config_builds_the_public_form_config_on_the_forms_host() {
    let derived = route_config(
        "https://acme.example.test",
        Some("forms"),
        "acme",
        "form-1",
        Some("https://acme.example.test"),
        Some("Spring campaign"),
        Some("camp-1"),
    )
    .unwrap();
    assert_eq!(
        derived,
        Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test")
            .with_tracking(Some("Spring campaign"), Some("camp-1"))
    );
    assert_eq!(derived.source.as_deref(), Some("Spring campaign"));
    assert_eq!(derived.campaign_id.as_deref(), Some("camp-1"));

    let bare = route_config("", Some("forms"), "acme", "form-1", None, None, None).unwrap();
    assert_eq!(bare.base_url, "");
    assert_eq!(bare.origin, None);
    assert_eq!(bare.source, None);
    assert_eq!(bare.campaign_id, None);
}

#[test]
fn route_config_rejects_other_hosts_and_invalid_ids() {
    for host in [None, Some(""), Some("portal"), Some("FORMS"), Some("forms ")] {
        assert_eq!(
            route_config(
                "https://acme.example.test",
                host,
                "acme",
                "form-1",
                Some("https://acme.example.test"),
                None,
                None,
            ),
            None,
            "{host:?}"
        );
    }
    for (slug, form) in [("Acme", "form-1"), ("", "form-1"), ("acme", "bad id"), ("acme", "")] {
        assert_eq!(
            route_config(
                "https://acme.example.test",
                Some("forms"),
                slug,
                form,
                Some("https://acme.example.test"),
                None,
                None,
            ),
            None,
            "{slug} {form}"
        );
    }
    let wide_slug = "a".repeat(129);
    assert_eq!(
        route_config(
            "https://acme.example.test",
            Some("forms"),
            &wide_slug,
            "form-1",
            None,
            None,
            None,
        ),
        None
    );
}

#[test]
fn tracking_truncates_source_by_scalar_and_drops_empty_values() {
    let wide = "é".repeat(121);
    let derived = config().with_tracking(Some(&wide), Some("camp-1"));
    let source = derived.source.unwrap();
    assert_eq!(source.chars().count(), 120);
    assert_eq!(source, "é".repeat(120));

    let boundary = format!("{}😀b", "a".repeat(119));
    let derived = config().with_tracking(Some(&boundary), None);
    let source = derived.source.unwrap();
    assert_eq!(source.chars().count(), 120);
    assert!(source.ends_with('😀'));

    let derived = config().with_tracking(Some(""), Some(""));
    assert_eq!(derived.source, None);
    assert_eq!(derived.campaign_id, None);

    let derived = config()
        .with_source("Partner referral")
        .with_campaign_id("camp-9")
        .with_tracking(None, None);
    assert_eq!(derived.source, None);
    assert_eq!(derived.campaign_id, None);
}

#[test]
fn submit_uses_the_truncated_tracking_source() {
    let derived = route_config(
        "https://acme.example.test",
        Some("forms"),
        "acme",
        "form-1",
        Some("https://acme.example.test"),
        Some(&"é".repeat(121)),
        Some("camp-1"),
    )
    .unwrap();
    let rec = Rec::new(vec![Ok((
        201,
        json!({"data":{"id":"lead-4","status":"pending"}}).to_string(),
    ))]);
    let port = HttpFormPort::new(rec.clone());
    let mut draft = submission();
    draft.source = derived.source.clone().unwrap();
    port.submit(
        &derived,
        2,
        &draft,
        "pubform-0123456789abcdef0123456789abcdef",
    )
    .unwrap();
    let calls = rec.calls();
    let body: Value = serde_json::from_str(&calls[0].body).unwrap();
    assert_eq!(body.get("source"), Some(&json!("é".repeat(120))));
    assert_eq!(body.get("campaignId"), Some(&json!("camp-1")));
}

#[test]
fn route_screen_gates_before_constructing_the_real_port() {
    let src = include_str!("../src/screens.rs");
    let route = &src[src.find("pub fn PublicFormRoute").unwrap()..src.find("fn unavailable_key").unwrap()];
    assert!(route.contains("route_config("));
    assert!(route.contains("HttpFormPort::new(transport)"));
    assert!(route.contains("PublicForm(port, config)"));
    assert!(route.contains("not_found_element()"));
    assert!(
        route.find("route_config(").unwrap() < route.find("HttpFormPort::new(transport)").unwrap()
    );
    assert!(!route.contains("Mock"));
    assert!(!route.contains("mock"));
}

fn key_of(call: &Call) -> Option<String> {
    call.headers
        .iter()
        .find(|(name, _)| name == "idempotency-key")
        .map(|(_, value)| value.clone())
}

#[test]
fn attempt_plan_replays_only_the_exact_uncertain_attempt() {
    let receipt = Receipt {
        id: "lead-1".into(),
        status: "pending".into(),
    };
    let uncertain = View::Uncertain(FormError::Unavailable("Down.".into()));
    assert_eq!(attempt_plan(&uncertain, true), AttemptPlan::Replay);
    assert_eq!(attempt_plan(&uncertain, false), AttemptPlan::Blocked);
    assert_eq!(attempt_plan(&View::Sending, true), AttemptPlan::Blocked);
    assert_eq!(attempt_plan(&View::Sending, false), AttemptPlan::Blocked);
    let denied = View::Failed(FormError::Denied("Use the form website.".into()));
    assert_eq!(attempt_plan(&denied, true), AttemptPlan::Mint);
    assert_eq!(attempt_plan(&denied, false), AttemptPlan::Mint);
    let invalid = View::Failed(FormError::Invalid("Bad request.".into()));
    assert_eq!(attempt_plan(&invalid, true), AttemptPlan::Mint);
    assert_eq!(
        attempt_plan(&View::Recorded(receipt.clone(), true), true),
        AttemptPlan::Mint
    );
    assert_eq!(
        attempt_plan(&View::Recorded(receipt, false), true),
        AttemptPlan::Mint
    );
    assert_eq!(attempt_plan(&View::Ready, false), AttemptPlan::Mint);
}

#[test]
fn submit_replay_same_key_and_body_returns_the_same_receipt() {
    let reply = json!({"data":{"id":"lead-1","status":"pending"}}).to_string();
    let rec = Rec::new(vec![Ok((201, reply.clone())), Ok((201, reply))]);
    let port = HttpFormPort::new(rec.clone());
    let key = "pubform-0123456789abcdef0123456789abcdef";
    let first = port.submit(&config(), 2, &submission(), key).unwrap();
    let second = port.submit(&config(), 2, &submission(), key).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.id, "lead-1");
    assert_eq!(first.status, "pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].url, calls[1].url);
    assert_eq!(calls[0].body, calls[1].body);
    assert_eq!(key_of(&calls[0]), Some(key.to_owned()));
    assert_eq!(key_of(&calls[0]), key_of(&calls[1]));
}

#[test]
fn submit_same_key_with_a_different_body_conflicts_without_retry() {
    let rec = Rec::new(vec![
        Ok((
            201,
            json!({"data":{"id":"lead-1","status":"pending"}}).to_string(),
        )),
        Ok((
            409,
            err_body(
                "IDEMPOTENCY_CONFLICT",
                "This submission key belongs to a different form.",
            ),
        )),
    ]);
    let port = HttpFormPort::new(rec.clone());
    let key = "pubform-0123456789abcdef0123456789abcdef";
    port.submit(&config(), 2, &submission(), key).unwrap();
    let mut changed = submission();
    changed.brief = "A different request entirely".into();
    let error = port.submit(&config(), 2, &changed, key).unwrap_err();
    assert!(matches!(error, FormError::Conflict(_)), "{error:?}");
    assert!(!error.retryable());
    assert_eq!(
        error.message(),
        "This submission key belongs to a different form."
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(key_of(&calls[0]), key_of(&calls[1]));
    assert_ne!(calls[0].body, calls[1].body);
}

#[test]
fn denied_submit_is_failed_and_a_new_key_may_resubmit() {
    let old_key = "pubform-0123456789abcdef0123456789abcdef";
    let new_key = "pubform-fedcba9876543210fedcba9876543210";
    let rec = Rec::new(vec![
        Ok((403, err_body("ORIGIN_FORBIDDEN", "Use the form website."))),
        Ok((
            201,
            json!({"data":{"id":"lead-9","status":"pending"}}).to_string(),
        )),
    ]);
    let port = HttpFormPort::new(rec.clone());
    let attempt = Attempt {
        config: config(),
        form_version: 2,
        submission: submission(),
        key: old_key.into(),
        edits: 1,
    };
    let denied = port
        .submit(&config(), 2, &submission(), old_key)
        .unwrap_err();
    assert!(matches!(denied, FormError::Denied(_)), "{denied:?}");
    assert!(!denied.retryable());
    assert_eq!(
        view_for(Some(&attempt), Some(&Err(denied.clone())), 1),
        View::Failed(denied)
    );
    assert_eq!(
        attempt_plan(
            &View::Failed(FormError::Denied("Use the form website.".into())),
            true
        ),
        AttemptPlan::Mint
    );
    let receipt = port.submit(&config(), 2, &submission(), new_key).unwrap();
    assert_eq!(receipt.id, "lead-9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(key_of(&calls[0]), Some(old_key.to_owned()));
    assert_eq!(key_of(&calls[1]), Some(new_key.to_owned()));
}

#[test]
fn submit_version_bounds_make_no_call() {
    for version in [-1, 9_007_199_254_740_992] {
        let rec = Rec::new(vec![Ok((
            201,
            json!({"data":{"id":"lead-3","status":"pending"}}).to_string(),
        ))]);
        let port = HttpFormPort::new(rec.clone());
        let error = port
            .submit(
                &config(),
                version,
                &submission(),
                "pubform-0123456789abcdef0123456789abcdef",
            )
            .unwrap_err();
        assert!(matches!(error, FormError::Invalid(_)), "{version} {error:?}");
        assert!(rec.calls().is_empty(), "{version}");
    }
}

#[test]
fn submit_without_an_origin_makes_no_call() {
    let bare = Config::new("https://acme.example.test", "acme", "form-1");
    let rec = Rec::new(vec![Ok((
        201,
        json!({"data":{"id":"lead-3","status":"pending"}}).to_string(),
    ))]);
    let port = HttpFormPort::new(rec.clone());
    let error = port
        .submit(
            &bare,
            2,
            &submission(),
            "pubform-0123456789abcdef0123456789abcdef",
        )
        .unwrap_err();
    assert!(matches!(error, FormError::Invalid(_)), "{error:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_context_user_stamp_reaches_load_get_and_submit_post_once() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((
            201,
            json!({"data":{"id":"lead-1","status":"pending"}}).to_string(),
        )),
    ]);
    let port = HttpFormPort::new(rec.clone()).with_context_user("u-1");
    port.load(&config()).unwrap();
    port.submit(
        &config(),
        2,
        &submission(),
        "pubform-0123456789abcdef0123456789abcdef",
    )
    .unwrap();
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        let stamped: Vec<&(String, String)> = call
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .collect();
        assert_eq!(stamped.len(), 1, "{call:?}");
        assert_eq!(stamped[0].1, "u-1");
        assert!(
            call.headers
                .iter()
                .any(|(name, value)| name.eq_ignore_ascii_case("host")
                    && value == "acme.example.test")
        );
    }
    let bare_rec = Rec::new(vec![Ok((200, ready_body()))]);
    let bare = HttpFormPort::new(bare_rec.clone()).with_context_user("");
    bare.load(&config()).unwrap();
    let bare_calls = bare_rec.calls();
    let bare_stamped = bare_calls[0]
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"));
    assert!(!bare_stamped);
}
