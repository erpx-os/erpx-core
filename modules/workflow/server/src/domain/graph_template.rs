use super::graph_action::{
    ActionBinding, ActionCataloguePort, CompiledActions, GraphActionError, MAX_PERMISSIONS,
    compile_actions,
};
use super::graph_document::{GraphDocument, NodeKind};
use super::routing_attention::FlowKind;
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_NAME_CHARS: usize = 512;
pub const MAX_CAPABILITIES: usize = 512;

const MAX_SCAN_DEPTH: usize = 64;
const SCRIPT_KEYS: [&str; 4] = ["script", "expression", "eval", "code"];
const SECRET_EXACT: [&str; 33] = [
    "script",
    "expression",
    "eval",
    "code",
    "secret",
    "password",
    "passwd",
    "pwd",
    "token",
    "authtoken",
    "accesstoken",
    "refreshtoken",
    "sessiontoken",
    "bearertoken",
    "apikey",
    "apisecret",
    "credential",
    "credentials",
    "privatekey",
    "secretkey",
    "accesskey",
    "clientsecret",
    "signingkey",
    "signingsecret",
    "encryptionkey",
    "databaseurl",
    "connectionstring",
    "auth",
    "authorization",
    "cookie",
    "bearer",
    "jwt",
    "hmac",
];
const SECRET_PARTS: [&str; 12] = [
    "secret",
    "password",
    "passwd",
    "pwd",
    "passphrase",
    "credential",
    "privatekey",
    "apikey",
    "connectionstring",
    "encryptionkey",
    "signingkey",
    "databaseurl",
];
const ACTIVATION_KEYS: [&str; 20] = [
    "active",
    "isactive",
    "enabled",
    "isenabled",
    "enable",
    "activate",
    "activated",
    "activation",
    "status",
    "state",
    "running",
    "paused",
    "checkpoint",
    "lease",
    "leasetoken",
    "runid",
    "executionid",
    "currentnode",
    "resumetoken",
    "startedat",
];
const RUNTIME_EXACT: &[&str] = &[
    "tenantid",
    "tenantcode",
    "tenantkey",
    "organizationid",
    "organisationid",
    "companyid",
    "workspaceid",
    "actorid",
    "decidedby",
    "decisionby",
    "signedby",
    "signatoryid",
    "submittedby",
    "initiatedby",
    "startedby",
    "completedby",
    "executedby",
    "triggeredby",
    "orgid",
    "orguuid",
    "orgkey",
    "orgcode",
    "userid",
    "useruuid",
    "userkey",
    "personid",
    "employeeid",
    "principalid",
    "assigneeid",
    "delegateid",
    "handlerid",
    "requesterid",
    "preparerid",
    "creatorid",
    "createdby",
    "updatedby",
    "modifiedby",
    "ownedby",
    "assignedto",
    "triggeredat",
    "triggerid",
    "webhookid",
    "subscriptionid",
];
const RUNTIME_BENIGN: &[&str] = &[
    "separateapprover",
    "executioncount",
    "executiontotal",
    "executionlimit",
    "executionusage",
    "executiontype",
    "executionkind",
    "executionformat",
    "executionversion",
    "executionscount",
    "executionstotal",
    "instancecount",
    "instancetotal",
    "instancelimit",
    "instanceusage",
    "instancetype",
    "instancekind",
    "instanceformat",
    "instanceversion",
    "instancescount",
    "instancestotal",
];
const TOKEN_OK: &[&str] = &[
    "count",
    "total",
    "limit",
    "usage",
    "used",
    "max",
    "min",
    "number",
    "qty",
    "quantity",
    "amount",
    "counter",
    "size",
    "length",
    "available",
    "remaining",
    "budget",
    "expires",
    "expiry",
    "expiration",
    "ttl",
];
const PAYLOAD: &[&str] = &[
    "text",
    "body",
    "content",
    "source",
    "value",
    "data",
    "string",
    "raw",
    "payload",
    "code",
    "script",
    "expression",
    "eval",
    "javascript",
    "js",
    "sql",
    "html",
    "xml",
    "css",
    "template",
    "query",
    "command",
    "program",
    "file",
    "blob",
    "snippet",
    "formula",
    "logic",
    "handler",
];
const BENIGN_TAIL: &[&str] = &[
    "id",
    "identifier",
    "name",
    "title",
    "label",
    "count",
    "total",
    "number",
    "qty",
    "quantity",
    "amount",
    "counter",
    "size",
    "length",
    "type",
    "kind",
    "category",
    "group",
    "status",
    "state",
    "mode",
    "version",
    "ref",
    "reference",
    "url",
    "uri",
    "path",
    "key",
    "hash",
    "digest",
    "fingerprint",
    "format",
    "lang",
    "language",
    "locale",
    "enabled",
    "disabled",
    "active",
    "valid",
    "date",
    "time",
    "at",
    "max",
    "min",
    "limit",
    "usage",
    "used",
    "available",
    "remaining",
    "budget",
    "expiry",
    "expires",
    "ttl",
    "description",
    "desc",
];
const VALUE_MARKERS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "credential",
    "apikey",
    "accesstoken",
    "refreshtoken",
    "sessiontoken",
    "bearertoken",
    "authtoken",
    "privatekey",
    "clientsecret",
    "connectionstring",
    "databaseurl",
    "signingsecret",
    "encryptionkey",
];

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_INVALID",
        "Provide a valid portable graph template with versioned topology and capabilities.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph template schema version.",
    )
}

fn secret() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_SECRET_REJECTED",
        "Remove secret or denied material from the graph template.",
    )
}

fn untrusted() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_UNTRUSTED_ACTION",
        "Map every template capability to a published action in the target catalogue.",
    )
}

fn stale() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_STALE_ACTION",
        "Map every template capability to the published action schema version.",
    )
}

fn remap_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_REMAP_INVALID",
        "Provide exactly one explicit capability remap per template capability.",
    )
}

fn activation() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_ACTIVATION_REJECTED",
        "Remove activation or runtime state from the graph template.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_name(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= MAX_NAME_CHARS
        && !value.chars().any(char::is_control)
}

fn valid_field(value: &str) -> bool {
    valid_id(value) && !exec_key(value) && !runtime_key(value)
}

fn value_has_subflow(value: &Value, depth: usize) -> bool {
    if depth > MAX_SCAN_DEPTH {
        return true;
    }
    match value {
        Value::Array(items) => items.iter().any(|item| value_has_subflow(item, depth + 1)),
        Value::Object(fields) => {
            let pinned = fields.keys().any(|key| key_norm(key) == "workflowid")
                && fields.keys().any(|key| key_norm(key) == "digest");
            let marked = fields.iter().any(|(key, item)| {
                let name = key_norm(key);
                name.contains("subflow")
                    || (matches!(name.as_str(), "kind" | "type" | "nodekind")
                        && item
                            .as_str()
                            .is_some_and(|text| key_norm(text) == "subflow"))
            });
            pinned
                || marked
                || fields
                    .values()
                    .any(|item| value_has_subflow(item, depth + 1))
        }
        _ => false,
    }
}

fn config_has_subflow(config: Option<&Value>) -> bool {
    config.is_some_and(|value| value_has_subflow(value, 0))
}

fn has_subflow(document: &GraphDocument) -> bool {
    document
        .nodes
        .iter()
        .any(|node| node.kind == NodeKind::Subflow || config_has_subflow(node.config.as_ref()))
        || document
            .edges
            .iter()
            .any(|edge| config_has_subflow(edge.config.as_ref()))
}

fn key_norm(key: &str) -> String {
    key.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn benign_word(word: &str) -> bool {
    BENIGN_TAIL.contains(&word)
        || word
            .strip_suffix('s')
            .is_some_and(|stem| BENIGN_TAIL.contains(&stem))
}

fn token_key(norm: &str) -> bool {
    let mut at = 0;
    while let Some(pos) = norm[at..].find("token") {
        let start = at + pos;
        let tail = &norm[start + 5..];
        let before = &norm[..start];
        let stem = tail.strip_suffix('s').unwrap_or(tail);
        let benign = TOKEN_OK.contains(&tail)
            || TOKEN_OK.contains(&stem)
            || (tail == "s" && (before.ends_with("total") || before.ends_with("count")));
        if !benign {
            return true;
        }
        at = start + 5;
    }
    false
}

fn parts(key: &str) -> Vec<String> {
    let chars: Vec<char> = key.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for (index, ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(cur.to_lowercase());
                cur.clear();
            }
            continue;
        }
        if ch.is_uppercase() && !cur.is_empty() {
            let prev = chars[index - 1];
            let next_lower = chars.get(index + 1).is_some_and(|next| next.is_lowercase());
            if prev.is_lowercase() || prev.is_ascii_digit() || (prev.is_uppercase() && next_lower) {
                out.push(cur.to_lowercase());
                cur.clear();
            }
        }
        cur.push(*ch);
    }
    if !cur.is_empty() {
        out.push(cur.to_lowercase());
    }
    out
}

fn exec_key(key: &str) -> bool {
    let norm = key_norm(key);
    if SCRIPT_KEYS.contains(&norm.as_str()) {
        return true;
    }
    let segs = parts(key);
    let mut found = false;
    for (index, seg) in segs.iter().enumerate() {
        let exec = SCRIPT_KEYS[..3].contains(&seg.as_str())
            || seg == "javascript"
            || seg == "js"
            || seg == "sql"
            || seg == "html";
        let code = seg == "code";
        if !exec && !code {
            continue;
        }
        found = true;
        let rest = &segs[index + 1..];
        if exec && rest.is_empty() {
            return true;
        }
        for next in rest {
            if PAYLOAD.contains(&next.as_str()) || !benign_word(next) {
                return true;
            }
        }
    }
    if found {
        return false;
    }
    for prefix in [
        "script",
        "expression",
        "eval",
        "code",
        "javascript",
        "sql",
        "html",
    ] {
        let Some(tail) = norm.strip_prefix(prefix) else {
            continue;
        };
        if tail.is_empty() || PAYLOAD.contains(&tail) || !benign_word(tail) {
            return true;
        }
    }
    false
}

fn secret_key(key: &str) -> bool {
    let norm = key_norm(key);
    if SECRET_EXACT.contains(&norm.as_str())
        || SECRET_PARTS.iter().any(|part| norm.contains(part))
        || token_key(&norm)
        || exec_key(key)
    {
        return true;
    }
    let segs = parts(key);
    for (index, seg) in segs.iter().enumerate() {
        let name = stem(seg);
        let rest = &segs[index + 1..];
        let benign_rest = !rest.is_empty() && rest.iter().all(|word| benign_tail(stem(word)));
        if name == "pass" && (rest.is_empty() || !benign_rest) {
            return true;
        }
        if name == "session"
            && (rest.is_empty()
                || matches!(
                    stem(&rest[0]),
                    "id" | "identifier" | "uuid" | "key" | "token" | "value" | "cookie" | "code"
                ))
        {
            return true;
        }
        if matches!(name, "auth" | "authorization" | "cookie" | "jwt" | "hmac" | "bearer")
            && (rest.is_empty()
                || matches!(
                    stem(&rest[0]),
                    "value"
                        | "header"
                        | "token"
                        | "secret"
                        | "key"
                        | "id"
                        | "code"
                        | "data"
                        | "pem"
                        | "uuid"
                ))
        {
            return true;
        }
        if name == "signature"
            && !rest.is_empty()
            && matches!(stem(&rest[0]), "key" | "secret" | "value")
        {
            return true;
        }
        for secret_name in [
            "auth",
            "authorization",
            "cookie",
            "jwt",
            "hmac",
            "bearer",
            "signature",
            "session",
            "pass",
        ] {
            let Some(pos) = seg.find(secret_name) else {
                continue;
            };
            let tail = stem(&seg[pos + secret_name.len()..]);
            if tail.is_empty() {
                if pos > 0 && !benign_rest && !(secret_name == "auth" && seg == "oauth") {
                    return true;
                }
                continue;
            }
            if [
                "value", "header", "token", "secret", "key", "id", "code", "data", "pem", "uuid",
            ]
            .iter()
            .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
    }
    false
}

fn secret_value(value: &str) -> bool {
    let lower = value.to_lowercase();
    if lower.contains("-----begin") || lower.contains("bearer ") {
        return true;
    }
    let trimmed = lower.trim();
    if trimmed.starts_with("sk-") || trimmed.starts_with("sk_") {
        return true;
    }
    if lower.contains("pwd=") || lower.contains("pwd%3d") {
        return true;
    }
    for scheme in ["basic", "token"] {
        let mut at = 0;
        while let Some(pos) = lower[at..].find(scheme) {
            let start = at + pos;
            let after = start + scheme.len();
            at = after;
            let before_ok = lower[..start]
                .chars()
                .next_back()
                .map_or(true, |ch| !ch.is_alphanumeric() && ch != '_');
            if !before_ok {
                continue;
            }
            if !lower[after..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_whitespace() || ch == ':')
            {
                continue;
            }
            let rest =
                lower[after..].trim_start_matches(|ch: char| ch.is_whitespace() || ch == ':');
            let token_len = rest
                .chars()
                .take_while(|&ch| {
                    ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=' | '-' | '_' | '.')
                })
                .count();
            if token_len >= 8 {
                return true;
            }
        }
    }
    let flat = key_norm(value);
    if VALUE_MARKERS.iter().any(|marker| flat.contains(marker)) {
        return true;
    }
    if let Some(scheme) = lower.find("://") {
        let rest = &lower[scheme + 3..];
        let authority_end = rest
            .find(|c| matches!(c, '/' | '?' | '#'))
            .unwrap_or(rest.len());
        if rest[..authority_end].contains('@') {
            return true;
        }
        if lower.contains("token=")
            || lower.contains("token%3d")
            || lower.contains("auth=")
            || lower.contains("auth%3d")
        {
            return true;
        }
        if let Some(at) = rest.find('@')
            && rest[..at].contains(':')
        {
            return true;
        }
    }
    let text = value.trim();
    text.chars().count() >= 48
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '-' | '_' | '.'))
        && text.chars().any(|c| c.is_ascii_digit())
        && text.chars().any(|c| c.is_ascii_lowercase())
        && text.chars().any(|c| c.is_ascii_uppercase())
        && !text.chars().all(|c| c.is_ascii_hexdigit())
}

fn endpoint_key(key: &str) -> bool {
    fn hit(word: &str) -> bool {
        let word = stem(word);
        let word = word.strip_suffix('s').unwrap_or(word);
        matches!(word, "endpoint" | "callback" | "url" | "uri" | "href")
    }
    if parts(key).iter().any(|seg| hit(seg)) {
        return true;
    }
    let norm = key_norm(key);
    let norm = stem(&norm);
    let norm = norm.strip_suffix('s').unwrap_or(norm);
    ["endpoint", "callback", "url", "uri", "href"]
        .iter()
        .any(|suffix| norm.ends_with(suffix))
}

fn stem(word: &str) -> &str {
    word.trim_end_matches(|ch: char| ch.is_ascii_digit())
}

fn benign_tail(word: &str) -> bool {
    TOKEN_OK.contains(&word) || matches!(word, "type" | "kind" | "format" | "version")
}

fn runtime_key(key: &str) -> bool {
    let norm = key_norm(key);
    if RUNTIME_BENIGN.contains(&norm.as_str()) {
        return false;
    }
    if RUNTIME_EXACT.contains(&norm.as_str()) {
        return true;
    }
    let segs = parts(key);
    for (index, seg) in segs.iter().enumerate() {
        let seg = stem(seg);
        let rest = &segs[index + 1..];
        let benign_rest = !rest.is_empty() && rest.iter().all(|word| benign_tail(stem(word)));
        if seg.starts_with("approv") {
            return true;
        }
        if matches!(seg, "execution" | "executions" | "instance" | "instances") && !benign_rest {
            return true;
        }
        if seg == "run"
            && rest.iter().any(|word| {
                matches!(
                    stem(word),
                    "id" | "identifier"
                        | "key"
                        | "token"
                        | "ref"
                        | "reference"
                        | "instance"
                        | "instances"
                        | "execution"
                        | "executions"
                        | "status"
                        | "state"
                        | "at"
                        | "by"
                )
            })
        {
            return true;
        }
        if matches!(
            seg,
            "checkpoint"
                | "lease"
                | "resume"
                | "currentnode"
                | "tenant"
                | "company"
                | "workspace"
                | "organization"
                | "organisation"
                | "org"
        ) && !benign_rest
        {
            return true;
        }
        if seg == "current"
            && rest.first().is_some_and(|word| stem(word) == "node")
            && (rest.len() == 1 || !rest[1..].iter().all(|word| benign_tail(stem(word))))
        {
            return true;
        }
        if matches!(
            seg,
            "user"
                | "users"
                | "assignee"
                | "assigned"
                | "delegate"
                | "principal"
                | "person"
                | "employee"
                | "requester"
                | "preparer"
                | "creator"
                | "handler"
        ) && (rest.is_empty()
            || matches!(
                stem(&rest[0]),
                "id" | "identifier" | "uuid" | "key" | "code" | "ref" | "reference" | "email" | "to"
            ))
        {
            return true;
        }
        if matches!(seg, "owner" | "branch" | "department" | "holding" | "division" | "scope")
            && !rest.is_empty()
            && matches!(
                stem(&rest[0]),
                "id" | "identifier" | "uuid" | "key" | "code" | "ref" | "reference"
            )
        {
            return true;
        }
        if matches!(
            seg,
            "active"
                | "activated"
                | "activation"
                | "enabled"
                | "enable"
                | "running"
                | "paused"
                | "live"
        ) && !benign_rest
        {
            return true;
        }
        if matches!(seg, "status" | "state")
            && (rest.is_empty()
                || matches!(
                    stem(&rest[0]),
                    "id" | "identifier" | "uuid" | "key" | "ref" | "reference" | "at" | "date"
                        | "time"
                ))
        {
            return true;
        }
        if matches!(
            seg,
            "trigger"
                | "triggers"
                | "triggered"
                | "webhook"
                | "webhooks"
                | "subscription"
                | "subscriptions"
                | "subscribed"
                | "listener"
                | "listeners"
        ) && !benign_rest
            && (rest.is_empty()
                || matches!(
                    stem(&rest[0]),
                    "id" | "identifier"
                        | "uuid"
                        | "key"
                        | "code"
                        | "ref"
                        | "reference"
                        | "url"
                        | "uri"
                        | "endpoint"
                        | "state"
                        | "status"
                        | "active"
                        | "enabled"
                        | "at"
                        | "time"
                        | "date"
                        | "next"
                        | "last"
                        | "previous"
                        | "token"
                        | "secret"
                        | "value"
                ))
        {
            return true;
        }
        if matches!(seg, "schedule" | "schedules" | "timer" | "timers")
            && !rest.is_empty()
            && matches!(
                stem(&rest[0]),
                "id" | "identifier"
                    | "uuid"
                    | "key"
                    | "code"
                    | "ref"
                    | "reference"
                    | "state"
                    | "status"
                    | "active"
                    | "enabled"
                    | "at"
                    | "time"
                    | "date"
                    | "next"
                    | "last"
            )
        {
            return true;
        }
        if matches!(
            seg,
            "ended" | "finished" | "completed" | "cancelled" | "canceled" | "aborted" | "expired"
        ) && (rest.is_empty()
            || matches!(stem(&rest[0]), "at" | "date" | "time"))
        {
            return true;
        }
        if matches!(seg, "locked" | "lock")
            && (rest.is_empty()
                || matches!(
                    stem(&rest[0]),
                    "by" | "at"
                        | "date"
                        | "time"
                        | "id"
                        | "identifier"
                        | "uuid"
                        | "key"
                        | "token"
                        | "owner"
                        | "user"
                        | "until"
                        | "expires"
                        | "expiry"
                ))
        {
            return true;
        }
        if let Some(pos) = seg.find("user") {
            let tail = stem(&seg[pos + 4..]);
            if ["id", "identifier", "uuid", "key", "code", "ref", "reference", "email"]
                .iter()
                .any(|word| tail.starts_with(word))
            {
                return true;
            }
            if tail.is_empty() && pos > 0 && !benign_rest {
                return true;
            }
        }
        if seg.starts_with("org") {
            let tail = stem(&seg[3..]);
            if ["id", "identifier", "uuid", "key", "code", "ref", "reference"]
                .iter()
                .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
        for name in [
            "triggered",
            "triggers",
            "trigger",
            "webhooks",
            "webhook",
            "subscriptions",
            "subscription",
            "subscribed",
            "listeners",
            "listener",
        ] {
            let Some(pos) = seg.find(name) else {
                continue;
            };
            let tail = stem(&seg[pos + name.len()..]);
            if tail.is_empty() {
                if pos > 0 && !benign_rest {
                    return true;
                }
                continue;
            }
            if [
                "id", "identifier", "uuid", "key", "code", "ref", "reference", "url", "uri",
                "endpoint", "state", "status", "active", "enabled", "at", "time", "date", "next",
                "last", "token", "secret", "value",
            ]
            .iter()
            .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
        for name in [
            "checkpoint",
            "lease",
            "resume",
            "currentnode",
            "tenant",
            "company",
            "workspace",
            "organization",
            "organisation",
        ] {
            let Some(pos) = seg.find(name) else {
                continue;
            };
            let tail = &seg[pos + name.len()..];
            if !tail.is_empty() && !benign_tail(stem(tail)) {
                return true;
            }
            if tail.is_empty() && pos > 0 && !benign_rest && !matches!(seg, "release" | "accompany")
            {
                return true;
            }
        }
        if let Some(pos) = seg.find("run") {
            let tail = &seg[pos + 3..];
            if [
                "status",
                "state",
                "identifier",
                "instance",
                "execution",
                "token",
                "key",
                "ref",
                "id",
                "at",
                "by",
            ]
            .iter()
            .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
        if let Some(pos) = seg.find("org") {
            let tail = stem(&seg[pos + 3..]);
            if ["id", "identifier", "uuid", "key", "code", "ref", "reference"]
                .iter()
                .any(|word| tail.starts_with(word))
            {
                return true;
            }
            if tail.is_empty() && pos > 0 && !benign_rest {
                return true;
            }
        }
        for name in ["owner", "branch", "department", "holding", "division", "scope"] {
            let Some(pos) = seg.find(name) else {
                continue;
            };
            let tail = stem(&seg[pos + name.len()..]);
            if ["id", "identifier", "uuid", "key", "code", "ref", "reference"]
                .iter()
                .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
        for name in [
            "users",
            "assignee",
            "assigned",
            "delegate",
            "principal",
            "person",
            "employee",
            "requester",
            "preparer",
            "creator",
            "handler",
        ] {
            let Some(pos) = seg.find(name) else {
                continue;
            };
            let tail = stem(&seg[pos + name.len()..]);
            if tail == "to"
                || ["id", "identifier", "uuid", "key", "code", "ref", "reference", "email"]
                    .iter()
                    .any(|word| tail.starts_with(word))
            {
                return true;
            }
            if tail.is_empty() && pos > 0 && !benign_rest {
                return true;
            }
        }
        for name in [
            "active",
            "activated",
            "activation",
            "enabled",
            "enable",
            "running",
            "paused",
        ] {
            let Some(pos) = seg.find(name) else {
                continue;
            };
            let tail = stem(&seg[pos + name.len()..]);
            if tail.is_empty() {
                if pos > 0
                    && !benign_rest
                    && !matches!(seg, "interactive" | "proactive" | "hyperactive")
                {
                    return true;
                }
                continue;
            }
            if name == "active" && (tail.starts_with("ation") || tail.starts_with("ated")) {
                continue;
            }
            if name == "enable" && tail.starts_with('d') {
                continue;
            }
            if !benign_tail(tail) {
                return true;
            }
        }
        if let Some(pos) = seg.find("live") {
            let tail = stem(&seg[pos + 4..]);
            if tail.is_empty() && pos > 0 && !benign_rest && seg != "olive" {
                return true;
            }
            if [
                "id", "identifier", "uuid", "key", "code", "ref", "reference", "state", "status",
                "at", "time", "date",
            ]
            .iter()
            .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
        for name in ["status", "state"] {
            let Some(pos) = seg.find(name) else {
                continue;
            };
            let tail = stem(&seg[pos + name.len()..]);
            if tail.is_empty() {
                if pos > 0
                    && !benign_rest
                    && !matches!(seg, "estate" | "upstate" | "interstate")
                {
                    return true;
                }
                continue;
            }
            if ["id", "identifier", "uuid", "key", "ref", "reference", "at", "date", "time"]
                .iter()
                .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
        for name in ["schedules", "schedule", "timers", "timer"] {
            let Some(pos) = seg.find(name) else {
                continue;
            };
            let tail = stem(&seg[pos + name.len()..]);
            if [
                "id", "identifier", "uuid", "key", "code", "ref", "reference", "state", "status",
                "active", "enabled", "at", "time", "date", "next", "last",
            ]
            .iter()
            .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
        for name in [
            "ended",
            "finished",
            "completed",
            "cancelled",
            "canceled",
            "aborted",
            "expired",
        ] {
            let Some(pos) = seg.find(name) else {
                continue;
            };
            let tail = stem(&seg[pos + name.len()..]);
            if tail.is_empty() {
                if pos > 0 && !benign_rest {
                    return true;
                }
                continue;
            }
            if ["at", "date", "time"]
                .iter()
                .any(|word| tail.starts_with(word))
            {
                return true;
            }
        }
        if !matches!(seg, "clock" | "clockwise" | "flock" | "unlock") {
            for name in ["locked", "lock"] {
                let Some(pos) = seg.find(name) else {
                    continue;
                };
                let tail = stem(&seg[pos + name.len()..]);
                if tail.is_empty() {
                    if pos > 0 && !benign_rest {
                        return true;
                    }
                    continue;
                }
                if [
                    "by", "at", "date", "time", "id", "identifier", "uuid", "key", "token",
                    "owner", "user", "until", "expires", "expiry",
                ]
                .iter()
                .any(|word| tail.starts_with(word))
                {
                    return true;
                }
            }
        }
    }
    norm.contains("execution") || norm.contains("instance") || norm.contains("approv")
}

fn activation_key(key: &str) -> bool {
    ACTIVATION_KEYS.contains(&key_norm(key).as_str()) || runtime_key(key)
}

fn check_activation(value: &Value, depth: usize) -> Result<(), BusinessError> {
    if depth > MAX_SCAN_DEPTH {
        return Err(invalid());
    }
    match value {
        Value::Array(items) => {
            for item in items {
                check_activation(item, depth + 1)?;
            }
            Ok(())
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                if activation_key(key) {
                    return Err(activation());
                }
                check_activation(item, depth + 1)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

enum KeyFrame {
    Array,
    Object {
        keys: HashSet<String>,
        expecting: bool,
    },
}

fn decode_key(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 1;
                match *bytes.get(i)? {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = |at: usize| -> Option<u32> {
                            u32::from_str_radix(
                                std::str::from_utf8(bytes.get(at..at + 4)?).ok()?,
                                16,
                            )
                            .ok()
                        };
                        let code = hex(i + 1)?;
                        i += 4;
                        if (0xd800..0xdc00).contains(&code) {
                            if bytes.get(i + 1) != Some(&b'\\') || bytes.get(i + 2) != Some(&b'u') {
                                return None;
                            }
                            let low = hex(i + 3)?;
                            if !(0xdc00..0xe000).contains(&low) {
                                return None;
                            }
                            i += 6;
                            let combined = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                            out.push(char::from_u32(combined)?);
                        } else if (0xdc00..0xe000).contains(&code) {
                            return None;
                        } else {
                            out.push(char::from_u32(code)?);
                        }
                    }
                    _ => return None,
                }
                i += 1;
            }
            b'"' => return None,
            _ => {
                let ch = raw.get(i..)?.chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    Some(out)
}

fn check_unique_keys(text: &str) -> Result<(), BusinessError> {
    let bytes = text.as_bytes();
    let mut stack: Vec<KeyFrame> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i + 1;
                let mut end = start;
                loop {
                    if end >= bytes.len() {
                        return Err(invalid());
                    }
                    match bytes[end] {
                        b'\\' => end += 2,
                        b'"' => break,
                        _ => end += 1,
                    }
                }
                if let Some(KeyFrame::Object { keys, expecting }) = stack.last_mut()
                    && *expecting
                {
                    let key = decode_key(&text[start..end]).ok_or_else(invalid)?;
                    if !keys.insert(key) {
                        return Err(invalid());
                    }
                    *expecting = false;
                }
                i = end + 1;
            }
            b'{' => {
                if stack.len() >= 128 {
                    return Err(invalid());
                }
                stack.push(KeyFrame::Object {
                    keys: HashSet::new(),
                    expecting: true,
                });
                i += 1;
            }
            b'[' => {
                if stack.len() >= 128 {
                    return Err(invalid());
                }
                stack.push(KeyFrame::Array);
                i += 1;
            }
            b'}' | b']' => {
                stack.pop();
                i += 1;
            }
            b',' => {
                if let Some(KeyFrame::Object { expecting, .. }) = stack.last_mut() {
                    *expecting = true;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    Ok(())
}

fn num_norm(token: &str) -> Option<(bool, String, i64)> {
    let negative = token.starts_with('-');
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let (mantissa, exponent_part) = match unsigned.find(['e', 'E']) {
        Some(at) => (&unsigned[..at], &unsigned[at + 1..]),
        None => (unsigned, "0"),
    };
    let exponent: i64 = exponent_part.parse().ok()?;
    let (int_part, frac_part) = match mantissa.split_once('.') {
        Some((int_part, frac_part)) => (int_part, frac_part),
        None => (mantissa, ""),
    };
    let mut digits = String::with_capacity(int_part.len() + frac_part.len());
    digits.push_str(int_part);
    digits.push_str(frac_part);
    if digits.bytes().all(|byte| byte == b'0') {
        return Some((false, "0".to_owned(), 0));
    }
    let frac_len = i64::try_from(frac_part.len()).ok()?;
    let mut exp10 = exponent.checked_sub(frac_len)?;
    let digits = digits.trim_start_matches('0');
    let trimmed = digits.trim_end_matches('0');
    let trailing = i64::try_from(digits.len() - trimmed.len()).ok()?;
    exp10 = exp10.checked_add(trailing)?;
    Some((negative, trimmed.to_owned(), exp10))
}

fn check_num(token: &str) -> Result<(), BusinessError> {
    let negative = token.starts_with('-');
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let exponent = unsigned.find(['e', 'E']);
    let mantissa = exponent.map_or(unsigned, |at| &unsigned[..at]);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let significant = digits.trim_start_matches('0').trim_end_matches('0');
    let frac_len = mantissa.split_once('.').map_or(0, |(_, frac)| frac.len());
    let exp_val = |part: &str| part.parse::<i64>().map_err(|_| invalid());
    if significant.is_empty() {
        if let Some(at) = exponent
            && exp_val(&unsigned[at + 1..])? >= frac_len as i64
        {
            return Err(invalid());
        }
        return Ok(());
    }
    if exponent.is_none() && !mantissa.contains('.') {
        let limit = if negative {
            "9223372036854775808"
        } else {
            "18446744073709551615"
        };
        let normalized = digits.trim_start_matches('0');
        if normalized.len() > limit.len() || (normalized.len() == limit.len() && normalized > limit)
        {
            return Err(invalid());
        }
        return Ok(());
    }
    if significant.len() > 17 {
        return Err(invalid());
    }
    let value: f64 = token.parse().map_err(|_| invalid())?;
    if !value.is_finite()
        || value.abs() < f64::MIN_POSITIVE
        || (value.fract() == 0.0 && value.abs() >= 9_007_199_254_740_992.0)
    {
        return Err(invalid());
    }
    if num_norm(token) != num_norm(&value.to_string()) {
        return Err(invalid());
    }
    if let Some(at) = exponent
        && exp_val(&unsigned[at + 1..])? >= frac_len as i64
    {
        return Err(invalid());
    }
    Ok(())
}

fn check_numbers(text: &str) -> Result<(), BusinessError> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 1,
                        b'"' => break,
                        _ => {}
                    }
                    i += 1;
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1;
                }
                check_num(&text[start..i])?;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(())
}

fn check_config_keys(
    value: &Value,
    denied: &HashSet<String>,
    depth: usize,
    endpoint: bool,
) -> Result<(), BusinessError> {
    if depth > MAX_SCAN_DEPTH {
        return Err(invalid());
    }
    match value {
        Value::Array(items) => {
            for item in items {
                check_config_keys(item, denied, depth + 1, endpoint)?;
            }
            Ok(())
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                if activation_key(key) {
                    return Err(activation());
                }
                if secret_key(key)
                    || secret_value(key)
                    || denied.contains(&key_norm(key))
                {
                    return Err(secret());
                }
                check_config_keys(item, denied, depth + 1, endpoint || endpoint_key(key))?;
            }
            Ok(())
        }
        Value::String(text) => {
            if (endpoint && text.contains("://")) || secret_value(text) {
                return Err(secret());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_document_configs(
    document: &GraphDocument,
    denied: &HashSet<&str>,
) -> Result<(), BusinessError> {
    let denied: HashSet<String> = denied.iter().map(|field| key_norm(field)).collect();
    for node in &document.nodes {
        if let Some(config) = &node.config {
            check_config_keys(config, &denied, 0, false)?;
        }
    }
    for edge in &document.edges {
        if let Some(config) = &edge.config {
            check_config_keys(config, &denied, 0, false)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawCapability")]
pub struct TemplateCapability {
    node_id: String,
    owner: String,
    action: String,
    schema_version: u32,
    permissions: Vec<String>,
    separate_approver: bool,
    fields: Vec<String>,
    output_fields: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawCapability {
    node_id: String,
    owner: String,
    action: String,
    schema_version: u32,
    permissions: Vec<String>,
    separate_approver: bool,
    fields: Vec<String>,
    output_fields: Vec<String>,
}

fn canonical_fields(mut fields: Vec<String>) -> Result<Vec<String>, BusinessError> {
    let mut seen: HashSet<&str> = HashSet::with_capacity(fields.len());
    for field in fields.iter() {
        if !valid_field(field) || secret_key(field) || !seen.insert(field.as_str()) {
            return Err(invalid());
        }
    }
    fields.sort();
    Ok(fields)
}

fn canonical_permissions(mut permissions: Vec<String>) -> Result<Vec<String>, BusinessError> {
    if permissions.is_empty() || permissions.len() > MAX_PERMISSIONS {
        return Err(invalid());
    }
    let mut seen: HashSet<&str> = HashSet::with_capacity(permissions.len());
    for permission in permissions.iter() {
        if !valid_id(permission) || !seen.insert(permission.as_str()) {
            return Err(invalid());
        }
    }
    permissions.sort();
    Ok(permissions)
}

struct CapabilityArgs<'a> {
    node_id: &'a str,
    owner: FlowKind,
    action: &'a str,
    schema_version: u32,
    permissions: Vec<String>,
    separate_approver: bool,
    fields: Vec<String>,
    output_fields: Vec<String>,
}

impl TemplateCapability {
    fn new(args: CapabilityArgs<'_>) -> Result<Self, BusinessError> {
        let CapabilityArgs {
            node_id,
            owner,
            action,
            schema_version,
            permissions,
            separate_approver,
            fields,
            output_fields,
        } = args;
        if !valid_id(node_id) || !valid_id(action) || schema_version == 0 {
            return Err(invalid());
        }
        Ok(Self {
            node_id: node_id.to_owned(),
            owner: owner.as_str().to_owned(),
            action: action.to_owned(),
            schema_version,
            permissions: canonical_permissions(permissions)?,
            separate_approver,
            fields: canonical_fields(fields)?,
            output_fields: canonical_fields(output_fields)?,
        })
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn action(&self) -> &str {
        &self.action
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn permissions(&self) -> &[String] {
        &self.permissions
    }

    pub fn requires_separate_approver(&self) -> bool {
        self.separate_approver
    }

    pub fn fields(&self) -> &[String] {
        &self.fields
    }

    pub fn output_fields(&self) -> &[String] {
        &self.output_fields
    }
}

impl TryFrom<RawCapability> for TemplateCapability {
    type Error = BusinessError;

    fn try_from(raw: RawCapability) -> Result<Self, BusinessError> {
        let owner = FlowKind::parse(&raw.owner).ok_or_else(invalid)?;
        Self::new(CapabilityArgs {
            node_id: &raw.node_id,
            owner,
            action: &raw.action,
            schema_version: raw.schema_version,
            permissions: raw.permissions,
            separate_approver: raw.separate_approver,
            fields: raw.fields,
            output_fields: raw.output_fields,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityRemap {
    pub node_id: String,
    pub to_owner: String,
    pub to_action: String,
    pub to_schema_version: u32,
    pub fields: Vec<String>,
    pub output_fields: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawGraphTemplate")]
pub struct GraphTemplate {
    schema_version: u32,
    id: String,
    name: String,
    document: GraphDocument,
    capabilities: Vec<TemplateCapability>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawGraphTemplate {
    schema_version: u32,
    id: String,
    name: String,
    document: GraphDocument,
    capabilities: Vec<RawCapability>,
}

impl TryFrom<RawGraphTemplate> for GraphTemplate {
    type Error = BusinessError;

    fn try_from(raw: RawGraphTemplate) -> Result<Self, BusinessError> {
        let mut capabilities = Vec::with_capacity(raw.capabilities.len());
        for capability in raw.capabilities {
            capabilities.push(TemplateCapability::try_from(capability)?);
        }
        capabilities.sort_by(|left, right| left.node_id.cmp(&right.node_id));
        let template = Self {
            schema_version: raw.schema_version,
            id: raw.id,
            name: raw.name,
            document: raw.document,
            capabilities,
        };
        template.validate()?;
        Ok(template)
    }
}

impl GraphTemplate {
    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(invalid());
        }
        check_unique_keys(json)?;
        check_numbers(json)?;
        let value: Value = serde_json::from_str(json).map_err(|_| invalid())?;
        check_activation(&value, 0)?;
        let raw: RawGraphTemplate = serde_json::from_str(json).map_err(|_| invalid())?;
        Self::try_from(raw)
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        self.validate()?;
        let encoded = serde_json::to_string(self).map_err(|_| invalid())?;
        if encoded.len() > MAX_BYTES {
            return Err(invalid());
        }
        Ok(encoded)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        if !valid_id(&self.id) || !valid_name(&self.name) {
            return Err(invalid());
        }
        if self.capabilities.len() > MAX_CAPABILITIES {
            return Err(invalid());
        }
        if has_subflow(&self.document) {
            return Err(invalid());
        }
        self.document.validate()?;
        let denied: HashSet<&str> = HashSet::new();
        check_document_configs(&self.document, &denied)?;
        if secret_value(&self.name) {
            return Err(secret());
        }
        for node in &self.document.nodes {
            if let Some(label) = &node.label
                && secret_value(label)
            {
                return Err(secret());
            }
        }
        for edge in &self.document.edges {
            if let Some(label) = &edge.label
                && secret_value(label)
            {
                return Err(secret());
            }
        }
        let mut expected: HashSet<&str> = HashSet::new();
        for node in &self.document.nodes {
            if matches!(node.kind, NodeKind::Task | NodeKind::Approval) {
                expected.insert(node.id.as_str());
            }
        }
        if expected.len() != self.capabilities.len() {
            return Err(invalid());
        }
        for window in self.capabilities.windows(2) {
            if window[0].node_id >= window[1].node_id {
                return Err(invalid());
            }
        }
        for capability in &self.capabilities {
            if !expected.contains(capability.node_id.as_str())
                || FlowKind::parse(&capability.owner).is_none()
                || !valid_id(&capability.action)
                || capability.schema_version == 0
            {
                return Err(invalid());
            }
            for window in capability.fields.windows(2) {
                if window[0] >= window[1] {
                    return Err(invalid());
                }
            }
            if capability.fields.iter().any(|field| !valid_field(field)) {
                return Err(invalid());
            }
            for window in capability.permissions.windows(2) {
                if window[0] >= window[1] {
                    return Err(invalid());
                }
            }
            if capability.permissions.is_empty()
                || capability.permissions.len() > MAX_PERMISSIONS
                || capability
                    .permissions
                    .iter()
                    .any(|permission| !valid_id(permission))
            {
                return Err(invalid());
            }
            for window in capability.output_fields.windows(2) {
                if window[0] >= window[1] {
                    return Err(invalid());
                }
            }
            if capability
                .output_fields
                .iter()
                .any(|field| !valid_field(field))
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn document(&self) -> &GraphDocument {
        &self.document
    }

    pub fn capabilities(&self) -> &[TemplateCapability] {
        &self.capabilities
    }
}

fn action_error(error: GraphActionError, remap: bool) -> BusinessError {
    match error {
        GraphActionError::DeniedField(_) => secret(),
        GraphActionError::Unknown { .. } => untrusted(),
        GraphActionError::Stale { .. } => stale(),
        GraphActionError::UnknownField(_)
        | GraphActionError::MissingField(_)
        | GraphActionError::TypeMismatch(_) => {
            if remap {
                remap_invalid()
            } else {
                invalid()
            }
        }
        _ => invalid(),
    }
}

pub fn export_template(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
    id: &str,
    name: &str,
) -> Result<GraphTemplate, BusinessError> {
    if !valid_id(id) || !valid_name(name) {
        return Err(invalid());
    }
    if has_subflow(document) {
        return Err(invalid());
    }
    document.validate()?;
    let denied: HashSet<&str> = catalogue
        .denied_fields()
        .iter()
        .map(String::as_str)
        .collect();
    check_document_configs(document, &denied)?;
    let compiled = compile_actions(document, bindings, catalogue)
        .map_err(|error| action_error(error, false))?;
    let mut capabilities = Vec::with_capacity(compiled.actions().len());
    for action in compiled.actions() {
        capabilities.push(TemplateCapability::new(CapabilityArgs {
            node_id: action.node_id(),
            owner: action.owner(),
            action: action.action(),
            schema_version: action.schema_version(),
            permissions: action.published().permissions().to_vec(),
            separate_approver: action.published().requires_separate_approver(),
            fields: action.fields().to_vec(),
            output_fields: action.output_fields().to_vec(),
        })?);
    }
    capabilities.sort_by(|left, right| left.node_id.cmp(&right.node_id));
    let template = GraphTemplate {
        schema_version: SCHEMA_VERSION,
        id: id.to_owned(),
        name: name.to_owned(),
        document: document.clone(),
        capabilities,
    };
    template.validate()?;
    Ok(template)
}

pub fn export_template_json(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
    id: &str,
    name: &str,
) -> Result<String, BusinessError> {
    export_template(document, bindings, catalogue, id, name)?.encode()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedTemplate {
    document: GraphDocument,
    compiled: CompiledActions,
}

impl ImportedTemplate {
    pub fn document(&self) -> &GraphDocument {
        &self.document
    }

    pub fn compiled(&self) -> &CompiledActions {
        &self.compiled
    }
}

struct StagedRemap {
    node_id: String,
    owner: FlowKind,
    action: String,
    schema_version: u32,
    fields: Vec<String>,
    output_fields: Vec<String>,
}

pub fn import_template(
    json: &str,
    catalogue: &dyn ActionCataloguePort,
    remaps: &[CapabilityRemap],
) -> Result<ImportedTemplate, BusinessError> {
    let template = GraphTemplate::parse(json)?;
    let denied: HashSet<&str> = catalogue
        .denied_fields()
        .iter()
        .map(String::as_str)
        .collect();
    check_document_configs(&template.document, &denied)?;
    let denied_norm: HashSet<String> = denied.iter().map(|field| key_norm(field)).collect();
    if remaps.len() != template.capabilities.len() {
        return Err(remap_invalid());
    }
    let mut known: HashMap<&str, &TemplateCapability> =
        HashMap::with_capacity(template.capabilities.len());
    for capability in &template.capabilities {
        known.insert(capability.node_id.as_str(), capability);
    }
    let mut seen: HashSet<&str> = HashSet::with_capacity(remaps.len());
    let mut staged: Vec<StagedRemap> = Vec::with_capacity(remaps.len());
    for remap in remaps {
        if !seen.insert(remap.node_id.as_str()) {
            return Err(remap_invalid());
        }
        let capability = known
            .get(remap.node_id.as_str())
            .copied()
            .ok_or_else(remap_invalid)?;
        let owner = FlowKind::parse(&remap.to_owner).ok_or_else(untrusted)?;
        let published = catalogue
            .published(owner, &remap.to_action)
            .ok_or_else(untrusted)?;
        if remap.to_schema_version != published.schema_version() {
            return Err(stale());
        }
        let claimed_owner = FlowKind::parse(capability.owner()).ok_or_else(invalid)?;
        let identity = owner == claimed_owner
            && remap.to_action == capability.action()
            && remap.to_schema_version == capability.schema_version();
        for field in capability
            .fields()
            .iter()
            .chain(capability.output_fields())
        {
            if denied_norm.contains(&key_norm(field)) || secret_key(field) {
                return Err(secret());
            }
        }
        if let Some(source) = catalogue.published(claimed_owner, capability.action()) {
            let permissions_match = source.permissions().len() == capability.permissions().len()
                && capability
                    .permissions()
                    .iter()
                    .all(|permission| source.permissions().contains(permission));
            if !permissions_match
                || source.requires_separate_approver() != capability.requires_separate_approver()
            {
                return Err(remap_invalid());
            }
            let version_matches = source.schema_version() == capability.schema_version();
            for field in capability.fields() {
                if version_matches
                    && !source
                        .input()
                        .iter()
                        .any(|schema| schema.name() == field.as_str())
                {
                    return Err(remap_invalid());
                }
            }
            for field in capability.output_fields() {
                if version_matches
                    && !source
                        .output()
                        .iter()
                        .any(|schema| schema.name() == field.as_str())
                {
                    return Err(remap_invalid());
                }
            }
        }
        if capability
            .permissions()
            .iter()
            .any(|permission| !published.permissions().contains(permission))
        {
            return Err(remap_invalid());
        }
        if capability.requires_separate_approver() && !published.requires_separate_approver() {
            return Err(remap_invalid());
        }
        let mut seen_fields: HashSet<&str> = HashSet::with_capacity(remap.fields.len());
        for field in remap.fields.iter() {
            if denied_norm.contains(&key_norm(field)) || secret_key(field) {
                return Err(secret());
            }
            if !valid_field(field) || !seen_fields.insert(field.as_str()) {
                return Err(remap_invalid());
            }
            if !published
                .input()
                .iter()
                .any(|schema| schema.name() == field.as_str())
            {
                return Err(remap_invalid());
            }
        }
        let mut fields = remap.fields.clone();
        fields.sort();
        let mut seen_outputs: HashSet<&str> = HashSet::with_capacity(remap.output_fields.len());
        for field in remap.output_fields.iter() {
            if denied_norm.contains(&key_norm(field)) || secret_key(field) {
                return Err(secret());
            }
            if !valid_field(field) || !seen_outputs.insert(field.as_str()) {
                return Err(remap_invalid());
            }
            if !published
                .output()
                .iter()
                .any(|schema| schema.name() == field.as_str())
            {
                return Err(remap_invalid());
            }
        }
        if remap.output_fields.len() > capability.output_fields().len()
            || (remap.output_fields.is_empty() && !published.output().is_empty())
        {
            return Err(remap_invalid());
        }
        if identity
            && (remap
                .fields
                .iter()
                .any(|field| !capability.fields().contains(field))
                || remap
                    .output_fields
                    .iter()
                    .any(|field| !capability.output_fields().contains(field)))
        {
            return Err(remap_invalid());
        }
        let mut output_fields = remap.output_fields.clone();
        output_fields.sort();
        staged.push(StagedRemap {
            node_id: remap.node_id.clone(),
            owner,
            action: remap.to_action.clone(),
            schema_version: remap.to_schema_version,
            fields,
            output_fields,
        });
    }
    let refs: Vec<Vec<&str>> = staged
        .iter()
        .map(|item| item.fields.iter().map(String::as_str).collect())
        .collect();
    let out_refs: Vec<Vec<&str>> = staged
        .iter()
        .map(|item| {
            item.output_fields
                .iter()
                .map(String::as_str)
                .collect::<Vec<&str>>()
        })
        .collect();
    let bindings: Vec<ActionBinding<'_>> = staged
        .iter()
        .zip(refs.iter())
        .zip(out_refs.iter())
        .map(|((item, fields), output_fields)| ActionBinding {
            node_id: &item.node_id,
            owner: item.owner.as_str(),
            action: &item.action,
            schema_version: item.schema_version,
            fields,
            output_fields,
        })
        .collect();
    let compiled = compile_actions(&template.document, &bindings, catalogue)
        .map_err(|error| action_error(error, true))?;
    Ok(ImportedTemplate {
        document: template.document,
        compiled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_action::{ActionCatalogue, FieldKind, FieldSchema, PublishedAction};
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode};
    use serde_json::json;

    fn field(name: &str, kind: FieldKind, required: bool) -> FieldSchema {
        FieldSchema::new(name, kind, required).unwrap()
    }

    fn submit() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "submit",
            1,
            vec![
                field("amount", FieldKind::Integer, true),
                field("note", FieldKind::Text, false),
            ],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.submit".to_owned()],
            false,
        )
        .unwrap()
    }

    fn approve() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "approve",
            1,
            vec![field("decision", FieldKind::Bool, true)],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.approve".to_owned()],
            true,
        )
        .unwrap()
    }

    fn publish() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "publish",
            1,
            vec![field("amount", FieldKind::Integer, true)],
            vec![
                field("receipt", FieldKind::Text, true),
                field("audit", FieldKind::Text, true),
            ],
            vec!["expense.publish".to_owned()],
            false,
        )
        .unwrap()
    }

    fn catalogue_named(denied: &str) -> ActionCatalogue {
        ActionCatalogue::new(vec![denied.to_owned()], vec![submit(), approve()]).unwrap()
    }

    fn catalogue() -> ActionCatalogue {
        catalogue_named("secret")
    }

    fn renamed_submit() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "submit_expense",
            2,
            vec![
                field("amount_cents", FieldKind::Integer, true),
                field("note", FieldKind::Text, false),
            ],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.submit".to_owned()],
            false,
        )
        .unwrap()
    }

    fn renamed_approve() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "approve_expense",
            1,
            vec![field("decision", FieldKind::Bool, true)],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.approve".to_owned()],
            true,
        )
        .unwrap()
    }

    fn downgraded_approve() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "approve_expense",
            1,
            vec![field("decision", FieldKind::Bool, true)],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.write".to_owned()],
            false,
        )
        .unwrap()
    }

    fn unseparated_approve() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "approve_expense",
            1,
            vec![field("decision", FieldKind::Bool, true)],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.approve".to_owned()],
            false,
        )
        .unwrap()
    }

    fn renamed_publish() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "publish_report",
            2,
            vec![field("amount_cents", FieldKind::Integer, true)],
            vec![field("receipt_ref", FieldKind::Text, true)],
            vec!["expense.publish".to_owned()],
            false,
        )
        .unwrap()
    }

    fn target_catalogue() -> ActionCatalogue {
        ActionCatalogue::new(
            vec!["secret".to_owned()],
            vec![renamed_submit(), renamed_approve()],
        )
        .unwrap()
    }

    fn node(id: &str, kind: NodeKind) -> GraphNode {
        GraphNode {
            id: id.into(),
            kind,
            label: None,
            config: None,
        }
    }

    fn edge(id: &str, from: &str, to: &str) -> GraphEdge {
        GraphEdge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind: EdgeKind::Next,
            label: None,
            config: None,
        }
    }

    fn document() -> GraphDocument {
        let mut gate = node("c", NodeKind::Condition);
        gate.config = Some(json!({ "conditionId": "route-1" }));
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("a", NodeKind::Approval),
                gate,
                node("e", NodeKind::End),
                node("e2", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "a"),
                edge("e3", "a", "c"),
                edge("e4", "c", "e"),
                edge("e5", "c", "e2"),
            ],
        )
        .unwrap()
    }

    fn bind<'a>(
        node_id: &'a str,
        action: &'a str,
        version: u32,
        fields: &'a [&'a str],
    ) -> ActionBinding<'a> {
        ActionBinding {
            node_id,
            owner: "expense",
            action,
            schema_version: version,
            fields,
            output_fields: &["receipt"],
        }
    }

    fn bind_out<'a>(
        node_id: &'a str,
        action: &'a str,
        version: u32,
        fields: &'a [&'a str],
        output_fields: &'a [&'a str],
    ) -> ActionBinding<'a> {
        ActionBinding {
            node_id,
            owner: "expense",
            action,
            schema_version: version,
            fields,
            output_fields,
        }
    }

    fn bindings() -> [ActionBinding<'static>; 2] {
        [
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ]
    }

    fn exported() -> GraphTemplate {
        export_template(
            &document(),
            &bindings(),
            &catalogue(),
            "tpl1",
            "Expense flow",
        )
        .unwrap()
    }

    fn remap(
        node_id: &str,
        to_owner: &str,
        to_action: &str,
        to_schema_version: u32,
        fields: &[&str],
    ) -> CapabilityRemap {
        remap_out(
            node_id,
            to_owner,
            to_action,
            to_schema_version,
            fields,
            &["receipt"],
        )
    }

    fn remap_out(
        node_id: &str,
        to_owner: &str,
        to_action: &str,
        to_schema_version: u32,
        fields: &[&str],
        output_fields: &[&str],
    ) -> CapabilityRemap {
        CapabilityRemap {
            node_id: node_id.to_owned(),
            to_owner: to_owner.to_owned(),
            to_action: to_action.to_owned(),
            to_schema_version,
            fields: fields.iter().map(|field| field.to_string()).collect(),
            output_fields: output_fields
                .iter()
                .map(|field| field.to_string())
                .collect(),
        }
    }

    fn identity_remaps(template: &GraphTemplate) -> Vec<CapabilityRemap> {
        template
            .capabilities()
            .iter()
            .map(|capability| CapabilityRemap {
                node_id: capability.node_id().to_owned(),
                to_owner: capability.owner().to_owned(),
                to_action: capability.action().to_owned(),
                to_schema_version: capability.schema_version(),
                fields: capability.fields().to_vec(),
                output_fields: capability.output_fields().to_vec(),
            })
            .collect()
    }

    fn value_of(template: &GraphTemplate) -> Value {
        serde_json::from_str(&template.encode().unwrap()).unwrap()
    }

    fn text_of(value: &Value) -> String {
        serde_json::to_string(value).unwrap()
    }

    fn import_code(
        json: &str,
        catalogue: &dyn ActionCataloguePort,
        remaps: &[CapabilityRemap],
    ) -> &'static str {
        import_template(json, catalogue, remaps).unwrap_err().code
    }

    #[test]
    fn round_trip_identity_import_compiles_actions() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let parsed = GraphTemplate::parse(&encoded).unwrap();
        assert_eq!(parsed, template);
        assert_eq!(parsed.schema_version(), SCHEMA_VERSION);
        assert_eq!(parsed.id(), "tpl1");
        assert_eq!(parsed.name(), "Expense flow");
        assert_eq!(parsed.document(), &document());
        let names: Vec<&str> = parsed
            .capabilities()
            .iter()
            .map(TemplateCapability::node_id)
            .collect();
        assert_eq!(names, vec!["a", "t"]);
        let approval = &parsed.capabilities()[0];
        assert_eq!(approval.owner(), "expense");
        assert_eq!(approval.action(), "approve");
        assert_eq!(approval.schema_version(), 1);
        assert_eq!(approval.permissions(), ["expense.approve"]);
        assert!(approval.requires_separate_approver());
        assert_eq!(approval.fields(), ["decision"]);
        assert_eq!(approval.output_fields(), ["receipt"]);
        let task_capability = &parsed.capabilities()[1];
        assert_eq!(task_capability.permissions(), ["expense.submit"]);
        assert!(!task_capability.requires_separate_approver());
        assert_eq!(task_capability.output_fields(), ["receipt"]);
        let imported = import_template(&encoded, &catalogue(), &identity_remaps(&parsed)).unwrap();
        assert_eq!(imported.document(), &document());
        let task = imported.compiled().get("t").unwrap();
        assert_eq!(task.owner(), FlowKind::Expense);
        assert_eq!(task.action(), "submit");
        assert_eq!(task.schema_version(), 1);
        assert_eq!(task.fields(), ["amount"]);
        assert_eq!(task.output_fields(), ["receipt"]);
        let gate = imported.compiled().get("a").unwrap();
        assert_eq!(gate.action(), "approve");
        assert_eq!(gate.output_fields(), ["receipt"]);
        assert!(gate.published().requires_separate_approver());
    }

    #[test]
    fn export_is_canonical_regardless_of_binding_order() {
        let reversed = [
            bind("a", "approve", 1, &["decision"]),
            bind("t", "submit", 1, &["amount"]),
        ];
        let encoded =
            export_template_json(&document(), &reversed, &catalogue(), "tpl1", "Expense flow")
                .unwrap();
        assert_eq!(encoded, exported().encode().unwrap());
        assert!(encoded.starts_with("{\"schemaVersion\":1,\"id\":\"tpl1\""));
    }

    #[test]
    fn export_rejects_secret_config_keys() {
        for config in [
            json!({ "secret": "x" }),
            json!({ "dbPassword": "x" }),
            json!({ "outer": { "apiSecret": "x" } }),
            json!({ "items": [{ "clientSecret": "x" }] }),
        ] {
            let mut doc = document();
            doc.nodes[1].config = Some(config);
            assert_eq!(
                export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut doc = document();
        doc.nodes[1].config = Some(json!({ "tokenCount": 3 }));
        assert!(export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").is_ok());
    }

    #[test]
    fn export_rejects_token_and_executable_config_aliases() {
        for config in [
            json!({ "apiToken": "x" }),
            json!({ "outer": { "apiToken": "x" } }),
            json!({ "items": [{ "scriptText": "x" }] }),
            json!({ "deep": { "list": [{ "evalCode": "x" }] } }),
            json!({ "scriptBody": "x" }),
            json!({ "codeText": "x" }),
            json!({ "expressionText": "x" }),
            json!({ "userToken": "x" }),
            json!({ "tokenValue": "x" }),
            json!({ "customExpression": "x" }),
            json!({ "tokenCountValue": 3 }),
            json!({ "codeIdPayload": "x" }),
            json!({ "scriptIdPayload": "x" }),
            json!({ "jsText": "x" }),
            json!({ "sqlQuery": "x" }),
            json!({ "htmlText": "x" }),
        ] {
            let mut doc = document();
            doc.nodes[1].config = Some(config);
            assert_eq!(
                export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut doc = document();
        doc.edges[0].config = Some(json!({ "nested": { "apiToken": "x" } }));
        assert_eq!(
            export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
    }

    #[test]
    fn export_retains_benign_config_names() {
        for config in [
            json!({ "tokenCount": 3 }),
            json!({ "nested": { "tokenCount": 3, "tokenLimit": 9, "tokenUsage": 2 } }),
            json!({ "description": "x", "codeId": "c1", "zipCode": "10110", "promoCode": "P1" }),
            json!({ "items": [{ "totalTokens": 4, "codeName": "n" }] }),
            json!({ "tokenCounts": 3, "codeIds": ["c1"], "scriptIdType": "x" }),
            json!({ "jsonData": { "format": "json" } }),
        ] {
            let mut doc = document();
            doc.nodes[1].config = Some(config);
            assert!(
                export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").is_ok()
            );
        }
    }

    #[test]
    fn export_rejects_denied_unknown_and_stale_bindings() {
        let cat = catalogue();
        let denied = [
            bind("t", "submit", 1, &["secret"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            export_template(&document(), &denied, &cat, "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let unknown = [
            bind("t", "explode", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            export_template(&document(), &unknown, &cat, "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_UNTRUSTED_ACTION"
        );
        let stale_bindings = [
            bind("t", "submit", 99, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            export_template(&document(), &stale_bindings, &cat, "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_STALE_ACTION"
        );
        let unknown_field = [
            bind("t", "submit", 1, &["nope"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            export_template(&document(), &unknown_field, &cat, "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn export_rejects_bad_topology_and_bad_identity() {
        let orphan = GraphDocument {
            schema_version: 1,
            nodes: vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            edges: vec![edge("e1", "s", "e")],
        };
        assert_eq!(
            export_template(&orphan, &bindings(), &catalogue(), "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_DOCUMENT_INVALID"
        );
        for (id, name) in [
            ("has space", "Expense flow"),
            ("tpl1", "  "),
            ("tpl1", "bad\u{1}name"),
            ("", "Expense flow"),
        ] {
            assert_eq!(
                export_template(&document(), &bindings(), &catalogue(), id, name)
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_INVALID"
            );
        }
    }

    #[test]
    fn import_rejects_activation_payloads() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value
            .as_object_mut()
            .unwrap()
            .insert("active".to_owned(), json!(true));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]
            .as_object_mut()
            .unwrap()
            .insert("enabled".to_owned(), json!(true));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "checkpoint": "x" }));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
        let mut value = value_of(&template);
        value
            .as_object_mut()
            .unwrap()
            .insert("status".to_owned(), json!("running"));
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
    }

    #[test]
    fn import_requires_explicit_complete_remap() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        assert_eq!(
            import_code(&encoded, &cat, &[]),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let only_task = [remap("t", "expense", "submit", 1, &["amount"])];
        assert_eq!(
            import_code(&encoded, &cat, &only_task),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let duplicate = [
            remap("t", "expense", "submit", 1, &["amount"]),
            remap("t", "expense", "submit", 1, &["amount"]),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &duplicate),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let ghost = [
            remap("ghost", "expense", "submit", 1, &["amount"]),
            remap("a", "expense", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &ghost),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
    }

    #[test]
    fn import_rejects_untrusted_and_stale_targets() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let approve_part = remap("a", "expense", "approve", 1, &["decision"]);
        let cases: [(CapabilityRemap, &str); 4] = [
            (
                remap("t", "expense", "explode", 1, &["amount"]),
                "GRAPH_TEMPLATE_UNTRUSTED_ACTION",
            ),
            (
                remap("t", "galaxy", "submit", 1, &["amount"]),
                "GRAPH_TEMPLATE_UNTRUSTED_ACTION",
            ),
            (
                remap("t", "leave", "submit", 1, &["amount"]),
                "GRAPH_TEMPLATE_UNTRUSTED_ACTION",
            ),
            (
                remap("t", "expense", "submit", 99, &["amount"]),
                "GRAPH_TEMPLATE_STALE_ACTION",
            ),
        ];
        for (task_part, code) in cases {
            let remaps = [task_part, approve_part.clone()];
            assert_eq!(import_code(&encoded, &cat, &remaps), code);
        }
    }

    #[test]
    fn import_remaps_to_renamed_capabilities() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let remaps = [
            remap("t", "expense", "submit_expense", 2, &["amount_cents"]),
            remap("a", "expense", "approve_expense", 1, &["decision"]),
        ];
        let imported = import_template(&encoded, &target_catalogue(), &remaps).unwrap();
        let task = imported.compiled().get("t").unwrap();
        assert_eq!(task.action(), "submit_expense");
        assert_eq!(task.schema_version(), 2);
        assert_eq!(task.fields(), ["amount_cents"]);
        assert_eq!(task.output_fields(), ["receipt"]);
        assert_eq!(task.owner(), FlowKind::Expense);
        let gate = imported.compiled().get("a").unwrap();
        assert_eq!(gate.action(), "approve_expense");
        assert_eq!(gate.schema_version(), 1);
        assert_eq!(gate.fields(), ["decision"]);
        let source = template
            .capabilities()
            .iter()
            .find(|item| item.node_id() == "t")
            .unwrap();
        assert_eq!(source.action(), "submit");
        assert_eq!(source.schema_version(), 1);
    }

    #[test]
    fn import_rejects_secret_unknown_and_duplicate_target_fields() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let approve_part = remap("a", "expense", "approve", 1, &["decision"]);
        let secret_fields = [
            remap("t", "expense", "submit", 1, &["secret"]),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &secret_fields),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let unknown_fields = [
            remap("t", "expense", "submit", 1, &["nope"]),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &unknown_fields),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let duplicate_fields = [
            remap("t", "expense", "submit", 1, &["amount", "amount"]),
            approve_part,
        ];
        assert_eq!(
            import_code(&encoded, &cat, &duplicate_fields),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
    }

    #[test]
    fn import_rejects_target_denied_config_keys() {
        let mut doc = document();
        doc.nodes[1].config = Some(json!({ "launchCode": "x" }));
        let template =
            export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").unwrap();
        let encoded = template.encode().unwrap();
        let remaps = identity_remaps(&template);
        assert_eq!(
            import_code(&encoded, &catalogue_named("launchCode"), &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
    }

    #[test]
    fn import_rejects_unknown_fields_bad_version_and_oversize() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), json!(true));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_INVALID"
        );
        let bumped = encoded.replace("\"schemaVersion\":1", "\"schemaVersion\":2");
        assert_eq!(
            import_code(&bumped, &cat, &remaps),
            "GRAPH_VERSION_UNSUPPORTED"
        );
        assert_eq!(
            GraphTemplate::parse(&" ".repeat(MAX_BYTES + 1))
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_INVALID"
        );
        assert_eq!(
            GraphTemplate::parse("not json").unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_bad_topology_and_capability_mismatch() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["document"]["edges"]
            .as_array_mut()
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_DOCUMENT_INVALID"
        );
        let mut value = value_of(&template);
        let duplicate = value["capabilities"][0].clone();
        value["capabilities"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"].as_array_mut().unwrap().remove(0);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["owner"] = json!("galaxy");
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["nodeId"] = json!("c");
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_nested_token_and_executable_config() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        for config in [
            json!({ "outer": { "apiToken": "x" } }),
            json!({ "items": [{ "scriptText": "x" }] }),
            json!({ "deep": { "evalCode": "x" } }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                import_code(&text_of(&value), &cat, &remaps),
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut value = value_of(&template);
        value["document"]["edges"][0]
            .as_object_mut()
            .unwrap()
            .insert(
                "config".to_owned(),
                json!({ "nested": { "codeText": "x" } }),
            );
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert(
                "config".to_owned(),
                json!({ "nested": { "tokenCount": 3 } }),
            );
        assert!(import_template(&text_of(&value), &cat, &remaps).is_ok());
    }

    #[test]
    fn import_rejects_sensitive_and_executable_field_aliases() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let approve_part = remap("a", "expense", "approve", 1, &["decision"]);
        let script_fields = [
            remap("t", "expense", "submit", 1, &["scriptText"]),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &script_fields),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let token_fields = [
            remap("t", "expense", "submit", 1, &["apiToken"]),
            approve_part,
        ];
        assert_eq!(
            import_code(&encoded, &cat, &token_fields),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["fields"] = json!(["scriptText"]);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["fields"] = json!(["tokenCount"]);
        assert!(GraphTemplate::parse(&text_of(&value)).is_ok());
    }

    #[test]
    fn import_rejects_secret_config_in_payload() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "password": "x" }));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
    }

    #[test]
    fn scoped_export_keeps_output_scope_on_import() {
        let scoped =
            ActionCatalogue::new(vec!["secret".to_owned()], vec![publish(), approve()]).unwrap();
        let scoped_bindings = [
            bind_out("t", "publish", 1, &["amount"], &["receipt"]),
            bind_out("a", "approve", 1, &["decision"], &["receipt"]),
        ];
        let template = export_template(
            &document(),
            &scoped_bindings,
            &scoped,
            "tpl1",
            "Expense flow",
        )
        .unwrap();
        let task_capability = template
            .capabilities()
            .iter()
            .find(|item| item.node_id() == "t")
            .unwrap();
        assert_eq!(task_capability.output_fields(), ["receipt"]);
        assert_eq!(task_capability.permissions(), ["expense.publish"]);
        let encoded = template.encode().unwrap();
        let approve_part = remap("a", "expense", "approve", 1, &["decision"]);
        let widened = [
            remap_out(
                "t",
                "expense",
                "publish",
                1,
                &["amount"],
                &["receipt", "audit"],
            ),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &scoped, &widened),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let empty = [
            remap_out("t", "expense", "publish", 1, &["amount"], &[]),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &scoped, &empty),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let unknown = [
            remap_out("t", "expense", "publish", 1, &["amount"], &["nope"]),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &scoped, &unknown),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let secret_output = [
            remap_out("t", "expense", "publish", 1, &["amount"], &["secret"]),
            approve_part,
        ];
        assert_eq!(
            import_code(&encoded, &scoped, &secret_output),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let exact = [
            remap_out("t", "expense", "publish", 1, &["amount"], &["receipt"]),
            remap("a", "expense", "approve", 1, &["decision"]),
        ];
        let imported = import_template(&encoded, &scoped, &exact).unwrap();
        assert_eq!(
            imported.compiled().get("t").unwrap().output_fields(),
            ["receipt"]
        );
        let mut value = value_of(&template);
        value["capabilities"][0]
            .as_object_mut()
            .unwrap()
            .remove("outputFields");
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_permission_and_separation_downgrades() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let submit_part = remap("t", "expense", "submit_expense", 2, &["amount_cents"]);
        let approve_part = remap("a", "expense", "approve_expense", 1, &["decision"]);
        let downgraded = ActionCatalogue::new(
            vec!["secret".to_owned()],
            vec![renamed_submit(), downgraded_approve()],
        )
        .unwrap();
        assert_eq!(
            import_code(
                &encoded,
                &downgraded,
                &[submit_part.clone(), approve_part.clone()]
            ),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let unseparated = ActionCatalogue::new(
            vec!["secret".to_owned()],
            vec![renamed_submit(), unseparated_approve()],
        )
        .unwrap();
        assert_eq!(
            import_code(&encoded, &unseparated, &[submit_part, approve_part]),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["permissions"] = json!([]);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn export_and_import_reject_secret_config_values() {
        for config in [
            json!({ "description": "password=hunter2" }),
            json!({ "note": "Bearer abcdefghijklmnop" }),
            json!({ "description": "-----BEGIN PRIVATE KEY-----\nabc" }),
            json!({ "endpoint": "postgres://user:pass@db.internal/app" }),
            json!({ "description": "Ab3dEf6hIjKlMnOpQrStUvWxYz0123456789AbCdEfGhIjKlMnOp" }),
        ] {
            let mut doc = document();
            doc.nodes[1].config = Some(config);
            assert_eq!(
                export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut doc = document();
        doc.nodes[1].config = Some(json!({
            "fingerprint": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "homepage": "https://example.com/docs"
        }));
        assert!(export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").is_ok());
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert(
                "config".to_owned(),
                json!({ "description": "api_key=abc123" }),
            );
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
    }

    #[test]
    fn export_and_import_reject_secret_name_labels_and_config_keys() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["name"] = json!("Bearer abcdefghijklmnop");
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let mut value = value_of(&template);
        value["document"]["nodes"][1]["label"] = json!("sk-live-1234567890abcdef");
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let mut value = value_of(&template);
        value["document"]["edges"][0]["label"] = json!("password=hunter2");
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert(
                "config".to_owned(),
                json!({ "Ab3dEf6hIjKlMnOpQrStUvWxYz0123456789AbCdEfGhIjKlMnOp": 1 }),
            );
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let mut doc = document();
        doc.nodes[1].label = Some("sk-live-1234567890abcdef".to_owned());
        assert_eq!(
            export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let mut value = value_of(&template);
        value["document"]["nodes"][1]["label"] = json!("Review expense");
        value["document"]["edges"][0]["label"] = json!("Next step");
        assert!(import_template(&text_of(&value), &cat, &remaps).is_ok());
    }

    #[test]
    fn import_rejects_forged_claims_that_contradict_the_catalogue() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = ActionCatalogue::new(
            vec!["secret".to_owned()],
            vec![submit(), approve(), downgraded_approve()],
        )
        .unwrap();
        let identity = identity_remaps(&template);
        assert!(import_template(&encoded, &cat, &identity).is_ok());
        let mut value = value_of(&template);
        value["capabilities"][0]["permissions"] = json!(["expense.write"]);
        value["capabilities"][0]["separateApprover"] = json!(false);
        let forged = [
            remap("t", "expense", "submit", 1, &["amount"]),
            remap("a", "expense", "approve_expense", 1, &["decision"]),
        ];
        assert_eq!(
            import_code(&text_of(&value), &cat, &forged),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["separateApprover"] = json!(false);
        assert_eq!(
            import_code(&text_of(&value), &cat, &identity),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][1]["fields"] = json!(["nope"]);
        assert_eq!(
            import_code(&text_of(&value), &cat, &identity),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][1]["outputFields"] = json!(["nope"]);
        assert_eq!(
            import_code(&text_of(&value), &cat, &identity),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
    }

    #[test]
    fn import_rejects_same_action_output_and_field_substitution() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let approve_part = remap("a", "expense", "approve", 1, &["decision"]);
        let widened_fields = [
            remap("t", "expense", "submit", 1, &["amount", "note"]),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &widened_fields),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let scoped =
            ActionCatalogue::new(vec!["secret".to_owned()], vec![publish(), approve()]).unwrap();
        let scoped_bindings = [
            bind_out("t", "publish", 1, &["amount"], &["receipt"]),
            bind_out("a", "approve", 1, &["decision"], &["receipt"]),
        ];
        let scoped_template = export_template(
            &document(),
            &scoped_bindings,
            &scoped,
            "tpl1",
            "Expense flow",
        )
        .unwrap();
        let scoped_encoded = scoped_template.encode().unwrap();
        let substituted = [
            remap_out("t", "expense", "publish", 1, &["amount"], &["audit"]),
            remap("a", "expense", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            import_code(&scoped_encoded, &scoped, &substituted),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let renamed = ActionCatalogue::new(
            vec!["secret".to_owned()],
            vec![renamed_publish(), approve()],
        )
        .unwrap();
        let renamed_remaps = [
            remap_out(
                "t",
                "expense",
                "publish_report",
                2,
                &["amount_cents"],
                &["receipt_ref"],
            ),
            remap("a", "expense", "approve", 1, &["decision"]),
        ];
        let imported = import_template(&scoped_encoded, &renamed, &renamed_remaps).unwrap();
        assert_eq!(
            imported.compiled().get("t").unwrap().output_fields(),
            ["receipt_ref"]
        );
    }

    #[test]
    fn export_and_import_reject_separator_secret_aliases() {
        for config in [
            json!({ "api key": "x" }),
            json!({ "pass.word": "x" }),
            json!({ "api.key": "x" }),
            json!({ "description": "api key = abc123" }),
        ] {
            let mut doc = document();
            doc.nodes[1].config = Some(config);
            assert_eq!(
                export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut doc = document();
        doc.nodes[1].config = Some(json!({ "error.code": "E1", "api-version": "2" }));
        assert!(export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").is_ok());
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "pass.word": "x" }));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
    }

    #[test]
    fn parse_rejects_secret_capability_fields() {
        let template = exported();
        let mut value = value_of(&template);
        value["capabilities"][0]["fields"] = json!(["apiToken"]);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["fields"] = json!(["api.key"]);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["outputFields"] = json!(["secret"]);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_version_bumped_forged_claims() {
        let template = exported();
        let cat = ActionCatalogue::new(
            vec!["secret".to_owned()],
            vec![submit(), approve(), downgraded_approve()],
        )
        .unwrap();
        let mut value = value_of(&template);
        value["capabilities"][0]["permissions"] = json!(["expense.write"]);
        value["capabilities"][0]["separateApprover"] = json!(false);
        value["capabilities"][0]["schemaVersion"] = json!(99);
        let forged = [
            remap("t", "expense", "submit", 1, &["amount"]),
            remap("a", "expense", "approve_expense", 1, &["decision"]),
        ];
        assert_eq!(
            import_code(&text_of(&value), &cat, &forged),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
    }

    #[test]
    fn export_and_import_reject_secret_key_compound_aliases() {
        for config in [
            json!({ "passphrase": "x" }),
            json!({ "dbPwd": "x" }),
            json!({ "encryptionKeyValue": "x" }),
            json!({ "signingKeyValue": "x" }),
            json!({ "databaseUrlValue": "x" }),
            json!({ "outer": { "userPassphrase": "x" } }),
        ] {
            let mut doc = document();
            doc.nodes[1].config = Some(config);
            assert_eq!(
                export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut doc = document();
        doc.nodes[1].config = Some(json!({ "passageCount": 1 }));
        assert!(export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").is_ok());
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "passphrase": "x" }));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
    }

    #[test]
    fn parse_rejects_duplicate_keys_and_ids_before_normalization() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let duplicated = encoded.replace(
            "\"conditionId\":\"route-1\"",
            "\"conditionId\":\"route-1\",\"conditionId\":\"route-2\"",
        );
        assert_eq!(
            GraphTemplate::parse(&duplicated).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        assert_eq!(
            import_code(&duplicated, &cat, &remaps),
            "GRAPH_TEMPLATE_INVALID"
        );
        let escaped = encoded.replace(
            "\"conditionId\":\"route-1\"",
            "\"conditionId\":\"route-1\",\"condition\\u0049d\":\"route-2\"",
        );
        assert_eq!(
            GraphTemplate::parse(&escaped).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["nodeId"] = json!("t");
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        let duplicate_node = value["document"]["nodes"][1].clone();
        value["document"]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(duplicate_node);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_DOCUMENT_INVALID"
        );
    }

    #[test]
    fn import_never_preserves_foreign_authority_claims() {
        let template = exported();
        let cat = target_catalogue();
        let remaps = [
            remap("t", "expense", "submit_expense", 2, &["amount_cents"]),
            remap("a", "expense", "approve_expense", 1, &["decision"]),
        ];
        let mut value = value_of(&template);
        value["capabilities"][0]["owner"] = json!("leave");
        value["capabilities"][0]["action"] = json!("approve");
        value["capabilities"][0]["permissions"] = json!(["expense.approve"]);
        value["capabilities"][0]["separateApprover"] = json!(false);
        let imported = import_template(&text_of(&value), &cat, &remaps).unwrap();
        let gate = imported.compiled().get("a").unwrap();
        assert_eq!(gate.owner(), FlowKind::Expense);
        assert_eq!(gate.action(), "approve_expense");
        assert_eq!(gate.published().permissions(), ["expense.approve"]);
        assert!(gate.published().requires_separate_approver());
        let mut value = value_of(&template);
        value["capabilities"][0]["owner"] = json!("leave");
        value["capabilities"][0]["action"] = json!("approve");
        value["capabilities"][0]["permissions"] = json!(["expense.approve", "expense.audit"]);
        value["capabilities"][0]["separateApprover"] = json!(false);
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let unseparated = ActionCatalogue::new(
            vec!["secret".to_owned()],
            vec![renamed_submit(), unseparated_approve()],
        )
        .unwrap();
        let mut value = value_of(&template);
        value["capabilities"][0]["owner"] = json!("leave");
        value["capabilities"][0]["action"] = json!("approve");
        value["capabilities"][0]["permissions"] = json!(["expense.approve"]);
        value["capabilities"][0]["separateApprover"] = json!(true);
        assert_eq!(
            import_code(&text_of(&value), &unseparated, &remaps),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
    }

    #[test]
    fn export_rejects_subflow_nodes() {
        let mut doc = document();
        doc.nodes.push(node("cf", NodeKind::Subflow));
        assert_eq!(
            export_template(&doc, &bindings(), &catalogue(), "tpl-sub", "Subflow flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let bound = [
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
            bind("cf", "submit", 1, &["amount"]),
        ];
        assert_eq!(
            export_template(&doc, &bound, &catalogue(), "tpl-sub", "Subflow flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_subflow_nodes() {
        let template = exported();
        let mut value = value_of(&template);
        value["document"]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "cf",
                "kind": "subflow",
                "config": {
                    "workflowId": "child-1",
                    "version": 9,
                    "inputBindings": [{ "port": "amount" }],
                    "outputBindings": [{ "port": "receipt" }]
                }
            }));
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        assert_eq!(
            import_code(&text_of(&value), &catalogue(), &identity_remaps(&template)),
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["document"]["nodes"][2]["kind"] = json!("subflow");
        value["capabilities"]
            .as_array_mut()
            .unwrap()
            .retain(|capability| capability["nodeId"] != "a");
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_nested_subflow_configs() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let digest = "a".repeat(64);
        for config in [
            json!({ "child": { "workflowId": "foreign", "version": 9, "digest": digest.as_str() } }),
            json!({ "outer": [{ "kind": "subflow", "id": "cf" }] }),
            json!({ "type": "subflow" }),
            json!({ "document": { "nodes": [{ "id": "cf", "kind": "subflow" }], "edges": [] } }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
                "GRAPH_TEMPLATE_INVALID"
            );
            assert_eq!(
                import_code(&text_of(&value), &cat, &remaps),
                "GRAPH_TEMPLATE_INVALID"
            );
        }
        let mut value = value_of(&template);
        value["document"]["edges"][0]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "subflowId": "foreign-1" }));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn export_rejects_nested_subflow_configs() {
        let digest = "a".repeat(64);
        let mut doc = document();
        doc.nodes[1].config = Some(
            json!({ "child": { "workflowId": "foreign", "version": 9, "digest": digest.as_str() } }),
        );
        assert_eq!(
            export_template(&doc, &bindings(), &catalogue(), "tpl-sub", "Subflow flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_keeps_benign_nested_configs() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["document"]["nodes"][1].as_object_mut().unwrap().insert(
            "config".to_owned(),
            json!({ "outer": { "tokenCount": 3, "codeId": "c1" }, "items": [{ "conditionId": "route-1" }] }),
        );
        assert!(import_template(&text_of(&value), &cat, &remaps).is_ok());
    }

    #[test]
    fn import_rejects_retained_approval_and_execution_ids() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        for config in [
            json!({ "tenantExecutionId": "run-9" }),
            json!({ "executionid": "run-9" }),
            json!({ "workflowInstanceId": "inst-9" }),
            json!({ "childRunId": "run-9" }),
            json!({ "tenantId": "company-9" }),
            json!({ "checkpointId": "cp-9" }),
            json!({ "leaseExpiresAt": "2030-01-01" }),
            json!({ "checkpointid": "cp-9" }),
            json!({ "leaseexpiresat": "2030-01-01" }),
            json!({ "childrunid": "run-9" }),
            json!({ "currentNodeId": "node-9" }),
            json!({ "currentnodeid": "node-9" }),
            json!({ "tenantUuid": "company-9" }),
            json!({ "runStatus": "running" }),
            json!({ "runAt": "2030-01-01" }),
            json!({ "runid": "run-9" }),
            json!({ "resumetoken": "cp-9" }),
            json!({ "workspaceUuid": "company-9" }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                import_code(&text_of(&value), &cat, &remaps),
                "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
            );
        }
        for config in [
            json!({ "approvedBy": "user-9" }),
            json!({ "approverId": "user-9" }),
            json!({ "approvalState": "approved" }),
            json!({ "approvals": [{ "approver": "user-9" }] }),
            json!({ "decidedBy": "user-9" }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][2]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                import_code(&text_of(&value), &cat, &remaps),
                "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
            );
        }
        let mut value = value_of(&template);
        value["document"]["edges"][0]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "executionKey": "run-9" }));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert(
                "config".to_owned(),
                json!({ "executionCount": 3, "instanceType": "standard", "separateApprover": true, "conditionId": "route-1", "checkpointtype": "x", "runType": "standard" }),
            );
        assert!(import_template(&text_of(&value), &cat, &remaps).is_ok());
    }

    #[test]
    fn export_rejects_retained_approval_and_execution_ids() {
        for config in [
            json!({ "approvedBy": "user-9" }),
            json!({ "parentExecutionId": "run-9" }),
            json!({ "tenantId": "company-9" }),
            json!({ "checkpointid": "cp-9" }),
            json!({ "leaseexpiresat": "2030-01-01" }),
            json!({ "childrunid": "run-9" }),
            json!({ "currentNodeId": "node-9" }),
            json!({ "tenantUuid": "company-9" }),
            json!({ "runStatus": "running" }),
            json!({ "runAt": "2030-01-01" }),
        ] {
            let mut doc = document();
            doc.nodes[2].config = Some(config);
            assert_eq!(
                export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
            );
        }
        let mut doc = document();
        doc.nodes[2].config =
            Some(json!({ "executionCount": 1, "conditionId": "route-1", "checkpointtype": "x" }));
        assert!(export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").is_ok());
    }

    #[test]
    fn parse_rejects_runtime_capability_fields() {
        let template = exported();
        for field in [
            "executionId",
            "instanceId",
            "approvedBy",
            "checkpointid",
            "leaseexpiresat",
            "childrunid",
            "currentNodeId",
            "tenantUuid",
            "runStatus",
            "runAt",
            "runid",
            "resumetoken",
            "workspaceUuid",
        ] {
            let mut value = value_of(&template);
            value["capabilities"][0]["fields"] = json!([field]);
            assert_eq!(
                GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
                "GRAPH_TEMPLATE_INVALID"
            );
            let mut value = value_of(&template);
            value["capabilities"][0]["outputFields"] = json!([field]);
            assert_eq!(
                GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
                "GRAPH_TEMPLATE_INVALID"
            );
        }
    }

    #[test]
    fn import_rejects_org_user_credential_and_live_trigger_state() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        for config in [
            json!({ "orgId": "org-9" }),
            json!({ "orgUuid": "org-9" }),
            json!({ "orgid": "org-9" }),
            json!({ "userId": "user-9" }),
            json!({ "userid": "user-9" }),
            json!({ "boundUserId": "user-9" }),
            json!({ "assignedTo": "user-9" }),
            json!({ "assigneeId": "user-9" }),
            json!({ "principalId": "user-9" }),
            json!({ "personId": "person-9" }),
            json!({ "createdBy": "user-9" }),
            json!({ "branchId": "branch-9" }),
            json!({ "triggerId": "trigger-9" }),
            json!({ "triggerState": "pending" }),
            json!({ "triggeredAt": "2030-01-01" }),
            json!({ "webhookEnabled": true }),
            json!({ "webhookUrl": "https://example.com/hook" }),
            json!({ "subscriptionId": "sub-9" }),
            json!({ "timerState": "pending" }),
            json!({ "scheduleEnabled": true }),
            json!({ "isLive": true }),
            json!({ "workflowActive": true }),
            json!({ "nodeStatus": "pending" }),
            json!({ "activationState": "on" }),
            json!({ "boundorgid": "org-9" }),
            json!({ "ownerid": "x" }),
            json!({ "branchid": "x" }),
            json!({ "departmentid": "x" }),
            json!({ "holdingid": "x" }),
            json!({ "divisionid": "x" }),
            json!({ "scopeid": "x" }),
            json!({ "workflowactive": true }),
            json!({ "scheduleenabled": true }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                import_code(&text_of(&value), &cat, &remaps),
                "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
            );
        }
        for config in [
            json!({ "authorizationHeader": "x" }),
            json!({ "authHeader": "x" }),
            json!({ "sessionCookie": "x" }),
            json!({ "cookieValue": "x" }),
            json!({ "hmacKey": "x" }),
            json!({ "jwt": "x" }),
            json!({ "signatureKey": "x" }),
            json!({ "authheader": "x" }),
            json!({ "signaturevalue": "x" }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                import_code(&text_of(&value), &cat, &remaps),
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        for field in ["orgId", "userId", "triggerId", "boundorgid"] {
            let mut value = value_of(&template);
            value["capabilities"][0]["fields"] = json!([field]);
            assert_eq!(
                GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
                "GRAPH_TEMPLATE_INVALID"
            );
        }
        let mut value = value_of(&template);
        value["document"]["nodes"][1].as_object_mut().unwrap().insert(
            "config".to_owned(),
            json!({ "userCount": 3, "userName": "Team", "orgType": "standard", "triggerType": "manual", "webhookType": "standard", "authType": "basic", "cookieConsent": true, "scheduleType": "daily", "statusCode": 200, "usercount": 3, "orgtype": "standard", "authtype": "basic", "cookieconsent": true, "statuscode": 200 }),
        );
        assert!(import_template(&text_of(&value), &cat, &remaps).is_ok());
    }

    #[test]
    fn import_rejects_denied_claimed_fields_and_live_endpoint_secrets() {
        let template = exported();
        let target = catalogue_named("launchCode");
        let mut value = value_of(&template);
        value["capabilities"][1]["action"] = json!("explode");
        value["capabilities"][1]["permissions"] = json!(["expense.submit"]);
        value["capabilities"][1]["fields"] = json!(["launchCode"]);
        let remaps = [
            remap("t", "expense", "submit", 1, &["amount"]),
            remap("a", "expense", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            import_code(&text_of(&value), &target, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let mut value = value_of(&template);
        value["capabilities"][1]["action"] = json!("explode");
        value["capabilities"][1]["permissions"] = json!(["expense.submit"]);
        value["capabilities"][1]["fields"] = json!(["amount"]);
        assert!(import_template(&text_of(&value), &target, &remaps).is_ok());
        let cat = catalogue();
        let identity = identity_remaps(&template);
        for config in [
            json!({ "endpoint": "wss://key-abc123@hooks.example.com/hook" }),
            json!({ "description": "https://hooks.example.com/hook?token=abc123" }),
            json!({ "callbackUrl": "https://hooks.example.com/hook" }),
            json!({ "callbackUrl": ["https://hooks.example.com/hook"] }),
            json!({ "endpoint": { "href": "https://hooks.example.com/hook" } }),
            json!({ "endpointUrl": "https://hooks.example.com/hook?auth=abc123" }),
            json!({ "endpoints": ["https://hooks.example.com/hook"] }),
            json!({ "urls": ["https://hooks.example.com/hook"] }),
            json!({ "callbackurl": "https://hooks.example.com/hook" }),
            json!({ "endpointurl": "https://hooks.example.com/hook" }),
            json!({ "targetUrl": "https://hooks.example.com/hook" }),
            json!({ "redirect_uri": "https://hooks.example.com/hook" }),
            json!({ "href": "https://hooks.example.com/hook" }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                import_code(&text_of(&value), &cat, &identity),
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut value = value_of(&template);
        value["document"]["nodes"][1].as_object_mut().unwrap().insert(
            "config".to_owned(),
            json!({ "endpoint": "submit", "homepage": "https://example.com/docs", "description": "https://example.com/docs", "callback": { "name": "submit" }, "callbackUrl": ["submit"] }),
        );
        assert!(import_template(&text_of(&value), &cat, &identity).is_ok());
    }

    #[test]
    fn import_rejects_pass_session_lock_and_lifecycle_aliases() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        for config in [
            json!({ "dbPass": "x" }),
            json!({ "userPass": "x" }),
            json!({ "passValue": "x" }),
            json!({ "pass": "x" }),
            json!({ "dbpass": "x" }),
            json!({ "userpass": "x" }),
            json!({ "passkey": "x" }),
            json!({ "passvalue": "x" }),
            json!({ "passcode": "x" }),
            json!({ "passid": "x" }),
            json!({ "sessionId": "sess-9" }),
            json!({ "sessionid": "sess-9" }),
            json!({ "description": "Basic abcdefghijklmnop" }),
            json!({ "description": "Token abcdefghijklmnop" }),
            json!({ "description": "Authorization: Basic abcdefghijklmnop" }),
            json!({ "description": "Basic abcdefghijklmnop trailing" }),
            json!({ "description": "Token abcdefghijklmnop trailing" }),
            json!({ "description": "pwd=hunter2" }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                import_code(&text_of(&value), &cat, &remaps),
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut value = value_of(&template);
        value["name"] = json!("Basic abcdefghijklmnop");
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        for config in [
            json!({ "lockedBy": "user-9" }),
            json!({ "lockedby": "user-9" }),
            json!({ "lockExpiresAt": "2030-01-01" }),
            json!({ "completedAt": "2030-01-01" }),
            json!({ "finishedAt": "2030-01-01" }),
            json!({ "endedAt": "2030-01-01" }),
            json!({ "cancelledAt": "2030-01-01" }),
            json!({ "expiredAt": "2030-01-01" }),
            json!({ "completedat": "2030-01-01" }),
        ] {
            let mut value = value_of(&template);
            value["document"]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("config".to_owned(), config);
            assert_eq!(
                import_code(&text_of(&value), &cat, &remaps),
                "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
            );
        }
        for field in ["sessionId", "dbPass", "completedAt", "lockedBy", "dbpass", "passkey"] {
            let mut value = value_of(&template);
            value["capabilities"][0]["fields"] = json!([field]);
            assert_eq!(
                GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
                "GRAPH_TEMPLATE_INVALID"
            );
        }
        let mut value = value_of(&template);
        value["document"]["nodes"][1].as_object_mut().unwrap().insert(
            "config".to_owned(),
            json!({ "passCount": 3, "passType": "x", "passcount": 3, "passtype": "x", "passageCount": 1, "sessionType": "standard", "sessionCount": 2, "lockedType": "x", "lockCount": 1, "completedCount": 2, "expiredCount": 1, "description": "Basic flow", "conditionId": "route-1" }),
        );
        let imported = import_template(&text_of(&value), &cat, &remaps).unwrap();
        assert_eq!(
            imported.document().nodes[1].config.as_ref(),
            Some(&value["document"]["nodes"][1]["config"])
        );
    }

    #[test]
    fn parse_rejects_ambiguous_number_tokens() {
        let template = exported();
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "amount": 0 }));
        let base = text_of(&value);
        for token in [
            "1e2",
            "0.1234567890123456789",
            "9007199254740992.0",
            "123456789012345678901234567890",
        ] {
            let text = base.replace("\"amount\":0", &format!("\"amount\":{token}"));
            assert_eq!(
                GraphTemplate::parse(&text).unwrap_err().code,
                "GRAPH_TEMPLATE_INVALID"
            );
        }
        for token in ["100.0", "0.5", "1e-2", "-42"] {
            let text = base.replace("\"amount\":0", &format!("\"amount\":{token}"));
            assert!(GraphTemplate::parse(&text).is_ok());
        }
        let mut value = value_of(&template);
        value["document"]["nodes"][1]["label"] = json!("1e2 route");
        assert!(GraphTemplate::parse(&text_of(&value)).is_ok());
    }
}
