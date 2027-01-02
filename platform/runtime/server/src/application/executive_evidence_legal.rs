//! Orchestration for Executive evidence Wave-1 F2 Legal search/read.
//!
//! Mirrors retained `searchLegalEvidence`/`readLegalEvidence`
//! (`application/executive/evidence.ts:896-955`) sequencing exactly:
//! parse, `requireLegalEvidence` gate (`:888-895`: `currentAuthority`,
//! `legal.read`, catalog `available`), decoded cursor, facts call,
//! `limit`+1 slicing, fields, `queryHash`, `currentAuthority` recheck,
//! audit, `currentAuthority` recheck, projection. Composition supplies
//! every port; the fail-closed stubs below keep unwired builds closed
//! with `EXECUTIVE_EVIDENCE_UNAVAILABLE` until the lead wires real ports.
use crate::domain::executive_evidence::unavailable;
use crate::domain::executive_evidence_legal::{
    HOLDS_METRIC, LEGAL_PROVIDER_ID, LegalEvidenceCursor, LegalEvidenceFilters, LegalEvidenceRow,
    LegalEvidenceSearchInput, OBLIGATIONS_METRIC, decode_cursor, encode_cursor, forbidden,
    is_legal_metric, legal_fields, legal_href, not_found, query_hash, read_hash_input,
    search_hash_input,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type LegalEvidenceFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained gate permission (`evidence.ts:890`).
pub const LEGAL_READ_PERMISSION: &str = "legal.read";

/// Acting WorkContext subset this layer consumes. Composition resolves it
/// from the verified session; the facts port maps it to owner visibility.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalEvidenceActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
    pub permissions: Vec<String>,
}

impl LegalEvidenceActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }
}

/// One `metricCatalogFor` item (`evidence.ts:873-874` checks
/// `item.id === metric && item.available`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalCatalogItem {
    pub id: String,
    pub available: bool,
}

/// `ports.currentAuthority(actor)` (`evidence.ts:836,889,909,914,948,953`).
/// Composition-owed: re-validates the acting authority or fails.
pub trait LegalEvidenceAuthority: Send + Sync {
    fn current_authority<'a>(
        &'a self,
        actor: &'a LegalEvidenceActor,
    ) -> LegalEvidenceFuture<'a, ()>;
}

/// `ports.metricCatalogFor(actor)` (`evidence.ts:837,892`).
/// Composition-owed (exists in `platform/composition/src/executive_reports.rs`).
pub trait LegalEvidenceCatalog: Send + Sync {
    fn metric_catalog<'a>(
        &'a self,
        actor: &'a LegalEvidenceActor,
    ) -> LegalEvidenceFuture<'a, Vec<LegalCatalogItem>>;
}

/// `factsSearchLegalEvidence`/`factsReadLegalEvidence` (`evidence.ts:61-78`):
/// the native Legal read kinds behind the retained owner adapter
/// (`modules/legal/.../executive-main-evidence-sources.ts:89-128`).
pub trait LegalEvidenceFacts: Send + Sync {
    fn search<'a>(
        &'a self,
        actor: &'a LegalEvidenceActor,
        is_obligation: bool,
        cursor: Option<&'a LegalEvidenceCursor>,
        input: &'a LegalEvidenceSearchInput,
    ) -> LegalEvidenceFuture<'a, Vec<LegalEvidenceRow>>;

    fn read<'a>(
        &'a self,
        actor: &'a LegalEvidenceActor,
        is_obligation: bool,
        record_id: &'a str,
    ) -> LegalEvidenceFuture<'a, Option<LegalEvidenceRow>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalAuditAction {
    Search,
    Open,
}

impl LegalAuditAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Open => "open",
        }
    }
}

/// One retained `factsAudit` row (`evidence.ts:57-60`); `None` is the
/// retained `null` version (hold point-read first row).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalAuditRow {
    pub id: String,
    pub version: Option<i64>,
}

/// `factsAudit` (`evidence.ts:57`, audit helper `:878-887`). Composition
/// supplies it over the existing native audit port
/// (`domain/executive_access.rs`, `adapters/executive_access.rs`).
pub trait LegalEvidenceAudit: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn audit<'a>(
        &'a self,
        actor: &'a LegalEvidenceActor,
        provider: &'static str,
        metric: &'a str,
        action: LegalAuditAction,
        fields: &'a [&'static str],
        query_hash: &'a str,
        now: i64,
        rows: &'a [LegalAuditRow],
    ) -> LegalEvidenceFuture<'a, ()>;
}

/// Retained `ExecutiveEvidencePorts` slice F2 consumes (`evidence.ts:832-837`):
/// repository facts/audit, clock, `currentAuthority`, `metricCatalogFor`.
/// The digest is computed directly (pure `sha256` hex, no port).
pub struct LegalEvidencePorts<'a> {
    pub authority: &'a dyn LegalEvidenceAuthority,
    pub catalog: &'a dyn LegalEvidenceCatalog,
    pub facts: &'a dyn LegalEvidenceFacts,
    pub audit: &'a dyn LegalEvidenceAudit,
    pub clock: &'a (dyn Fn() -> i64 + Send + Sync),
}

/// Fail-closed stub: composition has not wired `currentAuthority` yet.
pub struct FailClosedLegalAuthority;
impl LegalEvidenceAuthority for FailClosedLegalAuthority {
    fn current_authority<'a>(
        &'a self,
        _actor: &'a LegalEvidenceActor,
    ) -> LegalEvidenceFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed stub: composition has not wired the metric catalog yet.
pub struct FailClosedLegalCatalog;
impl LegalEvidenceCatalog for FailClosedLegalCatalog {
    fn metric_catalog<'a>(
        &'a self,
        _actor: &'a LegalEvidenceActor,
    ) -> LegalEvidenceFuture<'a, Vec<LegalCatalogItem>> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed stub: composition has not wired the Legal facts reads yet.
pub struct FailClosedLegalFacts;
impl LegalEvidenceFacts for FailClosedLegalFacts {
    fn search<'a>(
        &'a self,
        _actor: &'a LegalEvidenceActor,
        _is_obligation: bool,
        _cursor: Option<&'a LegalEvidenceCursor>,
        _input: &'a LegalEvidenceSearchInput,
    ) -> LegalEvidenceFuture<'a, Vec<LegalEvidenceRow>> {
        Box::pin(async { Err(unavailable()) })
    }

    fn read<'a>(
        &'a self,
        _actor: &'a LegalEvidenceActor,
        _is_obligation: bool,
        _record_id: &'a str,
    ) -> LegalEvidenceFuture<'a, Option<LegalEvidenceRow>> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed stub: composition has not wired the audit write yet.
pub struct FailClosedLegalAudit;
impl LegalEvidenceAudit for FailClosedLegalAudit {
    fn audit<'a>(
        &'a self,
        _actor: &'a LegalEvidenceActor,
        _provider: &'static str,
        _metric: &'a str,
        _action: LegalAuditAction,
        _fields: &'a [&'static str],
        _query_hash: &'a str,
        _now: i64,
        _rows: &'a [LegalAuditRow],
    ) -> LegalEvidenceFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }
}

static FAIL_CLOSED_AUTHORITY: FailClosedLegalAuthority = FailClosedLegalAuthority;
static FAIL_CLOSED_CATALOG: FailClosedLegalCatalog = FailClosedLegalCatalog;
static FAIL_CLOSED_FACTS: FailClosedLegalFacts = FailClosedLegalFacts;
static FAIL_CLOSED_AUDIT: FailClosedLegalAudit = FailClosedLegalAudit;

/// Ports with every composition-owed port fail-closed. The lead replaces
/// each stub with the real composition supply (see lane report wiring).
pub fn fail_closed_ports<'a>(clock: &'a (dyn Fn() -> i64 + Send + Sync)) -> LegalEvidencePorts<'a> {
    LegalEvidencePorts {
        authority: &FAIL_CLOSED_AUTHORITY,
        catalog: &FAIL_CLOSED_CATALOG,
        facts: &FAIL_CLOSED_FACTS,
        audit: &FAIL_CLOSED_AUDIT,
        clock,
    }
}

/// Retained search projection item (`evidence.ts:919-928`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LegalEvidenceItem {
    pub id: String,
    pub label: String,
    pub summary: String,
    pub status: String,
    pub version: i64,
    pub href: String,
}

/// Retained search return (`evidence.ts:915-932`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalEvidenceSearch {
    pub provider: &'static str,
    pub metric: &'static str,
    pub fields: Vec<&'static str>,
    pub items: Vec<LegalEvidenceItem>,
    pub has_more: bool,
    pub next_cursor: Option<String>,
    pub query_hash: String,
}

/// Retained point-read record (`evidence.ts:941-942`), key order preserved.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum LegalEvidenceRecord {
    Obligation {
        id: String,
        item_id: String,
        title: String,
        category: String,
        due_date: Option<String>,
        status: String,
        version: i64,
        item_title: String,
        item_kind: String,
        item_version: i64,
        href: String,
    },
    Hold {
        id: String,
        item_id: String,
        status: String,
        created_at: i64,
        item_title: String,
        item_kind: String,
        item_version: i64,
        href: String,
    },
}

/// Retained read return (`evidence.ts:954`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalEvidenceRead {
    pub provider: &'static str,
    pub metric: &'static str,
    pub fields: Vec<&'static str>,
    pub record: LegalEvidenceRecord,
    pub query_hash: String,
}

/// Retained `requireLegalEvidence` (`evidence.ts:888-895`). No module gate
/// and no branch/department restriction apply to Legal (unlike finance).
async fn require_legal(
    actor: &LegalEvidenceActor,
    metric: &str,
    ports: &LegalEvidencePorts<'_>,
) -> Result<(), BusinessError> {
    ports.authority.current_authority(actor).await?;
    if !actor.has_permission(LEGAL_READ_PERMISSION) {
        return Err(forbidden());
    }
    let catalog = ports.catalog.metric_catalog(actor).await?;
    if !catalog
        .iter()
        .any(|item| item.id == metric && item.available)
    {
        return Err(forbidden());
    }
    Ok(())
}

/// Retained `audit` helper (`evidence.ts:878-887`): an empty search writes
/// no audit rows; any other empty row set audits one blank placeholder row.
async fn audit(
    actor: &LegalEvidenceActor,
    metric: &str,
    action: LegalAuditAction,
    rows: Vec<LegalAuditRow>,
    fields: &[&'static str],
    hash: &str,
    ports: &LegalEvidencePorts<'_>,
) -> Result<(), BusinessError> {
    if rows.is_empty() && action == LegalAuditAction::Search {
        return Ok(());
    }
    let now = (ports.clock)();
    let rows = if rows.is_empty() {
        vec![LegalAuditRow {
            id: String::new(),
            version: Some(0),
        }]
    } else {
        rows
    };
    ports
        .audit
        .audit(
            actor,
            LEGAL_PROVIDER_ID,
            metric,
            action,
            fields,
            hash,
            now,
            &rows,
        )
        .await
}

fn item_projection(row: &LegalEvidenceRow) -> LegalEvidenceItem {
    match row {
        LegalEvidenceRow::Obligation(row) => LegalEvidenceItem {
            id: row.id.clone(),
            label: row.title.clone(),
            summary: format!(
                "{} · {}{} · {}: {}",
                row.category,
                row.state,
                row.due_date
                    .as_ref()
                    .map(|due| format!(" · Due {due}"))
                    .unwrap_or_default(),
                row.item_kind,
                row.item_title,
            ),
            status: row.state.clone(),
            version: row.version,
            href: legal_href(&row.item_id),
        },
        LegalEvidenceRow::Hold(row) => LegalEvidenceItem {
            id: row.id.clone(),
            label: row.item_title.clone(),
            summary: format!(
                "Legal hold · {} · {}: {}",
                row.state, row.item_kind, row.item_title
            ),
            status: row.state.clone(),
            version: row.item_version,
            href: legal_href(&row.item_id),
        },
    }
}

fn record_projection(row: &LegalEvidenceRow) -> LegalEvidenceRecord {
    match row {
        LegalEvidenceRow::Obligation(row) => LegalEvidenceRecord::Obligation {
            id: row.id.clone(),
            item_id: row.item_id.clone(),
            title: row.title.clone(),
            category: row.category.clone(),
            due_date: row.due_date.clone(),
            status: row.state.clone(),
            version: row.version,
            item_title: row.item_title.clone(),
            item_kind: row.item_kind.clone(),
            item_version: row.item_version,
            href: legal_href(&row.item_id),
        },
        LegalEvidenceRow::Hold(row) => LegalEvidenceRecord::Hold {
            id: row.id.clone(),
            item_id: row.item_id.clone(),
            status: row.state.clone(),
            created_at: row.created_at,
            item_title: row.item_title.clone(),
            item_kind: row.item_kind.clone(),
            item_version: row.item_version,
            href: legal_href(&row.item_id),
        },
    }
}

/// Retained `searchLegalEvidence` (`evidence.ts:896-933`).
pub async fn search_legal_evidence(
    actor: &LegalEvidenceActor,
    raw: &Value,
    ports: &LegalEvidencePorts<'_>,
) -> Result<LegalEvidenceSearch, BusinessError> {
    let input = LegalEvidenceSearchInput::parse(raw)?;
    require_legal(actor, input.metric, ports).await?;
    let cursor = decode_cursor(input.cursor.as_deref())?;
    let is_obligation = input.metric != HOLDS_METRIC;
    let rows = ports
        .facts
        .search(actor, is_obligation, cursor.as_ref(), &input)
        .await?;
    let has_more = rows.len() as i64 > input.limit;
    let items: Vec<&LegalEvidenceRow> = rows.iter().take(input.limit as usize).collect();
    let fields = legal_fields(is_obligation);
    let hash = query_hash(&search_hash_input(
        input.metric,
        &input.filters,
        &input.query,
        input.cursor.as_deref(),
    ));
    ports.authority.current_authority(actor).await?;
    let mut audit_rows = Vec::new();
    for row in &items {
        if is_obligation {
            audit_rows.push(LegalAuditRow {
                id: row.id().to_owned(),
                version: Some(row.version()),
            });
        }
        audit_rows.push(LegalAuditRow {
            id: row.item_id().to_owned(),
            version: Some(row.item_version()),
        });
    }
    audit(
        actor,
        input.metric,
        LegalAuditAction::Search,
        audit_rows,
        fields,
        &hash,
        ports,
    )
    .await?;
    ports.authority.current_authority(actor).await?;
    let next_cursor = if has_more {
        items.last().map(|row| encode_cursor(row.id()))
    } else {
        None
    };
    Ok(LegalEvidenceSearch {
        provider: LEGAL_PROVIDER_ID,
        metric: input.metric,
        fields: fields.to_vec(),
        items: items.iter().map(|row| item_projection(row)).collect(),
        has_more,
        next_cursor,
        query_hash: hash,
    })
}

/// Retained `readLegalEvidence` (`evidence.ts:934-955`). The retained
/// dispatcher only routes legal metrics here; unknown metrics fail closed.
pub async fn read_legal_evidence(
    actor: &LegalEvidenceActor,
    metric: &str,
    record_id: &str,
    filters: &LegalEvidenceFilters,
    ports: &LegalEvidencePorts<'_>,
) -> Result<LegalEvidenceRead, BusinessError> {
    if !is_legal_metric(metric) {
        return Err(forbidden());
    }
    let is_obligation = metric != HOLDS_METRIC;
    require_legal(actor, metric, ports).await?;
    let row = ports
        .facts
        .read(actor, is_obligation, record_id)
        .await?
        .ok_or_else(not_found)?;
    let record = record_projection(&row);
    let record_version = row.version();
    let fields = legal_fields(is_obligation);
    let hash = query_hash(&read_hash_input(metric, filters, record_id));
    ports.authority.current_authority(actor).await?;
    audit(
        actor,
        metric,
        LegalAuditAction::Open,
        vec![
            LegalAuditRow {
                id: row.id().to_owned(),
                version: is_obligation.then_some(record_version),
            },
            LegalAuditRow {
                id: row.item_id().to_owned(),
                version: Some(row.item_version()),
            },
        ],
        fields,
        &hash,
        ports,
    )
    .await?;
    ports.authority.current_authority(actor).await?;
    Ok(LegalEvidenceRead {
        provider: LEGAL_PROVIDER_ID,
        metric: if is_obligation {
            OBLIGATIONS_METRIC
        } else {
            HOLDS_METRIC
        },
        fields: fields.to_vec(),
        record,
        query_hash: hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::executive_evidence_legal::{
        HOLDS_METRIC as DOMAIN_HOLDS, LegalHoldRow, LegalObligationRow,
        OBLIGATIONS_METRIC as DOMAIN_OBLIGATIONS,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    const NOW: i64 = 1_700_000_000_000;

    fn actor() -> LegalEvidenceActor {
        LegalEvidenceActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            assignment_id: "assignment-1".into(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: vec!["legal.read".into()],
        }
    }

    struct FakeAuthority {
        calls: Arc<Mutex<usize>>,
        fail_on: Option<usize>,
    }
    impl LegalEvidenceAuthority for FakeAuthority {
        fn current_authority<'a>(
            &'a self,
            _actor: &'a LegalEvidenceActor,
        ) -> LegalEvidenceFuture<'a, ()> {
            Box::pin(async move {
                let mut calls = self.calls.lock().unwrap();
                *calls += 1;
                if self.fail_on == Some(*calls) {
                    Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "EXECUTIVE_ACCESS_CHANGED",
                        "Your access changed.",
                    ))
                } else {
                    Ok(())
                }
            })
        }
    }

    struct FakeCatalog {
        items: Vec<LegalCatalogItem>,
    }
    impl LegalEvidenceCatalog for FakeCatalog {
        fn metric_catalog<'a>(
            &'a self,
            _actor: &'a LegalEvidenceActor,
        ) -> LegalEvidenceFuture<'a, Vec<LegalCatalogItem>> {
            Box::pin(async move { Ok(self.items.clone()) })
        }
    }

    struct FakeFacts {
        search_calls: Arc<Mutex<usize>>,
        search_rows: Vec<LegalEvidenceRow>,
        read_row: Option<LegalEvidenceRow>,
        seen_cursors: Arc<Mutex<Vec<Option<String>>>>,
    }
    impl LegalEvidenceFacts for FakeFacts {
        fn search<'a>(
            &'a self,
            _actor: &'a LegalEvidenceActor,
            _is_obligation: bool,
            cursor: Option<&'a LegalEvidenceCursor>,
            _input: &'a LegalEvidenceSearchInput,
        ) -> LegalEvidenceFuture<'a, Vec<LegalEvidenceRow>> {
            Box::pin(async move {
                *self.search_calls.lock().unwrap() += 1;
                self.seen_cursors
                    .lock()
                    .unwrap()
                    .push(cursor.map(|value| value.id.clone()));
                Ok(self.search_rows.clone())
            })
        }

        fn read<'a>(
            &'a self,
            _actor: &'a LegalEvidenceActor,
            _is_obligation: bool,
            _record_id: &'a str,
        ) -> LegalEvidenceFuture<'a, Option<LegalEvidenceRow>> {
            Box::pin(async move { Ok(self.read_row.clone()) })
        }
    }

    #[derive(Clone)]
    struct AuditCall {
        metric: String,
        action: &'static str,
        now: i64,
        rows: Vec<(String, Option<i64>)>,
    }
    struct FakeAudit {
        calls: Arc<Mutex<Vec<AuditCall>>>,
    }
    impl LegalEvidenceAudit for FakeAudit {
        fn audit<'a>(
            &'a self,
            _actor: &'a LegalEvidenceActor,
            _provider: &'static str,
            metric: &'a str,
            action: LegalAuditAction,
            _fields: &'a [&'static str],
            _query_hash: &'a str,
            now: i64,
            rows: &'a [LegalAuditRow],
        ) -> LegalEvidenceFuture<'a, ()> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(AuditCall {
                    metric: metric.to_owned(),
                    action: action.as_str(),
                    now,
                    rows: rows
                        .iter()
                        .map(|row| (row.id.clone(), row.version))
                        .collect(),
                });
                Ok(())
            })
        }
    }

    struct Rig {
        authority_calls: Arc<Mutex<usize>>,
        search_calls: Arc<Mutex<usize>>,
        seen_cursors: Arc<Mutex<Vec<Option<String>>>>,
        audit_calls: Arc<Mutex<Vec<AuditCall>>>,
    }

    fn make_rig(
        authority_fail_on: Option<usize>,
        catalog: Vec<LegalCatalogItem>,
        search_rows: Vec<LegalEvidenceRow>,
        read_row: Option<LegalEvidenceRow>,
    ) -> (Rig, FakeAuthority, FakeCatalog, FakeFacts, FakeAudit) {
        let rig = Rig {
            authority_calls: Arc::new(Mutex::new(0)),
            search_calls: Arc::new(Mutex::new(0)),
            seen_cursors: Arc::new(Mutex::new(Vec::new())),
            audit_calls: Arc::new(Mutex::new(Vec::new())),
        };
        (
            Rig {
                authority_calls: rig.authority_calls.clone(),
                search_calls: rig.search_calls.clone(),
                seen_cursors: rig.seen_cursors.clone(),
                audit_calls: rig.audit_calls.clone(),
            },
            FakeAuthority {
                calls: rig.authority_calls.clone(),
                fail_on: authority_fail_on,
            },
            FakeCatalog { items: catalog },
            FakeFacts {
                search_calls: rig.search_calls.clone(),
                search_rows,
                read_row,
                seen_cursors: rig.seen_cursors.clone(),
            },
            FakeAudit {
                calls: rig.audit_calls.clone(),
            },
        )
    }

    fn make_ports<'a>(
        authority: &'a dyn LegalEvidenceAuthority,
        catalog: &'a dyn LegalEvidenceCatalog,
        facts: &'a dyn LegalEvidenceFacts,
        audit: &'a dyn LegalEvidenceAudit,
    ) -> LegalEvidencePorts<'a> {
        LegalEvidencePorts {
            authority,
            catalog,
            facts,
            audit,
            clock: &|| NOW,
        }
    }

    fn catalog_for(metric: &str) -> Vec<LegalCatalogItem> {
        vec![LegalCatalogItem {
            id: metric.to_owned(),
            available: true,
        }]
    }

    fn obligation(id: &str, version: i64) -> LegalEvidenceRow {
        LegalEvidenceRow::Obligation(LegalObligationRow {
            id: id.into(),
            item_id: format!("item-{id}"),
            title: format!("Obligation {id}"),
            category: "Tax".into(),
            due_date: Some("2026-06-30".into()),
            state: "open".into(),
            version,
            item_title: "Tax item".into(),
            item_kind: "task".into(),
            item_version: 7,
        })
    }

    fn hold(id: &str) -> LegalEvidenceRow {
        LegalEvidenceRow::Hold(LegalHoldRow {
            id: id.into(),
            item_id: format!("item-{id}"),
            state: "active".into(),
            created_at: 42,
            item_title: "Tax item".into(),
            item_kind: "task".into(),
            item_version: 7,
        })
    }

    fn search_raw(metric: &str) -> Value {
        json!({
            "metric": metric,
            "filters": {"from": "2026-01-01", "to": "2026-12-31", "currency": "THB"},
            "query": "",
            "limit": 2,
        })
    }

    #[tokio::test]
    async fn search_obligation_slices_audits_and_projects() {
        let (rig, authority, catalog, facts, audit) = make_rig(
            None,
            catalog_for(DOMAIN_OBLIGATIONS),
            vec![
                obligation("obl-1", 3),
                obligation("obl-2", 4),
                obligation("obl-3", 5),
            ],
            None,
        );
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let result = search_legal_evidence(&actor(), &search_raw(DOMAIN_OBLIGATIONS), &ports)
            .await
            .unwrap();
        assert_eq!(result.provider, "legal-obligations-holds");
        assert_eq!(result.metric, DOMAIN_OBLIGATIONS);
        assert_eq!(result.fields.len(), 8);
        assert_eq!(result.items.len(), 2);
        assert!(result.has_more);
        assert_eq!(
            result.next_cursor.as_deref(),
            Some(encode_cursor("obl-2").as_str())
        );
        assert_eq!(result.items[0].label, "Obligation obl-1");
        assert_eq!(
            result.items[0].summary,
            "Tax · open · Due 2026-06-30 · task: Tax item"
        );
        assert_eq!(result.items[0].version, 3);
        assert_eq!(result.items[0].href, "/legal?record=item-obl-1");
        assert_eq!(
            result.query_hash,
            "5cc7037d8e265d2b0447c51bcddf8971ebf1b4f5b088128dbd64a31f78d22fa8"
        );
        // Gate + pre-audit + post-audit rechecks.
        assert_eq!(*rig.authority_calls.lock().unwrap(), 3);
        let calls = rig.audit_calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].metric, DOMAIN_OBLIGATIONS);
        assert_eq!(calls[0].action, "search");
        assert_eq!(calls[0].now, NOW);
        assert_eq!(
            calls[0].rows,
            vec![
                ("obl-1".to_owned(), Some(3)),
                ("item-obl-1".to_owned(), Some(7)),
                ("obl-2".to_owned(), Some(4)),
                ("item-obl-2".to_owned(), Some(7)),
            ]
        );
    }

    #[tokio::test]
    async fn search_hold_uses_item_rows_only() {
        let (rig, authority, catalog, facts, audit) = make_rig(
            None,
            catalog_for(DOMAIN_HOLDS),
            vec![hold("hold-1"), hold("hold-2")],
            None,
        );
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let result = search_legal_evidence(&actor(), &search_raw(DOMAIN_HOLDS), &ports)
            .await
            .unwrap();
        assert!(!result.has_more);
        assert_eq!(result.next_cursor, None);
        assert_eq!(result.fields.len(), 5);
        assert_eq!(result.items[0].label, "Tax item");
        assert_eq!(
            result.items[0].summary,
            "Legal hold · active · task: Tax item"
        );
        assert_eq!(result.items[0].version, 7);
        let calls = rig.audit_calls.lock().unwrap();
        assert_eq!(
            calls[0].rows,
            vec![
                ("item-hold-1".to_owned(), Some(7)),
                ("item-hold-2".to_owned(), Some(7)),
            ]
        );
    }

    #[tokio::test]
    async fn search_empty_skips_audit() {
        let (rig, authority, catalog, facts, audit) =
            make_rig(None, catalog_for(DOMAIN_OBLIGATIONS), vec![], None);
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let result = search_legal_evidence(&actor(), &search_raw(DOMAIN_OBLIGATIONS), &ports)
            .await
            .unwrap();
        assert!(result.items.is_empty());
        assert!(rig.audit_calls.lock().unwrap().is_empty());
        assert_eq!(*rig.authority_calls.lock().unwrap(), 3);
    }

    #[tokio::test]
    async fn search_permission_and_catalog_gates_block_before_facts() {
        let (rig, authority, catalog, facts, audit) = make_rig(
            None,
            catalog_for(DOMAIN_OBLIGATIONS),
            vec![obligation("obl-1", 1)],
            None,
        );
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let mut denied = actor();
        denied.permissions = vec![];
        let error = search_legal_evidence(&denied, &search_raw(DOMAIN_OBLIGATIONS), &ports)
            .await
            .unwrap_err();
        assert_eq!(error.code, "EVIDENCE_FORBIDDEN");
        assert_eq!(*rig.search_calls.lock().unwrap(), 0);

        let (rig2, authority2, catalog2, facts2, audit2) = make_rig(
            None,
            vec![LegalCatalogItem {
                id: DOMAIN_OBLIGATIONS.into(),
                available: false,
            }],
            vec![obligation("obl-1", 1)],
            None,
        );
        let ports2 = make_ports(&authority2, &catalog2, &facts2, &audit2);
        let error = search_legal_evidence(&actor(), &search_raw(DOMAIN_OBLIGATIONS), &ports2)
            .await
            .unwrap_err();
        assert_eq!(error.code, "EVIDENCE_FORBIDDEN");
        assert_eq!(*rig2.search_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn search_authority_rechecks_wrap_the_audit() {
        // Second authority call (pre-audit) fails: facts ran, audit did not.
        let (rig, authority, catalog, facts, audit) = make_rig(
            Some(2),
            catalog_for(DOMAIN_OBLIGATIONS),
            vec![obligation("obl-1", 1)],
            None,
        );
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let error = search_legal_evidence(&actor(), &search_raw(DOMAIN_OBLIGATIONS), &ports)
            .await
            .unwrap_err();
        assert_eq!(error.code, "EXECUTIVE_ACCESS_CHANGED");
        assert_eq!(*rig.search_calls.lock().unwrap(), 1);
        assert!(rig.audit_calls.lock().unwrap().is_empty());

        // Third authority call (post-audit) fails after the audit wrote.
        let (rig3, authority3, catalog3, facts3, audit3) = make_rig(
            Some(3),
            catalog_for(DOMAIN_OBLIGATIONS),
            vec![obligation("obl-1", 1)],
            None,
        );
        let ports3 = make_ports(&authority3, &catalog3, &facts3, &audit3);
        let error = search_legal_evidence(&actor(), &search_raw(DOMAIN_OBLIGATIONS), &ports3)
            .await
            .unwrap_err();
        assert_eq!(error.code, "EXECUTIVE_ACCESS_CHANGED");
        assert_eq!(rig3.audit_calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn search_invalid_cursor_fails_after_gate() {
        let (rig, authority, catalog, facts, audit) =
            make_rig(None, catalog_for(DOMAIN_OBLIGATIONS), vec![], None);
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let mut raw = search_raw(DOMAIN_OBLIGATIONS);
        raw["cursor"] = json!("!!!");
        let error = search_legal_evidence(&actor(), &raw, &ports)
            .await
            .unwrap_err();
        assert_eq!(error.code, "EVIDENCE_CURSOR_INVALID");
        assert_eq!(*rig.authority_calls.lock().unwrap(), 1);
        assert_eq!(*rig.search_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn search_passes_decoded_cursor_to_facts() {
        let (_rig, authority, catalog, facts, audit) = make_rig(
            None,
            catalog_for(DOMAIN_OBLIGATIONS),
            vec![obligation("obl-9", 1)],
            None,
        );
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let mut raw = search_raw(DOMAIN_OBLIGATIONS);
        raw["cursor"] = json!(encode_cursor("obl-8"));
        search_legal_evidence(&actor(), &raw, &ports).await.unwrap();
        assert_eq!(
            facts.seen_cursors.lock().unwrap().clone(),
            vec![Some("obl-8".to_owned())]
        );
        // The rig clone shares the same Arc; rebuild expectation from facts.
        let (_rig2, authority2, catalog2, facts2, audit2) = make_rig(
            None,
            catalog_for(DOMAIN_OBLIGATIONS),
            vec![obligation("obl-9", 1)],
            None,
        );
        let ports2 = make_ports(&authority2, &catalog2, &facts2, &audit2);
        let mut raw2 = search_raw(DOMAIN_OBLIGATIONS);
        raw2["cursor"] = json!("");
        search_legal_evidence(&actor(), &raw2, &ports2)
            .await
            .unwrap();
        assert_eq!(facts2.seen_cursors.lock().unwrap().clone(), vec![None]);
    }

    #[tokio::test]
    async fn read_obligation_projects_and_audits_open() {
        let (rig, authority, catalog, facts, audit) = make_rig(
            None,
            catalog_for(DOMAIN_OBLIGATIONS),
            vec![],
            Some(obligation("obl-1", 3)),
        );
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let result = read_legal_evidence(
            &actor(),
            DOMAIN_OBLIGATIONS,
            "obl-1",
            &LegalEvidenceFilters::defaults(),
            &ports,
        )
        .await
        .unwrap();
        assert_eq!(result.metric, DOMAIN_OBLIGATIONS);
        assert_eq!(result.fields.len(), 8);
        match &result.record {
            LegalEvidenceRecord::Obligation {
                id,
                title,
                due_date,
                status,
                version,
                href,
                ..
            } => {
                assert_eq!(id, "obl-1");
                assert_eq!(title, "Obligation obl-1");
                assert_eq!(due_date.as_deref(), Some("2026-06-30"));
                assert_eq!(status, "open");
                assert_eq!(*version, 3);
                assert_eq!(href, "/legal?record=item-obl-1");
            }
            other => panic!("unexpected record: {other:?}"),
        }
        assert_eq!(*rig.authority_calls.lock().unwrap(), 3);
        let calls = rig.audit_calls.lock().unwrap();
        assert_eq!(calls[0].action, "open");
        assert_eq!(
            calls[0].rows,
            vec![
                ("obl-1".to_owned(), Some(3)),
                ("item-obl-1".to_owned(), Some(7)),
            ]
        );
    }

    #[tokio::test]
    async fn read_hold_audits_null_first_version() {
        let (rig, authority, catalog, facts, audit) = make_rig(
            None,
            catalog_for(DOMAIN_HOLDS),
            vec![],
            Some(hold("hold-1")),
        );
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let result = read_legal_evidence(
            &actor(),
            DOMAIN_HOLDS,
            "hold-1",
            &LegalEvidenceFilters::defaults(),
            &ports,
        )
        .await
        .unwrap();
        match &result.record {
            LegalEvidenceRecord::Hold {
                created_at,
                item_version,
                ..
            } => {
                assert_eq!(*created_at, 42);
                assert_eq!(*item_version, 7);
            }
            other => panic!("unexpected record: {other:?}"),
        }
        assert_eq!(
            result.query_hash,
            "6823c026b046037c2161d5618a4de08f193e9572dd4cca4c3edd2be5ab8190c2"
        );
        let calls = rig.audit_calls.lock().unwrap();
        assert_eq!(
            calls[0].rows,
            vec![
                ("hold-1".to_owned(), None),
                ("item-hold-1".to_owned(), Some(7))
            ]
        );
    }

    #[tokio::test]
    async fn read_missing_and_unknown_metric_fail_closed() {
        let (rig, authority, catalog, facts, audit) =
            make_rig(None, catalog_for(DOMAIN_OBLIGATIONS), vec![], None);
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let error = read_legal_evidence(
            &actor(),
            DOMAIN_OBLIGATIONS,
            "missing",
            &LegalEvidenceFilters::defaults(),
            &ports,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "EVIDENCE_NOT_FOUND");
        assert!(rig.audit_calls.lock().unwrap().is_empty());

        let error = read_legal_evidence(
            &actor(),
            "receivables",
            "x",
            &LegalEvidenceFilters::defaults(),
            &ports,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "EVIDENCE_FORBIDDEN");
        // Unknown metric fails before any authority call.
        assert_eq!(*rig.authority_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn fail_closed_ports_are_unavailable() {
        let clock = || NOW;
        let ports = fail_closed_ports(&clock);
        let error = search_legal_evidence(&actor(), &search_raw(DOMAIN_OBLIGATIONS), &ports)
            .await
            .unwrap_err();
        assert_eq!(error.code, "EXECUTIVE_EVIDENCE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn outputs_serialize_with_retained_keys() {
        let (rig, authority, catalog, facts, audit) = make_rig(
            None,
            catalog_for(DOMAIN_HOLDS),
            vec![],
            Some(hold("hold-1")),
        );
        let _ = rig;
        let ports = make_ports(&authority, &catalog, &facts, &audit);
        let handle = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let read = handle
            .block_on(read_legal_evidence(
                &actor(),
                DOMAIN_HOLDS,
                "hold-1",
                &LegalEvidenceFilters::defaults(),
                &ports,
            ))
            .unwrap();
        // Direct struct serialization keeps declaration (retained) key order;
        // routing through `Value` would sort keys.
        assert_eq!(
            serde_json::to_string(&read).unwrap(),
            "{\"provider\":\"legal-obligations-holds\",\"metric\":\"active-legal-holds\",\"fields\":[\"state\",\"created_at\",\"legal_item.title\",\"legal_item.kind\",\"legal_item.version\"],\"record\":{\"id\":\"hold-1\",\"item_id\":\"item-hold-1\",\"status\":\"active\",\"created_at\":42,\"item_title\":\"Tax item\",\"item_kind\":\"task\",\"item_version\":7,\"href\":\"/legal?record=item-hold-1\"},\"queryHash\":\"6823c026b046037c2161d5618a4de08f193e9572dd4cca4c3edd2be5ab8190c2\"}"
        );
    }
}
