//! Bare PMS workspace read selection facts.
//!
//! Transport/selection mirror of the retained TS `pmsReadSelectionSchema`
//! (`modules/pms/ui/src/lib/pms-read-selection.ts`) as consumed by the bare
//! `GET /api/v1/holdings/{slug}/pms` route through `pmsReadSelectionFromSearch`.
//! The `rooms`, `housekeeping` and `front-desk` list views are deliberately
//! absent: those exact subpaths are already native (`/pms/rooms`,
//! `/pms/front-desk`) and this selection covers only the remaining workspace
//! payload (complete, dashboard, setup, report, choices, calendar, detail and
//! the other list sections). Session, scope, permissions, package entitlement
//! and the snapshot assembly itself stay composition/backend-owned.
use super::room_board::{
    MAX_PAGE, MAX_RECORDS, PmsBoardActor, PmsListMeta, PmsRecord, cp_len, ecma_trim, format_date,
    parse_date, read_limit, validate_record,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Retained Zod `idField` (`z.string().min(1).max(128)`, Unicode scalars, no trim).
pub(crate) const ID_MAX: usize = 128;
pub const WORKSPACE_Q_MAX: usize = 200;
pub const WORKSPACE_BUILDING_MAX: usize = 120;
pub const WORKSPACE_FLOOR_MAX: usize = 40;
/// Calendar and list ranges span at most 93 days (retained refine).
pub const WORKSPACE_RANGE_MAX_DAYS: i64 = 93;

/// The nine retained list sections. `rooms`, `housekeeping` and `front-desk`
/// parse here only so the workspace ingress can refuse them explicitly; they
/// are served by the native subpaths, never by the bare workspace handler.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsWorkspaceListSection {
    Reservations,
    GuestAccounts,
    Cashier,
    Inventory,
    Guests,
    NightAudit,
}

impl PmsWorkspaceListSection {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "reservations" => Some(Self::Reservations),
            "guest-accounts" => Some(Self::GuestAccounts),
            "cashier" => Some(Self::Cashier),
            "inventory" => Some(Self::Inventory),
            "guests" => Some(Self::Guests),
            "night-audit" => Some(Self::NightAudit),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reservations => "reservations",
            Self::GuestAccounts => "guest-accounts",
            Self::Cashier => "cashier",
            Self::Inventory => "inventory",
            Self::Guests => "guests",
            Self::NightAudit => "night-audit",
        }
    }
    /// Sections the bare workspace handler must refuse (native elsewhere).
    pub fn is_native_elsewhere(value: &str) -> bool {
        matches!(value, "rooms" | "housekeeping" | "front-desk")
    }
}

/// Retained list `status` enum (empty string is the default/no-filter value).
pub const WORKSPACE_LIST_STATUSES: &[&str] = &[
    "",
    "arrivals",
    "departures",
    "reserved",
    "in_house",
    "cancelled",
    "no_show",
    "completed",
    "checked_out",
    "payment_pending",
    "confirmed",
    "open",
    "closed",
    "reviewed",
    "dirty",
    "clean",
    "inspected",
    "running",
    "blocked",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsWorkspaceChoicesKind {
    Guest,
    Block,
}

impl PmsWorkspaceChoicesKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "guest" => Some(Self::Guest),
            "block" => Some(Self::Block),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Guest => "guest",
            Self::Block => "block",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(Default)]
pub enum PmsWorkspaceView {
    /// No `view` parameter: the retained complete workspace payload.
    #[default]
    Complete,
    Dashboard,
    Setup,
    Report,
    Choices {
        kind: PmsWorkspaceChoicesKind,
        q: String,
        selected_id: Option<String>,
    },
    Calendar {
        from: String,
        to: String,
    },
    Detail {
        id: String,
    },
    List {
        section: PmsWorkspaceListSection,
        from: Option<String>,
        to: Option<String>,
        page: u32,
        q: String,
        status: String,
        building: String,
        floor: String,
        type_id: Option<String>,
        selected_id: Option<String>,
    },
}


#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PmsWorkspaceSelection {
    /// Route-level `property` selector (no retained bound; the bounded
    /// 200-scalar ingress cap lives in the adapter). Empty stays empty so
    /// the backend keeps the retained not-found outcome.
    pub property_id: Option<String>,
    /// Retained route flag: only the exact value `1` includes day controls.
    pub day_controls: bool,
    pub view: PmsWorkspaceView,
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_WORKSPACE_REQUEST_INVALID",
        "Use one bounded PMS workspace selection.",
    )
}

pub fn invalid_range() -> BusinessError {
    BusinessError::invalid(
        "PMS_WORKSPACE_RANGE_INVALID",
        "Choose a workspace date range of at most 93 days.",
    )
}

/// Retained `idField` rule: 1..=128 Unicode scalars, no trim.
pub(crate) fn valid_id_field(value: &str) -> bool {
    !value.is_empty() && cp_len(value) <= ID_MAX
}

fn check_range(from: &str, to: &str, strict: bool) -> Result<(), BusinessError> {
    let from_days = parse_date(from).ok_or_else(invalid_range)?;
    let to_days = parse_date(to).ok_or_else(invalid_range)?;
    let ordered = if strict {
        from_days < to_days
    } else {
        from_days <= to_days
    };
    if !ordered || to_days - from_days > WORKSPACE_RANGE_MAX_DAYS {
        return Err(invalid_range());
    }
    Ok(())
}

impl PmsWorkspaceSelection {
    /// Retained Zod `.trim()` fields measure the trimmed text (`q`,
    /// `building`, `floor`); ids are measured untrimmed.
    pub fn normalize(&mut self) {
        match &mut self.view {
            PmsWorkspaceView::Choices { q, .. } => {
                *q = ecma_trim(q).to_owned();
            }
            PmsWorkspaceView::List {
                q, building, floor, ..
            } => {
                *q = ecma_trim(q).to_owned();
                *building = ecma_trim(building).to_owned();
                *floor = ecma_trim(floor).to_owned();
            }
            _ => {}
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self
            .property_id
            .as_ref()
            .is_some_and(|value| cp_len(value) > 200)
        {
            return Err(invalid());
        }
        match &self.view {
            PmsWorkspaceView::Complete
            | PmsWorkspaceView::Dashboard
            | PmsWorkspaceView::Setup
            | PmsWorkspaceView::Report => Ok(()),
            PmsWorkspaceView::Choices { q, selected_id, .. } => {
                if cp_len(ecma_trim(q)) > WORKSPACE_Q_MAX
                    || selected_id.as_ref().is_some_and(|id| !valid_id_field(id))
                {
                    return Err(invalid());
                }
                Ok(())
            }
            PmsWorkspaceView::Calendar { from, to } => check_range(from, to, true),
            PmsWorkspaceView::Detail { id } => {
                if valid_id_field(id) {
                    Ok(())
                } else {
                    Err(invalid())
                }
            }
            PmsWorkspaceView::List {
                section: _,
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
                if *page > MAX_PAGE
                    || !WORKSPACE_LIST_STATUSES.contains(&status.as_str())
                    || cp_len(ecma_trim(q)) > WORKSPACE_Q_MAX
                    || cp_len(ecma_trim(building)) > WORKSPACE_BUILDING_MAX
                    || cp_len(ecma_trim(floor)) > WORKSPACE_FLOOR_MAX
                    || type_id.as_ref().is_some_and(|value| !valid_id_field(value))
                    || selected_id
                        .as_ref()
                        .is_some_and(|value| !valid_id_field(value))
                {
                    return Err(invalid());
                }
                match (from, to) {
                    (Some(from), Some(to)) => check_range(from, to, false),
                    (Some(from), None) => {
                        parse_date(from).ok_or_else(invalid_range)?;
                        Ok(())
                    }
                    (None, Some(to)) => {
                        parse_date(to).ok_or_else(invalid_range)?;
                        Ok(())
                    }
                    (None, None) => Ok(()),
                }
            }
        }
    }

    /// The retained route only reads day controls for the complete and
    /// night-audit selections; the backend still owns the permission gate.
    pub fn day_controls_requested(&self) -> bool {
        self.day_controls
            && (matches!(self.view, PmsWorkspaceView::Complete)
                || matches!(
                    &self.view,
                    PmsWorkspaceView::List {
                        section: PmsWorkspaceListSection::NightAudit,
                        ..
                    }
                ))
    }
}

pub fn read_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_WORKSPACE_READ_INVALID",
        "The hotel workspace could not be read.",
    )
}

/// Which companion sections the retained TS `pmsWorkspace` loads for one
/// selection + actor (front-desk mode is always off on the bare `/pms`
/// route). Mirrors `application/pms.ts` lines 1190-1361 exactly; the
/// caller supplies whether a property snapshot exists (`s` in TS), which
/// several gates require.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PmsWorkspaceGates {
    pub staff: bool,
    pub configuration: bool,
    pub accounting: bool,
    pub branches: bool,
    pub parties: bool,
    pub products: bool,
    pub warehouses: bool,
    pub documents: bool,
    pub ledger: bool,
    pub control_balances: bool,
    pub transfer_requests: bool,
    pub charge_corrections: bool,
    pub booking_delivery: bool,
    pub stripe_connection: bool,
    pub stripe_payments: bool,
    pub counter_refunds: bool,
    pub booking_refunds: bool,
    pub transfer_bank_evidence: bool,
    pub day_controls: bool,
}

pub fn gates(
    actor: &PmsBoardActor,
    selection: &PmsWorkspaceSelection,
    has_property: bool,
) -> PmsWorkspaceGates {
    let complete = matches!(selection.view, PmsWorkspaceView::Complete);
    let setup = matches!(selection.view, PmsWorkspaceView::Setup);
    let report = matches!(selection.view, PmsWorkspaceView::Report);
    let section = match &selection.view {
        PmsWorkspaceView::List { section, .. } => Some(*section),
        _ => None,
    };
    let guest_accounts = section == Some(PmsWorkspaceListSection::GuestAccounts);
    let can_configure = actor.has("pms.configure")
        || actor.has("pms.accounting.prepare")
        || actor.has("pms.accounting.approve");
    let configuration =
        (complete || setup || !has_property || section == Some(PmsWorkspaceListSection::Inventory))
            && can_configure;
    let accounting = (complete || setup)
        && (actor.has("pms.accounting.prepare") || actor.has("pms.accounting.approve"));
    let cashier_section = complete || guest_accounts;
    PmsWorkspaceGates {
        staff: complete
            || matches!(
                section,
                Some(
                    PmsWorkspaceListSection::Cashier
                        | PmsWorkspaceListSection::NightAudit
                        | PmsWorkspaceListSection::GuestAccounts
                )
            ),
        configuration,
        accounting,
        branches: configuration,
        parties: (complete || setup || report || guest_accounts)
            && (actor.has("pms.cashier") || actor.has("pms.configure") || actor.has("pms.reports")),
        products: configuration,
        warehouses: configuration,
        documents: has_property
            && (complete
                || matches!(
                    selection.view,
                    PmsWorkspaceView::List { .. } | PmsWorkspaceView::Detail { .. }
                ))
            && (actor.has("pms.cashier") || actor.has("pms.reports")),
        ledger: (complete || report) && has_property && actor.has("pms.reports"),
        control_balances: report && has_property && actor.has("pms.reports"),
        transfer_requests: cashier_section
            && has_property
            && (actor.has("pms.cashier") || actor.has("finance.approve")),
        charge_corrections: cashier_section
            && has_property
            && (actor.has("pms.cashier") || actor.has("pms.approve")),
        booking_delivery: (complete || setup) && has_property && actor.has("pms.configure"),
        stripe_connection: cashier_section && actor.has("pms.cashier"),
        stripe_payments: cashier_section && has_property && actor.has("pms.cashier"),
        counter_refunds: cashier_section && has_property && actor.has("pms.approve"),
        booking_refunds: cashier_section && has_property && actor.has("pms.approve"),
        transfer_bank_evidence: cashier_section && has_property && actor.has("finance.approve"),
        day_controls: selection.day_controls_requested()
            && has_property
            && (actor.has("pms.audit") || actor.has("pms.reports")),
    }
}

/// Retained `loadPms` choices permission gate (`PMS_CHOICES_FORBIDDEN`).
pub fn choices_gate(
    actor: &PmsBoardActor,
    kind: PmsWorkspaceChoicesKind,
) -> Result<(), BusinessError> {
    let allowed = match kind {
        PmsWorkspaceChoicesKind::Block => actor.has("pms.reservations"),
        PmsWorkspaceChoicesKind::Guest => {
            actor.has("pms.reservations") || actor.has("pms.frontdesk") || actor.has("pms.cashier")
        }
    };
    if allowed {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_CHOICES_FORBIDDEN",
            "Guest and allocation choices require hotel operation permission.",
        ))
    }
}

pub fn plus_days(date: &str, days: i64) -> Option<String> {
    parse_date(date).map(|value| format_date(value + days))
}

/// Retained list range defaults (`readPmsOperationsList` /
/// `readPmsSectionList`): `from` defaults to business date minus 30 days,
/// `to` to `from` plus 90 days; the resolved span must stay within 93 days.
pub fn resolve_list_range(
    business_date: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<(String, String), BusinessError> {
    let from = match from {
        Some(value) => value.to_owned(),
        None => plus_days(business_date, -30).ok_or_else(invalid_range)?,
    };
    let to = match to {
        Some(value) => value.to_owned(),
        None => plus_days(&from, 90).ok_or_else(invalid_range)?,
    };
    let from_days = parse_date(&from).ok_or_else(invalid_range)?;
    let to_days = parse_date(&to).ok_or_else(invalid_range)?;
    if from_days > to_days || to_days - from_days > WORKSPACE_RANGE_MAX_DAYS {
        return Err(invalid_range());
    }
    Ok((from, to))
}

/// Primary record kind for a non-operational list section (retained
/// `readPmsSectionList` mapping). `rooms`/`housekeeping`/`front-desk`
/// never reach the bare workspace handler.
pub fn section_kind(section: PmsWorkspaceListSection) -> &'static str {
    match section {
        PmsWorkspaceListSection::GuestAccounts => "guest_account",
        PmsWorkspaceListSection::Cashier => "shift",
        PmsWorkspaceListSection::Inventory => "item",
        PmsWorkspaceListSection::Guests => "guest",
        PmsWorkspaceListSection::NightAudit => "night",
        PmsWorkspaceListSection::Reservations => "reservation",
    }
}

/// Retained `visibleSnapshot` record filtering (`application/pms.ts`):
/// guest/financial/pricing visibility by permission. Config redaction and
/// list-metadata redaction stay with the caller (`redact_config`,
/// `redact_workspace_meta`).
pub fn visible_workspace_records(
    actor: &PmsBoardActor,
    records: Vec<PmsRecord>,
) -> Result<Vec<PmsRecord>, BusinessError> {
    let financial = actor.has("pms.cashier") || actor.has("pms.reports");
    let guest = actor.has("pms.reservations") || actor.has("pms.frontdesk") || financial;
    let pricing = guest
        || actor.has("pms.configure")
        || actor.has("pms.accounting.prepare")
        || actor.has("pms.accounting.approve");
    let mut visible = Vec::with_capacity(records.len());
    for mut record in records {
        validate_record(&record)?;
        if !guest
            && matches!(
                record.kind.as_str(),
                "guest" | "reservation" | "guest_account" | "entry" | "refund" | "credit" | "shift"
            )
        {
            continue;
        }
        if !guest
            && record.kind == "block"
            && record.data.get("kind").and_then(serde_json::Value::as_str) == Some("group")
        {
            continue;
        }
        if guest
            && !financial
            && matches!(
                record.kind.as_str(),
                "entry" | "refund" | "credit" | "shift"
            )
        {
            continue;
        }
        if !pricing && record.kind == "rate" {
            continue;
        }
        if !pricing && record.kind == "item"
            && let Some(data) = record.data.as_object_mut() {
                data.insert("price".into(), serde_json::Value::from(0));
            }
        if !guest && record.kind == "stay"
            && let Some(data) = record.data.as_object_mut() {
                data.remove("upgrades");
                data.remove("bookingPolicy");
            }
        if !financial && record.kind == "stay"
            && let Some(data) = record.data.as_object_mut() {
                data.insert("prices".into(), serde_json::Value::Array(Vec::new()));
            }
        if !financial && record.kind == "guest_account"
            && let Some(data) = record.data.as_object_mut() {
                for key in ["due", "advance", "advanceTax", "deposit"] {
                    data.insert(key.into(), serde_json::Value::from(0));
                }
            }
        visible.push(record);
    }
    if visible.len() > MAX_RECORDS {
        return Err(read_limit("The hotel workspace exceeds its bounded read."));
    }
    Ok(visible)
}

/// Retained `redactListMetadata`: keep only ids that survived visibility.
pub fn redact_workspace_meta(records: &[PmsRecord], meta: &mut PmsListMeta) {
    let visible: std::collections::BTreeSet<&str> =
        records.iter().map(|row| row.id.as_str()).collect();
    meta.ids.retain(|id| visible.contains(id.as_str()));
    if meta
        .selected_id
        .as_ref()
        .is_some_and(|id| !visible.contains(id.as_str()))
    {
        meta.selected_id = None;
    }
}

fn money_number(value: Option<&serde_json::Value>) -> f64 {
    match value {
        Some(serde_json::Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(serde_json::Value::String(text)) => text.parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Retained report ledger totals (`pmsWorkspace`): journal debit/credit
/// sums plus receivable/advance/deposit balances against the property
/// control accounts. `lines` are Finance rows `{account_id, debit, credit}`.
pub fn ledger_totals(config: &serde_json::Value, lines: &[serde_json::Value]) -> serde_json::Value {
    let mut debit = 0.0;
    let mut credit = 0.0;
    let account = |key: &str| {
        config
            .get("accounts")
            .and_then(serde_json::Value::as_object)
            .and_then(|accounts| accounts.get(key))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let receivable = account("receivable");
    let advance = account("advance");
    let deposit = account("deposit");
    let mut receivable_balance = 0.0;
    let mut advance_balance = 0.0;
    let mut deposit_balance = 0.0;
    for line in lines {
        let line_debit = money_number(line.get("debit"));
        let line_credit = money_number(line.get("credit"));
        debit += line_debit;
        credit += line_credit;
        let delta = line_debit - line_credit;
        match line.get("account_id").and_then(serde_json::Value::as_str) {
            Some(id) if id == receivable => receivable_balance += delta,
            Some(id) if id == advance => advance_balance += delta,
            Some(id) if id == deposit => deposit_balance += delta,
            _ => {}
        }
    }
    serde_json::json!({
        "debit": debit,
        "credit": credit,
        "receivable": receivable_balance,
        "advance": -advance_balance,
        "deposit": -deposit_balance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_elsewhere_sections_are_refused_by_list_parse() {
        for section in ["rooms", "housekeeping", "front-desk"] {
            assert!(PmsWorkspaceListSection::is_native_elsewhere(section));
            assert_eq!(PmsWorkspaceListSection::parse(section), None, "{section}");
        }
        for section in [
            "reservations",
            "guest-accounts",
            "cashier",
            "inventory",
            "guests",
            "night-audit",
        ] {
            assert!(!PmsWorkspaceListSection::is_native_elsewhere(section));
            assert_eq!(
                PmsWorkspaceListSection::parse(section).map(|s| s.as_str()),
                Some(section)
            );
        }
    }

    #[test]
    fn calendar_requires_strict_order_within_93_days() {
        let ok = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Calendar {
                from: "2026-01-01".to_owned(),
                to: "2026-04-04".to_owned(),
            },
            ..Default::default()
        };
        ok.validate().expect("93-day calendar");
        for (from, to) in [
            ("2026-01-01", "2026-01-01"),
            ("2026-01-02", "2026-01-01"),
            ("2026-01-01", "2026-04-05"),
            ("2026-02-30", "2026-03-01"),
        ] {
            let selection = PmsWorkspaceSelection {
                view: PmsWorkspaceView::Calendar {
                    from: from.to_owned(),
                    to: to.to_owned(),
                },
                ..Default::default()
            };
            assert_eq!(
                selection.validate().expect_err("bad calendar").code,
                "PMS_WORKSPACE_RANGE_INVALID",
                "{from}..{to}"
            );
        }
    }

    #[test]
    fn id_fields_measure_untrimmed_scalars() {
        let padded = format!(" {} ", "x".repeat(126));
        assert!(valid_id_field(&padded));
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Detail { id: padded },
            ..Default::default()
        };
        selection.validate().expect("untrimmed id within cap");
        let empty = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Detail { id: String::new() },
            ..Default::default()
        };
        assert_eq!(
            empty.validate().expect_err("empty id").code,
            "PMS_WORKSPACE_REQUEST_INVALID"
        );
    }

    #[test]
    fn day_controls_only_complete_or_night_audit() {
        let complete = PmsWorkspaceSelection {
            day_controls: true,
            ..Default::default()
        };
        assert!(complete.day_controls_requested());
        let night = PmsWorkspaceSelection {
            day_controls: true,
            view: PmsWorkspaceView::List {
                section: PmsWorkspaceListSection::NightAudit,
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
        assert!(night.day_controls_requested());
        let setup = PmsWorkspaceSelection {
            day_controls: true,
            view: PmsWorkspaceView::Setup,
            ..Default::default()
        };
        assert!(!setup.day_controls_requested());
    }

    fn actor(permissions: &[&str]) -> crate::domain::room_board::PmsBoardActor {
        crate::domain::room_board::PmsBoardActor {
            user_id: "u1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
            modules: vec!["pms".into()],
            expires_at: i64::MAX,
        }
    }

    fn record(kind: &str, data: serde_json::Value) -> PmsRecord {
        PmsRecord {
            id: format!("{kind}-1"),
            kind: kind.into(),
            version: 1,
            updated_at: 1,
            data,
        }
    }

    #[test]
    fn gates_mirror_retained_workspace_sections() {
        let full = actor(&[
            "pms.read",
            "pms.configure",
            "pms.cashier",
            "pms.reports",
            "pms.audit",
            "pms.accounting.prepare",
        ]);
        let complete = PmsWorkspaceSelection {
            day_controls: true,
            ..Default::default()
        };
        let g = gates(&full, &complete, true);
        assert!(g.staff && g.configuration && g.accounting && g.branches && g.parties);
        assert!(g.products && g.warehouses && g.documents && g.ledger);
        assert!(g.transfer_requests && g.charge_corrections && g.booking_delivery);
        assert!(g.stripe_connection && g.stripe_payments && g.day_controls);
        assert!(!g.control_balances);

        let report = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Report,
            ..Default::default()
        };
        let g = gates(&full, &report, true);
        assert!(g.ledger && g.control_balances && g.parties);
        assert!(!g.staff && !g.documents && !g.booking_delivery && !g.day_controls);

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
        let g = gates(&full, &cashier, true);
        // Retained TS loads cashier-section money companions only for the
        // complete payload and the guest-accounts section, not cashier.
        assert!(g.staff && g.documents);
        assert!(!g.stripe_payments && !g.transfer_requests && !g.counter_refunds);
        assert!(!g.configuration && !g.ledger && !g.booking_delivery);

        let accounts = PmsWorkspaceSelection {
            view: PmsWorkspaceView::List {
                section: PmsWorkspaceListSection::GuestAccounts,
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
        let g = gates(&full, &accounts, true);
        assert!(g.staff && g.stripe_payments && g.transfer_requests);
        assert!(g.stripe_connection && g.parties);
        // Counter refunds need pms.approve; bank evidence needs finance.approve.
        assert!(!g.counter_refunds && !g.transfer_bank_evidence);

        // No property still loads configuration sections for setup actors.
        let bare = actor(&["pms.read", "pms.configure"]);
        let dashboard = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Dashboard,
            ..Default::default()
        };
        let g = gates(&bare, &dashboard, false);
        assert!(g.configuration && g.branches && g.products && g.warehouses);
        assert!(!g.parties && !g.documents && !g.ledger);
        let g = gates(&bare, &dashboard, true);
        assert!(!g.configuration);
    }

    #[test]
    fn choices_gate_matches_retained_permissions() {
        let cashier = actor(&["pms.read", "pms.cashier"]);
        choices_gate(&cashier, PmsWorkspaceChoicesKind::Guest).expect("guest choices");
        assert_eq!(
            choices_gate(&cashier, PmsWorkspaceChoicesKind::Block)
                .expect_err("block needs reservations")
                .code,
            "PMS_CHOICES_FORBIDDEN"
        );
        let reader = actor(&["pms.read"]);
        assert_eq!(
            choices_gate(&reader, PmsWorkspaceChoicesKind::Guest)
                .expect_err("guest needs operation perm")
                .code,
            "PMS_CHOICES_FORBIDDEN"
        );
    }

    #[test]
    fn list_range_defaults_and_span_guard() {
        let (from, to) = resolve_list_range("2026-03-15", None, None).expect("defaults");
        assert_eq!((from.as_str(), to.as_str()), ("2026-02-13", "2026-05-14"));
        let (from, to) =
            resolve_list_range("2026-03-15", Some("2026-01-01"), None).expect("default to");
        assert_eq!((from.as_str(), to.as_str()), ("2026-01-01", "2026-04-01"));
        assert_eq!(
            resolve_list_range("2026-03-15", Some("2026-01-01"), Some("2026-05-01"))
                .expect_err("span over 93 days")
                .code,
            "PMS_WORKSPACE_RANGE_INVALID"
        );
        assert_eq!(
            resolve_list_range("2026-03-15", Some("2026-03-16"), Some("2026-03-15"))
                .expect_err("reversed range")
                .code,
            "PMS_WORKSPACE_RANGE_INVALID"
        );
    }

    #[test]
    fn visible_records_follow_guest_financial_pricing() {
        let rows = vec![
            record("guest", serde_json::json!({})),
            record("entry", serde_json::json!({})),
            record("rate", serde_json::json!({})),
            record("item", serde_json::json!({"price": 500})),
            record("block", serde_json::json!({"kind": "group"})),
            record("block", serde_json::json!({"kind": "maintenance"})),
            record(
                "stay",
                serde_json::json!({"prices": [1], "upgrades": [], "bookingPolicy": {}}),
            ),
            record(
                "guest_account",
                serde_json::json!({"due": 9, "advance": 8, "advanceTax": 7, "deposit": 6}),
            ),
        ];
        let reader = actor(&["pms.read"]);
        let visible = visible_workspace_records(&reader, rows.clone()).expect("visible");
        let kinds: Vec<&str> = visible.iter().map(|r| r.kind.as_str()).collect();
        assert_eq!(
            kinds,
            ["item", "block", "stay"],
            "guest kinds dropped, group block dropped, rate dropped"
        );
        assert_eq!(visible[0].data["price"], serde_json::json!(0));
        assert_eq!(visible[2].data["prices"], serde_json::json!([]));
        assert!(visible[2].data.get("upgrades").is_none());

        let desk = actor(&["pms.read", "pms.frontdesk"]);
        let visible = visible_workspace_records(&desk, rows.clone()).expect("visible");
        let kinds: Vec<&str> = visible.iter().map(|r| r.kind.as_str()).collect();
        assert!(
            !kinds.contains(&"entry") && kinds.contains(&"guest_account"),
            "guest without financial keeps account, drops entries: {kinds:?}"
        );
        let account = visible
            .iter()
            .find(|r| r.kind == "guest_account")
            .expect("account");
        assert_eq!(account.data["due"], serde_json::json!(0));

        let cashier = actor(&["pms.read", "pms.cashier"]);
        let visible = visible_workspace_records(&cashier, rows).expect("visible");
        assert_eq!(visible.len(), 8, "financial actor sees every kind");
    }

    #[test]
    fn ledger_totals_sum_and_balance_controls() {
        let config = serde_json::json!({
            "accounts": {"receivable": "r1", "advance": "a1", "deposit": "d1"}
        });
        let lines = vec![
            serde_json::json!({"account_id": "r1", "debit": "100.5", "credit": "20"}),
            serde_json::json!({"account_id": "a1", "debit": 0, "credit": 30}),
            serde_json::json!({"account_id": "d1", "debit": 5, "credit": 5}),
            serde_json::json!({"account_id": "x", "debit": 1, "credit": 2}),
        ];
        let totals = ledger_totals(&config, &lines);
        assert_eq!(totals["debit"], serde_json::json!(106.5));
        assert_eq!(totals["credit"], serde_json::json!(57.0));
        assert_eq!(totals["receivable"], serde_json::json!(80.5));
        assert_eq!(totals["advance"], serde_json::json!(30.0));
        assert_eq!(totals["deposit"], serde_json::json!(0.0));
    }

    #[test]
    fn visible_records_keep_full_choice_data_for_authorized_actors() {
        let rows = vec![
            record(
                "guest",
                serde_json::json!({"name": "Ann", "email": "ann@example.com", "phone": "+66810000000", "preferences": {"floor": "high"}}),
            ),
            record(
                "block",
                serde_json::json!({"name": "Rain Group", "kind": "group", "state": "active", "roomTypeId": "deluxe", "arrival": "2026-04-01", "departure": "2026-04-03"}),
            ),
        ];
        let desk = actor(&["pms.read", "pms.frontdesk"]);
        let visible = visible_workspace_records(&desk, rows.clone()).expect("visible");
        assert_eq!(visible.len(), rows.len());
        for (got, want) in visible.iter().zip(rows.iter()) {
            assert_eq!(got.data, want.data);
        }
        let reader = actor(&["pms.read"]);
        let visible = visible_workspace_records(&reader, rows).expect("visible");
        assert!(visible.is_empty());
    }
}
