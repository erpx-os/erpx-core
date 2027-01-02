use std::sync::Mutex;

use erpx_client::wire::{data_envelope, error_fields, escape, public_headers};
use erpx_client::{Context, Transport, TransportResponse};
use erpx_ui::graph_editor::GRAPH_SCHEMA_VERSION;
use erpx_ui::graph_preview::{
    GraphPreviewError, GraphPreviewPort, GraphRevision, PublishIntent, RollbackIntent,
};
use serde_json::{json, Value};

use super::codec;

const MAX_VERSION: u64 = 9_007_199_254_740_991;
const BLOCKED: [&str; 15] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-user",
    "x-erpx-requested-company",
    "content-type",
    "accept",
    "origin",
    "x-erpx-graph-editor",
];
const STALE_SCOPE: &str = "work context changed: reload before reading or writing";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    revision: u64,
    pointer: u64,
}

struct Published {
    revision: u64,
    pointer: u64,
    can_publish: bool,
    document: erpx_ui::graph_editor::GraphDocumentView,
}

pub struct GraphClient {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    product: String,
    workflow: String,
    graph_id: String,
    context: Context,
    held: Mutex<Held>,
}

impl GraphClient {
    pub fn new(
        base: String,
        slug: String,
        headers: Vec<(String, String)>,
        product: String,
        workflow: String,
        context: Context,
    ) -> Result<Self, String> {
        let base = base.trim_end_matches('/').to_owned();
        if !base_ok(&base) {
            return Err("invalid graph publication base".to_owned());
        }
        if !scope_ok(&slug) {
            return Err("holding slug is required".to_owned());
        }
        if !scope_ok(&product) || !scope_ok(&workflow) {
            return Err("product and workflow are required".to_owned());
        }
        let graph_id = format!("{product}/{workflow}");
        if !graph_id_ok(&graph_id) {
            return Err("invalid graph scope".to_owned());
        }
        stamp_headers_ok(&headers, &context)?;
        Ok(Self {
            base,
            slug,
            headers,
            product,
            workflow,
            graph_id,
            context,
            held: Mutex::new(Held {
                revision: 0,
                pointer: 0,
            }),
        })
    }

    pub fn load(&self) -> Result<(GraphRevision, bool), String> {
        self.load_with(&erpx_ui::live_transport())
    }

    fn load_with<T: Transport>(
        &self,
        transport: &T,
    ) -> Result<(GraphRevision, bool), String> {
        let reply = transport.get(&self.url(""), &self.send_headers(false))?;
        if reply.status != 200 {
            return Err(load_error(&reply));
        }
        let data = data_envelope(&reply.body)?;
        if data.is_null() {
            *self.lock_held() = Held {
                revision: 0,
                pointer: 0,
            };
            return Ok((
                GraphRevision::new(self.graph_id.clone(), 0, empty_document()),
                false,
            ));
        }
        if data
            .as_object()
            .is_some_and(|object| object.contains_key("unpublished"))
        {
            let can_publish = parse_absent(&data, &self.product, &self.workflow)?;
            *self.lock_held() = Held {
                revision: 0,
                pointer: 0,
            };
            return Ok((
                GraphRevision::new(self.graph_id.clone(), 0, empty_document()),
                can_publish,
            ));
        }
        let Published {
            revision,
            pointer,
            can_publish,
            document,
        } = parse_published(&data, &self.product, &self.workflow)?;
        *self.lock_held() = Held { revision, pointer };
        Ok((
            GraphRevision::new(self.graph_id.clone(), revision, document),
            can_publish,
        ))
    }

    fn publish_with<T: Transport>(
        &self,
        transport: &T,
        intent: &PublishIntent,
    ) -> Result<GraphRevision, GraphPreviewError> {
        if intent.graph_id != self.graph_id {
            return Err(GraphPreviewError::InvalidRevision(
                "publication intent belongs to a different graph".to_owned(),
            ));
        }
        let mut held = self.lock_held();
        if intent.expected_version != held.revision {
            return Err(GraphPreviewError::Stale {
                expected: intent.expected_version,
                actual: held.revision,
            });
        }
        let (Some(revision), Some(pointer)) = (
            held.revision.checked_add(1),
            held.pointer.checked_add(1),
        ) else {
            return Err(exhausted());
        };
        if revision > MAX_VERSION || pointer > MAX_VERSION {
            return Err(exhausted());
        }
        let document =
            codec::encode(&intent.document).map_err(GraphPreviewError::InvalidRevision)?;
        let intent_view = codec::decode(&document).map_err(GraphPreviewError::InvalidRevision)?;
        let body = json!({ "expectedVersion": held.revision, "document": document }).to_string();
        let reply = transport
            .post(&self.url("/publish"), &self.send_headers(true), &body)
            .map_err(GraphPreviewError::Port)?;
        if reply.status != 201 {
            return Err(mutation_error(
                reply.status,
                &reply.body,
                intent.expected_version,
                held.revision,
            ));
        }
        let published = receipt(&reply, &self.product, &self.workflow)?;
        if published.revision != revision || published.pointer != pointer {
            return Err(GraphPreviewError::Port(
                "malformed publication receipt: unexpected version".to_owned(),
            ));
        }
        if published.document != intent_view {
            return Err(GraphPreviewError::Port(
                "malformed publication receipt: document mismatch".to_owned(),
            ));
        }
        *held = Held {
            revision: published.revision,
            pointer: published.pointer,
        };
        Ok(GraphRevision::new(
            self.graph_id.clone(),
            published.revision,
            published.document,
        ))
    }

    fn rollback_with<T: Transport>(
        &self,
        transport: &T,
        intent: &RollbackIntent,
    ) -> Result<GraphRevision, GraphPreviewError> {
        if intent.graph_id != self.graph_id {
            return Err(GraphPreviewError::InvalidRevision(
                "publication intent belongs to a different graph".to_owned(),
            ));
        }
        let mut held = self.lock_held();
        if intent.target_version == 0
            || intent.target_version > MAX_VERSION
            || intent.target_version == held.revision
        {
            return Err(GraphPreviewError::InvalidRevision(
                "invalid rollback target version".to_owned(),
            ));
        }
        if intent.expected_version != held.revision {
            return Err(GraphPreviewError::Stale {
                expected: intent.expected_version,
                actual: held.revision,
            });
        }
        let (Some(revision), Some(pointer)) = (
            held.revision.checked_add(1),
            held.pointer.checked_add(1),
        ) else {
            return Err(exhausted());
        };
        if revision > MAX_VERSION || pointer > MAX_VERSION {
            return Err(exhausted());
        }
        let intent_view = codec::decode(
            &codec::encode(&intent.document).map_err(GraphPreviewError::InvalidRevision)?,
        )
        .map_err(GraphPreviewError::InvalidRevision)?;
        let body = json!({
            "expectedVersion": held.revision,
            "targetVersion": intent.target_version,
        })
        .to_string();
        let reply = transport
            .post(&self.url("/rollback"), &self.send_headers(true), &body)
            .map_err(GraphPreviewError::Port)?;
        if reply.status != 201 {
            return Err(mutation_error(
                reply.status,
                &reply.body,
                intent.expected_version,
                held.revision,
            ));
        }
        let published = receipt(&reply, &self.product, &self.workflow)?;
        if published.revision != revision || published.pointer != pointer {
            return Err(GraphPreviewError::Port(
                "malformed publication receipt: unexpected version".to_owned(),
            ));
        }
        if published.document != intent_view {
            return Err(GraphPreviewError::Port(
                "malformed publication receipt: document mismatch".to_owned(),
            ));
        }
        *held = Held {
            revision: published.revision,
            pointer: published.pointer,
        };
        Ok(GraphRevision::new(
            self.graph_id.clone(),
            published.revision,
            published.document,
        ))
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/workflows/{}/{}/graph/publication{}",
            self.base,
            escape(&self.slug),
            escape(&self.product),
            escape(&self.workflow),
            suffix
        )
    }

    fn send_headers(&self, mutation: bool) -> Vec<(String, String)> {
        let mut out = public_headers(&self.headers, &BLOCKED);
        out.push((
            "x-erpx-context-company".to_owned(),
            self.context.company().to_owned(),
        ));
        out.push((
            "x-erpx-context-assignment".to_owned(),
            self.context.assignment().to_owned(),
        ));
        out.push((
            "x-erpx-context-revision".to_owned(),
            self.context.revision().to_string(),
        ));
        out.push((
            "x-erpx-context-assignment-version".to_owned(),
            self.context.assignment_version().to_string(),
        ));
        if let Some(branch) = self.context.branch() {
            out.push(("x-erpx-workspace-branch".to_owned(), branch.to_owned()));
        }
        if let Some(department) = self.context.department() {
            out.push((
                "x-erpx-workspace-department".to_owned(),
                department.to_owned(),
            ));
        }
        if let Some(module) = self.context.module() {
            out.push(("x-erpx-context-module".to_owned(), module.to_owned()));
        }
        if let Some(destination) = self.context.destination() {
            out.push((
                "x-erpx-context-destination".to_owned(),
                destination.to_owned(),
            ));
        }
        if let Some(proof) = self.context.proof() {
            out.push(("x-erpx-context-proof".to_owned(), proof.to_owned()));
        }
        out.push((
            "x-erpx-requested-company".to_owned(),
            self.context.company().to_owned(),
        ));
        if !mutation {
            out.push(("x-erpx-graph-editor".to_owned(), "1".to_owned()));
        }
        if mutation {
            out.push(("content-type".to_owned(), "application/json".to_owned()));
            if let Some(origin) = origin_of(&self.base) {
                out.push(("origin".to_owned(), origin));
            }
        }
        out
    }

    fn lock_held(&self) -> std::sync::MutexGuard<'_, Held> {
        match self.held.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl GraphPreviewPort for GraphClient {
    fn publish(&self, intent: &PublishIntent) -> Result<GraphRevision, GraphPreviewError> {
        self.publish_with(&erpx_ui::live_transport(), intent)
    }

    fn rollback(&self, intent: &RollbackIntent) -> Result<GraphRevision, GraphPreviewError> {
        self.rollback_with(&erpx_ui::live_transport(), intent)
    }
}

fn empty_document() -> erpx_ui::graph_editor::GraphDocumentView {
    erpx_ui::graph_editor::GraphDocumentView {
        schema_version: GRAPH_SCHEMA_VERSION,
        nodes: Vec::new(),
        edges: Vec::new(),
    }
}

fn exhausted() -> GraphPreviewError {
    GraphPreviewError::InvalidRevision("graph version is exhausted".to_owned())
}

fn base_ok(base: &str) -> bool {
    if base
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
        || base.contains('?')
        || base.contains('#')
    {
        return false;
    }
    base.is_empty() || origin_of(base).is_some()
}

fn scope_ok(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.contains('/')
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn graph_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn stamp_headers_ok(
    headers: &[(String, String)],
    context: &Context,
) -> Result<(), String> {
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("x-erpx-context-company") && value != context.company() {
            return Err(STALE_SCOPE.to_owned());
        }
        if name.eq_ignore_ascii_case("x-erpx-requested-company")
            && !value.is_empty()
            && value != context.company()
        {
            return Err(STALE_SCOPE.to_owned());
        }
    }
    Ok(())
}

fn origin_of(base: &str) -> Option<String> {
    let (scheme, rest) = base.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

fn parse_published(data: &Value, product: &str, workflow: &str) -> Result<Published, String> {
    let object = data
        .as_object()
        .ok_or_else(|| "malformed graph publication".to_owned())?;
    scope_field(object, "product", product)?;
    scope_field(object, "workflow", workflow)?;
    if object.contains_key("unpublished") {
        return Err("malformed graph publication".to_owned());
    }
    let revision = version_field(object, "version")?;
    let pointer = version_field(object, "pointerVersion")?;
    let raw = object
        .get("document")
        .ok_or_else(|| "malformed graph publication".to_owned())?;
    let document = codec::decode(raw).map_err(|error| {
        if error.starts_with("unsupported graph") {
            error
        } else {
            format!("malformed graph document: {error}")
        }
    })?;
    let can_publish = match object.get("canPublish") {
        None => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err("malformed graph publication".to_owned()),
    };
    Ok(Published {
        revision,
        pointer,
        can_publish,
        document,
    })
}

fn parse_absent(data: &Value, product: &str, workflow: &str) -> Result<bool, String> {
    let object = data
        .as_object()
        .ok_or_else(|| "malformed graph publication".to_owned())?;
    scope_field(object, "product", product)?;
    scope_field(object, "workflow", workflow)?;
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "product"
                | "workflow"
                | "unpublished"
                | "canPublish"
                | "version"
                | "pointerVersion"
        )
    }) {
        return Err("malformed graph publication".to_owned());
    }
    if object.get("unpublished") != Some(&Value::Bool(true)) {
        return Err("malformed graph publication".to_owned());
    }
    let can_publish = match object.get("canPublish") {
        Some(Value::Bool(value)) => *value,
        _ => return Err("malformed graph publication".to_owned()),
    };
    for key in ["version", "pointerVersion"] {
        if let Some(raw) = object.get(key) {
            if raw.as_i64() != Some(0) {
                return Err("malformed graph publication".to_owned());
            }
        }
    }
    Ok(can_publish)
}

fn scope_field(
    object: &serde_json::Map<String, Value>,
    key: &str,
    want: &str,
) -> Result<(), String> {
    match object.get(key).and_then(Value::as_str) {
        Some(value) if value == want => Ok(()),
        Some(_) => Err("graph publication scope mismatch".to_owned()),
        None => Err("malformed graph publication".to_owned()),
    }
}

fn version_field(object: &serde_json::Map<String, Value>, key: &str) -> Result<u64, String> {
    let raw = object
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| "malformed graph publication".to_owned())?;
    u64::try_from(raw)
        .ok()
        .filter(|value| (1..=MAX_VERSION).contains(value))
        .ok_or_else(|| "malformed graph publication".to_owned())
}

fn receipt(
    reply: &TransportResponse,
    product: &str,
    workflow: &str,
) -> Result<Published, GraphPreviewError> {
    let data = data_envelope(&reply.body).map_err(|error| {
        GraphPreviewError::Port(format!("malformed publication receipt: {error}"))
    })?;
    parse_published(&data, product, workflow).map_err(|error| {
        GraphPreviewError::Port(format!("malformed publication receipt: {error}"))
    })
}

fn load_error(reply: &TransportResponse) -> String {
    let (code, message) = error_fields(&reply.body);
    match (code, message) {
        (Some(code), Some(message)) => format!("{code}: {message}"),
        (None, Some(message)) => message,
        (Some(code), None) => code,
        (None, None) => format!(
            "graph publication request failed with status {}",
            reply.status
        ),
    }
}

fn mutation_error(status: u16, body: &str, expected: u64, actual: u64) -> GraphPreviewError {
    let (code, message) = error_fields(body);
    let text = message.unwrap_or_default();
    match code.as_deref() {
        Some("GRAPH_PUBLICATION_STALE") => GraphPreviewError::Stale { expected, actual },
        Some("GRAPH_PUBLICATION_FORBIDDEN") => GraphPreviewError::Forbidden,
        Some(
            "WORK_CONTEXT_CHANGED"
            | "GRAPH_PUBLICATION_SCOPE_REQUIRED"
            | "GRAPH_PUBLICATION_SCOPE_NOT_ENTITLED"
            | "COMPANY_REQUIRED"
            | "COMPANY_CONTEXT_REQUIRED",
        ) => GraphPreviewError::Port(if text.is_empty() {
            STALE_SCOPE.to_owned()
        } else {
            text
        }),
        Some("GRAPH_PUBLICATION_INVALID" | "GRAPH_PUBLICATION_NO_ACTIVE") => {
            GraphPreviewError::InvalidRevision(if text.is_empty() {
                "invalid graph publication request".to_owned()
            } else {
                text
            })
        }
        Some("GRAPH_PUBLICATION_TARGET_NOT_FOUND") => {
            GraphPreviewError::InvalidRevision(if text.is_empty() {
                "target graph revision not found".to_owned()
            } else {
                text
            })
        }
        Some(code @ ("GRAPH_PUBLICATION_CONTRACT_STALE" | "GRAPH_ACTIVE_INCOMPATIBLE")) => {
            GraphPreviewError::Port(if text.is_empty() {
                code.to_owned()
            } else {
                format!("{code}: {text}")
            })
        }
        _ if status == 403 => GraphPreviewError::Forbidden,
        _ if status == 422 => GraphPreviewError::InvalidRevision(if text.is_empty() {
            "invalid graph publication request".to_owned()
        } else {
            text
        }),
        _ if status == 404 => GraphPreviewError::InvalidRevision(if text.is_empty() {
            "graph publication not found".to_owned()
        } else {
            text
        }),
        _ => match (code.as_deref(), text.is_empty()) {
            (Some(code), false) => GraphPreviewError::Port(format!("{code}: {text}")),
            (Some(code), true) => GraphPreviewError::Port(code.to_owned()),
            (None, false) => GraphPreviewError::Port(text),
            (None, true) => {
                GraphPreviewError::Port(format!("unexpected graph publication status {status}"))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use serde_json::{json, Value};

    use erpx_ui::graph_editor::{
        GraphEdgeKind, GraphNodeKind, GraphWireDocument, GraphWireEdge, GraphWireNode,
    };

    use super::*;

    type Call = (String, String, Vec<(String, String)>, Option<String>);

    struct Fake {
        replies: Mutex<VecDeque<Result<TransportResponse, String>>>,
        calls: Mutex<Vec<Call>>,
    }

    impl Fake {
        fn new(replies: Vec<Result<TransportResponse, String>>) -> Self {
            Self {
                replies: Mutex::new(replies.into()),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: Option<&str>,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.map(str::to_owned),
            ));
            self.replies.lock().unwrap().pop_front().unwrap_or_else(|| {
                Ok(TransportResponse {
                    status: 500,
                    body: String::new(),
                })
            })
        }
    }

    impl Transport for Fake {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, None)
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, Some(body))
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, Some(body))
        }
    }

    fn ctx() -> Context {
        Context::new(
            "co-acme",
            "as-1",
            7,
            3,
            Some("north".to_owned()),
            Some("engineering".to_owned()),
        )
        .unwrap()
    }

    fn client() -> GraphClient {
        GraphClient::new(
            "https://acme.example.test".to_owned(),
            "acme".to_owned(),
            vec![
                ("cookie".to_owned(), "session=x".to_owned()),
                (
                    "x-erpx-context-company".to_owned(),
                    "co-acme".to_owned(),
                ),
            ],
            "finance".to_owned(),
            "approve".to_owned(),
            ctx(),
        )
        .unwrap()
    }

    fn seeded(revision: u64, pointer: u64) -> GraphClient {
        let client = client();
        *client.lock_held() = Held { revision, pointer };
        client
    }

    fn held_of(client: &GraphClient) -> Held {
        *client.lock_held()
    }

    fn reply(status: u16, body: String) -> Result<TransportResponse, String> {
        Ok(TransportResponse { status, body })
    }

    fn doc_value() -> Value {
        json!({
            "schemaVersion": 1,
            "nodes": [
                { "id": "s", "kind": "start" },
                { "id": "e", "kind": "end" },
            ],
            "edges": [
                { "id": "e1", "from": "s", "to": "e", "kind": "next" },
            ],
        })
    }

    fn wire_doc() -> GraphWireDocument {
        GraphWireDocument {
            schema_version: 1,
            nodes: vec![
                GraphWireNode {
                    id: "s".to_owned(),
                    kind: GraphNodeKind::Start,
                    label: None,
                    config: None,
                },
                GraphWireNode {
                    id: "e".to_owned(),
                    kind: GraphNodeKind::End,
                    label: None,
                    config: None,
                },
            ],
            edges: vec![GraphWireEdge {
                id: "e1".to_owned(),
                from: "s".to_owned(),
                to: "e".to_owned(),
                kind: GraphEdgeKind::Next,
                label: None,
                config: None,
            }],
        }
    }

    fn receipt_body(version: u64, pointer: u64, can_publish: Option<bool>) -> String {
        let mut data = json!({
            "product": "finance",
            "workflow": "approve",
            "version": version,
            "pointerVersion": pointer,
            "document": doc_value(),
        });
        if let Some(value) = can_publish {
            data.as_object_mut()
                .unwrap()
                .insert("canPublish".to_owned(), Value::Bool(value));
        }
        json!({ "data": data }).to_string()
    }

    fn absent_body(can_publish: bool) -> String {
        json!({ "data": {
            "product": "finance",
            "workflow": "approve",
            "unpublished": true,
            "canPublish": can_publish,
        }})
        .to_string()
    }

    fn alt_receipt_body(version: u64, pointer: u64) -> String {
        let data = json!({
            "product": "finance",
            "workflow": "approve",
            "version": version,
            "pointerVersion": pointer,
            "document": {
                "schemaVersion": 1,
                "nodes": [
                    { "id": "s", "kind": "start", "label": "other" },
                    { "id": "e", "kind": "end" },
                ],
                "edges": [
                    { "id": "e1", "from": "s", "to": "e", "kind": "next" },
                ],
            },
        });
        json!({ "data": data }).to_string()
    }

    fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn header_count(headers: &[(String, String)], name: &str) -> usize {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .count()
    }

    #[test]
    fn new_rejects_bad_scope_base_and_company_stamp() {
        let build = |slug: &str,
                     product: &str,
                     workflow: &str,
                     base: &str,
                     headers: Vec<(String, String)>| {
            GraphClient::new(
                base.to_owned(),
                slug.to_owned(),
                headers,
                product.to_owned(),
                workflow.to_owned(),
                ctx(),
            )
        };
        assert!(build("", "finance", "approve", "https://a.test", vec![]).is_err());
        assert!(build("acme", "", "approve", "https://a.test", vec![]).is_err());
        assert!(build("acme", "finance", "ap prove", "https://a.test", vec![]).is_err());
        assert!(build("acme", "finance", "approve", "https://a.test?x=1", vec![]).is_err());
        assert!(build("acme", "finance", "approve", "a.test", vec![]).is_err());
        assert!(build("acme", "finance", "approve", "ftp://a.test", vec![]).is_err());
        assert!(build("acme", "a/b", "approve", "https://a.test", vec![]).is_err());
        assert!(build("acme", "finance", "a/b", "https://a.test", vec![]).is_err());
        assert!(build(
            "acme",
            "finance",
            "approve",
            "https://a.test",
            vec![(
                "x-erpx-requested-company".to_owned(),
                "co-other".to_owned(),
            )],
        )
        .is_err());
        assert!(build(
            "acme",
            "finance",
            "approve",
            "https://a.test",
            vec![(
                "x-erpx-context-company".to_owned(),
                "co-other".to_owned(),
            )],
        )
        .is_err());
        assert!(build("acme", "finance", "approve", "", vec![]).is_ok());
    }

    #[test]
    fn urls_escape_segments() {
        assert_eq!(
            client().url(""),
            "https://acme.example.test/api/v1/holdings/acme/workflows/finance/approve/graph/publication"
        );
        assert_eq!(
            client().url("/publish"),
            "https://acme.example.test/api/v1/holdings/acme/workflows/finance/approve/graph/publication/publish"
        );
        assert!(GraphClient::new(
            "https://a.test".to_owned(),
            "acme".to_owned(),
            vec![],
            "a/b".to_owned(),
            "approve".to_owned(),
            ctx(),
        )
        .is_err());
    }

    #[test]
    fn headers_use_context_stamp_once() {
        let read = client().send_headers(false);
        assert_eq!(header_count(&read, "x-erpx-context-company"), 1);
        assert_eq!(
            header_value(&read, "x-erpx-context-company"),
            Some("co-acme")
        );
        assert_eq!(
            header_value(&read, "x-erpx-requested-company"),
            Some("co-acme")
        );
        assert_eq!(header_value(&read, "x-erpx-context-assignment"), Some("as-1"));
        assert_eq!(header_value(&read, "origin"), None);
        assert_eq!(header_value(&read, "content-type"), None);
        assert_eq!(header_count(&read, "x-erpx-graph-editor"), 1);
        assert_eq!(header_value(&read, "x-erpx-graph-editor"), Some("1"));
        let write = client().send_headers(true);
        assert_eq!(
            header_value(&write, "content-type"),
            Some("application/json")
        );
        assert_eq!(
            header_value(&write, "origin"),
            Some("https://acme.example.test")
        );
        assert_eq!(header_count(&write, "x-erpx-context-company"), 1);
        assert_eq!(header_count(&write, "x-erpx-graph-editor"), 0);
        let spoofed = GraphClient::new(
            "https://acme.example.test".to_owned(),
            "acme".to_owned(),
            vec![("x-erpx-graph-editor".to_owned(), "1".to_owned())],
            "finance".to_owned(),
            "approve".to_owned(),
            ctx(),
        )
        .unwrap();
        assert_eq!(
            header_count(&spoofed.send_headers(false), "x-erpx-graph-editor"),
            1
        );
        assert_eq!(
            header_count(&spoofed.send_headers(true), "x-erpx-graph-editor"),
            0
        );
    }

    #[test]
    fn load_parses_revision_pointer_and_can_publish() {
        let fake = Fake::new(vec![reply(200, receipt_body(3, 2, Some(true)))]);
        let client = client();
        let (revision, can_publish) = client.load_with(&fake).unwrap();
        assert_eq!(revision.graph_id, "finance/approve");
        assert_eq!(revision.version, 3);
        assert!(can_publish);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 3,
                pointer: 2
            }
        );
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/workflows/finance/approve/graph/publication"
        );
    }

    #[test]
    fn load_defaults_can_publish_to_denied() {
        let fake = Fake::new(vec![reply(200, receipt_body(1, 1, None))]);
        let (_, can_publish) = client().load_with(&fake).unwrap();
        assert!(!can_publish);
        let fake = Fake::new(vec![reply(200, receipt_body(1, 1, Some(false)))]);
        let (_, can_publish) = client().load_with(&fake).unwrap();
        assert!(!can_publish);
    }

    #[test]
    fn load_rejects_scope_and_malformed_fields() {
        let wrong_scope = json!({ "data": {
            "product": "finance",
            "workflow": "other",
            "version": 1,
            "pointerVersion": 1,
            "document": doc_value(),
        }})
        .to_string();
        let fake = Fake::new(vec![reply(200, wrong_scope)]);
        assert_eq!(
            client().load_with(&fake).unwrap_err(),
            "graph publication scope mismatch"
        );
        let bad_pointer = json!({ "data": {
            "product": "finance",
            "workflow": "approve",
            "version": 1,
            "pointerVersion": 0,
            "document": doc_value(),
        }})
        .to_string();
        let fake = Fake::new(vec![reply(200, bad_pointer)]);
        assert_eq!(
            client().load_with(&fake).unwrap_err(),
            "malformed graph publication"
        );
        let bad_version = json!({ "data": {
            "product": "finance",
            "workflow": "approve",
            "version": 1.5,
            "pointerVersion": 1,
            "document": doc_value(),
        }})
        .to_string();
        let fake = Fake::new(vec![reply(200, bad_version)]);
        assert!(client().load_with(&fake).is_err());
        let bad_can = json!({ "data": {
            "product": "finance",
            "workflow": "approve",
            "version": 1,
            "pointerVersion": 1,
            "document": doc_value(),
            "canPublish": "yes",
        }})
        .to_string();
        let fake = Fake::new(vec![reply(200, bad_can)]);
        assert_eq!(
            client().load_with(&fake).unwrap_err(),
            "malformed graph publication"
        );
    }

    #[test]
    fn load_null_returns_empty_first_revision_and_publishes() {
        let fake = Fake::new(vec![reply(200, json!({ "data": null }).to_string())]);
        let client = seeded(3, 2);
        let (revision, can_publish) = client.load_with(&fake).unwrap();
        assert_eq!(revision.graph_id, "finance/approve");
        assert_eq!(revision.version, 0);
        assert!(revision.document.nodes.is_empty());
        assert!(revision.document.edges.is_empty());
        assert!(!can_publish);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 0,
                pointer: 0
            }
        );
        let fake = Fake::new(vec![reply(201, receipt_body(1, 1, None))]);
        let published = client.publish_with(&fake, &publish_intent(0)).unwrap();
        assert_eq!(published.version, 1);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 1,
                pointer: 1
            }
        );
    }

    #[test]
    fn load_absent_marker_first_publish_and_denial() {
        let fake = Fake::new(vec![reply(200, absent_body(true))]);
        let client = seeded(3, 2);
        let (revision, can_publish) = client.load_with(&fake).unwrap();
        assert_eq!(revision.graph_id, "finance/approve");
        assert_eq!(revision.version, 0);
        assert!(revision.document.nodes.is_empty());
        assert!(revision.document.edges.is_empty());
        assert!(can_publish);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 0,
                pointer: 0
            }
        );
        let calls = fake.calls();
        assert_eq!(calls[0].0, "GET");
        assert_eq!(header_count(&calls[0].2, "x-erpx-graph-editor"), 1);
        assert_eq!(header_value(&calls[0].2, "x-erpx-graph-editor"), Some("1"));
        let fake = Fake::new(vec![reply(201, receipt_body(1, 1, None))]);
        let published = client.publish_with(&fake, &publish_intent(0)).unwrap();
        assert_eq!(published.version, 1);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 1,
                pointer: 1
            }
        );
        let calls = fake.calls();
        assert_eq!(header_count(&calls[0].2, "x-erpx-graph-editor"), 0);
        let sent: Value = serde_json::from_str(calls[0].3.as_deref().unwrap()).unwrap();
        assert_eq!(sent["expectedVersion"], 0);
        let fake = Fake::new(vec![reply(200, absent_body(false))]);
        let (revision, can_publish) = seeded(3, 2).load_with(&fake).unwrap();
        assert_eq!(revision.version, 0);
        assert!(!can_publish);
        let zeroed = json!({ "data": {
            "product": "finance",
            "workflow": "approve",
            "unpublished": true,
            "canPublish": true,
            "version": 0,
            "pointerVersion": 0,
        }})
        .to_string();
        let fake = Fake::new(vec![reply(200, zeroed)]);
        let (revision, can_publish) = seeded(0, 0).load_with(&fake).unwrap();
        assert_eq!(revision.version, 0);
        assert!(can_publish);
    }

    #[test]
    fn load_absent_rejects_inconsistent_without_advancing_held() {
        let wrong_scope = json!({ "data": {
            "product": "finance",
            "workflow": "other",
            "unpublished": true,
            "canPublish": true,
        }})
        .to_string();
        let fake = Fake::new(vec![reply(200, wrong_scope)]);
        let client = seeded(3, 2);
        assert_eq!(
            client.load_with(&fake).unwrap_err(),
            "graph publication scope mismatch"
        );
        assert_eq!(
            held_of(&client),
            Held {
                revision: 3,
                pointer: 2
            }
        );
        let bodies = [
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": false, "canPublish": true } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": "true", "canPublish": true } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": true } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": true, "canPublish": "yes" } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": true, "canPublish": true, "version": 1 } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": true, "canPublish": true, "pointerVersion": 1 } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": true, "canPublish": true, "version": 0.0 } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": true, "canPublish": true, "document": doc_value() } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": true, "canPublish": true, "extra": true } }).to_string(),
            json!({ "data": { "product": "finance", "workflow": "approve", "unpublished": true, "canPublish": true, "version": 1, "pointerVersion": 1, "document": doc_value() } }).to_string(),
        ];
        for body in bodies {
            let fake = Fake::new(vec![reply(200, body)]);
            let client = seeded(3, 2);
            assert_eq!(
                client.load_with(&fake).unwrap_err(),
                "malformed graph publication"
            );
            assert_eq!(
                held_of(&client),
                Held {
                    revision: 3,
                    pointer: 2
                }
            );
        }
        let mut receipt: Value = serde_json::from_str(&receipt_body(1, 1, None)).unwrap();
        receipt["data"]
            .as_object_mut()
            .unwrap()
            .insert("unpublished".to_owned(), Value::Bool(true));
        let fake = Fake::new(vec![reply(201, receipt.to_string())]);
        let client = seeded(0, 0);
        assert!(matches!(
            client.publish_with(&fake, &publish_intent(0)),
            Err(GraphPreviewError::Port(_))
        ));
        assert_eq!(
            held_of(&client),
            Held {
                revision: 0,
                pointer: 0
            }
        );
    }

    #[test]
    fn load_rejects_subflow_document_explicitly() {
        let body = json!({ "data": {
            "product": "finance",
            "workflow": "approve",
            "version": 1,
            "pointerVersion": 1,
            "document": {
                "schemaVersion": 1,
                "nodes": [
                    { "id": "s", "kind": "start" },
                    { "id": "sub", "kind": "subflow" },
                    { "id": "e", "kind": "end" },
                ],
                "edges": [
                    { "id": "e1", "from": "s", "to": "sub", "kind": "next" },
                    { "id": "e2", "from": "sub", "to": "e", "kind": "next" },
                ],
            },
        }})
        .to_string();
        let fake = Fake::new(vec![reply(200, body)]);
        let client = seeded(3, 2);
        assert_eq!(
            client.load_with(&fake).unwrap_err(),
            "unsupported graph node kind: subflow"
        );
        assert_eq!(
            held_of(&client),
            Held {
                revision: 3,
                pointer: 2
            }
        );
    }

    fn publish_intent(expected: u64) -> PublishIntent {
        PublishIntent {
            graph_id: "finance/approve".to_owned(),
            expected_version: expected,
            document: wire_doc(),
        }
    }

    fn rollback_intent(expected: u64, target: u64) -> RollbackIntent {
        RollbackIntent {
            graph_id: "finance/approve".to_owned(),
            expected_version: expected,
            target_version: target,
            document: wire_doc(),
        }
    }

    fn error_body(code: &str, message: &str) -> String {
        json!({ "error": { "code": code, "message": message } }).to_string()
    }

    #[test]
    fn publish_sends_revision_cas_and_commits_receipt() {
        let fake = Fake::new(vec![reply(201, receipt_body(4, 3, None))]);
        let client = seeded(3, 2);
        let published = client.publish_with(&fake, &publish_intent(3)).unwrap();
        assert_eq!(published.graph_id, "finance/approve");
        assert_eq!(published.version, 4);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 4,
                pointer: 3
            }
        );
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/graph/publication/publish"));
        let sent: Value = serde_json::from_str(calls[0].3.as_deref().unwrap()).unwrap();
        assert_eq!(sent["expectedVersion"], 3);
        assert!(sent["document"].is_object());
        assert_eq!(
            header_value(&calls[0].2, "content-type"),
            Some("application/json")
        );
    }

    #[test]
    fn publish_first_revision_sends_zero() {
        let fake = Fake::new(vec![reply(201, receipt_body(1, 1, None))]);
        let client = seeded(0, 0);
        let published = client.publish_with(&fake, &publish_intent(0)).unwrap();
        assert_eq!(published.version, 1);
        let calls = fake.calls();
        let sent: Value = serde_json::from_str(calls[0].3.as_deref().unwrap()).unwrap();
        assert_eq!(sent["expectedVersion"], 0);
    }

    #[test]
    fn publish_rejects_stale_and_foreign_intents_without_calling() {
        let fake = Fake::new(vec![]);
        let client = seeded(3, 2);
        assert_eq!(
            client.publish_with(&fake, &publish_intent(99)).unwrap_err(),
            GraphPreviewError::Stale {
                expected: 99,
                actual: 3
            }
        );
        let mut foreign = publish_intent(3);
        foreign.graph_id = "other/graph".to_owned();
        assert!(matches!(
            client.publish_with(&fake, &foreign),
            Err(GraphPreviewError::InvalidRevision(_))
        ));
        assert!(fake.calls().is_empty());
        assert_eq!(
            held_of(&client),
            Held {
                revision: 3,
                pointer: 2
            }
        );
    }

    #[test]
    fn publish_maps_server_outcomes_without_retry() {
        let fake = Fake::new(vec![reply(
            409,
            error_body("GRAPH_PUBLICATION_STALE", "stale copy"),
        )]);
        let client = seeded(3, 2);
        assert_eq!(
            client.publish_with(&fake, &publish_intent(3)).unwrap_err(),
            GraphPreviewError::Stale {
                expected: 3,
                actual: 3
            }
        );
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 3,
                pointer: 2
            }
        );
        let fake = Fake::new(vec![reply(
            403,
            error_body("GRAPH_PUBLICATION_FORBIDDEN", "no role"),
        )]);
        assert_eq!(
            seeded(3, 2)
                .publish_with(&fake, &publish_intent(3))
                .unwrap_err(),
            GraphPreviewError::Forbidden
        );
        assert_eq!(fake.calls().len(), 1);
        let fake = Fake::new(vec![reply(
            418,
            error_body("TEAPOT", "short and stout"),
        )]);
        match seeded(3, 2).publish_with(&fake, &publish_intent(3)) {
            Err(GraphPreviewError::Port(message)) => {
                assert!(message.contains("TEAPOT"), "{message}");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(fake.calls().len(), 1);
        let fake = Fake::new(vec![reply(
            409,
            error_body("GRAPH_PUBLICATION_CONTRACT_STALE", "contracts changed"),
        )]);
        match seeded(3, 2).publish_with(&fake, &publish_intent(3)) {
            Err(GraphPreviewError::Port(message)) => {
                assert!(message.contains("GRAPH_PUBLICATION_CONTRACT_STALE"), "{message}");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(fake.calls().len(), 1);
        let fake = Fake::new(vec![reply(409, String::new())]);
        assert_eq!(
            seeded(3, 2).publish_with(&fake, &publish_intent(3)).unwrap_err(),
            GraphPreviewError::Port("unexpected graph publication status 409".to_owned())
        );
        assert_eq!(fake.calls().len(), 1);
    }

    #[test]
    fn publish_and_rollback_reject_substituted_receipt_document() {
        let fake = Fake::new(vec![reply(201, alt_receipt_body(4, 3))]);
        let client = seeded(3, 2);
        assert_eq!(
            client.publish_with(&fake, &publish_intent(3)).unwrap_err(),
            GraphPreviewError::Port(
                "malformed publication receipt: document mismatch".to_owned()
            )
        );
        assert_eq!(
            held_of(&client),
            Held {
                revision: 3,
                pointer: 2
            }
        );
        let fake = Fake::new(vec![reply(201, alt_receipt_body(4, 3))]);
        let client = seeded(3, 2);
        assert_eq!(
            client.rollback_with(&fake, &rollback_intent(3, 1)).unwrap_err(),
            GraphPreviewError::Port(
                "malformed publication receipt: document mismatch".to_owned()
            )
        );
        assert_eq!(
            held_of(&client),
            Held {
                revision: 3,
                pointer: 2
            }
        );
    }

    #[test]
    fn rollback_above_current_target_reaches_server() {
        let fake = Fake::new(vec![reply(201, receipt_body(4, 3, None))]);
        let client = seeded(3, 2);
        let published = client
            .rollback_with(&fake, &rollback_intent(3, 4))
            .unwrap();
        assert_eq!(published.version, 4);
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        let sent: Value = serde_json::from_str(calls[0].3.as_deref().unwrap()).unwrap();
        assert_eq!(sent["targetVersion"], 4);
    }

    #[test]
    fn publish_rejects_bad_receipt_and_transport_error_once() {
        let fake = Fake::new(vec![reply(201, receipt_body(9, 9, None))]);
        let client = seeded(3, 2);
        assert!(matches!(
            client.publish_with(&fake, &publish_intent(3)),
            Err(GraphPreviewError::Port(_))
        ));
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 3,
                pointer: 2
            }
        );
        let fake = Fake::new(vec![Err("network down".to_owned())]);
        assert_eq!(
            seeded(3, 2)
                .publish_with(&fake, &publish_intent(3))
                .unwrap_err(),
            GraphPreviewError::Port("network down".to_owned())
        );
        assert_eq!(fake.calls().len(), 1);
    }

    #[test]
    fn rollback_sends_revision_and_target() {
        let fake = Fake::new(vec![reply(201, receipt_body(4, 3, None))]);
        let client = seeded(3, 2);
        let published = client
            .rollback_with(&fake, &rollback_intent(3, 1))
            .unwrap();
        assert_eq!(published.version, 4);
        assert_eq!(
            held_of(&client),
            Held {
                revision: 4,
                pointer: 3
            }
        );
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/graph/publication/rollback"));
        let sent: Value = serde_json::from_str(calls[0].3.as_deref().unwrap()).unwrap();
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(sent["targetVersion"], 1);
        assert!(sent.get("document").is_none());
    }

    #[test]
    fn rollback_rejects_bad_target_without_calling() {
        let fake = Fake::new(vec![]);
        let client = seeded(3, 2);
        for target in [0, 3] {
            assert!(matches!(
                client.rollback_with(&fake, &rollback_intent(3, target)),
                Err(GraphPreviewError::InvalidRevision(_))
            ));
        }
        assert!(matches!(
            client.rollback_with(&fake, &rollback_intent(99, 1)),
            Err(GraphPreviewError::Stale {
                expected: 99,
                actual: 3
            })
        ));
        assert!(fake.calls().is_empty());
    }
}
