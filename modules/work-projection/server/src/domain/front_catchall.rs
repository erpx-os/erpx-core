//! Pure dispatch classification for the Front catch-all
//! (`GET|POST|PUT /api/v1/front/{holdingSlug}/{companySlug}/{app}/{...path}`),
//! ported from the retained handler in
//! `platform/workplace/src/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route.ts`.
//! Branch order below mirrors that file literally; authority resolution,
//! body parsing and owner data stay with composition ports in
//! `application/front_catchall.rs`. No IO happens here.

use crate::domain::front_app::FrontAppKind;
use serde_json::Value;

/// First-segment kinds the PMS attachment adapter serves
/// (`frontPmsAttachmentPaths` in `application/front-attachments.ts`).
pub const FRONT_PMS_ATTACHMENT_PATHS: &[&str] = &["attachment-sets", "attachment-links", "uploads"];

pub fn front_pms_attachment_kind(segment: &str) -> bool {
    FRONT_PMS_ATTACHMENT_PATHS.contains(&segment)
}

/// Closed native POS command set (`NATIVE_POS_COMMANDS` in
/// `modules/pos/ui/src/adapters/server/native-pos-cash.ts`). Operations in
/// this set (plus `cash.create` at the route) require the native owner
/// service; everything else took the retained TypeScript POS writer.
pub const NATIVE_POS_COMMANDS: &[&str] = &[
    "connection.create",
    "connection.refresh",
    "payment.retry",
    "payment.cancel",
    "kitchen.send",
    "kitchen.start",
    "kitchen.ready",
    "kitchen.deliver",
    "kitchen.cancel",
    "shift.open",
    "shift.close",
    "shift.review",
    "cash.approve",
    "sale.create",
    "sale.add",
    "sale.update_line",
    "sale.customer",
    "sale.guests",
    "sale.move_table",
    "sale.remove",
    "sale.discount",
    "sale.merge",
    "sale.split",
    "payment.create",
    "payment.verify_transfer",
    "payment.cancel_transfer",
    "sale.complete",
    "sale.hold",
    "sale.resume",
    "sale.cancel",
    "sale.approve_discount",
    "refund.request",
    "refund.approve",
    "refund.reject",
    "settings.operations",
    "settings.schedules",
    "settings.service_policy",
    "accounting.approve",
    "table.create",
    "settings.save",
    "accounting.prepare",
    "register.save",
    "catalog.save",
    "settlement.refresh",
    "settlement.map_external",
    "settlement.match",
    "exception.attach_provider",
    "exception.retry",
    "sale.charge_to_room",
    "room_charge_reversal.request",
    "room_charge_reversal.approve_pos",
    "room_charge_reversal.reject_pos",
];

/// Route `nativeRequired`: the closed set or the `cash.create` exception.
pub fn native_pos_command_required(operation: &str) -> bool {
    operation == "cash.create" || NATIVE_POS_COMMANDS.contains(&operation)
}

/// GET branches, in retained-handler order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FrontGetRoute {
    RoomChargeReversals,
    Money,
    PmsAttachment,
    TaxDocuments,
    PmsHome,
    Roles,
    QuickAccess,
    PosImage,
    /// Any other non-empty path: 403 without resolving an actor.
    ForbiddenPath,
    /// Empty path on POS: the actor resolves first, then 403.
    PosWorkspaceForbidden,
    PmsWorkspace,
}

pub fn classify_get(app: FrontAppKind, segments: &[String]) -> FrontGetRoute {
    if segments.join("/") == "room-charge-reversals" {
        return FrontGetRoute::RoomChargeReversals;
    }
    if segments.len() == 1 && segments[0] == "money" {
        return FrontGetRoute::Money;
    }
    if app == FrontAppKind::Pms
        && segments
            .first()
            .is_some_and(|first| front_pms_attachment_kind(first))
    {
        return FrontGetRoute::PmsAttachment;
    }
    if segments.len() == 1 && segments[0] == "tax-documents" {
        return FrontGetRoute::TaxDocuments;
    }
    if app == FrontAppKind::Pms && segments.first().map(|first| first == "home") == Some(true) {
        return FrontGetRoute::PmsHome;
    }
    if segments.len() == 1 && segments[0] == "roles" {
        return FrontGetRoute::Roles;
    }
    if segments.len() == 1 && segments[0] == "quick-access" {
        return FrontGetRoute::QuickAccess;
    }
    if app == FrontAppKind::Pos && segments.len() == 2 && segments[0] == "images" {
        return FrontGetRoute::PosImage;
    }
    if !segments.is_empty() {
        return FrontGetRoute::ForbiddenPath;
    }
    match app {
        FrontAppKind::Pos => FrontGetRoute::PosWorkspaceForbidden,
        FrontAppKind::Pms => FrontGetRoute::PmsWorkspace,
    }
}

/// POST branches, in retained-handler order. `legacy_cookie` is the
/// route-local legacy-session test on the Cookie header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FrontPostRoute {
    PmsAttachment,
    /// Everything after the leading `home` segment (`path.slice(1)`).
    PmsHome,
    Roles,
    QuickAccessLegacy,
    MoneyBranch,
    QuickAccess,
    PmsRoomChargeReversal {
        operation: &'static str,
    },
    /// POS two-segment operations (`{noun}/{verb}` joined with `.`).
    PosBranch,
    BookingChanges,
    /// Empty path: guest-account operations through the PMS command port.
    GuestOperations,
    /// Remaining non-empty paths: actor resolves, then 403.
    ForbiddenCommand,
}

pub fn classify_post(
    app: FrontAppKind,
    segments: &[String],
    legacy_cookie: bool,
) -> FrontPostRoute {
    if app == FrontAppKind::Pms
        && segments
            .first()
            .is_some_and(|first| front_pms_attachment_kind(first))
    {
        return FrontPostRoute::PmsAttachment;
    }
    if app == FrontAppKind::Pms && segments.first().map(|first| first == "home") == Some(true) {
        return FrontPostRoute::PmsHome;
    }
    if segments.len() == 1 && segments[0] == "roles" {
        return FrontPostRoute::Roles;
    }
    if segments.len() == 1 && segments[0] == "quick-access" && legacy_cookie {
        return FrontPostRoute::QuickAccessLegacy;
    }
    if segments.first().map(|first| first == "money") == Some(true) {
        return FrontPostRoute::MoneyBranch;
    }
    if segments.len() == 1 && segments[0] == "quick-access" {
        return FrontPostRoute::QuickAccess;
    }
    if app == FrontAppKind::Pms
        && segments.len() == 2
        && segments[0] == "room_charge_reversal"
        && segments[1] == "approve_pms"
    {
        return FrontPostRoute::PmsRoomChargeReversal {
            operation: "room_charge_reversal.approve_pms",
        };
    }
    if app == FrontAppKind::Pms
        && segments.len() == 2
        && segments[0] == "room_charge_reversal"
        && segments[1] == "reject_pms"
    {
        return FrontPostRoute::PmsRoomChargeReversal {
            operation: "room_charge_reversal.reject_pms",
        };
    }
    if app == FrontAppKind::Pos {
        return FrontPostRoute::PosBranch;
    }
    if segments.len() == 1 && segments[0] == "booking-changes" {
        return FrontPostRoute::BookingChanges;
    }
    if !segments.is_empty() {
        return FrontPostRoute::ForbiddenCommand;
    }
    FrontPostRoute::GuestOperations
}

/// PUT serves only PMS `uploads/...` (the route rejects every other shape
/// with its upload-specific 404 before any actor resolution).
pub fn classify_put_upload(app_raw: &str, segments: &[String]) -> bool {
    app_raw == "pms" && segments.first().map(|first| first == "uploads") == Some(true)
}

/// Handover acknowledgement version (`x-erpx-handover-version`): absent
/// header stays absent; a present one must match `^[1-9][0-9]{0,15}$` and
/// be a safe integer. Err is the route's 422 case.
pub fn parse_handover_version(header: Option<&str>) -> Result<Option<i64>, ()> {
    let Some(value) = header else {
        return Ok(None);
    };
    let valid_shape = !value.is_empty()
        && value.len() <= 16
        && value.as_bytes()[0] != b'0'
        && value.bytes().all(|byte| byte.is_ascii_digit());
    if !valid_shape {
        return Err(());
    }
    let parsed: i64 = value.parse().map_err(|_| ())?;
    if parsed > 9_007_199_254_740_991 {
        return Err(());
    }
    Ok(Some(parsed))
}

/// Zod `z.string().uuid()` acceptance: hyphenated 8-4-4-4-12 hex with a
/// version nibble of 1..8 and the 8/9/a/b variant, case-insensitive.
pub fn is_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        let ok = match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            14 => matches!(byte, b'1'..=b'8'),
            19 => matches!(byte, b'8' | b'9' | b'a' | b'b' | b'A' | b'B'),
            _ => byte.is_ascii_hexdigit(),
        };
        if !ok {
            return false;
        }
    }
    true
}

/// JSON type names used by the retained Zod v4 default messages.
fn zod_received(value: Option<&Value>) -> &'static str {
    match value {
        None | Some(Value::Null) => {
            // Missing object keys surface as `undefined`; an explicit null
            // is reported by the caller where Zod distinguishes them.
            if value.is_none() {
                "undefined"
            } else {
                "null"
            }
        }
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// Port of the route money-preference schema shape
/// (`preferenceSchema`: `{ currency: /^[A-Z]{3}$/ }` plus the known-code
/// refine). Returns the currency code, or the first Zod issue message.
/// The known ISO 4217 refine stays with the save port (finance owner).
pub fn parse_money_preference(value: &Value) -> Result<String, String> {
    let Some(map) = value.as_object() else {
        return Err(format!(
            "Invalid input: expected object, received {}",
            zod_received(Some(value))
        ));
    };
    let Some(raw) = map.get("currency") else {
        return Err("Invalid input: expected string, received undefined".to_owned());
    };
    let Some(currency) = raw.as_str() else {
        return Err(format!(
            "Invalid input: expected string, received {}",
            zod_received(Some(raw))
        ));
    };
    let shaped = currency.len() == 3 && currency.bytes().all(|byte| byte.is_ascii_uppercase());
    if !shaped {
        return Err("Invalid string: must match pattern /^[A-Z]{3}$/".to_owned());
    }
    Ok(currency.to_owned())
}

/// Port of the route quick-access body schema
/// (`pinnedIds: string[1..128] array[<=6] | null`, `expectedVersion: int>=0`).
/// Returns the change fields (without the request key) or the first Zod
/// issue message, in schema field order.
pub fn parse_quick_access_change(value: &Value) -> Result<(Option<Vec<String>>, i64), String> {
    let Some(map) = value.as_object() else {
        return Err(format!(
            "Invalid input: expected object, received {}",
            zod_received(Some(value))
        ));
    };
    let pinned_ids = match map.get("pinnedIds") {
        None => {
            return Err("Invalid input: expected array, received undefined".to_owned());
        }
        Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            if items.len() > 6 {
                return Err("Too big: expected array to have <=6 items".to_owned());
            }
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                let Some(text) = item.as_str() else {
                    return Err(format!(
                        "Invalid input: expected string, received {}",
                        zod_received(Some(item))
                    ));
                };
                if utf16_len(text) < 1 {
                    return Err("Too small: expected string to have >=1 characters".to_owned());
                }
                if utf16_len(text) > 128 {
                    return Err("Too big: expected string to have <=128 characters".to_owned());
                }
                ids.push(text.to_owned());
            }
            Some(ids)
        }
        Some(other) => {
            return Err(format!(
                "Invalid input: expected array, received {}",
                zod_received(Some(other))
            ));
        }
    };
    let expected_version = parse_nonnegative_int(map.get("expectedVersion"))?;
    Ok((pinned_ids, expected_version))
}

/// Port of the route roles body schema
/// (`location: string[1..256]`, `assignmentId: string[1..128]`,
/// `revision: int>=0`). Returns `(location, assignment_id, revision)` or
/// the first Zod issue message, in schema field order.
pub fn parse_roles_input(value: &Value) -> Result<(String, String, i64), String> {
    let Some(map) = value.as_object() else {
        return Err(format!(
            "Invalid input: expected object, received {}",
            zod_received(Some(value))
        ));
    };
    let location = parse_bounded_string(map.get("location"), 256)?;
    let assignment_id = parse_bounded_string(map.get("assignmentId"), 128)?;
    let revision = parse_nonnegative_int(map.get("revision"))?;
    Ok((location, assignment_id, revision))
}

fn parse_bounded_string(value: Option<&Value>, max: usize) -> Result<String, String> {
    let Some(raw) = value else {
        return Err("Invalid input: expected string, received undefined".to_owned());
    };
    let Some(text) = raw.as_str() else {
        return Err(format!(
            "Invalid input: expected string, received {}",
            zod_received(Some(raw))
        ));
    };
    if utf16_len(text) < 1 {
        return Err("Too small: expected string to have >=1 characters".to_owned());
    }
    if utf16_len(text) > max {
        return Err(format!(
            "Too big: expected string to have <={max} characters"
        ));
    }
    Ok(text.to_owned())
}

fn parse_nonnegative_int(value: Option<&Value>) -> Result<i64, String> {
    let Some(raw) = value else {
        return Err("Invalid input: expected number, received undefined".to_owned());
    };
    let Some(number) = raw.as_number() else {
        return Err(format!(
            "Invalid input: expected number, received {}",
            zod_received(Some(raw))
        ));
    };
    let Some(int) = number.as_i64().or_else(|| {
        number
            .as_u64()
            .and_then(|unsigned| i64::try_from(unsigned).ok())
    }) else {
        return Err("Invalid input: expected int, received number".to_owned());
    };
    if int < 0 {
        return Err("Too small: expected number to be >=0".to_owned());
    }
    Ok(int)
}

/// Port of `guestAccountOperation` (`guest-account-compat.ts`, canonical
/// direction): a leading `folio.` (optionally `pms.`-prefixed) becomes
/// `guest_account.`, then the first `stay.route_folio` becomes
/// `stay.route_guest_account`.
pub fn guest_account_operation(value: &str) -> String {
    let prefixed = if let Some(rest) = value.strip_prefix("pms.folio.") {
        format!("pms.guest_account.{rest}")
    } else if let Some(rest) = value.strip_prefix("folio.") {
        format!("guest_account.{rest}")
    } else {
        value.to_owned()
    };
    match prefixed.find("stay.route_folio") {
        Some(index) => {
            let mut out = String::with_capacity(prefixed.len() + 2);
            out.push_str(&prefixed[..index]);
            out.push_str("stay.route_guest_account");
            out.push_str(&prefixed[index + "stay.route_folio".len()..]);
            out
        }
        None => prefixed,
    }
}

/// Port of `canonicalGuestAccount` (canonical direction of
/// `guest-account-compat.ts`): legacy `folio*` keys and values become
/// guest-account vocabulary at every depth. Err is the conflict marker
/// the TS converter throws (`GUEST_ACCOUNT_REFERENCE_CONFLICT`).
pub fn canonical_guest_account(value: &Value) -> Result<Value, String> {
    convert_guest_account(value)
}

fn guest_key_mapping(key: &str) -> &str {
    match key {
        "folio" => "guestAccount",
        "folios" => "guestAccounts",
        "folioId" => "guestAccountId",
        "toFolioId" => "toGuestAccountId",
        "folioIds" => "guestAccountIds",
        "folio_id" => "guest_account_id",
        "folio_entry_id" => "guest_account_entry_id",
        "folioEntryId" => "guestAccountEntryId",
        other => other,
    }
}

fn convert_guest_account(value: &Value) -> Result<Value, String> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(convert_guest_account)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Object(map) => {
            let mut output = serde_json::Map::new();
            for (key, item) in map {
                let name = guest_key_mapping(key);
                let next = if (key == "operation" || key == "eventType") && item.as_str().is_some()
                {
                    Value::String(guest_account_operation(item.as_str().expect("string")))
                } else if (key == "kind" || key == "recordKind") && item.as_str() == Some("folio") {
                    Value::String("guest_account".to_owned())
                } else if key == "section" && item.as_str() == Some("folios") {
                    Value::String("guest-accounts".to_owned())
                } else {
                    convert_guest_account(item)?
                };
                if let Some(existing) = output.get(name) {
                    if *existing != next {
                        return Err("GUEST_ACCOUNT_REFERENCE_CONFLICT".to_owned());
                    }
                }
                output.insert(name.to_owned(), next);
            }
            Ok(Value::Object(output))
        }
        other => Ok(other.clone()),
    }
}

/// Room-charge queue rows for one app (`row.stage === app`).
pub fn filter_room_charge_reversals(rows: Vec<Value>, app: FrontAppKind) -> Vec<Value> {
    rows.into_iter()
        .filter(|row| row.get("stage").and_then(Value::as_str) == Some(app.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn segments(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    #[test]
    fn native_pos_set_matches_retained_list() {
        assert_eq!(NATIVE_POS_COMMANDS.len(), 52);
        assert!(native_pos_command_required("sale.create"));
        assert!(native_pos_command_required("cash.create"));
        assert!(native_pos_command_required(
            "room_charge_reversal.approve_pos"
        ));
        assert!(!native_pos_command_required("sale.configure"));
        assert!(!native_pos_command_required("cash.approve_pos"));
    }

    #[test]
    fn get_classification_follows_route_order() {
        let both = [FrontAppKind::Pos, FrontAppKind::Pms];
        for app in both {
            assert_eq!(
                classify_get(app, &segments(&["room-charge-reversals"])),
                FrontGetRoute::RoomChargeReversals
            );
            assert_eq!(
                classify_get(app, &segments(&["money"])),
                FrontGetRoute::Money
            );
            assert_eq!(
                classify_get(app, &segments(&["tax-documents"])),
                FrontGetRoute::TaxDocuments
            );
            assert_eq!(
                classify_get(app, &segments(&["roles"])),
                FrontGetRoute::Roles
            );
            assert_eq!(
                classify_get(app, &segments(&["quick-access"])),
                FrontGetRoute::QuickAccess
            );
            assert_eq!(
                classify_get(app, &segments(&["money", "preference"])),
                FrontGetRoute::ForbiddenPath
            );
        }
        // PMS attachment kinds win over later branches; POS has no such leg.
        for kind in ["attachment-sets", "attachment-links", "uploads"] {
            assert_eq!(
                classify_get(FrontAppKind::Pms, &segments(&[kind])),
                FrontGetRoute::PmsAttachment
            );
            assert_eq!(
                classify_get(FrontAppKind::Pos, &segments(&[kind])),
                FrontGetRoute::ForbiddenPath
            );
        }
        assert_eq!(
            classify_get(FrontAppKind::Pms, &segments(&["home", "today"])),
            FrontGetRoute::PmsHome
        );
        assert_eq!(
            classify_get(FrontAppKind::Pos, &segments(&["images", "img-1"])),
            FrontGetRoute::PosImage
        );
        assert_eq!(
            classify_get(FrontAppKind::Pos, &segments(&["images"])),
            FrontGetRoute::ForbiddenPath
        );
        assert_eq!(
            classify_get(FrontAppKind::Pms, &segments(&[])),
            FrontGetRoute::PmsWorkspace
        );
        assert_eq!(
            classify_get(FrontAppKind::Pos, &segments(&[])),
            FrontGetRoute::PosWorkspaceForbidden
        );
    }

    #[test]
    fn post_classification_follows_route_order() {
        let pms = FrontAppKind::Pms;
        let pos = FrontAppKind::Pos;
        assert_eq!(
            classify_post(pms, &segments(&["uploads", "u1", "content"]), false),
            FrontPostRoute::PmsAttachment
        );
        assert_eq!(
            classify_post(pms, &segments(&["home", "handover"]), false),
            FrontPostRoute::PmsHome
        );
        assert_eq!(
            classify_post(pos, &segments(&["roles"]), true),
            FrontPostRoute::Roles
        );
        assert_eq!(
            classify_post(pos, &segments(&["quick-access"]), true),
            FrontPostRoute::QuickAccessLegacy
        );
        assert_eq!(
            classify_post(pos, &segments(&["quick-access"]), false),
            FrontPostRoute::QuickAccess
        );
        assert_eq!(
            classify_post(pos, &segments(&["money", "preference"]), false),
            FrontPostRoute::MoneyBranch
        );
        assert_eq!(
            classify_post(
                pms,
                &segments(&["room_charge_reversal", "approve_pms"]),
                false
            ),
            FrontPostRoute::PmsRoomChargeReversal {
                operation: "room_charge_reversal.approve_pms"
            }
        );
        assert_eq!(
            classify_post(pos, &segments(&["sale", "create"]), false),
            FrontPostRoute::PosBranch
        );
        assert_eq!(
            classify_post(pos, &segments(&["booking-changes"]), false),
            FrontPostRoute::PosBranch
        );
        assert_eq!(
            classify_post(pms, &segments(&["booking-changes"]), false),
            FrontPostRoute::BookingChanges
        );
        assert_eq!(
            classify_post(pms, &segments(&["anything"]), false),
            FrontPostRoute::ForbiddenCommand
        );
        assert_eq!(
            classify_post(pms, &segments(&[]), false),
            FrontPostRoute::GuestOperations
        );
        // POS never reaches the guest-account leg (its branch closes first).
        assert_eq!(
            classify_post(pos, &segments(&[]), false),
            FrontPostRoute::PosBranch
        );
    }

    #[test]
    fn put_classification_is_pms_uploads_only() {
        assert!(classify_put_upload("pms", &segments(&["uploads", "u1"])));
        assert!(!classify_put_upload("pos", &segments(&["uploads", "u1"])));
        assert!(!classify_put_upload("pms", &segments(&["attachment-sets"])));
        assert!(!classify_put_upload("pms", &segments(&[])));
    }

    #[test]
    fn handover_version_matches_route_rule() {
        assert_eq!(parse_handover_version(None), Ok(None));
        assert_eq!(parse_handover_version(Some("1")), Ok(Some(1)));
        assert_eq!(
            parse_handover_version(Some("9007199254740991")),
            Ok(Some(9_007_199_254_740_991))
        );
        for bad in [
            "",
            "0",
            "01",
            "-1",
            "1.5",
            "abc",
            "9007199254740992",
            "12345678901234567",
        ] {
            assert_eq!(parse_handover_version(Some(bad)), Err(()), "{bad}");
        }
    }

    #[test]
    fn uuid_matches_zod_acceptance() {
        for good in [
            "550e8400-e29b-41d4-a716-446655440000",
            "550e8400-e29b-61d4-a716-446655440000",
            "550E8400-E29B-41D4-A716-446655440000",
        ] {
            assert!(is_uuid(good), "{good}");
        }
        for bad in [
            "550e8400-e29b-01d4-a716-446655440000",
            "550e8400-e29b-91d4-a716-446655440000",
            "550e8400-e29b-f1d4-a716-446655440000",
            "550e8400-e29b-41d4-c716-446655440000",
            "550e8400e29b41d4a716446655440000",
            "not-a-uuid",
            "",
        ] {
            assert!(!is_uuid(bad), "{bad}");
        }
    }

    #[test]
    fn body_schemas_match_probed_zod_messages() {
        assert_eq!(
            parse_money_preference(&json!({"currency": "USD"})).unwrap(),
            "USD"
        );
        assert_eq!(
            parse_money_preference(&json!({"currency": "usd"})).unwrap_err(),
            "Invalid string: must match pattern /^[A-Z]{3}$/"
        );
        assert_eq!(
            parse_money_preference(&json!({})).unwrap_err(),
            "Invalid input: expected string, received undefined"
        );
        assert_eq!(
            parse_money_preference(&json!({"currency": 5})).unwrap_err(),
            "Invalid input: expected string, received number"
        );

        assert_eq!(
            parse_quick_access_change(&json!({"pinnedIds": null, "expectedVersion": 0})).unwrap(),
            (None, 0)
        );
        assert_eq!(
            parse_quick_access_change(&json!({"pinnedIds": ["a", "a"], "expectedVersion": 2}))
                .unwrap(),
            (Some(vec!["a".to_owned(), "a".to_owned()]), 2)
        );
        assert_eq!(
            parse_quick_access_change(&json!({"expectedVersion": 0})).unwrap_err(),
            "Invalid input: expected array, received undefined"
        );
        assert_eq!(
            parse_quick_access_change(
                &json!({"pinnedIds": ["a", "b", "c", "d", "e", "f", "g"], "expectedVersion": 0})
            )
            .unwrap_err(),
            "Too big: expected array to have <=6 items"
        );
        assert_eq!(
            parse_quick_access_change(&json!({"pinnedIds": [""], "expectedVersion": 0}))
                .unwrap_err(),
            "Too small: expected string to have >=1 characters"
        );
        assert_eq!(
            parse_quick_access_change(
                &json!({"pinnedIds": ["x".repeat(129)], "expectedVersion": 0})
            )
            .unwrap_err(),
            "Too big: expected string to have <=128 characters"
        );
        assert_eq!(
            parse_quick_access_change(&json!({"pinnedIds": null, "expectedVersion": -1}))
                .unwrap_err(),
            "Too small: expected number to be >=0"
        );
        assert_eq!(
            parse_quick_access_change(&json!({"pinnedIds": null, "expectedVersion": 1.5}))
                .unwrap_err(),
            "Invalid input: expected int, received number"
        );
        assert_eq!(
            parse_quick_access_change(&json!({"pinnedIds": null, "expectedVersion": "1"}))
                .unwrap_err(),
            "Invalid input: expected number, received string"
        );

        assert_eq!(
            parse_roles_input(&json!({"location": "holding", "assignmentId": "a1", "revision": 0}))
                .unwrap(),
            ("holding".to_owned(), "a1".to_owned(), 0)
        );
        assert_eq!(
            parse_roles_input(&json!({"assignmentId": "a1", "revision": 0})).unwrap_err(),
            "Invalid input: expected string, received undefined"
        );
        assert_eq!(
            parse_roles_input(
                &json!({"location": "x".repeat(257), "assignmentId": "a1", "revision": 0})
            )
            .unwrap_err(),
            "Too big: expected string to have <=256 characters"
        );
        assert_eq!(
            parse_roles_input(
                &json!({"location": "holding", "assignmentId": "a1", "revision": -2})
            )
            .unwrap_err(),
            "Too small: expected number to be >=0"
        );
    }

    #[test]
    fn guest_account_canonicalization_matches_ts() {
        assert_eq!(guest_account_operation("folio.open"), "guest_account.open");
        assert_eq!(
            guest_account_operation("pms.folio.open"),
            "pms.guest_account.open"
        );
        assert_eq!(
            guest_account_operation("stay.route_folio"),
            "stay.route_guest_account"
        );
        assert_eq!(
            guest_account_operation("folio.stay.route_folio"),
            "guest_account.stay.route_guest_account"
        );
        assert_eq!(guest_account_operation("charge.add"), "charge.add");

        let input = json!({
            "operation": "folio.open",
            "folioId": "f-1",
            "kind": "folio",
            "section": "folios",
            "nested": [{"eventType": "folio.ping"}, {"toFolioId": "f-2"}],
            "keep": 3
        });
        let converted = canonical_guest_account(&input).unwrap();
        assert_eq!(converted["operation"], "guest_account.open");
        assert_eq!(converted["guestAccountId"], "f-1");
        assert_eq!(converted["kind"], "guest_account");
        assert_eq!(converted["section"], "guest-accounts");
        assert_eq!(converted["nested"][0]["eventType"], "guest_account.ping");
        assert_eq!(converted["nested"][1]["toGuestAccountId"], "f-2");
        assert_eq!(converted["keep"], 3);

        // Same-value collisions merge; differing values conflict.
        assert!(
            canonical_guest_account(&json!({"folioId": "f-1", "guestAccountId": "f-1"})).is_ok()
        );
        assert_eq!(
            canonical_guest_account(&json!({"folioId": "f-1", "guestAccountId": "f-2"}))
                .unwrap_err(),
            "GUEST_ACCOUNT_REFERENCE_CONFLICT"
        );
        assert_eq!(canonical_guest_account(&json!("plain")), Ok(json!("plain")));
    }

    #[test]
    fn room_charge_rows_filter_by_stage() {
        let rows = vec![
            json!({"stage": "pos", "id": 1}),
            json!({"stage": "pms", "id": 2}),
            json!({"id": 3}),
            json!("other"),
        ];
        assert_eq!(
            filter_room_charge_reversals(rows.clone(), FrontAppKind::Pos),
            vec![json!({"stage": "pos", "id": 1})]
        );
        assert_eq!(
            filter_room_charge_reversals(rows, FrontAppKind::Pms),
            vec![json!({"stage": "pms", "id": 2})]
        );
    }
}
