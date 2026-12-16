//! Native bare-workspace read use case for `GET /pms` (exact path).
//!
//! Mirrors the retained TS `pmsWorkspace` + `loadPms` selection dispatch
//! (`modules/pms/server/src/application/pms.ts`): property resolution,
//! per-view record reads, visibility filtering, readiness and the gated
//! companion sections. PMS tables go through [`PmsWorkspaceRepository`];
//! Organization/Finance/Commerce/People/POS facts arrive through
//! [`PmsWorkspaceCrossOwner`] / [`PmsStaffDirectory`] ports supplied by
//! composition. Front-desk mode is always off on this route. This owner
//! mints no session, scope, entitlement or cross-owner row.
use crate::application::room_board::{PmsBoardEntitlementPort, PmsBoardFuture, PmsStaffDirectory};
use crate::domain::pms_workspace::{
    PmsWorkspaceChoicesKind, PmsWorkspaceListSection, PmsWorkspaceSelection, PmsWorkspaceView,
    choices_gate, gates, ledger_totals, redact_workspace_meta, resolve_list_range, section_kind,
    visible_workspace_records,
};
use crate::domain::room_board::{
    MAX_PROPERTIES, PmsBoardActor, PmsBoardSetup, PmsListMeta, PmsPropertyRow, PmsRecord,
    PmsSnapshot, PmsWorkspace, booking_readiness, default_date, not_found, readiness,
    readiness_from_facts, record_not_found, redact_config, staff, validate_properties,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// One paged list read: related records plus the retained `listMeta` facts.
#[derive(Clone, Debug)]
pub struct PmsOperationsPage {
    pub records: Vec<PmsRecord>,
    pub ids: Vec<String>,
    pub has_next: bool,
    pub from: String,
    pub to: String,
}

/// PMS-table reads for the bare workspace. Each method mirrors one retained
/// TS read port (`read-repository.ts` / `adapters/pms.ts` companion reads)
/// with its exact positional binds; the Pg adapter executes the frozen
/// native statements on the caller's serializable unit.
pub trait PmsWorkspaceRepository: Send {
    type Error: From<BusinessError> + Send;
    fn properties<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsPropertyRow>, Self::Error>;
    fn dashboard<'a>(
        &'a mut self,
        property_id: &'a str,
        business_date: &'a str,
    ) -> PmsBoardFuture<'a, (Vec<PmsRecord>, bool), Self::Error>;
    fn operations<'a>(
        &'a mut self,
        property_id: &'a str,
        business_date: &'a str,
        kind: &'a str,
        status: &'a str,
        q: &'a str,
        from: &'a str,
        to: &'a str,
        page: u32,
        selected_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, PmsOperationsPage, Self::Error>;
    fn section<'a>(
        &'a mut self,
        property_id: &'a str,
        business_date: &'a str,
        section: PmsWorkspaceListSection,
        kind: &'a str,
        status: &'a str,
        q: &'a str,
        building: &'a str,
        floor: &'a str,
        type_id: &'a str,
        from: &'a str,
        to: &'a str,
        page: u32,
        selected_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, PmsOperationsPage, Self::Error>;
    fn choices<'a>(
        &'a mut self,
        property_id: &'a str,
        kind: PmsWorkspaceChoicesKind,
        q: &'a str,
        selected_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error>;
    fn calendar<'a>(
        &'a mut self,
        property_id: &'a str,
        from: &'a str,
        to: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error>;
    fn detail<'a>(
        &'a mut self,
        property_id: &'a str,
        id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error>;
    fn configuration<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error>;
    fn all_records<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error>;
    fn setup_facts<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsBoardSetup, Self::Error>;
    /// PMS documents for the snapshot guest accounts. `None` account ids
    /// mirror the retained complete-payload null membership (all latest
    /// 200); `Some` mirrors the selection JSON id list.
    fn documents<'a>(
        &'a mut self,
        property_id: &'a str,
        account_ids: Option<Vec<String>>,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn transfer_requests<'a>(
        &'a mut self,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn charge_corrections<'a>(
        &'a mut self,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn booking_emails<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn stripe_payments<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn counter_refunds<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn booking_refunds<'a>(
        &'a mut self,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    /// Retained `readPmsRecords` sums: `{due, advance, deposit}` values.
    fn guest_account_sums<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, serde_json::Value, Self::Error>;
}

/// Cross-owner workspace facts. Composition binds each method to the
/// owning crate's public port (Organization nodes, Finance
/// accounts/charts/parties/journal lines/bank evidence, Commerce
/// products/warehouses, POS connections and day-control counts). Rows are
/// forwarded as generic JSON values exactly as the retained TS payload
/// embeds them; this owner computes only the report ledger totals.
pub trait PmsWorkspaceCrossOwner: Send {
    type Error: Send;
    fn branches<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn accounts<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn charts<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn parties<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn products<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn warehouses<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn journal_lines<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn bank_transactions<'a>(
        &'a mut self,
        company_id: &'a str,
        bank_account: &'a str,
        currency: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error>;
    fn stripe_connection<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, bool, Self::Error>;
    fn connect_ready<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, bool, Self::Error>;
    fn booking_email_configured<'a>(&'a mut self) -> PmsBoardFuture<'a, bool, Self::Error>;
    /// Retained `hospitalityDayControls` payload for one business date;
    /// `None` keeps the native `dayControls: null` until composition binds
    /// the POS/Finance counts.
    fn day_controls<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: &'a str,
        property_id: &'a str,
        business_date: &'a str,
    ) -> PmsBoardFuture<'a, Option<serde_json::Value>, Self::Error>;
}

/// Fail-closed cross-owner port: every section empty/absent. Composition
/// replaces this with the bound owner ports before serving live traffic;
/// the mounted board/front-desk payloads already degrade identically.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmptyPmsWorkspaceCrossOwner;

impl PmsWorkspaceCrossOwner for EmptyPmsWorkspaceCrossOwner {
    type Error = BusinessError;
    fn branches<'a>(
        &'a mut self,
        _company_id: &'a str,
        _branch_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn accounts<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn charts<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn parties<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn products<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn warehouses<'a>(
        &'a mut self,
        _company_id: &'a str,
        _branch_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn journal_lines<'a>(
        &'a mut self,
        _property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn bank_transactions<'a>(
        &'a mut self,
        _company_id: &'a str,
        _bank_account: &'a str,
        _currency: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn stripe_connection<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> PmsBoardFuture<'a, bool, Self::Error> {
        Box::pin(async { Ok(false) })
    }
    fn connect_ready<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> PmsBoardFuture<'a, bool, Self::Error> {
        Box::pin(async { Ok(false) })
    }
    fn booking_email_configured<'a>(&'a mut self) -> PmsBoardFuture<'a, bool, Self::Error> {
        Box::pin(async { Ok(false) })
    }
    fn day_controls<'a>(
        &'a mut self,
        _company_id: &'a str,
        _branch_id: &'a str,
        _property_id: &'a str,
        _business_date: &'a str,
    ) -> PmsBoardFuture<'a, Option<serde_json::Value>, Self::Error> {
        Box::pin(async { Ok(None) })
    }
}

/// Workspace reply. The retained dashboard/bank-evidence facts ride on
/// the payload itself (`snapshot.dashboardHasStays`,
/// `transferBankEvidence`), exactly as the TS payload serializes them.
#[derive(Clone, Debug)]
pub struct PmsWorkspaceData {
    pub workspace: PmsWorkspace,
}

fn beta_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PMS_BRANCH_REQUIRED",
        "Select a company or branch area.",
    )
}

/// Bare workspace read (`GET /pms`). `beta` is the retained work-context
/// beta flag composition resolves from the Account authorizer (the board
/// actor carries no beta fact of its own).
#[allow(clippy::too_many_arguments)]
pub async fn pms_workspace<R, X, S, E>(
    actor: &PmsBoardActor,
    beta: bool,
    selection: &PmsWorkspaceSelection,
    repository: &mut R,
    cross_owner: &mut X,
    staff_directory: &mut S,
    entitlement: &mut E,
    now: i64,
) -> Result<PmsWorkspaceData, R::Error>
where
    R: PmsWorkspaceRepository,
    X: PmsWorkspaceCrossOwner,
    S: PmsStaffDirectory,
    E: PmsBoardEntitlementPort,
    R::Error: From<X::Error> + From<S::Error> + From<E::Error>,
{
    actor.require_action("pms.read", now)?;
    if beta {
        return Err(beta_required().into());
    }
    let mut normalized = selection.clone();
    normalized.normalize();
    normalized.validate()?;
    entitlement
        .entitlement(&actor.company_id)
        .await
        .map_err(R::Error::from)?
        .require_history()?;
    let properties = validate_properties(
        actor,
        repository
            .properties(&actor.company_id, actor.branch_id.as_deref())
            .await?,
    )?;
    if properties.len() > MAX_PROPERTIES {
        return Err(crate::domain::pms_workspace::read_invalid().into());
    }
    let selected = match normalized.property_id.as_deref() {
        Some(id) => Some(
            properties
                .iter()
                .find(|row| row.id == id)
                .cloned()
                .ok_or_else(not_found)?,
        ),
        None => properties.first().cloned(),
    };
    let has_property = selected.is_some();
    let gate = gates(actor, &normalized, has_property);

    let mut dashboard_has_stays: Option<bool> = None;
    let mut readiness_checks: Vec<String> = Vec::new();
    let mut snapshot: Option<PmsSnapshot> = None;
    let mut raw_account_ids: Vec<String> = Vec::new();
    let mut raw_property: Option<crate::domain::room_board::PmsProperty> = None;

    if let Some(selected) = &selected {
        if let PmsWorkspaceView::Choices { kind, .. } = &normalized.view {
            choices_gate(actor, *kind)?;
        }
        let mut list_meta: Option<PmsListMeta> = None;
        let raw_records: Vec<PmsRecord> = match &normalized.view {
            PmsWorkspaceView::Complete => repository.all_records(&selected.id).await?,
            PmsWorkspaceView::Dashboard => {
                let (records, has_stays) = repository
                    .dashboard(&selected.id, &selected.business_date)
                    .await?;
                dashboard_has_stays = Some(has_stays);
                records
            }
            PmsWorkspaceView::Setup => repository.configuration(&selected.id).await?,
            PmsWorkspaceView::Report => Vec::new(),
            PmsWorkspaceView::Choices {
                kind,
                q,
                selected_id,
            } => {
                repository
                    .choices(&selected.id, *kind, q, selected_id.as_deref())
                    .await?
            }
            PmsWorkspaceView::Calendar { from, to } => {
                repository.calendar(&selected.id, from, to).await?
            }
            PmsWorkspaceView::Detail { id } => repository.detail(&selected.id, id).await?,
            PmsWorkspaceView::List {
                section,
                from,
                to,
                page,
                q,
                status,
                building,
                floor,
                type_id,
                selected_id,
            } => {
                let (from, to) =
                    resolve_list_range(&selected.business_date, from.as_deref(), to.as_deref())?;
                let page_result = if *section == PmsWorkspaceListSection::Reservations {
                    repository
                        .operations(
                            &selected.id,
                            &selected.business_date,
                            "reservation",
                            status,
                            q,
                            &from,
                            &to,
                            *page,
                            selected_id.as_deref(),
                        )
                        .await?
                } else {
                    repository
                        .section(
                            &selected.id,
                            &selected.business_date,
                            *section,
                            section_kind(*section),
                            status,
                            q,
                            building,
                            floor,
                            type_id.as_deref().unwrap_or_default(),
                            &from,
                            &to,
                            *page,
                            selected_id.as_deref(),
                        )
                        .await?
                };
                list_meta = Some(PmsListMeta {
                    room_summary: None,
                    section: section.as_str().to_owned(),
                    kind: match section {
                        PmsWorkspaceListSection::Reservations => "reservation".to_owned(),
                        other => section_kind(*other).to_owned(),
                    },
                    ids: page_result.ids.clone(),
                    from: page_result.from.clone(),
                    to: page_result.to.clone(),
                    page: *page,
                    q: q.clone(),
                    status: status.clone(),
                    building: building.clone(),
                    floor: floor.clone(),
                    type_id: type_id.clone().unwrap_or_default(),
                    has_next: page_result.has_next,
                    selected_id: selected_id.clone(),
                });
                page_result.records
            }
        };
        raw_account_ids = raw_records
            .iter()
            .filter(|row| row.kind == "guest_account")
            .map(|row| row.id.clone())
            .collect();
        let property = selected.view()?;
        readiness_checks = if matches!(normalized.view, PmsWorkspaceView::Dashboard) {
            readiness(&property, &raw_records)
        } else {
            let facts = repository.setup_facts(&selected.id).await?;
            readiness_from_facts(&property, facts)
        };
        let records = visible_workspace_records(actor, raw_records)?;
        if let PmsWorkspaceView::Detail { id } = &normalized.view {
            if !records.iter().any(|row| &row.id == id) {
                return Err(record_not_found().into());
            }
        }
        let mut property_view = property.clone();
        redact_config(actor, &mut property_view);
        if let Some(meta) = &mut list_meta {
            redact_workspace_meta(&records, meta);
        }
        raw_property = Some(property);
        snapshot = Some(PmsSnapshot {
            property: property_view,
            records,
            list_meta,
            dashboard_has_stays,
        });
    }
    finish_workspace(
        actor,
        &normalized,
        selected.as_ref(),
        raw_property.as_ref(),
        gate,
        snapshot,
        readiness_checks,
        raw_account_ids,
        properties,
        repository,
        cross_owner,
        staff_directory,
        now,
    )
    .await
}

/// Companion sections + reply assembly (retained TS gates, front mode off).
#[allow(clippy::too_many_arguments)]
async fn finish_workspace<R, X, S>(
    actor: &PmsBoardActor,
    normalized: &PmsWorkspaceSelection,
    selected: Option<&PmsPropertyRow>,
    raw_property: Option<&crate::domain::room_board::PmsProperty>,
    gate: crate::domain::pms_workspace::PmsWorkspaceGates,
    snapshot: Option<PmsSnapshot>,
    readiness_checks: Vec<String>,
    raw_account_ids: Vec<String>,
    properties: Vec<PmsPropertyRow>,
    repository: &mut R,
    cross_owner: &mut X,
    staff_directory: &mut S,
    now: i64,
) -> Result<PmsWorkspaceData, R::Error>
where
    R: PmsWorkspaceRepository,
    X: PmsWorkspaceCrossOwner,
    S: PmsStaffDirectory,
    R::Error: From<X::Error> + From<S::Error>,
{
    let branch_id = selected
        .map(|row| row.branch_id.clone())
        .or_else(|| actor.branch_id.clone());
    let staff_rows = if gate.staff {
        staff(
            staff_directory
                .staff(&actor.company_id, branch_id.as_deref())
                .await
                .map_err(R::Error::from)?,
        )?
    } else {
        Vec::new()
    };
    let branches = if gate.branches {
        cross_owner
            .branches(&actor.company_id, actor.branch_id.as_deref())
            .await
            .map_err(R::Error::from)?
    } else {
        Vec::new()
    };
    let accounts = if gate.accounting {
        cross_owner
            .accounts(&actor.company_id)
            .await
            .map_err(R::Error::from)?
    } else {
        Vec::new()
    };
    let charts = if gate.accounting {
        cross_owner
            .charts(&actor.company_id)
            .await
            .map_err(R::Error::from)?
    } else {
        Vec::new()
    };
    let parties = if gate.parties {
        cross_owner
            .parties(&actor.company_id)
            .await
            .map_err(R::Error::from)?
    } else {
        Vec::new()
    };
    let products = if gate.products {
        cross_owner
            .products(&actor.company_id)
            .await
            .map_err(R::Error::from)?
    } else {
        Vec::new()
    };
    let warehouses = if gate.warehouses {
        cross_owner
            .warehouses(&actor.company_id, branch_id.as_deref().unwrap_or_default())
            .await
            .map_err(R::Error::from)?
    } else {
        Vec::new()
    };
    let documents = match (gate.documents, selected) {
        (true, Some(row)) => {
            let account_ids = if matches!(normalized.view, PmsWorkspaceView::Complete) {
                None
            } else {
                Some(raw_account_ids)
            };
            repository.documents(&row.id, account_ids).await?
        }
        _ => Vec::new(),
    };
    let ledger = match (gate.ledger, selected, raw_property) {
        (true, Some(row), Some(property)) => {
            let lines = cross_owner
                .journal_lines(&row.id)
                .await
                .map_err(R::Error::from)?;
            Some(ledger_totals(&property.config, &lines))
        }
        _ => None,
    };
    let control_balances = match (gate.control_balances, selected) {
        (true, Some(row)) => {
            let sums = repository.guest_account_sums(&row.id).await?;
            let pick = |key: &str| sums.get(key).cloned().unwrap_or(serde_json::Value::from(0));
            Some(serde_json::json!({
                "due": pick("due"),
                "advance": pick("advance"),
                "deposit": pick("deposit"),
            }))
        }
        _ => None,
    };
    let transfer_requests = match (gate.transfer_requests, selected) {
        (true, Some(row)) => {
            repository
                .transfer_requests(&actor.company_id, &row.id)
                .await?
        }
        _ => Vec::new(),
    };
    let charge_corrections = match (gate.charge_corrections, selected) {
        (true, Some(row)) => {
            repository
                .charge_corrections(&actor.company_id, &row.id)
                .await?
        }
        _ => Vec::new(),
    };
    let booking_delivery = match (gate.booking_delivery, selected) {
        (true, Some(row)) => repository.booking_emails(&row.id).await?,
        _ => Vec::new(),
    };
    let stripe_connection_ready = if gate.stripe_connection {
        cross_owner
            .stripe_connection(&actor.company_id)
            .await
            .map_err(R::Error::from)?
    } else {
        false
    };
    let stripe_payments = match (gate.stripe_payments, selected) {
        (true, Some(row)) => repository.stripe_payments(&row.id).await?,
        _ => Vec::new(),
    };
    let counter_refunds = match (gate.counter_refunds, selected) {
        (true, Some(row)) => repository.counter_refunds(&row.id).await?,
        _ => Vec::new(),
    };
    let booking_refunds = match (gate.booking_refunds, selected) {
        (true, Some(row)) => {
            repository
                .booking_refunds(&actor.company_id, &row.id)
                .await?
        }
        _ => Vec::new(),
    };
    let transfer_bank_evidence = match (gate.transfer_bank_evidence, selected, raw_property) {
        (true, Some(_row), Some(property)) => {
            let bank = property
                .config
                .get("accounts")
                .and_then(|v| v.get("bank"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let currency = property
                .config
                .get("currency")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            cross_owner
                .bank_transactions(&actor.company_id, &bank, &currency)
                .await
                .map_err(R::Error::from)?
        }
        _ => Vec::new(),
    };
    let day_controls = match (gate.day_controls, selected) {
        (true, Some(row)) => cross_owner
            .day_controls(
                &actor.company_id,
                &row.branch_id,
                &row.id,
                &row.business_date,
            )
            .await
            .map_err(R::Error::from)?,
        _ => None,
    };
    let mut booking = raw_property.map(booking_readiness).unwrap_or_default();
    booking.email = cross_owner
        .booking_email_configured()
        .await
        .map_err(R::Error::from)?;
    booking.connect = cross_owner
        .connect_ready(&actor.company_id)
        .await
        .map_err(R::Error::from)?;
    Ok(PmsWorkspaceData {
        workspace: PmsWorkspace {
            properties: properties.iter().map(PmsPropertyRow::summary).collect(),
            snapshot,
            default_date: default_date(now),
            readiness: readiness_checks,
            front_ready: None,
            can_review_booking_media: actor.can_review_booking_media(),
            booking_readiness: booking,
            can_manage_setup: actor.can_manage_setup(),
            permissions: actor.permissions(),
            available_payment_methods: vec!["cash".to_owned()],
            user_id: actor.user_id.clone(),
            branches,
            staff: staff_rows,
            accounts,
            charts,
            parties,
            products,
            warehouses,
            documents,
            transfer_requests,
            charge_corrections,
            stripe_connection_ready,
            stripe_payments,
            counter_refunds,
            booking_refunds,
            booking_delivery,
            transfer_bank_evidence,
            ledger,
            control_balances,
            day_controls,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::room_board::{PmsBoardEntitlement, PmsStaff};

    fn actor(permissions: &[&str]) -> PmsBoardActor {
        PmsBoardActor {
            user_id: "u1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
            modules: vec!["pms".into()],
            expires_at: i64::MAX,
        }
    }

    fn property() -> PmsPropertyRow {
        PmsPropertyRow {
            id: "prop1".into(),
            company_id: "c1".into(),
            branch_id: "b1".into(),
            name: "Hotel".into(),
            business_date: "2026-03-15".into(),
            state: "open".into(),
            config_json: serde_json::json!({
                "chartId": "ch1", "currency": "THB", "minorUnit": 2,
                "approvedBy": "fin1",
                "accounts": {"receivable": "r1", "advance": "a1", "deposit": "d1", "bank": "bank1"}
            })
            .to_string(),
            version: 1,
        }
    }

    fn record(id: &str, kind: &str) -> PmsRecord {
        PmsRecord {
            id: id.into(),
            kind: kind.into(),
            version: 1,
            updated_at: 1,
            data: serde_json::json!({"active": true}),
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        properties: Vec<PmsPropertyRow>,
        records: Vec<PmsRecord>,
        calls: Vec<String>,
    }

    impl PmsWorkspaceRepository for FakeRepo {
        type Error = BusinessError;
        fn properties<'a>(
            &'a mut self,
            _c: &'a str,
            _b: Option<&'a str>,
        ) -> PmsBoardFuture<'a, Vec<PmsPropertyRow>, Self::Error> {
            Box::pin(async move { Ok(self.properties.clone()) })
        }
        fn dashboard<'a>(
            &'a mut self,
            _p: &'a str,
            _d: &'a str,
        ) -> PmsBoardFuture<'a, (Vec<PmsRecord>, bool), Self::Error> {
            Box::pin(async move {
                self.calls.push("dashboard".into());
                Ok((self.records.clone(), true))
            })
        }
        fn operations<'a>(
            &'a mut self,
            _p: &'a str,
            _bd: &'a str,
            _k: &'a str,
            _s: &'a str,
            _q: &'a str,
            from: &'a str,
            to: &'a str,
            _page: u32,
            _sel: Option<&'a str>,
        ) -> PmsBoardFuture<'a, PmsOperationsPage, Self::Error> {
            Box::pin(async move {
                self.calls.push("operations".into());
                Ok(PmsOperationsPage {
                    records: self.records.clone(),
                    ids: self.records.iter().map(|r| r.id.clone()).collect(),
                    has_next: false,
                    from: from.to_owned(),
                    to: to.to_owned(),
                })
            })
        }
        fn section<'a>(
            &'a mut self,
            _p: &'a str,
            _bd: &'a str,
            _sec: PmsWorkspaceListSection,
            _k: &'a str,
            _s: &'a str,
            _q: &'a str,
            _b: &'a str,
            _f: &'a str,
            _t: &'a str,
            from: &'a str,
            to: &'a str,
            _page: u32,
            _sel: Option<&'a str>,
        ) -> PmsBoardFuture<'a, PmsOperationsPage, Self::Error> {
            Box::pin(async move {
                self.calls.push("section".into());
                Ok(PmsOperationsPage {
                    records: self.records.clone(),
                    ids: self.records.iter().map(|r| r.id.clone()).collect(),
                    has_next: true,
                    from: from.to_owned(),
                    to: to.to_owned(),
                })
            })
        }
        fn choices<'a>(
            &'a mut self,
            _p: &'a str,
            _k: PmsWorkspaceChoicesKind,
            _q: &'a str,
            _s: Option<&'a str>,
        ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
            Box::pin(async move {
                self.calls.push("choices".into());
                Ok(self.records.clone())
            })
        }
        fn calendar<'a>(
            &'a mut self,
            _p: &'a str,
            _f: &'a str,
            _t: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
            Box::pin(async move {
                self.calls.push("calendar".into());
                Ok(self.records.clone())
            })
        }
        fn detail<'a>(
            &'a mut self,
            _p: &'a str,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
            Box::pin(async move {
                self.calls.push("detail".into());
                Ok(self.records.clone())
            })
        }
        fn configuration<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
            Box::pin(async move {
                self.calls.push("configuration".into());
                Ok(self.records.clone())
            })
        }
        fn all_records<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
            Box::pin(async move {
                self.calls.push("all_records".into());
                Ok(self.records.clone())
            })
        }
        fn setup_facts<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, PmsBoardSetup, Self::Error> {
            Box::pin(async move {
                self.calls.push("setup_facts".into());
                Ok(PmsBoardSetup {
                    has_room_types: true,
                    has_active_rooms: true,
                    has_active_rates: true,
                })
            })
        }
        fn documents<'a>(
            &'a mut self,
            _p: &'a str,
            _ids: Option<Vec<String>>,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("documents".into());
                Ok(vec![serde_json::json!({"id": "doc1"})])
            })
        }
        fn transfer_requests<'a>(
            &'a mut self,
            _c: &'a str,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("transfer_requests".into());
                Ok(Vec::new())
            })
        }
        fn charge_corrections<'a>(
            &'a mut self,
            _c: &'a str,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("charge_corrections".into());
                Ok(Vec::new())
            })
        }
        fn booking_emails<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("booking_emails".into());
                Ok(Vec::new())
            })
        }
        fn stripe_payments<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("stripe_payments".into());
                Ok(Vec::new())
            })
        }
        fn counter_refunds<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("counter_refunds".into());
                Ok(Vec::new())
            })
        }
        fn booking_refunds<'a>(
            &'a mut self,
            _c: &'a str,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("booking_refunds".into());
                Ok(Vec::new())
            })
        }
        fn guest_account_sums<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, serde_json::Value, Self::Error> {
            Box::pin(async move {
                self.calls.push("sums".into());
                Ok(serde_json::json!({"due": 3, "advance": 2, "deposit": 1}))
            })
        }
    }

    #[derive(Default)]
    struct FakeCross {
        calls: Vec<String>,
    }

    impl PmsWorkspaceCrossOwner for FakeCross {
        type Error = BusinessError;
        fn branches<'a>(
            &'a mut self,
            _c: &'a str,
            _b: Option<&'a str>,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("branches".into());
                Ok(Vec::new())
            })
        }
        fn accounts<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn charts<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn parties<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn products<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn warehouses<'a>(
            &'a mut self,
            _c: &'a str,
            _b: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn journal_lines<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("journal".into());
                Ok(vec![serde_json::json!({
                    "account_id": "r1", "debit": 10, "credit": 0
                })])
            })
        }
        fn bank_transactions<'a>(
            &'a mut self,
            _c: &'a str,
            _b: &'a str,
            _cur: &'a str,
        ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("bank".into());
                Ok(vec![serde_json::json!({"id": "bt1"})])
            })
        }
        fn stripe_connection<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn connect_ready<'a>(&'a mut self, _c: &'a str) -> PmsBoardFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn booking_email_configured<'a>(&'a mut self) -> PmsBoardFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn day_controls<'a>(
            &'a mut self,
            _c: &'a str,
            _b: &'a str,
            _p: &'a str,
            _d: &'a str,
        ) -> PmsBoardFuture<'a, Option<serde_json::Value>, Self::Error> {
            Box::pin(async move {
                self.calls.push("day_controls".into());
                Ok(Some(serde_json::json!({"blockers": []})))
            })
        }
    }

    #[derive(Default)]
    struct FakeStaff {
        calls: usize,
    }

    impl PmsStaffDirectory for FakeStaff {
        type Error = BusinessError;
        fn staff<'a>(
            &'a mut self,
            _c: &'a str,
            _b: Option<&'a str>,
        ) -> PmsBoardFuture<'a, Vec<PmsStaff>, Self::Error> {
            Box::pin(async move {
                self.calls += 1;
                Ok(vec![PmsStaff {
                    id: "s1".into(),
                    name: "Ann".into(),
                }])
            })
        }
    }

    struct FakeEntitlement;

    impl PmsBoardEntitlementPort for FakeEntitlement {
        type Error = BusinessError;
        fn entitlement<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, PmsBoardEntitlement, Self::Error> {
            Box::pin(async move {
                Ok(PmsBoardEntitlement {
                    enforced: false,
                    history_allowed: true,
                })
            })
        }
    }

    fn full_actor() -> PmsBoardActor {
        actor(&[
            "pms.read",
            "pms.configure",
            "pms.cashier",
            "pms.reservations",
            "pms.reports",
            "pms.audit",
            "finance.approve",
            "pms.approve",
        ])
    }

    #[tokio::test]
    async fn setup_view_reads_configuration_with_facts() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![record("rt1", "room_type")],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Setup,
            ..Default::default()
        };
        let data = pms_workspace(
            &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("setup workspace");
        assert!(repo.calls.contains(&"configuration".to_string()));
        assert!(repo.calls.contains(&"setup_facts".to_string()));
        assert!(cross.calls.contains(&"branches".to_string()));
        let snapshot = data.workspace.snapshot.expect("snapshot");
        assert_eq!(snapshot.records.len(), 1);
        assert!(data.workspace.readiness.is_empty());
        assert_eq!(staff.calls, 0, "setup does not load staff");
    }

    #[tokio::test]
    async fn report_view_has_no_records_but_loads_ledger_and_sums() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![record("x1", "room")],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Report,
            ..Default::default()
        };
        let data = pms_workspace(
            &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("report workspace");
        let snapshot = data.workspace.snapshot.expect("snapshot");
        assert!(snapshot.records.is_empty());
        assert!(repo.calls.contains(&"sums".to_string()));
        assert!(cross.calls.contains(&"journal".to_string()));
        assert_eq!(
            data.workspace.ledger.expect("ledger")["receivable"],
            serde_json::json!(10.0)
        );
        assert_eq!(
            data.workspace.control_balances.expect("sums")["due"],
            serde_json::json!(3)
        );
    }

    #[tokio::test]
    async fn dashboard_derives_readiness_without_setup_facts() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![record("rt1", "room_type"), record("r1", "room")],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Dashboard,
            ..Default::default()
        };
        let data = pms_workspace(
            &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("dashboard workspace");
        let snapshot = data.workspace.snapshot.as_ref().expect("snapshot");
        assert_eq!(snapshot.dashboard_has_stays, Some(true));
        let value = data.workspace.value();
        assert_eq!(
            value["snapshot"]["dashboardHasStays"],
            serde_json::json!(true)
        );
        assert_eq!(value["transferBankEvidence"], serde_json::json!([]));
        assert!(!repo.calls.contains(&"setup_facts".to_string()));
        assert!(
            data.workspace
                .readiness
                .contains(&"Add a rate plan".to_string()),
            "readiness derived from records: {:?}",
            data.workspace.readiness
        );
    }

    #[tokio::test]
    async fn choices_block_forbidden_and_detail_missing() {
        let a = actor(&["pms.read", "pms.cashier"]);
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Choices {
                kind: PmsWorkspaceChoicesKind::Block,
                q: String::new(),
                selected_id: None,
            },
            ..Default::default()
        };
        let err = pms_workspace(
            &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect_err("block choices forbidden");
        assert_eq!(err.code, "PMS_CHOICES_FORBIDDEN");
        assert!(!repo.calls.contains(&"choices".to_string()));

        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![record("other", "room")],
            ..Default::default()
        };
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Detail {
                id: "missing".into(),
            },
            ..Default::default()
        };
        let err = pms_workspace(
            &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect_err("detail missing");
        assert_eq!(err.code, "PMS_RECORD_NOT_FOUND");
    }

    #[tokio::test]
    async fn beta_unknown_property_and_empty_workspace() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let err = pms_workspace(
            &a,
            true,
            &PmsWorkspaceSelection::default(),
            &mut repo,
            &mut cross,
            &mut staff,
            &mut ent,
            1000,
        )
        .await
        .expect_err("beta refused");
        assert_eq!(err.code, "PMS_BRANCH_REQUIRED");

        let missing = PmsWorkspaceSelection {
            property_id: Some("nope".into()),
            ..Default::default()
        };
        let err = pms_workspace(
            &a, false, &missing, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect_err("unknown property");
        assert_eq!(err.code, "PMS_NOT_FOUND");

        let mut empty = FakeRepo::default();
        let data = pms_workspace(
            &a,
            false,
            &PmsWorkspaceSelection::default(),
            &mut empty,
            &mut cross,
            &mut staff,
            &mut ent,
            1000,
        )
        .await
        .expect("empty complete workspace");
        assert!(data.workspace.snapshot.is_none());
        assert!(data.workspace.readiness.is_empty());
        assert_eq!(staff.calls, 1, "complete view still loads staff");
    }

    #[tokio::test]
    async fn reservations_list_meta_and_cashier_staff_and_docs() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![record("res1", "reservation")],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::List {
                section: PmsWorkspaceListSection::Reservations,
                from: None,
                to: None,
                page: 0,
                q: String::new(),
                status: String::new(),
                building: String::new(),
                floor: String::new(),
                type_id: None,
                selected_id: None,
            },
            ..Default::default()
        };
        let data = pms_workspace(
            &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("reservations list");
        assert!(repo.calls.contains(&"operations".to_string()));
        let snapshot = data.workspace.snapshot.expect("snapshot");
        let meta = snapshot.list_meta.expect("meta");
        assert_eq!(
            (meta.from.as_str(), meta.to.as_str()),
            ("2026-02-13", "2026-05-14")
        );
        assert_eq!(meta.ids, ["res1"]);
        assert_eq!(staff.calls, 0, "reservations list does not load staff");

        let cashier = PmsWorkspaceSelection {
            view: PmsWorkspaceView::List {
                section: PmsWorkspaceListSection::Cashier,
                from: None,
                to: None,
                page: 0,
                q: String::new(),
                status: String::new(),
                building: String::new(),
                floor: String::new(),
                type_id: None,
                selected_id: None,
            },
            ..Default::default()
        };
        let data = pms_workspace(
            &a, false, &cashier, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("cashier list");
        assert!(repo.calls.contains(&"section".to_string()));
        assert!(repo.calls.contains(&"documents".to_string()));
        assert_eq!(staff.calls, 1, "cashier list loads staff");
        assert_eq!(data.workspace.documents.len(), 1);
        assert!(
            !data.workspace.stripe_connection_ready,
            "stripe connection loads only for complete/guest-accounts"
        );
    }

    #[tokio::test]
    async fn complete_day_controls_gate() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let selection = PmsWorkspaceSelection {
            day_controls: true,
            ..Default::default()
        };
        let data = pms_workspace(
            &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("complete with day controls");
        assert!(cross.calls.contains(&"day_controls".to_string()));
        assert!(data.workspace.day_controls.is_some());
        assert!(data.workspace.booking_readiness.email);
        assert!(data.workspace.booking_readiness.connect);
        assert_eq!(data.workspace.transfer_bank_evidence.len(), 1);

        let dashboard = PmsWorkspaceSelection {
            day_controls: true,
            view: PmsWorkspaceView::Dashboard,
            ..Default::default()
        };
        let before = cross.calls.len();
        let _ = pms_workspace(
            &a, false, &dashboard, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("dashboard ignores day controls");
        assert_eq!(
            cross.calls.len(),
            before,
            "dashboard must not load day controls"
        );
    }

    #[tokio::test]
    async fn complete_view_loads_all_records_and_companions() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![record("ga1", "guest_account")],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let data = pms_workspace(
            &a,
            false,
            &PmsWorkspaceSelection::default(),
            &mut repo,
            &mut cross,
            &mut staff,
            &mut ent,
            1000,
        )
        .await
        .expect("complete workspace");
        for call in [
            "all_records",
            "transfer_requests",
            "charge_corrections",
            "booking_emails",
            "stripe_payments",
            "counter_refunds",
            "booking_refunds",
        ] {
            assert!(repo.calls.contains(&call.to_string()), "missing {call}");
        }
        assert_eq!(data.workspace.transfer_bank_evidence.len(), 1);
        let value = data.workspace.value();
        assert_eq!(
            value["transferBankEvidence"].as_array().map(Vec::len),
            Some(1)
        );
        assert!(
            value["snapshot"].get("dashboardHasStays").is_none(),
            "only the dashboard view carries dashboardHasStays"
        );
    }

    #[tokio::test]
    async fn calendar_and_guest_choices_dispatch() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![record("r1", "reservation")],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let calendar = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Calendar {
                from: "2026-03-01".into(),
                to: "2026-03-31".into(),
            },
            ..Default::default()
        };
        pms_workspace(
            &a, false, &calendar, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("calendar workspace");
        assert!(repo.calls.contains(&"calendar".to_string()));

        let cashier = actor(&["pms.read", "pms.cashier"]);
        let choices = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Choices {
                kind: PmsWorkspaceChoicesKind::Guest,
                q: "ann".into(),
                selected_id: None,
            },
            ..Default::default()
        };
        pms_workspace(
            &cashier, false, &choices, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("guest choices for cashier");
        assert!(repo.calls.contains(&"choices".to_string()));
    }

    #[tokio::test]
    async fn inventory_list_dispatches_section_with_configuration() {
        let a = full_actor();
        let mut repo = FakeRepo {
            properties: vec![property()],
            records: vec![record("i1", "item")],
            ..Default::default()
        };
        let mut cross = FakeCross::default();
        let mut staff = FakeStaff::default();
        let mut ent = FakeEntitlement;
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::List {
                section: PmsWorkspaceListSection::Inventory,
                from: None,
                to: None,
                page: 0,
                q: String::new(),
                status: String::new(),
                building: String::new(),
                floor: String::new(),
                type_id: None,
                selected_id: None,
            },
            ..Default::default()
        };
        let data = pms_workspace(
            &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
        )
        .await
        .expect("inventory list");
        assert!(repo.calls.contains(&"section".to_string()));
        assert!(!repo.calls.contains(&"operations".to_string()));
        let snapshot = data.workspace.snapshot.expect("snapshot");
        assert_eq!(snapshot.list_meta.expect("meta").kind, "item");
        assert!(
            cross.calls.contains(&"branches".to_string()),
            "inventory loads the configuration sections"
        );
    }
}
