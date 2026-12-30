//! Files-owned `supplier_quotation` evidence binding for Procurement
//! RFQ offers (retained TypeScript `prepareAttachmentBinding` from
//! `modules/procurement/server/src/adapters/rfqs.ts`).
//!
//! The Procurement crate defines the `RfqEvidenceBindingPort` trait
//! and already depends on this crate, so the trait cannot be
//! implemented here without a dependency cycle. This type therefore
//! carries the exact port method shapes over the mirror binding
//! below; composition/procurement binds a thin adapter that converts
//! the Procurement binding fields and delegates. Every method runs
//! only on the caller-supplied connection inside the caller's
//! serializable unit and never opens a connection or transaction.
//!
//! Retained semantics (TS `application/attachments/service.ts`
//! `prepareAttachmentBinding` with the `rfqs.ts` contract
//! `{targetType: "procurement_rfq", bindingType:
//! "procurement_rfq_offer", contexts: [{purposeKey:
//! "supplier_quotation", componentKind: "action", componentRef:
//! "supplier-offer"}]}`):
//! - prepare validates and authorizes before any write: deduped
//!   1-20 sets scoped to the actor Company, each
//!   `target_type = "procurement_rfq"` / `target_id =
//!   binding.target_id`, exact context match (trimmed), still
//!   `draft`, `expected_target_version = binding.expected_version`;
//!   then the target is authorized for `bind` through the generic
//!   descriptor decision (`commerce.purchase`, RFQ row scoped to
//!   the actor Company, Branch/Department selectors). The RFQ row
//!   is re-read on this connection because the binding carries no
//!   Company or actor facts; the purchased-package admission
//!   (`supply.purchasing`) already ran ahead of this port in the
//!   same unit, exactly as in the retained flow. Available-link
//!   count is checked against the set's own `required_count`.
//! - guards re-assert at the retained position: legacy-writer per
//!   set, the full prepare re-validation (set state/version and
//!   link availability/checksum facts), and the RFQ target-version
//!   guard (`version = binding.expected_version`). Any drift maps
//!   to `ATTACHMENT_BINDING_CHANGED`, mirroring the sibling Files
//!   evidence guards.
//! - steps bind in retained order: links `draft -> bound` under
//!   `binding_type = "procurement_rfq_offer"` /
//!   `binding_id = binding.offer_id` (SR_058), set `draft -> bound`
//!   with `bound_command_id = binding.command_id` (SR_020), then
//!   the `set.bound` manifest event (SR_021) whose manifest
//!   accumulates across sets in binding order.
use crate::application::generic_descriptor_policy::GenericDescriptorFactsPort;
use crate::domain::generic_descriptor_policy::{
    GenericDescriptorActor, GenericDescriptorFacts, GenericDescriptorTargetKind,
    generic_descriptor_scope, target_kind,
};
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::collections::HashSet;

type Error = PgTransactionError<BusinessError>;

pub const TARGET_TYPE: &str = "procurement_rfq";
pub const BINDING_TYPE: &str = "procurement_rfq_offer";
pub const PURPOSE_KEY: &str = "supplier_quotation";
pub const COMPONENT_KIND: &str = "action";
pub const COMPONENT_REF: &str = "supplier-offer";

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::InvalidInput, code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn changed() -> Error {
    conflict(
        "ATTACHMENT_BINDING_CHANGED",
        "The original file set changed. Reload the files and try again.",
    )
}

/// Mirror of the Procurement port binding (same fields); the
/// binding adapter converts field-for-field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqEvidenceBinding {
    pub target_id: String,
    pub offer_id: String,
    pub expected_version: i64,
    pub command_id: String,
    pub attachment_set_ids: Vec<String>,
}

/// One prepared manifest row (retained `AttachmentManifestItem`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RfqEvidenceManifestItem {
    pub link_id: String,
    pub source_id: String,
    pub purpose_key: String,
    pub checksum_sha256: String,
    pub media_type: String,
    pub bytes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SetFacts {
    target_type: String,
    target_id: String,
    component_kind: String,
    component_ref: Option<String>,
    purpose_key: String,
    state: String,
    expected_target_version: i64,
    required_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LinkFacts {
    link_id: String,
    attachment_id: Option<String>,
    checksum_sha256: Option<String>,
    media_type: Option<String>,
    bytes: Option<i64>,
    source_state: Option<String>,
}

/// Dedupe preserving order; the retained 1-20 closed selection.
fn dedupe_set_ids(ids: &[String]) -> Result<Vec<String>, Error> {
    let mut seen = HashSet::new();
    let ids: Vec<String> = ids
        .iter()
        .filter(|id| seen.insert(id.as_str()))
        .cloned()
        .collect();
    if ids.is_empty() || ids.len() > 20 {
        return Err(invalid(
            "ATTACHMENT_SETS_REQUIRED",
            "Choose one to twenty file sets.",
        ));
    }
    Ok(ids)
}

fn trimmed(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim)
}

/// Retained per-set checks in TS order: target, context, state,
/// prepared version.
fn validate_set_facts(set: &SetFacts, binding: &RfqEvidenceBinding) -> Result<(), Error> {
    if set.target_type != TARGET_TYPE || set.target_id != binding.target_id {
        return Err(invalid(
            "ATTACHMENT_SET_TARGET",
            "A file set belongs to another record.",
        ));
    }
    if set.purpose_key != PURPOSE_KEY
        || set.component_kind != COMPONENT_KIND
        || trimmed(&set.component_ref) != Some(COMPONENT_REF)
    {
        return Err(invalid(
            "ATTACHMENT_BINDING_CONTEXT",
            "Choose only files prepared for this exact domain action and component.",
        ));
    }
    if set.state != "draft" {
        return Err(conflict(
            "ATTACHMENT_SET_LOCKED",
            "A file set was already bound or closed.",
        ));
    }
    if set.expected_target_version != binding.expected_version {
        return Err(conflict(
            "ATTACHMENT_SET_STALE",
            "Create a file set for the current record version.",
        ));
    }
    Ok(())
}

/// Retained link checks: at least one draft link, every linked
/// source scan-passed (`available`) with manifest facts present,
/// and at least the set's `required_count` links.
fn validate_link_facts(
    _purpose_key: &str,
    required_count: i64,
    links: &[LinkFacts],
) -> Result<(), Error> {
    if links.is_empty() {
        return Err(invalid(
            "ATTACHMENT_SET_EMPTY",
            "Bind at least one available file.",
        ));
    }
    if links.iter().any(|link| {
        link.source_state.as_deref() != Some("available")
            || link.attachment_id.is_none()
            || link.checksum_sha256.is_none()
            || link.media_type.is_none()
            || link.bytes.is_none()
    }) {
        return Err(conflict(
            "ATTACHMENT_SCAN_PENDING",
            "Every active file must pass malware scanning before this action.",
        ));
    }
    if (links.len() as i64) < required_count {
        return Err(invalid(
            "ATTACHMENT_REQUIRED",
            "The reviewed file set does not meet its required count.",
        ));
    }
    Ok(())
}

async fn fetch_set(c: &mut PgConnection, id: &str, company_id: &str) -> Result<SetFacts, Error> {
    let row = sqlx::query(
        "SELECT target_type,target_id,component_kind,component_ref,purpose_key,state,\
         expected_target_version,required_count FROM attachment_sets \
         WHERE id=$1 AND company_id=$2",
    )
    .bind(id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| -> Error {
        BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_SET_NOT_FOUND",
            "Attachment set not found.",
        )
        .into()
    })?;
    Ok(SetFacts {
        target_type: row.try_get("target_type")?,
        target_id: row.try_get("target_id")?,
        component_kind: row.try_get("component_kind")?,
        component_ref: row.try_get("component_ref")?,
        purpose_key: row.try_get("purpose_key")?,
        state: row.try_get("state")?,
        expected_target_version: row.try_get("expected_target_version")?,
        required_count: row.try_get("required_count")?,
    })
}

/// Retained `RD_FILES_DRAFT_LINK_ROWS`: draft links of the set in
/// creation order with their source facts.
async fn fetch_links(
    c: &mut PgConnection,
    set_id: &str,
    company_id: &str,
) -> Result<Vec<LinkFacts>, Error> {
    let rows = sqlx::query(
        "SELECT l.id link_id,l.attachment_id,a.checksum_sha256,a.media_type,a.bytes,\
         a.source_state FROM attachment_links l \
         JOIN attachment_sets s ON s.id=l.set_id \
         LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id \
         WHERE l.set_id=$1 AND s.company_id=$2 AND l.state='draft' \
         ORDER BY l.created_at,l.id",
    )
    .bind(set_id)
    .bind(company_id)
    .fetch_all(&mut *c)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(LinkFacts {
                link_id: row.try_get("link_id")?,
                attachment_id: row.try_get("attachment_id")?,
                checksum_sha256: row.try_get("checksum_sha256")?,
                media_type: row.try_get("media_type")?,
                bytes: row.try_get("bytes")?,
                source_state: row.try_get("source_state")?,
            })
        })
        .collect()
}

/// RFQ descriptor facts re-derived from the RFQ row on this
/// connection, scoped to the actor Company (a row in another
/// Company reads as absent, exactly like the retained descriptor
/// read).
async fn fetch_rfq_facts(
    c: &mut PgConnection,
    target_id: &str,
    company_id: &str,
) -> Result<Option<GenericDescriptorFacts>, Error> {
    let row = sqlx::query(
        "SELECT company_id,branch_id,department_id,version FROM procurement_rfqs \
         WHERE id=$1 AND company_id=$2",
    )
    .bind(target_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    row.map(|row| {
        Ok(GenericDescriptorFacts {
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            version: row.try_get("version")?,
        })
    })
    .transpose()
}

pub struct RfqOwnerFactsSnapshot {
    target_id: String,
    facts: Option<GenericDescriptorFacts>,
}

impl RfqOwnerFactsSnapshot {
    pub fn new(target_id: &str, facts: Option<GenericDescriptorFacts>) -> Self {
        Self {
            target_id: target_id.to_owned(),
            facts,
        }
    }

    fn scoped(
        &self,
        target_type: &str,
        target_id: &str,
        company_id: &str,
    ) -> Option<GenericDescriptorFacts> {
        if target_type != TARGET_TYPE || self.target_id != target_id {
            return None;
        }
        self.facts
            .clone()
            .filter(|fact| fact.company_id == company_id)
    }
}

impl GenericDescriptorFactsPort for RfqOwnerFactsSnapshot {
    fn read_generic_descriptor<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<GenericDescriptorFacts>, BusinessError> {
        Box::pin(async move { Ok(self.scoped(target_type, target_id, company_id)) })
    }
}

enum OwnerFacts {
    OnConnection,
    Snapshot(RfqOwnerFactsSnapshot),
}

/// Retained legacy-writer guard (`erpx_files_assert_legacy_writer`):
/// re-locks the set row and fails closed for native-owned targets.
async fn legacy_writer_guard(c: &mut PgConnection, set_id: &str) -> Result<(), Error> {
    sqlx::query_scalar::<_, bool>("SELECT erpx_files_assert_legacy_writer('set',$1)")
        .bind(set_id)
        .fetch_one(&mut *c)
        .await?;
    Ok(())
}

/// Files `supplier_quotation` RFQ evidence binding on the caller's
/// connection. Holds only the proof-derived actor facts the
/// descriptor authorize needs; the connection arrives per call.
pub struct PgRfqEvidenceBinding {
    actor: GenericDescriptorActor,
    owner: OwnerFacts,
}

impl PgRfqEvidenceBinding {
    pub fn new(actor: GenericDescriptorActor) -> Self {
        Self {
            actor,
            owner: OwnerFacts::OnConnection,
        }
    }

    pub fn new_independent(
        actor: GenericDescriptorActor,
        target_id: &str,
        facts: Option<GenericDescriptorFacts>,
    ) -> Self {
        Self {
            actor,
            owner: OwnerFacts::Snapshot(RfqOwnerFactsSnapshot::new(target_id, facts)),
        }
    }

    async fn rfq_facts(
        &self,
        c: &mut PgConnection,
        target_id: &str,
    ) -> Result<Option<GenericDescriptorFacts>, Error> {
        match &self.owner {
            OwnerFacts::OnConnection => {
                fetch_rfq_facts(c, target_id, &self.actor.company_id).await
            }
            OwnerFacts::Snapshot(snapshot) => {
                snapshot
                    .read_generic_descriptor(c, TARGET_TYPE, target_id, &self.actor.company_id)
                    .await
            }
        }
    }

    fn authorize(&self, row: Option<&GenericDescriptorFacts>) -> Result<(), Error> {
        let kind = target_kind(TARGET_TYPE, PURPOSE_KEY)
            .filter(|kind| *kind == GenericDescriptorTargetKind::ProcurementRfq)
            .expect("procurement_rfq supplier_quotation descriptor kind");
        generic_descriptor_scope(&self.actor, kind, Operation::Bind, row)?;
        Ok(())
    }

    /// Shared prepare read path in retained order. The authorize
    /// decision runs once (same target on every set) at its first
    /// retained position, after that set's row checks.
    async fn prepare_reads(
        &self,
        c: &mut PgConnection,
        binding: &RfqEvidenceBinding,
        ids: &[String],
    ) -> Result<Vec<(SetFacts, Vec<LinkFacts>)>, Error> {
        let mut prepared = Vec::with_capacity(ids.len());
        let mut authorized = false;
        for id in ids {
            let set = fetch_set(c, id, &self.actor.company_id).await?;
            legacy_writer_guard(c, id).await?;
            validate_set_facts(&set, binding)?;
            if !authorized {
                let row = self.rfq_facts(c, &binding.target_id).await?;
                self.authorize(row.as_ref())?;
                authorized = true;
            }
            let links = fetch_links(c, id, &self.actor.company_id).await?;
            validate_link_facts(&set.purpose_key, set.required_count, &links)?;
            prepared.push((set, links));
        }
        Ok(prepared)
    }

    /// Validate and authorize every set before any write; returns
    /// the normalized (deduped) binding.
    pub async fn prepare_evidence_on(
        &self,
        c: &mut PgConnection,
        binding: &RfqEvidenceBinding,
    ) -> Result<RfqEvidenceBinding, Error> {
        let ids = dedupe_set_ids(&binding.attachment_set_ids)?;
        self.prepare_reads(c, binding, &ids).await?;
        Ok(RfqEvidenceBinding {
            target_id: binding.target_id.clone(),
            offer_id: binding.offer_id.clone(),
            expected_version: binding.expected_version,
            command_id: binding.command_id.clone(),
            attachment_set_ids: ids,
        })
    }

    /// Re-assert the set/link guards plus the RFQ target-version
    /// guard at the retained position. Any drift since prepare is
    /// `ATTACHMENT_BINDING_CHANGED`.
    pub async fn stage_evidence_guards_on(
        &self,
        c: &mut PgConnection,
        binding: &RfqEvidenceBinding,
    ) -> Result<(), Error> {
        let ids = dedupe_set_ids(&binding.attachment_set_ids)?;
        self.prepare_reads(c, binding, &ids)
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(_) => changed(),
                other => other,
            })?;
        let row = self.rfq_facts(c, &binding.target_id).await?;
        match row {
            Some(facts) if facts.version == binding.expected_version => Ok(()),
            _ => Err(changed()),
        }
    }

    /// Bind links/sets and emit the `set.bound` manifest events at
    /// the retained position after the offer lines. Link updates
    /// keep the retained `state = 'draft'` predicate (SR_058); any
    /// row-count drift is `ATTACHMENT_BINDING_CHANGED`.
    pub async fn stage_evidence_steps_on(
        &self,
        c: &mut PgConnection,
        binding: &RfqEvidenceBinding,
    ) -> Result<(), Error> {
        let ids = dedupe_set_ids(&binding.attachment_set_ids)?;
        let now: i64 =
            sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp())*1000)::bigint")
                .fetch_one(&mut *c)
                .await?;
        let mut cumulative: Vec<RfqEvidenceManifestItem> = Vec::new();
        for set_id in &ids {
            let links = fetch_links(c, set_id, &self.actor.company_id).await?;
            for link in &links {
                let item = RfqEvidenceManifestItem {
                    link_id: link.link_id.clone(),
                    source_id: link.attachment_id.clone().ok_or_else(changed)?,
                    purpose_key: PURPOSE_KEY.into(),
                    checksum_sha256: link.checksum_sha256.clone().ok_or_else(changed)?,
                    media_type: link.media_type.clone().ok_or_else(changed)?,
                    bytes: link.bytes.ok_or_else(changed)?,
                };
                let updated = sqlx::query(
                    "UPDATE attachment_links l SET state='bound',bound_at=$1,\
                     binding_type=$2,binding_id=$3 FROM attachment_sets s \
                     WHERE l.id=$4 AND l.set_id=s.id AND s.company_id=$5 \
                     AND l.state='draft'",
                )
                .bind(now)
                .bind(BINDING_TYPE)
                .bind(&binding.offer_id)
                .bind(&link.link_id)
                .bind(&self.actor.company_id)
                .execute(&mut *c)
                .await?
                .rows_affected();
                if updated != 1 {
                    return Err(changed());
                }
                cumulative.push(item);
            }
            let updated = sqlx::query(
                "UPDATE attachment_sets SET state='bound',bound_at=$1,\
                 bound_command_id=$2,updated_at=$3 \
                 WHERE id=$4 AND company_id=$5 AND state='draft'",
            )
            .bind(now)
            .bind(&binding.command_id)
            .bind(now)
            .bind(set_id)
            .bind(&self.actor.company_id)
            .execute(&mut *c)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            let hash = hex::encode(Sha256::digest(
                format!("{}\0{}", binding.command_id, set_id).as_bytes(),
            ));
            let event_id = format!("attachment-bind-{}", &hash[..32]);
            let manifest = serde_json::to_string(&cumulative).map_err(|_| changed())?;
            let binding_id = serde_json::to_string(&binding.offer_id).map_err(|_| changed())?;
            let details = format!(
                "{{\"bindingType\":\"{BINDING_TYPE}\",\"bindingId\":{binding_id},\"manifest\":{manifest}}}"
            )
            .replace('<', "\\u003c");
            sqlx::query(
                "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,\
                 details_json,created_at) VALUES($1,$2,$3,$4,'set.bound',$5,$6)",
            )
            .bind(event_id)
            .bind(&self.actor.company_id)
            .bind(set_id)
            .bind(&self.actor.user_id)
            .bind(details)
            .bind(now)
            .execute(&mut *c)
            .await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection as _;

    fn code(error: &Error) -> String {
        match error {
            PgTransactionError::Business(business) => business.code.to_string(),
            PgTransactionError::Persistence(persistence) => format!("{persistence:?}"),
        }
    }

    fn binding(ids: &[&str]) -> RfqEvidenceBinding {
        RfqEvidenceBinding {
            target_id: "rfq-1".into(),
            offer_id: "offer-1".into(),
            expected_version: 3,
            command_id: "command-1".into(),
            attachment_set_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    fn set() -> SetFacts {
        SetFacts {
            target_type: TARGET_TYPE.into(),
            target_id: "rfq-1".into(),
            component_kind: COMPONENT_KIND.into(),
            component_ref: Some(COMPONENT_REF.into()),
            purpose_key: PURPOSE_KEY.into(),
            state: "draft".into(),
            expected_target_version: 3,
            required_count: 1,
        }
    }

    fn link(state: &str) -> LinkFacts {
        LinkFacts {
            link_id: "link-1".into(),
            attachment_id: Some("attachment-1".into()),
            checksum_sha256: Some("aa".into()),
            media_type: Some("application/pdf".into()),
            bytes: Some(12),
            source_state: Some(state.into()),
        }
    }

    fn actor(permissions: &[&str]) -> GenericDescriptorActor {
        GenericDescriptorActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    fn facts(branch: &str) -> GenericDescriptorFacts {
        GenericDescriptorFacts {
            company_id: "company-1".into(),
            branch_id: Some(branch.into()),
            department_id: None,
            version: 3,
        }
    }

    #[test]
    fn dedupe_enforces_one_to_twenty_closed_selection() {
        assert_eq!(
            code(&dedupe_set_ids(&[]).unwrap_err()),
            "ATTACHMENT_SETS_REQUIRED"
        );
        let twenty_one: Vec<String> = (0..21).map(|n| format!("set-{n}")).collect();
        assert_eq!(
            code(&dedupe_set_ids(&twenty_one).unwrap_err()),
            "ATTACHMENT_SETS_REQUIRED"
        );
        let duplicated: Vec<String> = (0..21).map(|n| format!("set-{}", n % 20)).collect();
        assert_eq!(dedupe_set_ids(&duplicated).unwrap().len(), 20);
        // Order is preserved after dedupe.
        assert_eq!(
            dedupe_set_ids(&["b".into(), "a".into(), "b".into()]).unwrap(),
            ["b", "a"]
        );
    }

    #[test]
    fn set_checks_cover_target_context_state_and_version() {
        let b = binding(&["set-1"]);
        validate_set_facts(&set(), &b).unwrap();

        let mut wrong = set();
        wrong.target_type = "purchase_order".into();
        assert_eq!(
            code(&validate_set_facts(&wrong, &b).unwrap_err()),
            "ATTACHMENT_SET_TARGET"
        );
        let mut wrong = set();
        wrong.target_id = "rfq-2".into();
        assert_eq!(
            code(&validate_set_facts(&wrong, &b).unwrap_err()),
            "ATTACHMENT_SET_TARGET"
        );

        for mutate in [
            |s: &mut SetFacts| s.purpose_key = "other".into(),
            |s: &mut SetFacts| s.component_kind = "record".into(),
            |s: &mut SetFacts| s.component_ref = Some("other".into()),
            |s: &mut SetFacts| s.component_ref = None,
        ] {
            let mut wrong = set();
            mutate(&mut wrong);
            assert_eq!(
                code(&validate_set_facts(&wrong, &b).unwrap_err()),
                "ATTACHMENT_BINDING_CONTEXT"
            );
        }
        // component_ref comparison trims both sides (retained).
        let mut padded = set();
        padded.component_ref = Some(" supplier-offer ".into());
        validate_set_facts(&padded, &b).unwrap();

        let mut bound = set();
        bound.state = "bound".into();
        assert_eq!(
            code(&validate_set_facts(&bound, &b).unwrap_err()),
            "ATTACHMENT_SET_LOCKED"
        );

        let mut stale = set();
        stale.expected_target_version = 2;
        assert_eq!(
            code(&validate_set_facts(&stale, &b).unwrap_err()),
            "ATTACHMENT_SET_STALE"
        );
    }

    #[test]
    fn link_checks_cover_empty_scan_and_required_count() {
        assert_eq!(
            code(&validate_link_facts(PURPOSE_KEY, 1, &[]).unwrap_err()),
            "ATTACHMENT_SET_EMPTY"
        );
        assert_eq!(
            code(&validate_link_facts(PURPOSE_KEY, 1, &[link("scanning")]).unwrap_err()),
            "ATTACHMENT_SCAN_PENDING"
        );
        let mut orphan = link("available");
        orphan.attachment_id = None;
        assert_eq!(
            code(&validate_link_facts(PURPOSE_KEY, 1, &[orphan]).unwrap_err()),
            "ATTACHMENT_SCAN_PENDING"
        );
        assert_eq!(
            code(&validate_link_facts(PURPOSE_KEY, 2, &[link("available")]).unwrap_err()),
            "ATTACHMENT_REQUIRED"
        );
        validate_link_facts(PURPOSE_KEY, 1, &[link("available")]).unwrap();
    }

    #[test]
    fn authorize_requires_purchase_permission_and_scope() {
        let port = PgRfqEvidenceBinding::new(actor(&["commerce.read"]));
        assert_eq!(
            code(&port.authorize(Some(&facts("branch-1"))).unwrap_err()),
            "ATTACHMENT_FORBIDDEN"
        );
        let port = PgRfqEvidenceBinding::new(actor(&["commerce.purchase"]));
        // RFQ row in another Company reads as absent (scoped read).
        assert_eq!(
            code(&port.authorize(None).unwrap_err()),
            "ATTACHMENT_TARGET_NOT_FOUND"
        );
        assert_eq!(
            code(&port.authorize(Some(&facts("branch-2"))).unwrap_err()),
            "ATTACHMENT_SCOPE_FORBIDDEN"
        );
        port.authorize(Some(&facts("branch-1"))).unwrap();
    }

    #[test]
    fn independent_snapshot_is_target_and_company_scoped_and_fail_closed() {
        let port = PgRfqEvidenceBinding::new_independent(
            actor(&["commerce.purchase"]),
            "rfq-1",
            Some(facts("branch-1")),
        );
        let snapshot = RfqOwnerFactsSnapshot::new("rfq-1", Some(facts("branch-1")));
        let own = snapshot.scoped(TARGET_TYPE, "rfq-1", "company-1");
        port.authorize(own.as_ref()).unwrap();
        assert_eq!(snapshot.scoped(TARGET_TYPE, "rfq-2", "company-1"), None);
        assert_eq!(
            snapshot.scoped("purchase_order", "rfq-1", "company-1"),
            None
        );
        assert_eq!(snapshot.scoped(TARGET_TYPE, "rfq-1", "company-2"), None);
        let mut foreign = facts("branch-1");
        foreign.company_id = "company-2".into();
        let foreign_snapshot = RfqOwnerFactsSnapshot::new("rfq-1", Some(foreign));
        let scoped = foreign_snapshot.scoped(TARGET_TYPE, "rfq-1", "company-1");
        assert_eq!(
            code(&port.authorize(scoped.as_ref()).unwrap_err()),
            "ATTACHMENT_TARGET_NOT_FOUND"
        );
        let absent_snapshot = RfqOwnerFactsSnapshot::new("rfq-1", None);
        let absent = absent_snapshot.scoped(TARGET_TYPE, "rfq-1", "company-1");
        assert_eq!(
            code(&port.authorize(absent.as_ref()).unwrap_err()),
            "ATTACHMENT_TARGET_NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn rfq_evidence_binds_on_the_caller_connection_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut c = pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(
                "CREATE TABLE procurement_rfqs(id text primary key,company_id text NOT NULL,\
                 branch_id text,department_id text,version bigint NOT NULL); \
                 CREATE TABLE attachment_sets(id text primary key,company_id text NOT NULL,\
                 target_type text NOT NULL,target_id text NOT NULL,component_kind text NOT NULL,\
                 component_ref text,purpose_key text NOT NULL,state text NOT NULL,\
                 expected_target_version bigint NOT NULL,policy_version bigint NOT NULL,\
                 required_count bigint NOT NULL,bound_at bigint,bound_command_id text,\
                 updated_at bigint NOT NULL); \
                 CREATE TABLE attachment_links(id text primary key,set_id text NOT NULL,\
                 attachment_id text,state text NOT NULL,created_at bigint NOT NULL,\
                 bound_at bigint,binding_type text,binding_id text); \
                 CREATE TABLE attachments(id text primary key,company_id text NOT NULL,\
                 source_state text,checksum_sha256 text,media_type text,bytes bigint); \
                 CREATE TABLE attachment_events(id text primary key,company_id text NOT NULL,\
                 set_id text NOT NULL,actor_id text,action text NOT NULL,\
                 details_json text NOT NULL,created_at bigint NOT NULL); \
                 CREATE FUNCTION erpx_files_assert_legacy_writer(text,text) RETURNS boolean \
                 LANGUAGE sql AS $$SELECT true$$; \
                 INSERT INTO procurement_rfqs VALUES('rfq-1','company-1','branch-1',NULL,3); \
                 INSERT INTO attachment_sets VALUES('set-1','company-1','procurement_rfq',\
                 'rfq-1','action','supplier-offer','supplier_quotation','draft',3,1,1,NULL,NULL,1); \
                 INSERT INTO attachments VALUES('att-1','company-1','available','aa',\
                 'application/pdf',12); \
                 INSERT INTO attachment_links(id,set_id,attachment_id,state,created_at) \
                 VALUES('link-1','set-1','att-1','draft',1)",
            )
            .execute(&mut *c)
            .await
            .unwrap();

            let port = PgRfqEvidenceBinding::new(actor(&["commerce.purchase"]));
            let mut tx = c
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            // Stale prepared version refuses before any write.
            let mut stale = binding(&["set-1"]);
            stale.expected_version = 2;
            assert_eq!(
                code(&port.prepare_evidence_on(&mut tx, &stale).await.unwrap_err()),
                "ATTACHMENT_SET_STALE"
            );
            let prepared = port
                .prepare_evidence_on(&mut tx, &binding(&["set-1", "set-1"]))
                .await
                .unwrap();
            assert_eq!(prepared.attachment_set_ids, ["set-1"]);
            port.stage_evidence_guards_on(&mut tx, &prepared)
                .await
                .unwrap();
            port.stage_evidence_steps_on(&mut tx, &prepared)
                .await
                .unwrap();
            let state: String =
                sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id='set-1'")
                    .fetch_one(&mut *tx)
                    .await
                    .unwrap();
            assert_eq!(state, "bound");
            let binding_row: (String, String, String) = sqlx::query_as(
                "SELECT state,binding_type,binding_id FROM attachment_links WHERE id='link-1'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                binding_row,
                (
                    "bound".into(),
                    "procurement_rfq_offer".into(),
                    "offer-1".into()
                )
            );
            let event: (String, String) = sqlx::query_as(
                "SELECT action,details_json FROM attachment_events WHERE set_id='set-1'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(event.0, "set.bound");
            assert!(
                event
                    .1
                    .contains("\"bindingType\":\"procurement_rfq_offer\"")
            );
            assert!(event.1.contains("\"linkId\":\"link-1\""));
            tx.rollback().await.unwrap();
            let count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM attachment_sets WHERE state='bound'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(count, 0);
        })
        .await;
    }

    #[tokio::test]
    async fn rfq_evidence_binds_from_owner_snapshot_without_rfq_table() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut c = pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(
                "CREATE TABLE attachment_sets(id text primary key,company_id text NOT NULL,\
                 target_type text NOT NULL,target_id text NOT NULL,component_kind text NOT NULL,\
                 component_ref text,purpose_key text NOT NULL,state text NOT NULL,\
                 expected_target_version bigint NOT NULL,policy_version bigint NOT NULL,\
                 required_count bigint NOT NULL,bound_at bigint,bound_command_id text,\
                 updated_at bigint NOT NULL); \
                 CREATE TABLE attachment_links(id text primary key,set_id text NOT NULL,\
                 attachment_id text,state text NOT NULL,created_at bigint NOT NULL,\
                 bound_at bigint,binding_type text,binding_id text); \
                 CREATE TABLE attachments(id text primary key,company_id text NOT NULL,\
                 source_state text,checksum_sha256 text,media_type text,bytes bigint); \
                 CREATE TABLE attachment_events(id text primary key,company_id text NOT NULL,\
                 set_id text NOT NULL,actor_id text,action text NOT NULL,\
                 details_json text NOT NULL,created_at bigint NOT NULL); \
                 CREATE FUNCTION erpx_files_assert_legacy_writer(text,text) RETURNS boolean \
                 LANGUAGE sql AS $$SELECT true$$; \
                 INSERT INTO attachment_sets VALUES('set-1','company-1','procurement_rfq',\
                 'rfq-1','action','supplier-offer','supplier_quotation','draft',3,1,1,NULL,NULL,1); \
                 INSERT INTO attachments VALUES('att-1','company-1','available','aa',\
                 'application/pdf',12); \
                 INSERT INTO attachment_links(id,set_id,attachment_id,state,created_at) \
                 VALUES('link-1','set-1','att-1','draft',1)",
            )
            .execute(&mut *c)
            .await
            .unwrap();

            let mut tx = c
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let missing = PgRfqEvidenceBinding::new_independent(
                actor(&["commerce.purchase"]),
                "rfq-1",
                None,
            );
            assert_eq!(
                code(&missing.prepare_evidence_on(&mut tx, &binding(&["set-1"])).await.unwrap_err()),
                "ATTACHMENT_TARGET_NOT_FOUND"
            );
            let mut foreign = facts("branch-1");
            foreign.company_id = "company-2".into();
            let foreign_port = PgRfqEvidenceBinding::new_independent(
                actor(&["commerce.purchase"]),
                "rfq-1",
                Some(foreign),
            );
            assert_eq!(
                code(&foreign_port.prepare_evidence_on(&mut tx, &binding(&["set-1"])).await.unwrap_err()),
                "ATTACHMENT_TARGET_NOT_FOUND"
            );
            let port = PgRfqEvidenceBinding::new_independent(
                actor(&["commerce.purchase"]),
                "rfq-1",
                Some(facts("branch-1")),
            );
            let prepared = port
                .prepare_evidence_on(&mut tx, &binding(&["set-1"]))
                .await
                .unwrap();
            let mut stale = facts("branch-1");
            stale.version = 2;
            let stale_port = PgRfqEvidenceBinding::new_independent(
                actor(&["commerce.purchase"]),
                "rfq-1",
                Some(stale),
            );
            assert_eq!(
                code(&stale_port.stage_evidence_guards_on(&mut tx, &prepared).await.unwrap_err()),
                "ATTACHMENT_BINDING_CHANGED"
            );
            port.stage_evidence_guards_on(&mut tx, &prepared)
                .await
                .unwrap();
            port.stage_evidence_steps_on(&mut tx, &prepared)
                .await
                .unwrap();
            let state: String =
                sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id='set-1'")
                    .fetch_one(&mut *tx)
                    .await
                    .unwrap();
            assert_eq!(state, "bound");
            tx.rollback().await.unwrap();
            let count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM attachment_sets WHERE state='bound'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(count, 0);
        })
        .await;
    }
}
