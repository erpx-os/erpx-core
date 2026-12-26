use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

use crate::Context;
use crate::HEADER_NAMES;
use crate::http::{HttpError, Transport};
use crate::legal_wire::{SAFE_INT, exact_keys, safe_int};
use crate::slug;
use crate::wire::{
    command_key, error_fields, escape, json_value, stale_record_header, valid_command_key,
};

const MAX_SEG: usize = 180;
const MAX_KEY: usize = 180;
const MAX_DEPTH: usize = 32;
const MAX_VALUES: usize = 8192;
const MAX_CONTAINER: usize = 256;
const MAX_TEXT: usize = 8192;
const MAX_CHARS: usize = 1_048_576;

fn seg_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_SEG
        && !value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
        && !value.contains(['/', '?', '#', '\\'])
}

fn actor_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
}

pub fn key_for(holding: &str, workspace: &str, form: &str, nonce: &str) -> String {
    command_key("workspace-form.submit", &[holding, workspace, form, nonce])
}

pub fn key_for_submission(
    holding: &str,
    workspace: &str,
    form: &str,
    actor: &str,
    nonce: &str,
    body: &str,
) -> String {
    command_key(
        "workspace-form.submit",
        &[holding, workspace, form, actor, nonce, body],
    )
}

pub fn url(base: &str, holding: &str, workspace: &str, form: &str) -> Option<String> {
    if !slug(holding) || !seg_ok(workspace) || !seg_ok(form) {
        return None;
    }
    Some(format!(
        "{}/api/v1/holdings/{}/workspaces/{}/forms/{}/submissions",
        base.trim_end_matches('/'),
        escape(holding),
        escape(workspace),
        escape(form)
    ))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Req {
    holding: String,
    workspace: String,
    form: String,
    expected_menu_version: i64,
    expected_document_version: i64,
    values: Value,
    key: String,
}

impl Req {
    pub fn new(
        holding: impl Into<String>,
        workspace: impl Into<String>,
        form: impl Into<String>,
        expected_menu_version: i64,
        expected_document_version: i64,
        values: Value,
        key: impl Into<String>,
    ) -> Option<Self> {
        let req = Self {
            holding: holding.into(),
            workspace: workspace.into(),
            form: form.into(),
            expected_menu_version,
            expected_document_version,
            values,
            key: key.into(),
        };
        req.valid().then_some(req)
    }

    fn valid(&self) -> bool {
        slug(&self.holding)
            && seg_ok(&self.workspace)
            && seg_ok(&self.form)
            && (1..=SAFE_INT).contains(&self.expected_menu_version)
            && (1..=SAFE_INT).contains(&self.expected_document_version)
            && valid_command_key(&self.key)
            && values_ok(&self.values)
    }

    pub fn holding(&self) -> &str {
        &self.holding
    }

    pub fn workspace(&self) -> &str {
        &self.workspace
    }

    pub fn form(&self) -> &str {
        &self.form
    }

    pub fn expected_menu_version(&self) -> i64 {
        self.expected_menu_version
    }

    pub fn expected_document_version(&self) -> i64 {
        self.expected_document_version
    }

    pub fn values(&self) -> &Value {
        &self.values
    }

    pub fn key(&self) -> &str {
        &self.key
    }
}

fn key_ok(key: &str) -> bool {
    !key.trim().is_empty() && key.chars().count() <= MAX_KEY && !key.chars().any(char::is_control)
}

fn values_ok(values: &Value) -> bool {
    let Some(object) = values.as_object() else {
        return false;
    };
    if object.len() > MAX_CONTAINER || object.keys().any(|key| !key_ok(key)) {
        return false;
    }
    let mut left = MAX_VALUES;
    let mut chars = MAX_CHARS;
    let mut walk: Vec<(&Value, usize)> = object.values().map(|value| (value, 1)).collect();
    while let Some((value, depth)) = walk.pop() {
        if depth > MAX_DEPTH || left == 0 {
            return false;
        }
        left -= 1;
        match value {
            Value::Object(nested) => {
                if nested.len() > MAX_CONTAINER {
                    return false;
                }
                for (key, item) in nested {
                    let len = key.chars().count();
                    if !key_ok(key) || chars <= len {
                        return false;
                    }
                    chars -= len;
                    walk.push((item, depth + 1));
                }
            }
            Value::Array(items) => {
                if items.len() > MAX_CONTAINER {
                    return false;
                }
                walk.extend(items.iter().map(|item| (item, depth + 1)));
            }
            Value::String(text) => {
                let len = text.chars().count();
                if len > MAX_TEXT || chars <= len {
                    return false;
                }
                chars -= len;
            }
            _ => {}
        }
    }
    true
}

pub fn body(req: &Req) -> Option<String> {
    req.valid().then(|| {
        serde_json::json!({
            "expectedDocumentVersion": req.expected_document_version,
            "expectedMenuVersion": req.expected_menu_version,
            "values": req.values,
        })
        .to_string()
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReceiptVersion {
    #[default]
    V2,
    V1,
}

impl ReceiptVersion {
    fn header(self) -> &'static str {
        match self {
            Self::V2 => "2",
            Self::V1 => "1",
        }
    }
}

pub fn send_headers(
    headers: &[(String, String)],
    context: &Context,
    actor: &str,
    key: &str,
) -> Option<Vec<(String, String)>> {
    send_headers_with_version(headers, context, actor, key, ReceiptVersion::V2)
}

pub fn send_headers_with_version(
    headers: &[(String, String)],
    context: &Context,
    actor: &str,
    key: &str,
    version: ReceiptVersion,
) -> Option<Vec<(String, String)>> {
    if !actor_ok(actor) || !valid_command_key(key) {
        return None;
    }
    let mut out: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            !stale_record_header(name)
                && !HEADER_NAMES
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
                && !name.eq_ignore_ascii_case("x-erpx-context-user")
                && !name.eq_ignore_ascii_case("idempotency-key")
                && !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("x-erpx-receipt-version")
        })
        .cloned()
        .collect();
    if !out
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
    {
        out.push(("accept".to_owned(), "application/json".to_owned()));
    }
    out.extend(context.headers());
    out.push(("x-erpx-context-user".to_owned(), actor.to_owned()));
    out.push((
        "x-erpx-receipt-version".to_owned(),
        version.header().to_owned(),
    ));
    out.push(("idempotency-key".to_owned(), key.to_owned()));
    out.push(("content-type".to_owned(), "application/json".to_owned()));
    Some(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Receipt {
    pub menu_id: String,
    pub company_id: String,
    pub version: i64,
    pub collection: String,
    pub values: BTreeMap<String, Value>,
    pub extension_values: BTreeMap<String, Value>,
}

fn parse_receipt(
    body: &str,
    req: &Req,
    context: &Context,
    actor: &str,
    keys: &[&str],
    actor_bound: bool,
) -> Option<Receipt> {
    let root = json_value(body).ok()?;
    if !exact_keys(&root, &["data"]) {
        return None;
    }
    let data = root.get("data")?;
    if !exact_keys(data, keys) {
        return None;
    }
    let menu_id = data.get("menuId")?.as_str()?;
    let company_id = data.get("companyId")?.as_str()?;
    let collection = data.get("collection")?.as_str()?;
    let workspace_id = data.get("workspaceId")?.as_str()?;
    let form_id = data.get("formId")?.as_str()?;
    let version = safe_int(data.get("version")?)?;
    let actor_id = if actor_bound {
        Some(data.get("actorId")?.as_str()?)
    } else {
        None
    };
    if actor_bound && actor_id != Some(actor) {
        return None;
    }
    if !actor_ok(actor)
        || !key_ok(menu_id)
        || company_id != context.company()
        || version != req.expected_menu_version()
        || version < 1
        || !key_ok(collection)
        || workspace_id != req.workspace()
        || form_id != req.form()
    {
        return None;
    }
    Some(Receipt {
        menu_id: menu_id.to_owned(),
        company_id: company_id.to_owned(),
        version,
        collection: collection.to_owned(),
        values: BTreeMap::new(),
        extension_values: BTreeMap::new(),
    })
}

pub fn receipt(body: &str, req: &Req, context: &Context, actor: &str) -> Option<Receipt> {
    parse_receipt(
        body,
        req,
        context,
        actor,
        &[
            "actorId",
            "collection",
            "companyId",
            "formId",
            "menuId",
            "version",
            "workspaceId",
        ],
        true,
    )
}

pub fn receipt_legacy_v1(
    body: &str,
    req: &Req,
    context: &Context,
    actor: &str,
) -> Option<Receipt> {
    parse_receipt(
        body,
        req,
        context,
        actor,
        &[
            "collection",
            "companyId",
            "formId",
            "menuId",
            "version",
            "workspaceId",
        ],
        false,
    )
}

fn retry_fingerprint(req: &Req, actor: &str) -> String {
    command_key(
        "workspace-form.retry",
        &[
            req.key(),
            actor,
            req.holding(),
            req.workspace(),
            req.form(),
            &req.expected_menu_version().to_string(),
            &req.expected_document_version().to_string(),
            &body(req).unwrap_or_default(),
        ],
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fail {
    pub error: HttpError,
    pub key: String,
    retry: String,
}

impl Fail {
    pub fn retry_matches(&self, req: &Req, actor: &str) -> bool {
        self.retry == retry_fingerprint(req, actor)
    }

    pub fn unknown(&self) -> bool {
        match &self.error {
            HttpError::Transport(_) | HttpError::Malformed(_) => true,
            HttpError::Status { status, .. } | HttpError::SessionExpired { status, .. } => {
                (500..600).contains(status)
            }
            _ => false,
        }
    }
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (idempotency-key {})", self.error, self.key)
    }
}

impl std::error::Error for Fail {}

fn fail(req: &Req, actor: &str, error: HttpError) -> Fail {
    Fail {
        error,
        key: req.key().to_owned(),
        retry: retry_fingerprint(req, actor),
    }
}

pub struct SubmitArgs<'a, T: Transport> {
    pub transport: &'a T,
    pub base: &'a str,
    pub headers: &'a [(String, String)],
    pub context: &'a Context,
    pub actor: &'a str,
    pub req: &'a Req,
    pub version: ReceiptVersion,
    pub current: &'a dyn Fn() -> bool,
}

pub fn submit<T: Transport>(
    transport: &T,
    base: &str,
    headers: &[(String, String)],
    context: &Context,
    actor: &str,
    req: &Req,
) -> Result<Receipt, Fail> {
    submit_with_version(
        transport,
        base,
        headers,
        context,
        actor,
        req,
        ReceiptVersion::V2,
    )
}

pub fn submit_if_current<T: Transport>(
    transport: &T,
    base: &str,
    headers: &[(String, String)],
    context: &Context,
    actor: &str,
    req: &Req,
    current: &dyn Fn() -> bool,
) -> Result<Receipt, Fail> {
    run(SubmitArgs {
        transport,
        base,
        headers,
        context,
        actor,
        req,
        version: ReceiptVersion::V2,
        current,
    })
}

pub fn submit_with_version<T: Transport>(
    transport: &T,
    base: &str,
    headers: &[(String, String)],
    context: &Context,
    actor: &str,
    req: &Req,
    version: ReceiptVersion,
) -> Result<Receipt, Fail> {
    run(SubmitArgs {
        transport,
        base,
        headers,
        context,
        actor,
        req,
        version,
        current: &|| true,
    })
}

pub fn submit_with_version_if_current<T: Transport>(
    args: SubmitArgs<'_, T>,
) -> Result<Receipt, Fail> {
    run(args)
}

fn stale(req: &Req, actor: &str) -> Fail {
    fail(
        req,
        actor,
        HttpError::Malformed("stale or malformed submission receipt".into()),
    )
}

fn run<T: Transport>(args: SubmitArgs<'_, T>) -> Result<Receipt, Fail> {
    let SubmitArgs {
        transport,
        base,
        headers,
        context,
        actor,
        req,
        version,
        current,
    } = args;
    if !req.valid() {
        return Err(fail(
            req,
            actor,
            HttpError::Invalid("invalid workspace form submission request".into()),
        ));
    }
    let Some(url) = url(base, req.holding(), req.workspace(), req.form()) else {
        return Err(fail(
            req,
            actor,
            HttpError::Invalid("invalid workspace form submission path".into()),
        ));
    };
    let Some(headers) = send_headers_with_version(headers, context, actor, req.key(), version)
    else {
        return Err(fail(
            req,
            actor,
            HttpError::Invalid("invalid workspace form submission headers".into()),
        ));
    };
    let Some(body) = body(req) else {
        return Err(fail(
            req,
            actor,
            HttpError::Invalid("invalid workspace form submission body".into()),
        ));
    };
    if !current() {
        return Err(stale(req, actor));
    }
    let reply = match transport.post(&url, &headers, &body) {
        Ok(reply) => reply,
        Err(message) => {
            if !current() {
                return Err(stale(req, actor));
            }
            return Err(fail(req, actor, HttpError::Transport(message)));
        }
    };
    if !current() {
        return Err(stale(req, actor));
    }
    if !(200..300).contains(&reply.status) {
        let (code, message) = error_fields(&reply.body);
        let code = code.unwrap_or_else(|| "HTTP_ERROR".to_owned());
        let message = message.unwrap_or_else(|| "request failed".to_owned());
        let error = if reply.status == 401 || code == "SESSION_EXPIRED" {
            HttpError::SessionExpired {
                status: reply.status,
                code,
                message,
            }
        } else {
            HttpError::Status {
                status: reply.status,
                code,
                message,
            }
        };
        return Err(fail(req, actor, error));
    }
    let parsed = match version {
        ReceiptVersion::V2 => receipt(&reply.body, req, context, actor),
        ReceiptVersion::V1 => receipt_legacy_v1(&reply.body, req, context, actor),
    };
    parsed.ok_or_else(|| stale(req, actor))
}

#[cfg(test)]
mod tests {
    use super::{
        ReceiptVersion, Req, SubmitArgs, body, key_for, key_for_submission, receipt,
        receipt_legacy_v1, send_headers,
        send_headers_with_version, submit, submit_if_current, submit_with_version,
        submit_with_version_if_current, url,
    };
    use crate::Context;
    use crate::http::{HttpError, Transport, TransportResponse};
    use serde_json::json;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    fn ctx() -> Context {
        Context::new("company-1", "assign-1", 3, 2, Some("main".to_owned()), None).unwrap()
    }

    fn req() -> Req {
        Req::new(
            "acme",
            "workspace-shift",
            "form-shift",
            4,
            7,
            json!({"note": "hi", "count": 2}),
            "submission-key-001",
        )
        .unwrap()
    }

    fn good_receipt() -> serde_json::Value {
        json!({
            "data": {
                "actorId": "editor-1",
                "menuId": "menu-shift-1",
                "companyId": "company-1",
                "version": 4,
                "collection": "ext_shift_records",
                "workspaceId": "workspace-shift",
                "formId": "form-shift"
            }
        })
    }

    fn legacy_receipt() -> serde_json::Value {
        json!({
            "data": {
                "menuId": "menu-shift-1",
                "companyId": "company-1",
                "version": 4,
                "collection": "ext_shift_records",
                "workspaceId": "workspace-shift",
                "formId": "form-shift"
            }
        })
    }

    type Call = (String, Vec<(String, String)>, String);

    #[derive(Default)]
    struct Fake {
        status: RefCell<u16>,
        reply: RefCell<String>,
        err: RefCell<Option<String>>,
        nav: RefCell<Option<Rc<Cell<bool>>>>,
        seen: RefCell<Vec<Call>>,
    }

    impl Fake {
        fn ok(status: u16, reply: serde_json::Value) -> Self {
            Self {
                status: RefCell::new(status),
                reply: RefCell::new(reply.to_string()),
                ..Self::default()
            }
        }
    }

    impl Transport for Fake {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.seen
                .borrow_mut()
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            if let Some(nav) = self.nav.borrow().as_ref() {
                nav.set(false);
            }
            if let Some(message) = self.err.borrow().clone() {
                return Err(message);
            }
            Ok(TransportResponse {
                status: *self.status.borrow(),
                body: self.reply.borrow().clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    fn header_values<'a>(headers: &'a [(String, String)], want: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(want))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    #[test]
    fn req_rejects_unbounded_versions_keys_values_and_segments() {
        assert!(req().valid());
        for (menu, doc) in [(0, 7), (4, 0), (-1, 7), (9_007_199_254_740_992, 7)] {
            assert!(
                Req::new(
                    "acme",
                    "workspace-shift",
                    "form-shift",
                    menu,
                    doc,
                    json!({"note": "hi"}),
                    "submission-key-001"
                )
                .is_none(),
                "{menu} {doc}"
            );
        }
        for key in ["", "short", "has space-key", "key/with-slash-1"] {
            assert!(
                Req::new(
                    "acme",
                    "workspace-shift",
                    "form-shift",
                    4,
                    7,
                    json!({"note": "hi"}),
                    key
                )
                .is_none(),
                "{key:?}"
            );
        }
        for values in [
            json!(["note"]),
            json!("note"),
            json!({"": 1}),
            json!({"a": "x".repeat(8193)}),
        ] {
            assert!(
                Req::new(
                    "acme",
                    "workspace-shift",
                    "form-shift",
                    4,
                    7,
                    values,
                    "submission-key-001"
                )
                .is_none()
            );
        }
        for form in ["", "form/shift", "form shift", "form?x"] {
            assert!(
                Req::new(
                    "acme",
                    "workspace-shift",
                    form,
                    4,
                    7,
                    json!({"note": "hi"}),
                    "submission-key-001"
                )
                .is_none(),
                "{form:?}"
            );
        }
        assert!(
            Req::new(
                "ACME",
                "workspace-shift",
                "form-shift",
                4,
                7,
                json!({"note": "hi"}),
                "submission-key-001"
            )
            .is_none()
        );
    }

    #[test]
    fn url_and_body_are_exact_and_escape_segments() {
        assert_eq!(
            url("https://x.test/", "acme", "workspace-shift", "form-shift").as_deref(),
            Some(
                "https://x.test/api/v1/holdings/acme/workspaces/workspace-shift/forms/form-shift/submissions"
            )
        );
        assert_eq!(url("https://x.test", "acme", "a/b", "form-shift"), None);
        let parsed: serde_json::Value = serde_json::from_str(&body(&req()).unwrap()).unwrap();
        assert_eq!(
            parsed,
            json!({
                "expectedDocumentVersion": 7,
                "expectedMenuVersion": 4,
                "values": {"count": 2, "note": "hi"}
            })
        );
    }

    #[test]
    fn headers_use_only_current_context_actor_and_key() {
        let stale = vec![
            ("x-erpx-context-company".to_owned(), "old-co".to_owned()),
            ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale".to_owned()),
            ("x-erpx-context-user".to_owned(), "old-user".to_owned()),
            ("Idempotency-Key".to_owned(), "old-key-12345".to_owned()),
            ("X-ERPX-RECEIPT-VERSION".to_owned(), "1".to_owned()),
            ("content-type".to_owned(), "text/plain".to_owned()),
            ("x-custom".to_owned(), "kept".to_owned()),
        ];
        let out = send_headers(&stale, &ctx(), "editor-1", "submission-key-001").unwrap();
        assert_eq!(
            header_values(&out, "x-erpx-context-company"),
            vec!["company-1"]
        );
        assert_eq!(header_values(&out, "x-erpx-context-user"), vec!["editor-1"]);
        assert_eq!(
            header_values(&out, "idempotency-key"),
            vec!["submission-key-001"]
        );
        assert_eq!(
            header_values(&out, "content-type"),
            vec!["application/json"]
        );
        assert_eq!(header_values(&out, "x-erpx-receipt-version"), vec!["2"]);
        assert_eq!(
            header_values(&out, "x-erpx-context-record"),
            Vec::<&str>::new()
        );
        assert_eq!(header_values(&out, "x-custom"), vec!["kept"]);
        assert_eq!(header_values(&out, "accept"), vec!["application/json"]);
        assert!(send_headers(&stale, &ctx(), "bad actor", "submission-key-001").is_none());
        assert!(send_headers(&stale, &ctx(), "bad\tactor", "submission-key-001").is_none());
        assert!(send_headers(&stale, &ctx(), "editor-1", "short").is_none());
    }

    #[test]
    fn submit_posts_and_decodes_bound_receipt() {
        let fake = Fake::ok(201, good_receipt());
        let got = submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap();
        assert_eq!(got.menu_id, "menu-shift-1");
        assert_eq!(got.company_id, "company-1");
        assert_eq!(got.version, 4);
        assert_eq!(got.collection, "ext_shift_records");
        assert!(got.values.is_empty());
        assert!(got.extension_values.is_empty());
        let seen = fake.seen.borrow();
        assert_eq!(
            seen[0].0,
            "https://x.test/api/v1/holdings/acme/workspaces/workspace-shift/forms/form-shift/submissions"
        );
        assert_eq!(
            header_values(&seen[0].1, "idempotency-key"),
            vec!["submission-key-001"]
        );
        assert_eq!(
            header_values(&seen[0].1, "x-erpx-receipt-version"),
            vec!["2"]
        );
        assert_eq!(seen.len(), 1);
    }

    #[test]
    fn submit_preserves_key_on_unknown_transport_and_http_failures() {
        let fake = Fake {
            err: RefCell::new(Some("network down".to_owned())),
            ..Fake::default()
        };
        let fail = submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(fail.unknown());
        assert!(matches!(fail.error, HttpError::Transport(_)));
        let fake = Fake::ok(
            409,
            json!({"error": {"code": "VERSION_CONFLICT", "message": "stale"}}),
        );
        let fail = submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(!fail.unknown());
        assert!(matches!(fail.error, HttpError::Status { status: 409, .. }));
    }

    #[test]
    fn receipt_forbids_stale_or_malformed_responses() {
        let good = good_receipt().to_string();
        assert!(receipt(&good, &req(), &ctx(), "editor-1").is_some());
        let mut stale_version = good_receipt();
        stale_version["data"]["version"] = json!(5);
        let mut stale_company = good_receipt();
        stale_company["data"]["companyId"] = json!("other-co");
        let mut stale_menu = good_receipt();
        stale_menu["data"]["menuId"] = json!("");
        let mut forged_workspace = good_receipt();
        forged_workspace["data"]["workspaceId"] = json!("workspace-other");
        let mut forged_form = good_receipt();
        forged_form["data"]["formId"] = json!("form-other");
        let mut wrong_actor = good_receipt();
        wrong_actor["data"]["actorId"] = json!("editor-2");
        let mut empty_actor = good_receipt();
        empty_actor["data"]["actorId"] = json!("");
        let mut typed_actor = good_receipt();
        typed_actor["data"]["actorId"] = json!(42);
        let mut missing_actor = good_receipt();
        missing_actor["data"]
            .as_object_mut()
            .unwrap()
            .remove("actorId")
            .unwrap();
        let mut legacy_values = good_receipt();
        legacy_values["data"]["values"] = json!({"note": "hi"});
        let mut legacy_extension = good_receipt();
        legacy_extension["data"]["extensionValues"] = json!({"shift.note": true});
        let mut float_version = good_receipt();
        float_version["data"]["version"] = json!(4.0);
        let bare = good_receipt()["data"].clone();
        for bad in [
            stale_version.to_string(),
            stale_company.to_string(),
            stale_menu.to_string(),
            forged_workspace.to_string(),
            forged_form.to_string(),
            wrong_actor.to_string(),
            empty_actor.to_string(),
            typed_actor.to_string(),
            missing_actor.to_string(),
            legacy_values.to_string(),
            legacy_extension.to_string(),
            float_version.to_string(),
            bare.to_string(),
            r#"{"data":{}}"#.to_owned(),
            good_receipt().to_string() + " {}",
        ] {
            assert!(receipt(&bad, &req(), &ctx(), "editor-1").is_none(), "{bad}");
            let fake = Fake {
                status: RefCell::new(200),
                reply: RefCell::new(bad.clone()),
                ..Fake::default()
            };
            let fail =
                submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
            assert_eq!(fail.key, "submission-key-001", "{bad}");
            assert_eq!(fake.seen.borrow().len(), 1, "{bad}");
            assert!(matches!(fail.error, HttpError::Malformed(_)), "{bad}");
        }
    }

    #[test]
    fn receipt_requires_bound_expected_actor() {
        let good = good_receipt().to_string();
        assert!(receipt(&good, &req(), &ctx(), "editor-1").is_some());
        assert!(receipt(&good, &req(), &ctx(), "editor-2").is_none());
        for actor in ["", "bad actor", "bad\tactor", " editor-1", "editor-1 "] {
            assert!(receipt(&good, &req(), &ctx(), actor).is_none(), "{actor:?}");
        }
        let fake = Fake::ok(201, good_receipt());
        let fail = submit(&fake, "https://x.test", &[], &ctx(), "bad actor", &req()).unwrap_err();
        assert!(matches!(fail.error, HttpError::Invalid(_)));
        assert!(fake.seen.borrow().is_empty());
    }

    #[test]
    fn receipt_legacy_v1_stays_separate_from_bound_v2() {
        let legacy = legacy_receipt().to_string();
        assert!(receipt_legacy_v1(&legacy, &req(), &ctx(), "editor-1").is_some());
        assert!(receipt(&legacy, &req(), &ctx(), "editor-1").is_none());
        let good = good_receipt().to_string();
        assert!(receipt_legacy_v1(&good, &req(), &ctx(), "editor-1").is_none());
        assert!(receipt_legacy_v1(&legacy, &req(), &ctx(), "bad actor").is_none());
        let fake = Fake::ok(201, legacy_receipt());
        let fail =
            submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        let seen = fake.seen.borrow();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            header_values(&seen[0].1, "x-erpx-receipt-version"),
            vec!["2"]
        );
    }

    #[test]
    fn default_submit_rejects_agent_port_legacy_shape_and_sends_only_v2() {
        let spoofed = vec![
            ("x-erpx-receipt-version".to_owned(), "1".to_owned()),
            ("X-Erpx-Receipt-Version".to_owned(), "9".to_owned()),
        ];
        let fake = Fake::ok(201, legacy_receipt());
        let fail =
            submit(&fake, "https://x.test", &spoofed, &ctx(), "actor-1", &req()).unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        {
            let seen = fake.seen.borrow();
            assert_eq!(seen.len(), 1);
            assert_eq!(
                header_values(&seen[0].1, "x-erpx-receipt-version"),
                vec!["2"]
            );
            assert_eq!(
                header_values(&seen[0].1, "x-erpx-context-user"),
                vec!["actor-1"]
            );
        }
        let mut bound = good_receipt();
        bound["data"]["actorId"] = json!("actor-1");
        let fake = Fake::ok(201, bound);
        let got =
            submit(&fake, "https://x.test", &spoofed, &ctx(), "actor-1", &req()).unwrap();
        assert_eq!(got.menu_id, "menu-shift-1");
        let seen = fake.seen.borrow();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            header_values(&seen[0].1, "x-erpx-receipt-version"),
            vec!["2"]
        );
    }

    #[test]
    fn negotiated_v1_accepts_valid_legacy_and_rejects_forged_v2_without_retry() {
        assert_eq!(ReceiptVersion::default(), ReceiptVersion::V2);
        let out = send_headers_with_version(
            &[],
            &ctx(),
            "editor-1",
            "submission-key-001",
            ReceiptVersion::V1,
        )
        .unwrap();
        assert_eq!(header_values(&out, "x-erpx-receipt-version"), vec!["1"]);
        let fake = Fake::ok(201, legacy_receipt());
        let got = submit_with_version(
            &fake,
            "https://x.test",
            &[],
            &ctx(),
            "editor-1",
            &req(),
            ReceiptVersion::V1,
        )
        .unwrap();
        assert_eq!(got.menu_id, "menu-shift-1");
        assert_eq!(got.company_id, "company-1");
        assert_eq!(got.version, 4);
        assert_eq!(got.collection, "ext_shift_records");
        assert!(got.values.is_empty());
        assert!(got.extension_values.is_empty());
        {
            let seen = fake.seen.borrow();
            assert_eq!(seen.len(), 1);
            assert_eq!(
                header_values(&seen[0].1, "x-erpx-receipt-version"),
                vec!["1"]
            );
            assert_eq!(
                header_values(&seen[0].1, "idempotency-key"),
                vec!["submission-key-001"]
            );
        }
        let mut forged_actor = good_receipt();
        forged_actor["data"]["actorId"] = json!("editor-2");
        let mut stale_legacy = legacy_receipt();
        stale_legacy["data"]["version"] = json!(5);
        for bad in [good_receipt(), forged_actor, stale_legacy] {
            let fake = Fake::ok(201, bad);
            let fail = submit_with_version(
                &fake,
                "https://x.test",
                &[],
                &ctx(),
                "editor-1",
                &req(),
                ReceiptVersion::V1,
            )
            .unwrap_err();
            assert_eq!(fail.key, "submission-key-001");
            assert!(matches!(fail.error, HttpError::Malformed(_)));
            let seen = fake.seen.borrow();
            assert_eq!(seen.len(), 1);
            assert_eq!(
                header_values(&seen[0].1, "x-erpx-receipt-version"),
                vec!["1"]
            );
        }
        let mut mismatched_v2 = good_receipt();
        mismatched_v2["data"]["actorId"] = json!("editor-2");
        let fake = Fake::ok(201, mismatched_v2);
        let fail =
            submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        assert_eq!(fake.seen.borrow().len(), 1);
        let fake = Fake::ok(201, legacy_receipt());
        let fail = submit_with_version(
            &fake,
            "https://x.test",
            &[],
            &ctx(),
            "bad actor",
            &req(),
            ReceiptVersion::V1,
        )
        .unwrap_err();
        assert!(matches!(fail.error, HttpError::Invalid(_)));
        assert!(fake.seen.borrow().is_empty());
    }

    #[test]
    fn key_for_is_deterministic_and_intent_bound() {
        let a = key_for("acme", "workspace-shift", "form-shift", "nonce-1");
        assert_eq!(
            a,
            key_for("acme", "workspace-shift", "form-shift", "nonce-1")
        );
        assert_ne!(
            a,
            key_for("acme", "workspace-shift", "form-shift", "nonce-2")
        );
        assert_ne!(
            a,
            key_for("acme", "workspace-other", "form-shift", "nonce-1")
        );
        let sent = body(&req()).unwrap();
        let bound = key_for_submission(
            "acme",
            "workspace-shift",
            "form-shift",
            "editor-1",
            "nonce-1",
            &sent,
        );
        assert_eq!(
            bound,
            key_for_submission(
                "acme",
                "workspace-shift",
                "form-shift",
                "editor-1",
                "nonce-1",
                &sent
            )
        );
        assert_ne!(a, bound);
        assert_ne!(
            bound,
            key_for_submission(
                "acme",
                "workspace-shift",
                "form-shift",
                "editor-2",
                "nonce-1",
                &sent
            )
        );
        assert_ne!(
            bound,
            key_for_submission(
                "acme",
                "workspace-shift",
                "form-shift",
                "editor-1",
                "nonce-2",
                &sent
            )
        );
        let edited = Req::new(
            "acme",
            "workspace-shift",
            "form-shift",
            4,
            7,
            json!({"note": "hi", "count": 3}),
            "submission-key-001",
        )
        .unwrap();
        assert_ne!(
            bound,
            key_for_submission(
                "acme",
                "workspace-shift",
                "form-shift",
                "editor-1",
                "nonce-1",
                &body(&edited).unwrap()
            )
        );
    }

    #[test]
    fn failed_submission_retry_identity_binds_payload_and_caller() {
        let fake = Fake {
            err: RefCell::new(Some("network down".to_owned())),
            ..Fake::default()
        };
        let fail = submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert!(fail.unknown());
        assert!(fail.retry_matches(&req(), "editor-1"));
        let edited = Req::new(
            "acme",
            "workspace-shift",
            "form-shift",
            4,
            7,
            json!({"note": "hi", "count": 3}),
            "submission-key-001",
        )
        .unwrap();
        let restated = Req::new(
            "acme",
            "workspace-shift",
            "form-shift",
            4,
            8,
            json!({"note": "hi", "count": 2}),
            "submission-key-001",
        )
        .unwrap();
        let rescoped = Req::new(
            "acme",
            "workspace-other",
            "form-shift",
            4,
            7,
            json!({"note": "hi", "count": 2}),
            "submission-key-001",
        )
        .unwrap();
        assert!(!fail.retry_matches(&edited, "editor-1"));
        assert!(!fail.retry_matches(&restated, "editor-1"));
        assert!(!fail.retry_matches(&rescoped, "editor-1"));
        assert!(!fail.retry_matches(&req(), "editor-2"));
        assert!(!fail.retry_matches(&req(), ""));
        let fake = Fake::ok(
            409,
            json!({"error": {"code": "VERSION_CONFLICT", "message": "stale"}}),
        );
        let fail = submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert!(!fail.unknown());
        assert!(fail.retry_matches(&req(), "editor-1"));
        assert!(!fail.retry_matches(&edited, "editor-1"));
        assert!(!fail.retry_matches(&req(), "editor-2"));
    }

    #[test]
    fn guarded_submit_rejects_response_after_navigation() {
        let cur = Rc::new(Cell::new(true));
        let fake = Fake {
            nav: RefCell::new(Some(cur.clone())),
            ..Fake::ok(201, good_receipt())
        };
        let fail = submit_if_current(
            &fake,
            "https://x.test",
            &[],
            &ctx(),
            "editor-1",
            &req(),
            &|| cur.get(),
        )
        .unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        assert!(!cur.get());
        assert_eq!(fake.seen.borrow().len(), 1);
        let cur = Rc::new(Cell::new(false));
        let fake = Fake::ok(201, good_receipt());
        let fail = submit_if_current(
            &fake,
            "https://x.test",
            &[],
            &ctx(),
            "editor-1",
            &req(),
            &|| cur.get(),
        )
        .unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        assert!(fake.seen.borrow().is_empty());
        let cur = Rc::new(Cell::new(true));
        let fake = Fake::ok(201, good_receipt());
        let got = submit_if_current(
            &fake,
            "https://x.test",
            &[],
            &ctx(),
            "editor-1",
            &req(),
            &|| cur.get(),
        )
        .unwrap();
        assert_eq!(got.version, 4);
        assert_eq!(fake.seen.borrow().len(), 1);
        let cur = Rc::new(Cell::new(true));
        let fake = Fake {
            nav: RefCell::new(Some(cur.clone())),
            ..Fake::ok(201, legacy_receipt())
        };
        let fail = submit_with_version_if_current(SubmitArgs {
            transport: &fake,
            base: "https://x.test",
            headers: &[],
            context: &ctx(),
            actor: "editor-1",
            req: &req(),
            version: ReceiptVersion::V1,
            current: &|| cur.get(),
        })
        .unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        assert!(fail.unknown());
        assert_eq!(fake.seen.borrow().len(), 1);
    }

    #[test]
    fn delayed_error_after_invalidation_is_stale() {
        let cur = Rc::new(Cell::new(true));
        let fake = Fake {
            nav: RefCell::new(Some(cur.clone())),
            ..Fake::ok(
                409,
                json!({"error": {"code": "VERSION_CONFLICT", "message": "stale"}}),
            )
        };
        let fail = submit_if_current(
            &fake,
            "https://x.test",
            &[],
            &ctx(),
            "editor-1",
            &req(),
            &|| cur.get(),
        )
        .unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        assert!(fail.retry_matches(&req(), "editor-1"));
        assert_eq!(fake.seen.borrow().len(), 1);
        let cur = Rc::new(Cell::new(true));
        let fake = Fake {
            nav: RefCell::new(Some(cur.clone())),
            err: RefCell::new(Some("network down".to_owned())),
            ..Fake::default()
        };
        let fail = submit_if_current(
            &fake,
            "https://x.test",
            &[],
            &ctx(),
            "editor-1",
            &req(),
            &|| cur.get(),
        )
        .unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        assert!(fail.retry_matches(&req(), "editor-1"));
        assert_eq!(fake.seen.borrow().len(), 1);
    }

    #[test]
    fn ambiguous_replies_stay_unknown_and_stale_document_is_definitive() {
        let fake = Fake::ok(
            409,
            json!({"error": {"code": "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH", "message": "stale schema"}}),
        );
        let fail = submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(!fail.unknown());
        assert!(matches!(
            &fail.error,
            HttpError::Status { status: 409, code, .. }
                if code.as_str() == "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH"
        ));
        {
            let seen = fake.seen.borrow();
            assert_eq!(seen.len(), 1);
            let sent: serde_json::Value = serde_json::from_str(&seen[0].2).unwrap();
            assert_eq!(sent["expectedDocumentVersion"], 7);
            assert_eq!(sent["expectedMenuVersion"], 4);
            assert_eq!(
                header_values(&seen[0].1, "idempotency-key"),
                vec!["submission-key-001"]
            );
        }
        let fake = Fake::ok(201, json!({"data": {}}));
        let fail = submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(fail.unknown());
        assert!(matches!(fail.error, HttpError::Malformed(_)));
        assert_eq!(fake.seen.borrow().len(), 1);
        let fake = Fake::ok(
            503,
            json!({"error": {"code": "WORKSPACE_SUBMISSION_UNAVAILABLE", "message": "down"}}),
        );
        let fail = submit(&fake, "https://x.test", &[], &ctx(), "editor-1", &req()).unwrap_err();
        assert_eq!(fail.key, "submission-key-001");
        assert!(fail.unknown());
        assert!(matches!(fail.error, HttpError::Status { status: 503, .. }));
        assert_eq!(fake.seen.borrow().len(), 1);
    }
}
