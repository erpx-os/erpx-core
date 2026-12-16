//! Pure value types and gates for one bounded native document-page derivative.
//!
//! No SQL, no I/O and no HTTP request lives here. The composition root supplies
//! the current actor, the owning expense authority and the byte store; the
//! adapter reads only Files-owned rows and writes the exact Files-owned effects.
//! Every gate that decides whether a page may be prepared is a pure function of
//! these facts.
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;

pub const MAX_PAGES: u32 = 20;
pub const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
pub const DERIVATIVE_OPERATION: &str = "expense.document.render";

/// The exact page payload accepted by the retained Next derivatives route.
/// `bytes` is the raw rendered JPEG body; it never travels in command JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentPageInput {
    pub page: u32,
    pub page_count: u32,
    pub original_checksum: String,
    pub bytes: Vec<u8>,
}

/// The exact Files-owned attachment projection used for a page decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentPageSource {
    pub owner_type: String,
    pub owner_id: String,
    pub checksum_sha256: String,
    pub media_type: String,
}

/// The complete native reply. `canonicalDestinationLinks` leaves `{id,page}`
/// unchanged because neither field is a destination href.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DocumentDerivativeResult {
    pub id: String,
    pub page: u32,
}

/// Retained evidence-manifest variant, selected by the attachments-v2
/// feature flags exactly as `expenseEvidenceVariant` did: unreadable v2 is
/// legacy v1, readable+read-only is v2-bound, otherwise v2-draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceVariant {
    V1,
    V2Bound,
    V2Draft,
}

/// Cross-owner facts resolved by the expense authority, never minted by a
/// request. `allowed` is the People Payroll preparation decision for the
/// current claim/stage; `version` is the claim version fenced at commit.
/// The remaining fields are the exact guard binds the retained TypeScript
/// commit staged after the authority guard: claim exists
/// (`workflow_stage`, `version`), payment draft (`payment_version`), the
/// evidence manifest image (`evidence_raw` under `evidence_variant`) and the
/// expense-authority snapshot image (`authority_snapshot` over the seven
/// company `authority_args` binds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivativeAuthority {
    pub expense_id: String,
    pub version: i64,
    pub allowed: bool,
    pub payment_id: Option<String>,
    pub workflow_stage: String,
    pub payment_version: Option<i64>,
    pub evidence_raw: Option<String>,
    pub evidence_variant: EvidenceVariant,
    pub authority_snapshot: String,
    pub authority_args: Vec<String>,
}

/// The finance-expenses claim facts the retained `expenseAiAllowed` decision
/// and source guards read (`people_payroll_rd_expense_ai_claim`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiClaimFacts {
    pub id: String,
    pub company_id: String,
    pub workflow_stage: String,
    pub version: i64,
    pub cancelled_at: Option<i64>,
    pub claimant_user_id: String,
    pub created_by: String,
    pub prepared_by: String,
    pub accounting_json: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The actor facts `samePerson` reads: the user id plus the IAM
/// `personUserIds` expansion (the same person under merged accounts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiActorFacts {
    pub user_id: String,
    pub company_id: String,
    pub role: String,
    pub assignment_scope_kind: String,
    pub person_user_ids: Vec<String>,
    /// `iam.permissions` when the IAM image carries the key at all; `None`
    /// keeps the retained role fallback in `hasPermission`.
    pub permissions: Option<Vec<String>>,
}

/// Owner reads behind `createExpenseAiAllowed`, filled lazily by the caller
/// in retained order (each input is only read when the branch needs it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiAllowedInputs {
    pub current_actor: bool,
    pub can_decide: bool,
    pub draft_payment: bool,
    pub approved_people: Vec<String>,
    pub treasury_users: Vec<String>,
    pub may_pay: bool,
}

/// Retained `samePerson`: the actor is the same person when the claimed user
/// id matches either directly or through the IAM person expansion.
pub fn same_person(actor: &AiActorFacts, user_id: Option<&str>) -> bool {
    user_id.is_some_and(|id| actor.user_id == id || actor.person_user_ids.iter().any(|p| p == id))
}

/// Retained `accounting_json.preparedBy` extraction; an absent or non-object
/// image yields no prepared-by identity, exactly like the optional chain.
pub fn accounting_prepared_by(accounting_json: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(accounting_json)
        .ok()
        .and_then(|value| {
            value
                .get("preparedBy")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
}

/// Pure port of `createExpenseAiAllowed` (people-payroll application),
/// purpose `new-work` as the derivative route used. Branch order and
/// short-circuits are the retained ones; the inputs are read by the caller
/// only for the branch that needs them.
pub fn expense_ai_allowed(
    actor: &AiActorFacts,
    claim: &AiClaimFacts,
    payment_id: Option<&str>,
    inputs: &AiAllowedInputs,
) -> bool {
    if !inputs.current_actor {
        return false;
    }
    if claim.cancelled_at.is_some() || claim.company_id != actor.company_id {
        return false;
    }
    if claim.workflow_stage == "draft" {
        return payment_id.is_none()
            && (same_person(actor, Some(claim.claimant_user_id.as_str()))
                || same_person(actor, Some(claim.created_by.as_str())));
    }
    if matches!(
        claim.workflow_stage.as_str(),
        "department_approval" | "accounts_review" | "accounts_approval"
    ) {
        return payment_id.is_none() && inputs.can_decide;
    }
    if claim.workflow_stage != "payment" || payment_id.is_none() {
        return false;
    }
    let prepared_by = accounting_prepared_by(&claim.accounting_json);
    let forbidden: Vec<Option<&str>> = vec![
        Some(claim.claimant_user_id.as_str()),
        Some(claim.created_by.as_str()),
        Some(claim.prepared_by.as_str()),
        prepared_by.as_deref(),
    ];
    let forbidden_hit = forbidden.iter().any(|id| same_person(actor, *id))
        || inputs
            .approved_people
            .iter()
            .any(|id| same_person(actor, Some(id.as_str())));
    inputs.draft_payment
        && inputs.may_pay
        && !forbidden_hit
        && inputs.treasury_users.iter().any(|id| id == &actor.user_id)
}

/// Stored-object facts returned by the derivative byte store `stat` port.
/// `bytes` is the stored length and `checksum_sha256` the owner-supplied
/// digest recorded at `put` time; both are rechecked before any commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivativeByteStat {
    pub bytes: u64,
    pub checksum_sha256: String,
}

/// Object keys are opaque to the store but never free-form: non-empty,
/// bounded, NUL-free, and without empty, `.` or `..` segments (the same
/// segment rule the verified local original store enforces on disk).
pub fn valid_derivative_object_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 4096
        && !key.contains('\0')
        && key
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// The owner checksum is a lowercase SHA-256 hex digest, exactly as
/// `hex::encode(Sha256)` mints it and `is_checksum` accepts it elsewhere.
pub fn is_derivative_checksum(checksum: &str) -> bool {
    checksum.len() == 64
        && checksum
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}

/// Pure `put` gate shared by every byte-store adapter: a valid key, a
/// non-empty page within the retained 2 MB bound, and a well-shaped
/// checksum. Digest equality against the bytes is the adapter's check.
pub fn validate_derivative_put(
    key: &str,
    bytes_len: usize,
    checksum: &str,
) -> Result<(), BusinessError> {
    if !valid_derivative_object_key(key) {
        return Err(BusinessError::invalid(
            "DERIVATIVE_OBJECT_KEY_INVALID",
            "The derivative object key is invalid.",
        ));
    }
    if bytes_len == 0 || bytes_len > MAX_PAGE_BYTES {
        return Err(BusinessError::invalid(
            "DOCUMENT_PAGE_LIMIT",
            "Use up to 20 pages, each at most 2 MB.",
        ));
    }
    if !is_derivative_checksum(checksum) {
        return Err(BusinessError::invalid(
            "DERIVATIVE_CHECKSUM_INVALID",
            "The derivative checksum is invalid.",
        ));
    }
    Ok(())
}

/// A `stat` result authorizes the commit only when size and checksum are
/// exactly the bytes the application just put.
pub fn stat_matches(stat: &DerivativeByteStat, bytes_len: usize, checksum: &str) -> bool {
    stat.bytes == bytes_len as u64 && stat.checksum_sha256 == checksum
}

/// Validate page bounds and the JPEG signature exactly as the retained route.
pub fn validate_page(input: &DocumentPageInput) -> Result<(), BusinessError> {
    if input.page == 0
        || input.page > input.page_count
        || input.page_count > MAX_PAGES
        || input.bytes.len() > MAX_PAGE_BYTES
    {
        return Err(BusinessError::invalid(
            "DOCUMENT_PAGE_LIMIT",
            "Use up to 20 pages, each at most 2 MB.",
        ));
    }
    if input.bytes.len() < 2 || input.bytes[0] != 0xff || input.bytes[1] != 0xd8 {
        return Err(BusinessError::invalid(
            "PAGE_TYPE",
            "Rendered pages must be JPEG images.",
        ));
    }
    Ok(())
}

/// Only PDF, JPEG, PNG and WebP originals may be rendered. Non-PDF originals
/// are strictly single page, matching the retained application gate.
pub fn validate_type(
    source: &DocumentPageSource,
    input: &DocumentPageInput,
) -> Result<(), BusinessError> {
    let renderable = matches!(
        source.media_type.as_str(),
        "application/pdf" | "image/jpeg" | "image/png" | "image/webp"
    );
    if !renderable || (source.media_type != "application/pdf" && input.page_count != 1) {
        return Err(BusinessError::invalid(
            "DOCUMENT_TYPE",
            "This document cannot be rendered for image preparation.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg() -> Vec<u8> {
        vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10]
    }

    fn page() -> DocumentPageInput {
        DocumentPageInput {
            page: 1,
            page_count: 1,
            original_checksum: "a".repeat(64),
            bytes: jpeg(),
        }
    }

    fn source(media_type: &str) -> DocumentPageSource {
        DocumentPageSource {
            owner_type: "expense_claim".into(),
            owner_id: "claim-1".into(),
            checksum_sha256: "a".repeat(64),
            media_type: media_type.into(),
        }
    }

    #[test]
    fn accepts_one_valid_pdf_page() {
        assert!(validate_page(&page()).is_ok());
        assert!(validate_type(&source("application/pdf"), &page()).is_ok());
    }

    #[test]
    fn rejects_out_of_range_and_oversized_pages() {
        let mut input = page();
        input.page = 0;
        assert_eq!(
            validate_page(&input).unwrap_err().code,
            "DOCUMENT_PAGE_LIMIT"
        );
        let mut input = page();
        input.page = 2;
        assert_eq!(
            validate_page(&input).unwrap_err().code,
            "DOCUMENT_PAGE_LIMIT"
        );
        let mut input = page();
        input.page_count = MAX_PAGES + 1;
        assert_eq!(
            validate_page(&input).unwrap_err().code,
            "DOCUMENT_PAGE_LIMIT"
        );
        let mut input = page();
        input.bytes = vec![0xff, 0xd8];
        input.bytes.extend(std::iter::repeat_n(0u8, MAX_PAGE_BYTES));
        assert_eq!(
            validate_page(&input).unwrap_err().code,
            "DOCUMENT_PAGE_LIMIT"
        );
    }

    #[test]
    fn rejects_non_jpeg_bytes() {
        let mut input = page();
        input.bytes = b"%PDF-1.4 not a jpeg".to_vec();
        assert_eq!(validate_page(&input).unwrap_err().code, "PAGE_TYPE");
    }

    fn claim(stage: &str) -> AiClaimFacts {
        AiClaimFacts {
            id: "claim-1".into(),
            company_id: "co-1".into(),
            workflow_stage: stage.into(),
            version: 3,
            cancelled_at: None,
            claimant_user_id: "claimant-1".into(),
            created_by: "creator-1".into(),
            prepared_by: "preparer-1".into(),
            accounting_json: "{\"preparedBy\":\"accounting-preparer\"}".into(),
            branch_id: None,
            department_id: None,
        }
    }

    fn ai_actor() -> AiActorFacts {
        AiActorFacts {
            user_id: "user-1".into(),
            company_id: "co-1".into(),
            role: "treasury".into(),
            assignment_scope_kind: "holding".into(),
            person_user_ids: vec!["alias-1".into()],
            permissions: None,
        }
    }

    #[test]
    fn allowed_draft_only_for_claimant_or_creator_same_person() {
        let inputs = AiAllowedInputs {
            current_actor: true,
            ..Default::default()
        };
        let mut c = claim("draft");
        c.claimant_user_id = "user-1".into();
        assert!(expense_ai_allowed(&ai_actor(), &c, None, &inputs));
        c.claimant_user_id = "alias-1".into();
        assert!(expense_ai_allowed(&ai_actor(), &c, None, &inputs));
        c.claimant_user_id = "other".into();
        c.created_by = "other".into();
        assert!(!expense_ai_allowed(&ai_actor(), &c, None, &inputs));
        // A payment-scoped draft page is never allowed at draft stage.
        c.claimant_user_id = "user-1".into();
        assert!(!expense_ai_allowed(&ai_actor(), &c, Some("pay-1"), &inputs));
    }

    #[test]
    fn allowed_review_stages_require_can_decide_without_payment() {
        for stage in [
            "department_approval",
            "accounts_review",
            "accounts_approval",
        ] {
            let yes = AiAllowedInputs {
                current_actor: true,
                can_decide: true,
                ..Default::default()
            };
            assert!(
                expense_ai_allowed(&ai_actor(), &claim(stage), None, &yes),
                "{stage}"
            );
            assert!(
                !expense_ai_allowed(&ai_actor(), &claim(stage), Some("pay-1"), &yes),
                "{stage}"
            );
            let no = AiAllowedInputs {
                current_actor: true,
                can_decide: false,
                ..Default::default()
            };
            assert!(
                !expense_ai_allowed(&ai_actor(), &claim(stage), None, &no),
                "{stage}"
            );
        }
    }

    #[test]
    fn allowed_payment_stage_requires_treasury_separation() {
        let ok = AiAllowedInputs {
            current_actor: true,
            draft_payment: true,
            approved_people: vec!["approver-1".into()],
            treasury_users: vec!["user-1".into()],
            may_pay: true,
            ..Default::default()
        };
        assert!(expense_ai_allowed(
            &ai_actor(),
            &claim("payment"),
            Some("pay-1"),
            &ok
        ));
        // Each retained conjunct denies on its own.
        let mut denied = ok.clone();
        denied.may_pay = false;
        assert!(!expense_ai_allowed(
            &ai_actor(),
            &claim("payment"),
            Some("pay-1"),
            &denied
        ));
        let mut denied = ok.clone();
        denied.draft_payment = false;
        assert!(!expense_ai_allowed(
            &ai_actor(),
            &claim("payment"),
            Some("pay-1"),
            &denied
        ));
        let mut denied = ok.clone();
        denied.treasury_users = vec!["someone-else".into()];
        assert!(!expense_ai_allowed(
            &ai_actor(),
            &claim("payment"),
            Some("pay-1"),
            &denied
        ));
        // Separation: claimant, creator, preparer, accounting preparer and
        // approved deciders are all forbidden identities.
        for forbidden in [
            "claimant-1",
            "creator-1",
            "preparer-1",
            "accounting-preparer",
            "approver-1",
        ] {
            let mut c = claim("payment");
            c.claimant_user_id = "user-1".into();
            if forbidden != "claimant-1" {
                c.claimant_user_id = "x".into();
            }
            match forbidden {
                "creator-1" => c.created_by = "user-1".into(),
                "preparer-1" => c.prepared_by = "user-1".into(),
                "accounting-preparer" => c.accounting_json = "{\"preparedBy\":\"user-1\"}".into(),
                "approver-1" => {}
                _ => {}
            }
            let inputs = if forbidden == "approver-1" {
                AiAllowedInputs {
                    approved_people: vec!["user-1".into()],
                    ..ok.clone()
                }
            } else {
                ok.clone()
            };
            assert!(
                !expense_ai_allowed(&ai_actor(), &c, Some("pay-1"), &inputs),
                "{forbidden}"
            );
        }
        // Unknown stages and payment stage without a payment deny.
        assert!(!expense_ai_allowed(
            &ai_actor(),
            &claim("payment"),
            None,
            &ok
        ));
        assert!(!expense_ai_allowed(
            &ai_actor(),
            &claim("posted"),
            Some("pay-1"),
            &ok
        ));
    }

    #[test]
    fn allowed_never_for_cancelled_stale_or_other_company_claims() {
        let inputs = AiAllowedInputs {
            current_actor: true,
            can_decide: true,
            ..Default::default()
        };
        let mut c = claim("accounts_review");
        c.cancelled_at = Some(7);
        assert!(!expense_ai_allowed(&ai_actor(), &c, None, &inputs));
        let mut c = claim("accounts_review");
        c.company_id = "co-2".into();
        assert!(!expense_ai_allowed(&ai_actor(), &c, None, &inputs));
        let stale = AiAllowedInputs::default();
        assert!(!expense_ai_allowed(
            &ai_actor(),
            &claim("draft"),
            None,
            &stale
        ));
    }

    #[test]
    fn byte_store_put_gate_rejects_bad_keys_sizes_and_checksums() {
        let checksum = "a".repeat(64);
        assert!(validate_derivative_put("acme/document-pages/d1", 4, &checksum).is_ok());
        for key in [
            "",
            "/leading",
            "trailing/",
            "a//b",
            "a/./b",
            "a/../b",
            "a\0b",
        ] {
            assert_eq!(
                validate_derivative_put(key, 4, &checksum).unwrap_err().code,
                "DERIVATIVE_OBJECT_KEY_INVALID",
                "{key:?}"
            );
        }
        assert_eq!(
            validate_derivative_put("acme/document-pages/d1", 0, &checksum)
                .unwrap_err()
                .code,
            "DOCUMENT_PAGE_LIMIT"
        );
        assert_eq!(
            validate_derivative_put("acme/document-pages/d1", MAX_PAGE_BYTES + 1, &checksum)
                .unwrap_err()
                .code,
            "DOCUMENT_PAGE_LIMIT"
        );
        for bad in ["", "abc", "A".repeat(64).as_str(), "g".repeat(64).as_str()] {
            assert_eq!(
                validate_derivative_put("acme/document-pages/d1", 4, bad)
                    .unwrap_err()
                    .code,
                "DERIVATIVE_CHECKSUM_INVALID",
                "{bad}"
            );
        }
    }

    #[test]
    fn byte_store_stat_must_match_exactly() {
        let checksum = "a".repeat(64);
        let stat = DerivativeByteStat {
            bytes: 4,
            checksum_sha256: checksum.clone(),
        };
        assert!(stat_matches(&stat, 4, &checksum));
        assert!(!stat_matches(&stat, 5, &checksum));
        assert!(!stat_matches(&stat, 4, &"b".repeat(64)));
    }

    #[test]
    fn non_pdf_originals_must_be_single_page() {
        let mut input = page();
        input.page_count = 2;
        input.page = 1;
        assert_eq!(
            validate_type(&source("image/png"), &input)
                .unwrap_err()
                .code,
            "DOCUMENT_TYPE"
        );
        assert!(validate_type(&source("application/pdf"), &input).is_ok());
        assert_eq!(
            validate_type(&source("text/plain"), &page())
                .unwrap_err()
                .code,
            "DOCUMENT_TYPE"
        );
    }
}
