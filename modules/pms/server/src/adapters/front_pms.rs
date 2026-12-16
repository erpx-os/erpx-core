//! Owner-local Front catch-all executors for the PMS legs (S4):
//! `pms_workspace` (G20, plus the G8 hotel-record detail), `pms_command`
//! (P24 guest operations) and `booking_change` (P22 staff booking-changes).
//!
//! These bind the existing [`PmsHttpBackend`] workspace/list/command/
//! staff-booking-change backends exactly as the bare `/pms` routes do;
//! composition (lead S0) adapts the work-projection
//! `FrontCatchAllBackend::pms_workspace/pms_command/booking_change` ports
//! to [`PmsFrontExecutor`]/[`PmsHttpFrontExecutor`] and supplies the
//! verified Front actor's `user_id` plus the request header facts. The
//! work-projection ingress already applied the origin gate, the Front
//! actor resolution, guest-account canonicalization of command bodies,
//! the 38-op front PMS allowlist and the idempotency-key presence rule;
//! this module re-checks the allowlist/disposition fail-closed (never a
//! silent pass) and applies the retained TS `frontMode=true` workspace
//! transform. It mints no session, scope, actor or permission.
use crate::adapters::pms_http::{
    PmsHttpBackend, PmsHttpFrontDeskRequest, PmsHttpFuture, PmsHttpReadRequest,
    PmsHttpStaffBookingChangeRequest, PmsHttpWorkspaceCommandRequest, PmsHttpWorkspaceRequest,
    exact_workspace_command_rejection, parse_staff_booking_change_command,
};
use crate::domain::front_desk::PmsFrontDeskSelection;
use crate::domain::pms_workspace::{
    PmsWorkspaceChoicesKind, PmsWorkspaceListSection, PmsWorkspaceSelection, PmsWorkspaceView,
    invalid as workspace_invalid, valid_id_field,
};
use crate::domain::pms_workspace_command::{PmsWorkspaceCommandDisposition, classify};
use crate::domain::room_board::{PmsBoardSection, PmsBoardSelection, cp_len};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeSet, sync::Arc};

/// Verified transport facts for one Front PMS invocation, supplied by
/// composition from the matched ingress request and Front actor:
/// `host`/`headers` are the registered Holding target and the request
/// headers (composition's `PmsHttpBackend` impl resolves the Account
/// session/proof from them exactly as on the bare routes), `user_id` is
/// `FrontActorFacts.user_id` (the retained `actor.userId` the TS
/// `frontMode` transform filters by).
pub struct PmsFrontContext<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub user_id: &'a str,
}

/// The 38 front PMS guest operations (`FRONT_PMS_OPERATIONS` in
/// work-projection `domain/front_app.rs`, re-checked here so a direct
/// composition call can never widen the front surface).
pub const FRONT_PMS_OPERATIONS: &[&str] = &[
    "reservation.create",
    "reservation.cancel",
    "reservation.no_show",
    "stay.cancel",
    "stay.no_show",
    "stay.assign",
    "stay.move",
    "stay.upgrade",
    "stay.guest",
    "stay.route_guest_account",
    "stay.check_in",
    "stay.preview_checkout",
    "stay.check_out",
    "stay.change_dates",
    "charge.add",
    "payment.receive",
    "payment.deposit",
    "payment.apply_deposit",
    "payment.request_transfer",
    "payment.cancel_transfer",
    "refund.request",
    "refund.pay",
    "charge.correction.request",
    "guest_account.close",
    "shift.open",
    "cash.move",
    "shift.close",
    "task.create",
    "task.assign",
    "task.start",
    "task.complete",
    "task.inspect",
    "room.dnd",
    "room.observe",
    "maintenance.open",
    "maintenance.close",
    "night.start",
    "night.resume",
];

/// Retained `frontPermissions` (`application/pms.ts`), in TS order.
const FRONT_PERMISSIONS: &[&str] = &[
    "pms.read",
    "pms.reservations",
    "pms.frontdesk",
    "pms.cashier",
    "pms.housekeeping",
    "pms.inspect",
    "pms.maintenance",
    "pms.audit",
];

/// Snapshot record kinds visible in front mode (retained TS filter).
const FRONT_RECORD_KINDS: &[&str] = &[
    "room_type",
    "room",
    "rate",
    "guest",
    "reservation",
    "stay",
    "guest_account",
    "entry",
    "task",
    "block",
    "shift",
    "refund",
    "night",
];

/// Retained `pmsAccountKeys` (`domain/pms-model.ts`), blanked in the
/// front-mode config redaction.
const FRONT_ACCOUNT_KEYS: &[&str] = &[
    "cash",
    "bank",
    "edc",
    "receivable",
    "advance",
    "deposit",
    "revenue",
    "service",
    "tax",
    "prepaidTax",
    "inventory",
    "consumption",
    "commission",
    "cashDifference",
];

fn board_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_BOARD_REQUEST_INVALID",
        "Use one bounded room board selection.",
    )
}

fn front_desk_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_FRONT_DESK_REQUEST_INVALID",
        "Use one bounded front-desk selection.",
    )
}

fn command_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FRONT_PMS_COMMAND_UNAVAILABLE",
        "The native PMS command service is unavailable.",
    )
}

/// Mirror of the `pms_http` ingress `id` rule (1..=200 scalars, no
/// control characters) under the caller's error code.
fn bounded_id(value: &str, code: &'static str) -> Result<String, BusinessError> {
    if value.is_empty() || cp_len(value) > 200 || value.chars().any(char::is_control) {
        return Err(BusinessError::invalid(
            code,
            "Use a valid bounded identifier.",
        ));
    }
    Ok(value.to_owned())
}

/// Duplicate-rejecting pair map with the leg's own malformed error,
/// mirroring `pms_http::exact_query_pairs`.
fn pairs_map(
    query: &[(String, String)],
    invalid: fn() -> BusinessError,
) -> Result<std::collections::BTreeMap<String, String>, BusinessError> {
    let mut pairs = std::collections::BTreeMap::new();
    for (name, value) in query {
        if pairs.insert(name.clone(), value.clone()).is_some() {
            return Err(invalid());
        }
    }
    Ok(pairs)
}

/// `canonicalGuestAccount` value mappings that reach the read selection
/// (`pmsReadSelectionFromSearch`): `section=folios` becomes
/// `guest-accounts`; `kind=folio` becomes `guest_account` (then fails
/// the choices-kind enum, exactly as the retained Zod parse does).
fn canonical_section(value: &str) -> &str {
    if value == "folios" {
        "guest-accounts"
    } else {
        value
    }
}

fn canonical_kind(value: &str) -> &str {
    if value == "folio" {
        "guest_account"
    } else {
        value
    }
}

/// One parsed Front workspace selection: the bare `/pms` ingress dispatch
/// (`read_workspace`) over already-decoded query pairs — `rooms`/
/// `housekeeping` list views to the board backend, `front-desk` to the
/// front-desk backend, everything else to the workspace backend.
#[derive(Clone, Debug)]
pub enum FrontWorkspaceSelection {
    Board(PmsBoardSelection),
    FrontDesk(PmsFrontDeskSelection),
    Workspace(PmsWorkspaceSelection),
}

fn board_selection(
    property: Option<&str>,
    query: &[(String, String)],
    section: PmsBoardSection,
) -> Result<PmsBoardSelection, BusinessError> {
    let pairs = pairs_map(query, board_malformed)?;
    let mut parsed = PmsBoardSelection::default();
    parsed.section = section;
    for (name, value) in &pairs {
        match name.as_str() {
            "view" | "section" | "selectedId" | "record" | "detailId" => {}
            "property" => {
                parsed.property_id = Some(bounded_id(value, "PMS_BOARD_REQUEST_INVALID")?);
            }
            "status" => parsed.status = value.clone(),
            "q" => parsed.q = value.clone(),
            "building" => parsed.building = value.clone(),
            "floor" => parsed.floor = value.clone(),
            "typeId" => {
                parsed.type_id = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            "page" => {
                parsed.page = value.parse::<u32>().map_err(|_| board_malformed())?;
            }
            "from" => {
                parsed.from = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            "to" => {
                parsed.to = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            _ => return Err(board_malformed()),
        }
    }
    if parsed.property_id.is_none() {
        if let Some(value) = property {
            parsed.property_id = Some(bounded_id(value, "PMS_BOARD_REQUEST_INVALID")?);
        }
    }
    if let Some(selected) = pairs
        .get("selectedId")
        .or_else(|| pairs.get("record"))
        .or_else(|| pairs.get("detailId"))
    {
        parsed.selected_id = Some(bounded_id(selected, "PMS_BOARD_REQUEST_INVALID")?);
    }
    parsed.normalize();
    parsed.validate()?;
    Ok(parsed)
}

fn front_desk_selection(
    property: Option<&str>,
    query: &[(String, String)],
) -> Result<PmsFrontDeskSelection, BusinessError> {
    let pairs = pairs_map(query, front_desk_malformed)?;
    let mut parsed = PmsFrontDeskSelection::default();
    for (name, value) in &pairs {
        match name.as_str() {
            "view" | "section" | "selectedId" | "record" | "detailId" | "guestAccount"
            | "queue" => {}
            "property" => {
                parsed.property_id = Some(bounded_id(value, "PMS_FRONT_DESK_REQUEST_INVALID")?);
            }
            "status" => parsed.status = value.clone(),
            "q" => parsed.q = value.clone(),
            "page" => {
                parsed.page = value.parse::<u32>().map_err(|_| front_desk_malformed())?;
            }
            "from" => {
                parsed.from = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            "to" => {
                parsed.to = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            _ => return Err(front_desk_malformed()),
        }
    }
    if parsed.property_id.is_none() {
        if let Some(value) = property {
            parsed.property_id = Some(bounded_id(value, "PMS_FRONT_DESK_REQUEST_INVALID")?);
        }
    }
    if let Some(status) = pairs.get("status").or_else(|| pairs.get("queue")) {
        parsed.status = status.clone();
    }
    if let Some(selected) = pairs
        .get("selectedId")
        .or_else(|| pairs.get("record"))
        .or_else(|| pairs.get("detailId"))
        .or_else(|| pairs.get("guestAccount"))
    {
        parsed.selected_id = Some(bounded_id(selected, "PMS_FRONT_DESK_REQUEST_INVALID")?);
    }
    parsed.normalize();
    parsed.validate()?;
    Ok(parsed)
}

/// Workspace-leg selection from decoded pairs, mirroring
/// `pms_http::parse_workspace_query` field-for-field (unknown or
/// duplicate keys refused, view-specific fields, 93-day ranges) with
/// guest-account canonicalization applied to `section`/`kind` values.
/// The explicit `property`/`day_controls` arguments (the ingress port's
/// first-value reads) win over the pairs when present.
fn workspace_selection(
    property: Option<&str>,
    day_controls: bool,
    query: &[(String, String)],
) -> Result<PmsWorkspaceSelection, BusinessError> {
    let mut property_pair: Option<String> = None;
    let mut day_pair: Option<String> = None;
    let mut view_name: Option<String> = None;
    let mut section: Option<String> = None;
    let mut kind: Option<String> = None;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut detail_id: Option<String> = None;
    let mut page_raw: Option<String> = None;
    let mut q = String::new();
    let mut status = String::new();
    let mut building = String::new();
    let mut floor = String::new();
    let mut type_id_raw: Option<String> = None;
    let mut selected_id: Option<String> = None;
    let mut seen = BTreeSet::new();
    for (name, value) in query {
        if !seen.insert(name.clone()) {
            return Err(workspace_invalid());
        }
        match name.as_str() {
            "property" => {
                if cp_len(value) > 200 {
                    return Err(workspace_invalid());
                }
                property_pair = Some(value.clone());
            }
            "dayControls" => day_pair = Some(value.clone()),
            "view" => view_name = Some(value.clone()),
            "section" => section = Some(canonical_section(value).to_owned()),
            "kind" => kind = Some(canonical_kind(value).to_owned()),
            "from" => from = Some(value.clone()),
            "to" => to = Some(value.clone()),
            "id" => detail_id = Some(value.clone()),
            "page" => page_raw = Some(value.clone()),
            "q" => q = value.clone(),
            "status" => status = value.clone(),
            "building" => building = value.clone(),
            "floor" => floor = value.clone(),
            "typeId" => type_id_raw = Some(value.clone()),
            "selectedId" => selected_id = Some(value.clone()),
            _ => return Err(workspace_invalid()),
        }
    }
    let optional_id = |raw: Option<String>| -> Result<Option<String>, BusinessError> {
        match raw {
            None => Ok(None),
            Some(value) if valid_id_field(&value) => Ok(Some(value)),
            Some(_) => Err(workspace_invalid()),
        }
    };
    let view = match view_name.as_deref() {
        None => PmsWorkspaceView::Complete,
        Some("dashboard") => PmsWorkspaceView::Dashboard,
        Some("setup") => PmsWorkspaceView::Setup,
        Some("report") => PmsWorkspaceView::Report,
        Some("choices") => {
            let kind = kind
                .as_deref()
                .and_then(PmsWorkspaceChoicesKind::parse)
                .ok_or_else(workspace_invalid)?;
            PmsWorkspaceView::Choices {
                kind,
                q,
                selected_id: optional_id(selected_id)?,
            }
        }
        Some("calendar") => {
            let from = from.ok_or_else(workspace_invalid)?;
            let to = to.ok_or_else(workspace_invalid)?;
            PmsWorkspaceView::Calendar { from, to }
        }
        Some("detail") => {
            let id = detail_id
                .filter(|value| valid_id_field(value))
                .ok_or_else(workspace_invalid)?;
            PmsWorkspaceView::Detail { id }
        }
        Some("list") => {
            let section_name = section.ok_or_else(workspace_invalid)?;
            if PmsWorkspaceListSection::is_native_elsewhere(&section_name) {
                return Err(workspace_invalid());
            }
            let section =
                PmsWorkspaceListSection::parse(&section_name).ok_or_else(workspace_invalid)?;
            let page = match page_raw.as_deref() {
                None | Some("") => 0,
                Some(raw) => raw.parse::<u32>().map_err(|_| workspace_invalid())?,
            };
            PmsWorkspaceView::List {
                section,
                from,
                to,
                page,
                q,
                status,
                building,
                floor,
                type_id: match type_id_raw {
                    None => None,
                    Some(value) if value.is_empty() => None,
                    Some(value) if valid_id_field(&value) => Some(value),
                    Some(_) => return Err(workspace_invalid()),
                },
                selected_id: optional_id(selected_id)?,
            }
        }
        Some(_) => return Err(workspace_invalid()),
    };
    let mut selection = PmsWorkspaceSelection {
        property_id: property.map(str::to_owned).or(property_pair),
        day_controls: day_pair.map(|value| value == "1").unwrap_or(day_controls),
        view,
    };
    selection.normalize();
    selection.validate()?;
    Ok(selection)
}

/// Parse one Front workspace query (already-decoded pairs) into the
/// bare-route dispatch legs. Exact-list detection mirrors
/// `pms_http::exact_list_kind`: first `view`/`section` values only; a
/// duplicated `view`/`section` falls through to the workspace leg
/// (which then refuses the duplicate).
pub fn parse_front_selection(
    property: Option<&str>,
    day_controls: bool,
    query: &[(String, String)],
) -> Result<FrontWorkspaceSelection, BusinessError> {
    let (mut view, mut section, mut duplicate) = (None, None, false);
    for (name, value) in query {
        match name.as_str() {
            "view" if view.is_none() => view = Some(value.as_str()),
            "section" if section.is_none() => section = Some(value.as_str()),
            "view" | "section" => duplicate = true,
            _ => {}
        }
    }
    if !duplicate && view == Some("list") {
        match section.map(canonical_section) {
            Some("rooms") => {
                return Ok(FrontWorkspaceSelection::Board(board_selection(
                    property,
                    query,
                    PmsBoardSection::Rooms,
                )?));
            }
            Some("housekeeping") => {
                return Ok(FrontWorkspaceSelection::Board(board_selection(
                    property,
                    query,
                    PmsBoardSection::Housekeeping,
                )?));
            }
            Some("front-desk") => {
                return Ok(FrontWorkspaceSelection::FrontDesk(front_desk_selection(
                    property, query,
                )?));
            }
            _ => {}
        }
    }
    Ok(FrontWorkspaceSelection::Workspace(workspace_selection(
        property,
        day_controls,
        query,
    )?))
}

/// Retained front-mode property-config redaction (`pms.ts`): only
/// currency/minorUnit/timezone survive; every account key blanks.
fn front_config(old: &serde_json::Value) -> serde_json::Value {
    let pick = |key: &str| old.get(key).cloned();
    let mut accounts = serde_json::Map::new();
    for key in FRONT_ACCOUNT_KEYS {
        accounts.insert((*key).to_owned(), serde_json::Value::String(String::new()));
    }
    serde_json::json!({
        "country": "",
        "currency": pick("currency").unwrap_or_else(|| serde_json::json!("")),
        "minorUnit": pick("minorUnit").unwrap_or_else(|| serde_json::json!(0)),
        "timezone": pick("timezone").unwrap_or_else(|| serde_json::json!("")),
        "checkIn": "",
        "checkOut": "",
        "cancellationPolicy": "",
        "chartId": "",
        "taxBps": 0,
        "serviceBps": 0,
        "taxInclusive": false,
        "advanceTax": false,
        "preparedBy": "",
        "approvedBy": null,
        "revision": 0,
        "accounts": accounts,
    })
}

/// Keep only rows whose `field` equals the Front actor's user id
/// (retained `recorded_by === actor.userId` / front corrections
/// `requested_by` filters). Non-array payloads pass through untouched.
fn filter_own_rows(value: &mut serde_json::Value, field: &str, user_id: &str) {
    if let Some(rows) = value.as_array_mut() {
        rows.retain(|row| row.get(field).and_then(serde_json::Value::as_str) == Some(user_id));
    }
}

/// Apply the retained TS `pmsWorkspace(..., frontMode=true, ...)`
/// transform to a bare-mode workspace payload (`PmsHttpResponse.data`
/// from the workspace backend): configuration/accounting/ledger
/// companions closed, front permission subset, own-rows filters,
/// snapshot record-kind filter with entry `sourceKey` masking, config
/// redaction, list-meta pruning, `frontReady` and audit-only day
/// controls. Non-object payloads pass through untouched.
pub fn front_mode_workspace(mut data: serde_json::Value, user_id: &str) -> serde_json::Value {
    let Some(map) = data.as_object_mut() else {
        return data;
    };
    let held: Vec<String> = map
        .get("permissions")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let held_audit = held.iter().any(|permission| permission == "pms.audit");
    for key in [
        "accounts",
        "charts",
        "parties",
        "products",
        "warehouses",
        "branches",
        "bookingDelivery",
        "stripePayments",
        "counterRefunds",
        "bookingRefunds",
        "transferBankEvidence",
    ] {
        map.insert(key.to_owned(), serde_json::Value::Array(Vec::new()));
    }
    map.insert("stripeConnectionReady".to_owned(), serde_json::json!(false));
    map.insert("ledger".to_owned(), serde_json::Value::Null);
    map.insert("controlBalances".to_owned(), serde_json::Value::Null);
    if !held_audit {
        map.insert("dayControls".to_owned(), serde_json::Value::Null);
    }
    map.insert(
        "permissions".to_owned(),
        serde_json::json!(
            FRONT_PERMISSIONS
                .iter()
                .filter(|permission| held.iter().any(|held| held == *permission))
                .collect::<Vec<_>>()
        ),
    );
    if let Some(readiness) = map
        .get_mut("bookingReadiness")
        .and_then(|value| value.as_object_mut())
    {
        readiness.insert("connect".to_owned(), serde_json::json!(false));
    }
    if let Some(rows) = map.get_mut("transferRequests") {
        filter_own_rows(rows, "recorded_by", user_id);
    }
    if let Some(rows) = map.get_mut("chargeCorrections") {
        filter_own_rows(rows, "requested_by", user_id);
    }
    let readiness_empty = map
        .get("readiness")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| items.is_empty());
    let mut front_ready = false;
    if let Some(snapshot) = map
        .get_mut("snapshot")
        .and_then(|value| value.as_object_mut())
    {
        let mut visible: Vec<String> = Vec::new();
        if let Some(records) = snapshot
            .get_mut("records")
            .and_then(serde_json::Value::as_array_mut)
        {
            let mut kept: Vec<serde_json::Value> = Vec::with_capacity(records.len());
            for row in records.iter_mut() {
                let kind = row
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                if !FRONT_RECORD_KINDS.contains(&kind) {
                    continue;
                }
                let own = |field: &str| {
                    row.get("data")
                        .and_then(|data| data.get(field))
                        .and_then(serde_json::Value::as_str)
                        == Some(user_id)
                };
                if kind == "refund" && !own("requestedBy") {
                    continue;
                }
                if kind == "shift" && !own("userId") {
                    continue;
                }
                if kind == "entry" {
                    if let Some(record_data) = row
                        .get_mut("data")
                        .and_then(serde_json::Value::as_object_mut)
                    {
                        let masked = match record_data
                            .get("sourceKey")
                            .and_then(serde_json::Value::as_str)
                        {
                            Some(source) if source.starts_with("pos:") => "pos",
                            _ => "front",
                        };
                        record_data.insert("sourceKey".to_owned(), serde_json::json!(masked));
                    }
                }
                if let Some(id) = row.get("id").and_then(serde_json::Value::as_str) {
                    visible.push(id.to_owned());
                }
                kept.push(row.clone());
            }
            *records = kept;
        }
        if let Some(property) = snapshot
            .get_mut("property")
            .and_then(serde_json::Value::as_object_mut)
        {
            front_ready = property.get("state").and_then(serde_json::Value::as_str) == Some("open")
                && readiness_empty;
            if let Some(config) = property.get_mut("config") {
                let redacted = front_config(config);
                *config = redacted;
            }
        }
        if let Some(meta) = snapshot
            .get_mut("listMeta")
            .and_then(serde_json::Value::as_object_mut)
        {
            if let Some(ids) = meta
                .get_mut("ids")
                .and_then(serde_json::Value::as_array_mut)
            {
                ids.retain(|id| {
                    id.as_str()
                        .is_some_and(|id| visible.iter().any(|seen| seen == id))
                });
            }
            let selected_gone = meta.get("selectedId").is_some_and(|selected| {
                !selected
                    .as_str()
                    .is_some_and(|id| visible.iter().any(|seen| seen == id))
            });
            if selected_gone {
                meta.remove("selectedId");
            }
        }
    }
    map.insert("frontReady".to_owned(), serde_json::json!(front_ready));
    data
}

/// Front workspace read (G20): parse the selection, dispatch to the
/// board/front-desk/workspace backend exactly as the bare ingress
/// does, and apply the `frontMode=true` transform to the workspace
/// payload. Board/front-desk list payloads pass through untouched
/// (bare-route parity; see REPORT waivers).
pub async fn front_pms_workspace(
    backend: &dyn PmsHttpBackend,
    context: &PmsFrontContext<'_>,
    property: Option<&str>,
    day_controls: bool,
    query: &[(String, String)],
) -> Result<serde_json::Value, BusinessError> {
    match parse_front_selection(property, day_controls, query)? {
        FrontWorkspaceSelection::Board(selection) => Ok(backend
            .read(PmsHttpReadRequest {
                host: context.host,
                holding_slug: context.holding_slug,
                headers: context.headers,
                selection,
            })
            .await?
            .data),
        FrontWorkspaceSelection::FrontDesk(selection) => Ok(backend
            .front_desk(PmsHttpFrontDeskRequest {
                host: context.host,
                holding_slug: context.holding_slug,
                headers: context.headers,
                selection,
            })
            .await?
            .data),
        FrontWorkspaceSelection::Workspace(selection) => {
            let reply = backend
                .workspace(PmsHttpWorkspaceRequest {
                    host: context.host,
                    holding_slug: context.holding_slug,
                    headers: context.headers,
                    selection,
                })
                .await?;
            Ok(front_mode_workspace(reply.data, context.user_id))
        }
    }
}

/// Front hotel-record detail read (G8): the retained home read calls
/// `pmsWorkspace(actor, property, false, true, {view:'detail', id})` —
/// property required, day controls off, front mode on.
pub async fn front_hotel_record(
    backend: &dyn PmsHttpBackend,
    context: &PmsFrontContext<'_>,
    record_id: &str,
    property: Option<&str>,
) -> Result<serde_json::Value, BusinessError> {
    let property = property
        .filter(|value| !value.is_empty())
        .ok_or_else(workspace_invalid)?;
    let mut selection = PmsWorkspaceSelection {
        property_id: Some(property.to_owned()),
        day_controls: false,
        view: PmsWorkspaceView::Detail {
            id: record_id.to_owned(),
        },
    };
    selection.validate()?;
    let reply = backend
        .workspace(PmsHttpWorkspaceRequest {
            host: context.host,
            holding_slug: context.holding_slug,
            headers: context.headers,
            selection,
        })
        .await?;
    Ok(front_mode_workspace(reply.data, context.user_id))
}

/// Fail-closed gate for one front guest operation: only the
/// Rust-native families of the owner registry may delegate. Exact
/// rejections keep their retained status/code/message verbatim;
/// `NotYetNative` (the PMS cashier cluster), provider-internal,
/// stripe-sibling, absent and non-front operations all fail closed
/// with 503 `FRONT_PMS_COMMAND_UNAVAILABLE` — never a silent pass.
pub fn front_command_gate(operation: &str) -> Result<(), BusinessError> {
    if !FRONT_PMS_OPERATIONS.contains(&operation) {
        return Err(command_unavailable());
    }
    match classify(operation) {
        None => Err(command_unavailable()),
        Some(command) => match command.disposition {
            PmsWorkspaceCommandDisposition::ExactRejection(_) => {
                Err(exact_workspace_command_rejection(operation)
                    .expect("exact rejection classified above"))
            }
            PmsWorkspaceCommandDisposition::GuestAccountNative
            | PmsWorkspaceCommandDisposition::ReservationNative
            | PmsWorkspaceCommandDisposition::StayRoomNative
            | PmsWorkspaceCommandDisposition::StayLifecycleNative
            | PmsWorkspaceCommandDisposition::RoomCommandNative
            | PmsWorkspaceCommandDisposition::NightAuditNative
            | PmsWorkspaceCommandDisposition::CashierNative => Ok(()),
            _ => Err(command_unavailable()),
        },
    }
}

/// Front guest operations (P24): gate on the owner registry, then bind
/// the `pms_http` workspace-command backend (which dispatches the
/// native families through their owner use cases). `body` is the
/// ingress-canonicalized command; its `operation` drives the gate.
pub async fn front_pms_command(
    backend: &dyn PmsHttpBackend,
    context: &PmsFrontContext<'_>,
    body: serde_json::Value,
    key: &str,
) -> Result<serde_json::Value, BusinessError> {
    let operation = body
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    front_command_gate(&operation)?;
    let reply = backend
        .workspace_command(PmsHttpWorkspaceCommandRequest {
            host: context.host,
            holding_slug: context.holding_slug,
            headers: context.headers,
            operation: &operation,
            idempotency_key: key.to_owned(),
            command: body,
        })
        .await?;
    Ok(reply.data)
}

/// Staff booking-changes (P22): re-parse the canonical command body
/// with the retained bare-route parser (same strict schema, error
/// surface and bounds) and bind the `pms_http` staff booking-change
/// backend.
pub async fn front_booking_change(
    backend: &dyn PmsHttpBackend,
    context: &PmsFrontContext<'_>,
    body: serde_json::Value,
    key: &str,
) -> Result<serde_json::Value, BusinessError> {
    let bytes = serde_json::to_vec(&body).map_err(|_| {
        BusinessError::invalid(
            "PMS_STAFF_BOOKING_CHANGE_INVALID",
            "Use one bounded staff booking change request.",
        )
    })?;
    let command = parse_staff_booking_change_command(&bytes, Some(key))?;
    let reply = backend
        .staff_booking_change(PmsHttpStaffBookingChangeRequest {
            host: context.host,
            holding_slug: context.holding_slug,
            headers: context.headers,
            action: &command.action,
            reservation_id: command.reservation_id,
            reason: command.reason,
            override_flag: command.override_flag,
            items: command.items,
            proposal_token: command.proposal_token,
            idempotency_key: command.idempotency_key,
        })
        .await?;
    Ok(reply.data)
}

/// Owner-local mirror of the work-projection
/// `FrontCatchAllBackend::{pms_workspace, pms_command, booking_change}`
/// ports (plus the G8 `hotel_record` detail the `pms_home_read` leg
/// needs), so lead S0 binds the ingress with one-line delegations.
/// Signatures are exact; only the actor type differs (`user_id` arrives
/// on [`PmsFrontContext`] instead of the work-projection actor facts).
pub trait PmsFrontExecutor: Send + Sync {
    fn pms_workspace<'a>(
        &'a self,
        context: &'a PmsFrontContext<'a>,
        property: Option<&'a str>,
        day_controls: bool,
        query: &'a [(String, String)],
    ) -> PmsHttpFuture<'a, serde_json::Value>;

    fn hotel_record<'a>(
        &'a self,
        context: &'a PmsFrontContext<'a>,
        record_id: &'a str,
        property: Option<&'a str>,
    ) -> PmsHttpFuture<'a, serde_json::Value>;

    fn pms_command<'a>(
        &'a self,
        context: &'a PmsFrontContext<'a>,
        body: serde_json::Value,
        key: &'a str,
    ) -> PmsHttpFuture<'a, serde_json::Value>;

    fn booking_change<'a>(
        &'a self,
        context: &'a PmsFrontContext<'a>,
        body: serde_json::Value,
        key: &'a str,
    ) -> PmsHttpFuture<'a, serde_json::Value>;
}

/// [`PmsFrontExecutor`] over a bound [`PmsHttpBackend`] (the same
/// backend instance composition mounts on the bare `/pms` routes).
pub struct PmsHttpFrontExecutor {
    backend: Arc<dyn PmsHttpBackend>,
}

impl PmsHttpFrontExecutor {
    pub fn new(backend: Arc<dyn PmsHttpBackend>) -> Self {
        Self { backend }
    }
}

impl PmsFrontExecutor for PmsHttpFrontExecutor {
    fn pms_workspace<'a>(
        &'a self,
        context: &'a PmsFrontContext<'a>,
        property: Option<&'a str>,
        day_controls: bool,
        query: &'a [(String, String)],
    ) -> PmsHttpFuture<'a, serde_json::Value> {
        Box::pin(front_pms_workspace(
            &*self.backend,
            context,
            property,
            day_controls,
            query,
        ))
    }

    fn hotel_record<'a>(
        &'a self,
        context: &'a PmsFrontContext<'a>,
        record_id: &'a str,
        property: Option<&'a str>,
    ) -> PmsHttpFuture<'a, serde_json::Value> {
        Box::pin(front_hotel_record(
            &*self.backend,
            context,
            record_id,
            property,
        ))
    }

    fn pms_command<'a>(
        &'a self,
        context: &'a PmsFrontContext<'a>,
        body: serde_json::Value,
        key: &'a str,
    ) -> PmsHttpFuture<'a, serde_json::Value> {
        Box::pin(front_pms_command(&*self.backend, context, body, key))
    }

    fn booking_change<'a>(
        &'a self,
        context: &'a PmsFrontContext<'a>,
        body: serde_json::Value,
        key: &'a str,
    ) -> PmsHttpFuture<'a, serde_json::Value> {
        Box::pin(front_booking_change(&*self.backend, context, body, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::pms_http::PmsHttpResponse;
    use std::sync::Mutex;

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn payload(audit: bool) -> serde_json::Value {
        serde_json::json!({
            "permissions": if audit {
                vec!["pms.read", "pms.configure", "pms.audit", "pms.cashier"]
            } else {
                vec!["pms.read", "pms.configure", "pms.reports"]
            },
            "accounts": [1],
            "charts": [1],
            "parties": [1],
            "products": [1],
            "warehouses": [1],
            "branches": [1],
            "bookingDelivery": [1],
            "stripePayments": [1],
            "counterRefunds": [1],
            "bookingRefunds": [1],
            "transferBankEvidence": [1],
            "stripeConnectionReady": true,
            "ledger": {"debit": 5},
            "controlBalances": {"due": 1},
            "dayControls": {"open": 1},
            "bookingReadiness": {"email": true, "connect": true},
            "readiness": [],
            "transferRequests": [
                {"recorded_by": "u1", "id": "t1"},
                {"recorded_by": "u2", "id": "t2"}
            ],
            "chargeCorrections": [
                {"requested_by": "u1", "id": "c1"},
                {"requested_by": "u2", "id": "c2"}
            ],
            "snapshot": {
                "property": {
                    "state": "open",
                    "config": {
                        "currency": "THB", "minorUnit": 2, "timezone": "Asia/Bangkok",
                        "chartId": "ch1", "country": "TH",
                        "accounts": {"bank": "b1", "cash": "ca1"}
                    }
                },
                "records": [
                    {"id": "r1", "kind": "room", "data": {}},
                    {"id": "r2", "kind": "credit", "data": {}},
                    {"id": "r3", "kind": "refund", "data": {"requestedBy": "u1"}},
                    {"id": "r4", "kind": "refund", "data": {"requestedBy": "u2"}},
                    {"id": "r5", "kind": "shift", "data": {"userId": "u1"}},
                    {"id": "r6", "kind": "shift", "data": {"userId": "u2"}},
                    {"id": "r7", "kind": "entry", "data": {"sourceKey": "pos:sale-1"}},
                    {"id": "r8", "kind": "entry", "data": {"total": 3}},
                    {"id": "r9", "kind": "guest", "data": {}}
                ],
                "listMeta": {"ids": ["r1", "r2", "r4", "r7"], "selectedId": "r4"}
            }
        })
    }

    #[derive(Default)]
    struct Fake {
        audit: bool,
        calls: Mutex<Vec<&'static str>>,
        selection: Mutex<Option<PmsWorkspaceSelection>>,
        board: Mutex<Option<PmsBoardSection>>,
        command: Mutex<Option<(String, String)>>,
        booking: Mutex<Option<(String, String, String, bool)>>,
    }

    impl Fake {
        fn noted(&self, call: &'static str) {
            self.calls.lock().expect("calls").push(call);
        }
        fn called(&self) -> Vec<&'static str> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl PmsHttpBackend for Fake {
        fn read<'a>(
            &'a self,
            request: PmsHttpReadRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.noted("read");
            *self.board.lock().expect("board") = Some(request.selection.section);
            Box::pin(async move {
                Ok(PmsHttpResponse {
                    data: serde_json::json!({"board": true}),
                    context: serde_json::json!({}),
                })
            })
        }

        fn front_desk<'a>(
            &'a self,
            _request: PmsHttpFrontDeskRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.noted("front_desk");
            Box::pin(async move {
                Ok(PmsHttpResponse {
                    data: serde_json::json!({"desk": true}),
                    context: serde_json::json!({}),
                })
            })
        }

        fn workspace<'a>(
            &'a self,
            request: PmsHttpWorkspaceRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.noted("workspace");
            *self.selection.lock().expect("selection") = Some(request.selection);
            let data = payload(self.audit);
            Box::pin(async move {
                Ok(PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn workspace_command<'a>(
            &'a self,
            request: PmsHttpWorkspaceCommandRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.noted("workspace_command");
            *self.command.lock().expect("command") =
                Some((request.operation.to_owned(), request.idempotency_key));
            Box::pin(async move {
                Ok(PmsHttpResponse {
                    data: serde_json::json!({"ok": true}),
                    context: serde_json::json!({}),
                })
            })
        }

        fn staff_booking_change<'a>(
            &'a self,
            request: PmsHttpStaffBookingChangeRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.noted("staff_booking_change");
            *self.booking.lock().expect("booking") = Some((
                request.action.to_owned(),
                request.reservation_id,
                request.reason,
                request.override_flag,
            ));
            Box::pin(async move {
                Ok(PmsHttpResponse {
                    data: serde_json::json!({"proposal": {}}),
                    context: serde_json::json!({}),
                })
            })
        }
    }

    fn context<'a>(headers: &'a HeaderMap) -> PmsFrontContext<'a> {
        PmsFrontContext {
            host: "acme.example.com",
            holding_slug: "acme",
            headers,
            user_id: "u1",
        }
    }

    #[tokio::test]
    async fn workspace_complete_applies_front_mode() {
        let fake = Fake {
            audit: true,
            ..Default::default()
        };
        let headers = HeaderMap::new();
        let data = front_pms_workspace(
            &fake,
            &context(&headers),
            None,
            true,
            &pairs(&[("dayControls", "1")]),
        )
        .await
        .expect("workspace");
        assert_eq!(fake.called(), ["workspace"]);
        let selection = fake
            .selection
            .lock()
            .expect("selection")
            .clone()
            .expect("sel");
        assert!(selection.day_controls);
        assert_eq!(selection.view, PmsWorkspaceView::Complete);
        for key in [
            "accounts",
            "charts",
            "parties",
            "products",
            "warehouses",
            "branches",
            "bookingDelivery",
            "stripePayments",
            "counterRefunds",
            "bookingRefunds",
            "transferBankEvidence",
        ] {
            assert_eq!(data[key], serde_json::json!([]), "{key}");
        }
        assert_eq!(data["stripeConnectionReady"], serde_json::json!(false));
        assert_eq!(data["ledger"], serde_json::Value::Null);
        assert_eq!(data["controlBalances"], serde_json::Value::Null);
        assert_eq!(data["dayControls"], serde_json::json!({"open": 1}));
        assert_eq!(
            data["permissions"],
            serde_json::json!(["pms.read", "pms.cashier", "pms.audit"])
        );
        assert_eq!(
            data["bookingReadiness"]["connect"],
            serde_json::json!(false)
        );
        assert_eq!(data["frontReady"], serde_json::json!(true));
        assert_eq!(data["transferRequests"].as_array().expect("rows").len(), 1);
        assert_eq!(data["chargeCorrections"].as_array().expect("rows").len(), 1);
        let snapshot = &data["snapshot"];
        let ids: Vec<&str> = snapshot["records"]
            .as_array()
            .expect("records")
            .iter()
            .map(|row| row["id"].as_str().expect("id"))
            .collect();
        assert_eq!(ids, ["r1", "r3", "r5", "r7", "r8", "r9"]);
        assert_eq!(
            snapshot["records"][3]["data"]["sourceKey"],
            serde_json::json!("pos")
        );
        assert_eq!(
            snapshot["records"][4]["data"]["sourceKey"],
            serde_json::json!("front")
        );
        assert_eq!(snapshot["listMeta"]["ids"], serde_json::json!(["r1", "r7"]));
        assert!(snapshot["listMeta"].get("selectedId").is_none());
        let config = &snapshot["property"]["config"];
        assert_eq!(config["currency"], serde_json::json!("THB"));
        assert_eq!(config["minorUnit"], serde_json::json!(2));
        assert_eq!(config["country"], serde_json::json!(""));
        assert_eq!(config["chartId"], serde_json::json!(""));
        assert_eq!(config["approvedBy"], serde_json::Value::Null);
        assert_eq!(config["accounts"]["bank"], serde_json::json!(""));
        assert_eq!(
            config["accounts"].as_object().expect("accounts").len(),
            FRONT_ACCOUNT_KEYS.len()
        );
    }

    #[tokio::test]
    async fn workspace_day_controls_require_audit_in_front_mode() {
        let fake = Fake::default();
        let headers = HeaderMap::new();
        let data = front_pms_workspace(
            &fake,
            &context(&headers),
            None,
            true,
            &pairs(&[("dayControls", "1")]),
        )
        .await
        .expect("workspace");
        assert_eq!(data["dayControls"], serde_json::Value::Null);
        assert_eq!(data["permissions"], serde_json::json!(["pms.read"]));
    }

    #[tokio::test]
    async fn workspace_list_dispatch_and_canonical_section() {
        let fake = Fake {
            audit: true,
            ..Default::default()
        };
        let headers = HeaderMap::new();
        // rooms list -> board backend, payload passthrough.
        let data = front_pms_workspace(
            &fake,
            &context(&headers),
            Some("hotel-1"),
            false,
            &pairs(&[("view", "list"), ("section", "rooms"), ("page", "2")]),
        )
        .await
        .expect("rooms");
        assert_eq!(data, serde_json::json!({"board": true}));
        assert_eq!(
            *fake.board.lock().expect("board"),
            Some(PmsBoardSection::Rooms)
        );
        // front-desk list -> front-desk backend.
        let data = front_pms_workspace(
            &fake,
            &context(&headers),
            None,
            false,
            &pairs(&[
                ("view", "list"),
                ("section", "front-desk"),
                ("queue", "arrivals"),
            ]),
        )
        .await
        .expect("desk");
        assert_eq!(data, serde_json::json!({"desk": true}));
        // canonicalized folios section -> workspace guest-accounts list.
        front_pms_workspace(
            &fake,
            &context(&headers),
            None,
            false,
            &pairs(&[("view", "list"), ("section", "folios")]),
        )
        .await
        .expect("folios");
        let selection = fake
            .selection
            .lock()
            .expect("selection")
            .clone()
            .expect("sel");
        assert!(matches!(
            selection.view,
            PmsWorkspaceView::List {
                section: PmsWorkspaceListSection::GuestAccounts,
                ..
            }
        ));
        assert_eq!(fake.called(), ["read", "front_desk", "workspace"]);
    }

    #[test]
    fn workspace_parse_rejects_duplicate_and_unknown_keys() {
        let duplicate = pairs(&[("view", "dashboard"), ("view", "dashboard")]);
        assert_eq!(
            parse_front_selection(None, false, &duplicate)
                .expect_err("duplicate")
                .code,
            "PMS_WORKSPACE_REQUEST_INVALID"
        );
        let unknown = pairs(&[("bogus", "1")]);
        assert_eq!(
            parse_front_selection(None, false, &unknown)
                .expect_err("unknown")
                .code,
            "PMS_WORKSPACE_REQUEST_INVALID"
        );
        let board_unknown = pairs(&[("view", "list"), ("section", "rooms"), ("bogus", "1")]);
        assert_eq!(
            parse_front_selection(None, false, &board_unknown)
                .expect_err("board unknown")
                .code,
            "PMS_BOARD_REQUEST_INVALID"
        );
    }

    #[tokio::test]
    async fn hotel_record_reads_detail_with_front_mode() {
        let fake = Fake {
            audit: true,
            ..Default::default()
        };
        let headers = HeaderMap::new();
        let data = front_hotel_record(&fake, &context(&headers), "rec-1", Some("hotel-1"))
            .await
            .expect("detail");
        let selection = fake
            .selection
            .lock()
            .expect("selection")
            .clone()
            .expect("sel");
        assert_eq!(selection.property_id.as_deref(), Some("hotel-1"));
        assert!(!selection.day_controls);
        assert_eq!(
            selection.view,
            PmsWorkspaceView::Detail {
                id: "rec-1".to_owned()
            }
        );
        assert_eq!(data["frontReady"], serde_json::json!(true));
        let missing = front_hotel_record(&fake, &context(&headers), "rec-1", None)
            .await
            .expect_err("property required");
        assert_eq!(missing.code, "PMS_WORKSPACE_REQUEST_INVALID");
        assert_eq!(fake.called(), ["workspace"]);
    }

    #[test]
    fn command_gate_partitions_front_ops_27_native_11_closed() {
        assert_eq!(FRONT_PMS_OPERATIONS.len(), 38);
        let native = [
            "reservation.create",
            "reservation.cancel",
            "reservation.no_show",
            "stay.cancel",
            "stay.no_show",
            "stay.assign",
            "stay.move",
            "stay.guest",
            "stay.route_guest_account",
            "stay.check_in",
            "stay.preview_checkout",
            "stay.check_out",
            "charge.add",
            "shift.open",
            "cash.move",
            "shift.close",
            "task.create",
            "task.assign",
            "task.start",
            "task.complete",
            "task.inspect",
            "room.dnd",
            "room.observe",
            "maintenance.open",
            "maintenance.close",
            "night.start",
            "night.resume",
        ];
        assert_eq!(native.len(), 27);
        for operation in native {
            front_command_gate(operation).unwrap_or_else(|error| panic!("{operation}: {error:?}"));
        }
        let closed = [
            "stay.upgrade",
            "stay.change_dates",
            "payment.receive",
            "payment.deposit",
            "payment.apply_deposit",
            "payment.request_transfer",
            "payment.cancel_transfer",
            "refund.request",
            "refund.pay",
            "charge.correction.request",
            "guest_account.close",
        ];
        assert_eq!(closed.len(), 11);
        for operation in closed {
            let error = front_command_gate(operation).expect_err("closed");
            assert_eq!(error.code, "FRONT_PMS_COMMAND_UNAVAILABLE", "{operation}");
            assert_eq!(error.kind, FailureKind::Unavailable, "{operation}");
        }
        // Non-front native and unknown operations stay closed too.
        for operation in ["property.create", "guest_account.create", "bogus.op", ""] {
            assert_eq!(
                front_command_gate(operation).expect_err("closed").code,
                "FRONT_PMS_COMMAND_UNAVAILABLE",
                "{operation}"
            );
        }
    }

    #[tokio::test]
    async fn command_delegates_native_and_never_calls_for_closed() {
        let fake = Fake::default();
        let headers = HeaderMap::new();
        let data = front_pms_command(
            &fake,
            &context(&headers),
            serde_json::json!({"operation": "stay.check_in", "id": "s1"}),
            "key-1",
        )
        .await
        .expect("native");
        assert_eq!(data, serde_json::json!({"ok": true}));
        assert_eq!(
            fake.command.lock().expect("command").clone(),
            Some(("stay.check_in".to_owned(), "key-1".to_owned()))
        );
        let error = front_pms_command(
            &fake,
            &context(&headers),
            serde_json::json!({"operation": "payment.receive"}),
            "key-2",
        )
        .await
        .expect_err("cashier cluster closed");
        assert_eq!(error.code, "FRONT_PMS_COMMAND_UNAVAILABLE");
        assert_eq!(fake.called(), ["workspace_command"]);
    }

    #[tokio::test]
    async fn booking_change_parses_and_delegates() {
        let fake = Fake::default();
        let headers = HeaderMap::new();
        let data = front_booking_change(
            &fake,
            &context(&headers),
            serde_json::json!({
                "action": "change-quote",
                "reservationId": "res-1",
                "reason": "  guest asked to move dates  ",
                "items": []
            }),
            "key-9",
        )
        .await
        .expect("booking change");
        assert_eq!(data, serde_json::json!({"proposal": {}}));
        assert_eq!(
            fake.booking.lock().expect("booking").clone(),
            Some((
                "change-quote".to_owned(),
                "res-1".to_owned(),
                "guest asked to move dates".to_owned(),
                false
            ))
        );
        for body in [
            serde_json::json!({"action": "bogus", "reservationId": "r", "reason": "long enough"}),
            serde_json::json!({"action": "change-confirm", "reservationId": "r", "reason": "long enough"}),
        ] {
            let error = front_booking_change(&fake, &context(&headers), body, "key-9")
                .await
                .expect_err("malformed");
            assert_eq!(error.code, "PMS_STAFF_BOOKING_CHANGE_INVALID");
        }
        assert_eq!(fake.called(), ["staff_booking_change"]);
    }

    #[test]
    fn front_mode_passthrough_for_non_object() {
        assert_eq!(
            front_mode_workspace(serde_json::json!([1, 2]), "u1"),
            serde_json::json!([1, 2])
        );
    }
}
