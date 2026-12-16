//! Pure domain contract for `POST /posts/{id}/ai-drafts` (R3 slice).
//!
//! Field-for-field successor of the retained TS chain
//! `betaHandler("ai-drafts")` (`modules/manage-erpx/server/src/adapters/beta-api.ts:54,58`)
//! -> `createBetaApiApplication.handle` non-GET gate
//! (`modules/manage-erpx/server/src/application/api.ts:111-118`)
//! -> `createAiDraft` (`modules/collaboration/server/src/application/social-ai.ts:88`):
//! the Idempotency-Key rule (`/^[a-zA-Z0-9:_.-]{8,120}$/`, 422
//! `COMMAND_KEY_REQUIRED`) runs before the `aiRequestSchema` parse
//! (`domain/social-ai.ts:2-5`: `kind` enum `summary|task`, `commentIds`
//! default `[]`, at most 20 ids of 1..=160 UTF-16 units, unknown keys
//! stripped; failures 422 `VALIDATION_FAILED` first-issue shape).
//! The body transport caps (origin-if-present, 24000 bytes -> 413
//! `INPUT_TOO_LARGE`, malformed JSON 422 `INVALID_JSON`) run before this
//! contract in the adapter, matching TS `betaBody` order.
//!
//! The request parse itself is the landed [`crate::domain::beta_reads`]
//! contract; this module adds only the per-route command shape, the
//! parse order and the two status remaps the TS error mapper needs
//! (`INPUT_TOO_LARGE` -> 413, `AI_LIMIT` -> 429). Snapshot reads,
//! prior-draft replay and the roster probe stay in
//! `crate::adapters::beta_pg::PgBetaBackend::ai_draft`; reserve/provider/
//! finish execution stays behind the composition-bound
//! `crate::adapters::beta_pg::BetaAiDraftPort` (agent owner), whose
//! unbound default answers 503 `SOCIAL_AI_DRAFT_PORT_UNAVAILABLE` —
//! never a fabricated draft.
use crate::domain::beta_reads::{AiDraftKind, AiDraftRequest, parse_ai_request, valid_command_key};
use crate::adapters::wave2_posts_collab::social_ai::kind_str;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub use crate::domain::beta_reads::{MAX_BODY, command_key_required};

/// The wire values of TS `kind` (`summary`/`task`), via the wave-2 slice.
pub fn kind_wire(kind: AiDraftKind) -> &'static str {
    kind_str(kind)
}

/// One validated ai-draft command: the TS `handle` arguments
/// `(actor, id, aiRequest.parse(input), key)` minus the actor, which the
/// backend resolves from gateway context headers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostAiDraftCommand {
    pub post_id: String,
    pub key: String,
    pub request: AiDraftRequest,
}

/// TS non-GET order (`application/api.ts:111-118`): Idempotency-Key rule
/// first, then the `aiRequestSchema` parse.
pub fn parse_command(
    post_id: &str,
    key: &str,
    raw: &Value,
) -> Result<PostAiDraftCommand, BusinessError> {
    if !valid_command_key(key) {
        return Err(command_key_required());
    }
    Ok(PostAiDraftCommand {
        post_id: post_id.to_owned(),
        key: key.to_owned(),
        request: parse_ai_request(raw)?,
    })
}

/// The fail-closed answer while composition has not bound the agent
/// provider port (TS `createAiDraft` cannot run without its provider):
/// 503 `SOCIAL_AI_DRAFT_PORT_UNAVAILABLE`, the `BetaBackend::ai_draft`
/// default shape.
pub fn port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE",
        "The native Social AI draft service is unavailable.",
    )
}

/// Status remaps the generic kind mapping cannot express: TS `betaBody`
/// answers 413 `INPUT_TOO_LARGE` and the reserve phase answers 429
/// `AI_LIMIT` (carried as `InvalidInput`, which would map to 422).
pub fn status_for_code(code: &str) -> Option<u16> {
    match code {
        "INPUT_TOO_LARGE" => Some(413),
        "AI_LIMIT" => Some(429),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn key_rule_runs_before_kind_parse() {
        // Both invalid: the TS gate answers COMMAND_KEY_REQUIRED first.
        let error = parse_command("p1", "short", &json!({"kind": "bogus"})).unwrap_err();
        assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(error.message, "Provide an Idempotency-Key.");
        // Valid key, invalid kind: the schema parse answers.
        let error = parse_command("p1", "draft-key-0001", &json!({"kind": "bogus"})).unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
    }

    #[test]
    fn command_shape_defaults_comment_ids() {
        let command = parse_command("p1", "draft-key-0001", &json!({"kind": "summary"})).unwrap();
        assert_eq!(command.post_id, "p1");
        assert_eq!(command.key, "draft-key-0001");
        assert_eq!(command.request.kind, AiDraftKind::Summary);
        assert!(command.request.comment_ids.is_empty());
        assert_eq!(kind_wire(command.request.kind), "summary");

        let command = parse_command(
            "p2",
            "draft-key-0002",
            &json!({"kind": "task", "commentIds": ["c2", "c1"], "ignored": true}),
        )
        .unwrap();
        assert_eq!(command.request.kind, AiDraftKind::Task);
        assert_eq!(command.request.comment_ids, vec!["c2", "c1"]);
        assert_eq!(kind_wire(command.request.kind), "task");
    }

    #[test]
    fn comment_id_bounds_match_schema() {
        // At most 20 ids; each 1..=160 UTF-16 units (astral char = 2).
        let ids: Vec<Value> = (0..20).map(|i| json!(format!("c{i}"))).collect();
        assert!(
            parse_command(
                "p1",
                "draft-key-0001",
                &json!({"kind": "task", "commentIds": ids})
            )
            .is_ok()
        );
        let ids: Vec<Value> = (0..21).map(|i| json!(format!("c{i}"))).collect();
        let error = parse_command(
            "p1",
            "draft-key-0001",
            &json!({"kind": "task", "commentIds": ids}),
        )
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");

        let exact = "a".repeat(160);
        assert!(
            parse_command(
                "p1",
                "draft-key-0001",
                &json!({"kind": "task", "commentIds": [exact]}),
            )
            .is_ok()
        );
        // 159 ASCII + one astral char = 161 UTF-16 units: over the cap.
        let astral = format!("{}\u{1F600}", "a".repeat(159));
        let error = parse_command(
            "p1",
            "draft-key-0001",
            &json!({"kind": "task", "commentIds": [astral]}),
        )
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert_eq!(
            error.message,
            "String must contain at most 160 character(s)"
        );
    }

    #[test]
    fn status_remaps_and_port_shape() {
        assert_eq!(status_for_code("INPUT_TOO_LARGE"), Some(413));
        assert_eq!(status_for_code("AI_LIMIT"), Some(429));
        assert_eq!(status_for_code("AI_UNAVAILABLE"), None);
        let error = port_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE");
    }
}
