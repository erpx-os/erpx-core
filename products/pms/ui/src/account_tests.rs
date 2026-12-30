use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    AccountFilter, CashierPage, ChargeCorrection, ChargeCorrectionPage, Entry, Fut, Guest,
    GuestAccount, GuestAccountDetail, GuestAccountPage, GuestFilter, GuestPage, HttpPmsPort,
    MAX_ADJUSTMENT_MINOR, PmsError, PmsPort, Reservation, ReservationFilter, ReservationPage,
    RoomPage, SectionAction, SectionIntent, StayPage, TransferPage, build_section_command,
    can_adjustment,
    can_account_close, can_account_create, can_account_merge, can_account_rename,
    can_correction_request, can_correction_review, can_entry_transfer, pos_sourced,
};
use crate::screens::{
    GuestAccounts, correctable_entries, correction_row, next_section_intent, pending_corrections,
    reversible_entries, reversal_components, section_terms_changed, transferable_entries,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn account(id: &str, state: &str, due: Option<i64>, advance: Option<i64>, deposit: Option<i64>) -> GuestAccount {
    GuestAccount {
        id: id.to_owned(),
        name: "Ada bill".to_owned(),
        guest_id: "g1".to_owned(),
        reservation_id: "res1".to_owned(),
        state: state.to_owned(),
        due_minor: due,
        advance_minor: advance,
        deposit_minor: deposit,
        currency: "THB".to_owned(),
    }
}

fn entry(id: &str, kind: &str, total_minor: i64) -> Entry {
    Entry {
        id: id.to_owned(),
        account_id: "ga1".to_owned(),
        date: "2026-01-01".to_owned(),
        description: "Minibar".to_owned(),
        kind: kind.to_owned(),
        reference: String::new(),
        total_minor,
        net_minor: total_minor,
        service_minor: 0,
        tax_minor: 0,
        method: String::new(),
        original_id: String::new(),
        source_key: String::new(),
        currency: "THB".to_owned(),
    }
}

fn adjustment(original_entry_id: Option<&str>) -> SectionAction {
    SectionAction::GuestAccountAdjustment {
        account_id: "ga1".to_owned(),
        original_entry_id: original_entry_id.map(str::to_owned),
        description: "Goodwill reduction".to_owned(),
        net_minor: -900,
        service_minor: -100,
        tax_minor: -53,
        total_minor: -1053,
    }
}

fn intent(target: &str, action: SectionAction) -> SectionIntent {
    SectionIntent {
        target_id: target.to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

fn create() -> SectionAction {
    SectionAction::GuestAccountCreate {
        guest_id: "g1".to_owned(),
        reservation_id: "res1".to_owned(),
        name: "Ada bill".to_owned(),
    }
}

fn correction(entry_id: &str, status: &str, version: i64, requested_by: &str) -> ChargeCorrection {
    ChargeCorrection {
        id: "c1".to_owned(),
        entry_id: entry_id.to_owned(),
        guest_account_id: "ga1".to_owned(),
        status: status.to_owned(),
        version,
        reason: "Charged twice".to_owned(),
        requested_by: requested_by.to_owned(),
        entry_kind: "charge".to_owned(),
        entry_description: "Minibar".to_owned(),
        entry_total_minor: 1053,
        currency: "THB".to_owned(),
    }
}

fn correction_request() -> SectionAction {
    SectionAction::ChargeCorrectionRequest {
        entry_id: "e1".to_owned(),
        reason: "Wrong minibar charge".to_owned(),
    }
}

fn correction_review(approve: bool) -> SectionAction {
    SectionAction::ChargeCorrectionReview {
        correction_id: "c1".to_owned(),
        expected_version: 1,
        approve,
        reason: "Confirmed wrong charge".to_owned(),
    }
}

fn transfer() -> SectionAction {
    SectionAction::GuestAccountTransfer {
        account_id: "ga1".to_owned(),
        entry_id: "e1".to_owned(),
        to_account_id: "ga2".to_owned(),
        reason: "Split bill".to_owned(),
    }
}

#[test]
fn account_gates_match_server() {
    let cashier = vec!["pms.cashier".to_owned()];
    let frontdesk = vec!["pms.frontdesk".to_owned()];
    assert!(can_account_create(&cashier));
    assert!(!can_account_create(&frontdesk));
    assert!(!can_account_create(&[]));
    let open = account("ga1", "open", Some(1500), Some(500), Some(200));
    assert!(can_account_rename(&open));
    assert!(can_account_rename(&account("ga1", "credit", Some(0), Some(0), Some(0))));
    assert!(!can_account_rename(&account("ga1", "closed", Some(0), Some(0), Some(0))));
    assert!(can_account_close(&account("ga1", "open", Some(0), Some(0), Some(0))));
    assert!(can_account_close(&account("ga1", "credit", Some(1500), Some(0), Some(0))));
    assert!(!can_account_close(&account("ga1", "open", Some(1), Some(0), Some(0))));
    assert!(!can_account_close(&account("ga1", "open", Some(0), Some(1), Some(0))));
    assert!(!can_account_close(&account("ga1", "open", Some(0), Some(0), Some(1))));
    assert!(!can_account_close(&account("ga1", "closed", Some(0), Some(0), Some(0))));
    assert!(!can_account_close(&account("ga1", "open", None, None, None)));
    let other = account("ga2", "open", Some(0), Some(0), Some(0));
    assert!(can_account_merge(&open, &other));
    assert!(!can_account_merge(&open, &open));
    assert!(!can_account_merge(&open, &account("ga2", "closed", Some(0), Some(0), Some(0))));
    let different_booking = GuestAccount {
        reservation_id: "res2".to_owned(),
        ..account("ga2", "open", Some(0), Some(0), Some(0))
    };
    assert!(!can_account_merge(&open, &different_booking));
    assert!(can_entry_transfer(&open, &entry("e1", "charge", 1053), &other));
    assert!(can_entry_transfer(&open, &entry("e1", "transfer", 1500), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "payment", -500), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "charge", 1501), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "adjustment", 100), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "charge", 0), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "charge", 100), &open));
    assert!(!can_entry_transfer(&open, &entry("e1", "charge", 100), &account("ga2", "closed", Some(0), Some(0), Some(0))));
    let wrong_account = Entry {
        account_id: "ga2".to_owned(),
        ..entry("e1", "charge", 100)
    };
    assert!(!can_entry_transfer(&open, &wrong_account, &other));
    assert!(!can_entry_transfer(&account("ga1", "open", None, None, None), &entry("e1", "charge", 100), &other));
}

#[test]
fn transferable_entries_keep_only_movable_charges() {
    let entries = vec![
        entry("e1", "charge", 1053),
        entry("e2", "payment", -1053),
        entry("e3", "transfer", 200),
        entry("e4", "charge", 0),
        entry("e5", "adjustment", -50),
    ];
    let kept = transferable_entries(&entries);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].id, "e1");
    assert_eq!(kept[1].id, "e3");
}

#[test]
fn account_action_targets_match_server() {
    assert_eq!(create().operation(), "guest_account.create");
    assert_eq!(create().target_id(), None);
    assert_eq!(create().target_kind(), None);
    let update = SectionAction::GuestAccountUpdate {
        account_id: "ga1".to_owned(),
        name: "Renamed".to_owned(),
    };
    assert_eq!(update.operation(), "guest_account.update");
    assert_eq!(update.target_id(), Some("ga1"));
    assert_eq!(update.target_kind(), Some("guest_account"));
    assert_eq!(transfer().operation(), "guest_account.transfer");
    assert_eq!(transfer().target_id(), Some("ga1"));
    assert_eq!(transfer().target_kind(), Some("guest_account"));
    let close = SectionAction::GuestAccountClose {
        account_id: "ga1".to_owned(),
    };
    assert_eq!(close.operation(), "guest_account.close");
    assert_eq!(close.target_id(), Some("ga1"));
    assert_eq!(close.target_kind(), Some("guest_account"));
    let merge = SectionAction::GuestAccountMerge {
        account_id: "ga1".to_owned(),
        to_account_id: "ga2".to_owned(),
    };
    assert_eq!(merge.operation(), "guest_account.merge");
    assert_eq!(merge.target_id(), Some("ga1"));
    assert_eq!(merge.target_kind(), Some("guest_account"));
}

#[test]
fn build_account_commands_envelope_and_validation_hold() {
    let created = build_section_command("prop1", 1, None, &intent("", create())).expect("create command");
    assert_eq!(created["operation"], "guest_account.create");
    assert_eq!(created["propertyId"], "prop1");
    assert_eq!(created["expectedVersion"], 1);
    assert_eq!(created["input"]["guestId"], "g1");
    assert_eq!(created["input"]["reservationId"], "res1");
    assert_eq!(created["input"]["name"], "Ada bill");
    let unlinked = build_section_command(
        "prop1",
        1,
        None,
        &intent(
            "",
            SectionAction::GuestAccountCreate {
                guest_id: "g1".to_owned(),
                reservation_id: String::new(),
                name: "Solo bill".to_owned(),
            },
        ),
    )
    .expect("unlinked create command");
    assert_eq!(unlinked["input"]["reservationId"], "");
    let renamed = build_section_command(
        "prop1",
        1,
        Some(3),
        &intent(
            "ga1",
            SectionAction::GuestAccountUpdate {
                account_id: "ga1".to_owned(),
                name: "  Renamed bill  ".to_owned(),
            },
        ),
    )
    .expect("rename command");
    assert_eq!(renamed["operation"], "guest_account.update");
    assert_eq!(renamed["input"]["accountId"], "ga1");
    assert_eq!(renamed["input"]["name"], "Renamed bill");
    let moved = build_section_command("prop1", 1, Some(3), &intent("ga1", transfer())).expect("transfer command");
    assert_eq!(moved["operation"], "guest_account.transfer");
    assert_eq!(moved["input"]["entryId"], "e1");
    assert_eq!(moved["input"]["toGuestAccountId"], "ga2");
    assert_eq!(moved["input"]["reason"], "Split bill");
    assert!(moved["input"].get("accountId").is_none());
    let closed = build_section_command(
        "prop1",
        1,
        Some(3),
        &intent(
            "ga1",
            SectionAction::GuestAccountClose {
                account_id: "ga1".to_owned(),
            },
        ),
    )
    .expect("close command");
    assert_eq!(closed["operation"], "guest_account.close");
    assert_eq!(closed["input"]["id"], "ga1");
    let merged = build_section_command(
        "prop1",
        1,
        Some(3),
        &intent(
            "ga1",
            SectionAction::GuestAccountMerge {
                account_id: "ga1".to_owned(),
                to_account_id: "ga2".to_owned(),
            },
        ),
    )
    .expect("merge command");
    assert_eq!(merged["operation"], "guest_account.merge");
    assert_eq!(merged["input"]["id"], "ga1");
    assert_eq!(merged["input"]["toGuestAccountId"], "ga2");
    let bad_cases: Vec<(String, SectionAction)> = vec![
        (
            "".to_owned(),
            SectionAction::GuestAccountCreate {
                guest_id: String::new(),
                reservation_id: "res1".to_owned(),
                name: "Ada bill".to_owned(),
            },
        ),
        (
            "".to_owned(),
            SectionAction::GuestAccountCreate {
                guest_id: "g1".to_owned(),
                reservation_id: "res1".to_owned(),
                name: " ".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountUpdate {
                account_id: "ga1".to_owned(),
                name: "x".repeat(2001),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountTransfer {
                account_id: "ga1".to_owned(),
                entry_id: String::new(),
                to_account_id: "ga2".to_owned(),
                reason: "Split bill".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountTransfer {
                account_id: "ga1".to_owned(),
                entry_id: "e1".to_owned(),
                to_account_id: "ga1".to_owned(),
                reason: "Split bill".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountTransfer {
                account_id: "ga1".to_owned(),
                entry_id: "e1".to_owned(),
                to_account_id: "ga2".to_owned(),
                reason: " ".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountMerge {
                account_id: "ga1".to_owned(),
                to_account_id: "ga1".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountMerge {
                account_id: "ga1".to_owned(),
                to_account_id: String::new(),
            },
        ),
    ];
    for (target, action) in bad_cases {
        let built = build_section_command("prop1", 1, Some(3), &intent(&target, action));
        assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
    }
    let wrong_target = build_section_command("prop1", 1, Some(3), &intent("ga2", transfer()));
    assert!(matches!(wrong_target, Err(PmsError::Invalid(_))));
}

#[test]
fn account_intent_reuse_rules_hold() {
    let prev = intent("ga1", transfer());
    let same = next_section_intent(Some(prev.clone()), "ga1", transfer(), true).expect("same terms reuse");
    assert_eq!(same, prev);
    let changed = SectionAction::GuestAccountTransfer {
        account_id: "ga1".to_owned(),
        entry_id: "e1".to_owned(),
        to_account_id: "ga2".to_owned(),
        reason: "Guest asked".to_owned(),
    };
    assert_eq!(next_section_intent(Some(prev.clone()), "ga1", changed.clone(), true), None);
    assert!(section_terms_changed(Some(&prev), "ga1", &changed, true));
    assert!(!section_terms_changed(Some(&prev), "ga1", &changed, false));
    let fresh = next_section_intent(Some(prev.clone()), "ga1", changed, false).expect("certain change mints");
    assert_ne!(fresh.key, prev.key);
    assert_eq!(fresh.key.len(), 32);
    assert!(fresh.key.bytes().all(|byte| byte.is_ascii_hexdigit()));
}

#[test]
fn adjustment_gates_reversals_and_targets_match_server() {
    assert!(can_adjustment("open"));
    assert!(can_adjustment("credit"));
    assert!(!can_adjustment("closed"));
    assert!(!can_adjustment(""));
    let split = Entry {
        net_minor: 900,
        service_minor: 100,
        tax_minor: 53,
        ..entry("e1", "charge", 1053)
    };
    assert_eq!(reversal_components(&split), (-900, -100, -53, -1053));
    let opening = Entry {
        method: "opening".to_owned(),
        ..entry("e6", "charge", 1053)
    };
    let entries = vec![
        split.clone(),
        entry("e2", "payment", -1053),
        entry("e3", "transfer", 200),
        entry("e4", "charge", 0),
        entry("e5", "adjustment", -50),
        opening,
    ];
    let kept = reversible_entries(&entries);
    assert_eq!(
        kept.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
        vec!["e1", "e3"]
    );
    let mut with_reversal = entries.clone();
    with_reversal.push(Entry {
        original_id: "e1".to_owned(),
        ..entry("e9", "adjustment", -1053)
    });
    let kept = reversible_entries(&with_reversal);
    assert_eq!(
        kept.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
        vec!["e3"]
    );
    assert_eq!(adjustment(None).operation(), "guest_account.adjustment");
    assert_eq!(adjustment(None).target_id(), Some("ga1"));
    assert_eq!(adjustment(None).target_kind(), Some("guest_account"));
    assert_eq!(adjustment(Some("e1")).operation(), "guest_account.adjustment");
    assert_eq!(adjustment(Some("e1")).target_id(), Some("ga1"));
    assert_eq!(adjustment(Some("e1")).target_kind(), Some("guest_account"));
}

#[test]
fn build_adjustment_commands_envelope_and_validation_hold() {
    let manual = build_section_command("prop1", 1, Some(3), &intent("ga1", adjustment(None)))
        .expect("manual adjustment command");
    assert_eq!(manual["operation"], "guest_account.adjustment");
    assert_eq!(manual["propertyId"], "prop1");
    assert_eq!(manual["expectedVersion"], 1);
    assert_eq!(manual["input"]["guestAccountId"], "ga1");
    assert_eq!(manual["input"]["description"], "Goodwill reduction");
    assert_eq!(manual["input"]["net"], -900);
    assert_eq!(manual["input"]["service"], -100);
    assert_eq!(manual["input"]["tax"], -53);
    assert_eq!(manual["input"]["total"], -1053);
    assert!(manual["input"].get("originalEntryId").is_none());
    assert_eq!(manual["input"].as_object().expect("input object").len(), 6);
    let reversal =
        build_section_command("prop1", 1, Some(3), &intent("ga1", adjustment(Some("e1"))))
            .expect("reversal command");
    assert_eq!(reversal["input"]["originalEntryId"], "e1");
    assert_eq!(reversal["input"].as_object().expect("input object").len(), 7);
    let make = |net: i64,
                service: i64,
                tax: i64,
                total: i64,
                description: &str,
                original: Option<&str>| {
        SectionAction::GuestAccountAdjustment {
            account_id: "ga1".to_owned(),
            original_entry_id: original.map(str::to_owned),
            description: description.to_owned(),
            net_minor: net,
            service_minor: service,
            tax_minor: tax,
            total_minor: total,
        }
    };
    let bad_cases: Vec<(String, SectionAction)> = vec![
        ("ga1".to_owned(), make(0, 0, 0, 0, "Goodwill", None)),
        ("ga1".to_owned(), make(-900, -100, -53, -1000, "Goodwill", None)),
        (
            "ga1".to_owned(),
            make(
                MAX_ADJUSTMENT_MINOR + 1,
                0,
                0,
                MAX_ADJUSTMENT_MINOR + 1,
                "Goodwill",
                None,
            ),
        ),
        ("ga1".to_owned(), make(-900, -100, -53, -1053, " ", None)),
        (
            "ga1".to_owned(),
            make(-900, -100, -53, -1053, &"x".repeat(2001), None),
        ),
        ("ga1".to_owned(), make(-900, -100, -53, -1053, "Goodwill", Some(""))),
        ("ga2".to_owned(), adjustment(None)),
    ];
    for (target, action) in bad_cases {
        let built = build_section_command("prop1", 1, Some(3), &intent(&target, action));
        assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
    }
}

#[test]
fn correction_gates_match_server() {
    let cashier = vec!["pms.cashier".to_owned()];
    let approve = vec!["pms.approve".to_owned()];
    let open = account("ga1", "open", Some(1500), Some(0), Some(0));
    let charge = entry("e1", "charge", 1053);
    let pending = correction("e1", "pending", 1, "u2");
    assert!(can_correction_request(&cashier, "open", &open, &charge, &[]));
    assert!(can_correction_request(&cashier, "open", &open, &entry("e1", "transfer", 1053), &[]));
    assert!(!can_correction_request(&approve, "open", &open, &charge, &[]));
    assert!(!can_correction_request(&cashier, "setup", &open, &charge, &[]));
    assert!(!can_correction_request(&cashier, "open", &account("ga1", "closed", Some(0), Some(0), Some(0)), &charge, &[]));
    assert!(!can_correction_request(&cashier, "open", &open, &entry("e1", "payment", -1053), &[]));
    assert!(!can_correction_request(&cashier, "open", &open, &entry("e1", "charge", 0), &[]));
    assert!(!can_correction_request(&cashier, "open", &open, &charge, std::slice::from_ref(&pending)));
    let other_pending = correction("e9", "pending", 1, "u2");
    assert!(can_correction_request(&cashier, "open", &open, &charge, std::slice::from_ref(&other_pending)));
    let wrong_account = Entry {
        account_id: "ga2".to_owned(),
        ..entry("e1", "charge", 1053)
    };
    assert!(!can_correction_request(&cashier, "open", &open, &wrong_account, &[]));
    let pos_entry = Entry {
        source_key: "pos:bill-1".to_owned(),
        ..entry("e1", "charge", 1053)
    };
    assert!(!can_correction_request(&cashier, "open", &open, &pos_entry, &[]));
    let masked_pos = Entry {
        source_key: "pos".to_owned(),
        ..entry("e1", "charge", 1053)
    };
    assert!(!can_correction_request(&cashier, "open", &open, &masked_pos, &[]));
    assert!(can_correction_review(&pending, &approve, "open", "u1"));
    assert!(!can_correction_review(&pending, &cashier, "open", "u1"));
    assert!(!can_correction_review(&pending, &approve, "setup", "u1"));
    assert!(!can_correction_review(&pending, &approve, "open", "u2"));
    assert!(!can_correction_review(&pending, &approve, "open", ""));
    assert!(!can_correction_review(&correction("e1", "approved", 2, "u2"), &approve, "open", "u1"));
    assert!(!can_correction_review(&correction("e1", "pending", 0, "u2"), &approve, "open", "u1"));
    let entries = vec![
        entry("e1", "charge", 1053),
        entry("e2", "payment", -1053),
        entry("e3", "transfer", 200),
        entry("e4", "charge", 0),
        entry("e5", "charge", 300),
        Entry {
            source_key: "pos:bill-1".to_owned(),
            ..entry("e6", "charge", 400)
        },
    ];
    let kept = correctable_entries(&entries, &[correction("e5", "pending", 1, "u2")]);
    assert_eq!(kept.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), vec!["e1", "e3"]);
    let page = ChargeCorrectionPage {
        items: vec![
            correction("e1", "pending", 1, "u2"),
            correction("e2", "approved", 2, "u2"),
        ],
        permissions: vec!["pms.approve".to_owned()],
        user_id: "u1".to_owned(),
        property_state: "open".to_owned(),
        currency: "THB".to_owned(),
    };
    let awaiting = pending_corrections(&page);
    assert_eq!(awaiting.len(), 1);
    assert_eq!(awaiting[0].entry_id, "e1");
    let row = correction_row(&pending);
    assert_eq!(row.title, "Minibar");
    assert!(row.sub.contains("Awaiting independent review"), "{}", row.sub);
    assert_eq!(row.amount, "10.53 THB");
}

#[test]
fn pos_sourced_boundaries_hold() {
    let sourced = |source_key: &str| {
        pos_sourced(&Entry {
            source_key: source_key.to_owned(),
            ..entry("e1", "charge", 1053)
        })
    };
    assert!(sourced("pos"));
    assert!(sourced("pos:"));
    assert!(sourced("pos:bill-1"));
    assert!(sourced("pos::bill-1"));
    assert!(!sourced(""));
    assert!(!sourced("po"));
    assert!(!sourced("posx"));
    assert!(!sourced("pos-"));
    assert!(!sourced("pos "));
    assert!(!sourced(" pos"));
    assert!(!sourced(" pos:bill-1"));
    assert!(!sourced("POS"));
    assert!(!sourced("Pos:bill-1"));
    assert!(!sourced("POS:bill-1"));
    assert!(!sourced("xpos:bill-1"));
}

#[test]
fn correction_form_excludes_pos_sourced_including_masked_pos() {
    let cashier = vec!["pms.cashier".to_owned()];
    let open = account("ga1", "open", Some(1500), Some(0), Some(0));
    for source_key in ["pos", "pos:", "pos:bill-1"] {
        let masked_pos = Entry {
            source_key: source_key.to_owned(),
            ..entry("e1", "charge", 1053)
        };
        assert!(pos_sourced(&masked_pos), "{source_key}");
        assert!(!can_correction_request(&cashier, "open", &open, &masked_pos, &[]), "{source_key}");
        assert!(correctable_entries(std::slice::from_ref(&masked_pos), &[]).is_empty(), "{source_key}");
        let masked_transfer = Entry {
            source_key: source_key.to_owned(),
            ..entry("e1", "transfer", 1053)
        };
        assert!(!can_correction_request(&cashier, "open", &open, &masked_transfer, &[]), "{source_key}");
        assert!(correctable_entries(std::slice::from_ref(&masked_transfer), &[]).is_empty(), "{source_key}");
    }
    for source_key in ["", "posx", "Pos:bill-1", "POS:bill-1"] {
        let ordinary = Entry {
            source_key: source_key.to_owned(),
            ..entry("e1", "charge", 1053)
        };
        assert!(!pos_sourced(&ordinary), "{source_key}");
        assert!(can_correction_request(&cashier, "open", &open, &ordinary, &[]), "{source_key}");
        assert_eq!(correctable_entries(std::slice::from_ref(&ordinary), &[]).len(), 1, "{source_key}");
    }
    let entries = vec![
        entry("e1", "charge", 1053),
        Entry {
            source_key: "pos".to_owned(),
            ..entry("e7", "charge", 400)
        },
        Entry {
            source_key: "pos:bill-1".to_owned(),
            ..entry("e6", "charge", 400)
        },
        Entry {
            source_key: "posx".to_owned(),
            ..entry("e8", "charge", 400)
        },
    ];
    let kept = correctable_entries(&entries, &[]);
    assert_eq!(kept.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), vec!["e1", "e8"]);
}

#[test]
fn correction_action_targets_match_server() {
    assert_eq!(correction_request().operation(), "charge.correction.request");
    assert_eq!(correction_request().target_id(), None);
    assert_eq!(correction_request().target_kind(), None);
    assert_eq!(correction_review(true).operation(), "charge.correction.review");
    assert_eq!(correction_review(false).target_id(), None);
    assert_eq!(correction_review(false).target_kind(), None);
}

#[test]
fn build_correction_commands_envelope_and_validation_hold() {
    let requested = build_section_command("prop1", 1, None, &intent("", correction_request())).expect("request command");
    assert_eq!(requested["operation"], "charge.correction.request");
    assert_eq!(requested["propertyId"], "prop1");
    assert_eq!(requested["expectedVersion"], 1);
    assert_eq!(requested["input"]["id"], "e1");
    assert_eq!(requested["input"]["reason"], "Wrong minibar charge");
    assert_eq!(requested["input"].as_object().expect("input object").len(), 2);
    let approved = build_section_command("prop1", 1, None, &intent("", correction_review(true))).expect("approve command");
    assert_eq!(approved["operation"], "charge.correction.review");
    assert_eq!(approved["input"]["id"], "c1");
    assert_eq!(approved["input"]["expectedVersion"], 1);
    assert_eq!(approved["input"]["action"], "approve");
    assert_eq!(approved["input"]["reason"], "Confirmed wrong charge");
    assert_eq!(approved["input"].as_object().expect("input object").len(), 4);
    let rejected = build_section_command("prop1", 1, None, &intent("", correction_review(false))).expect("reject command");
    assert_eq!(rejected["input"]["action"], "reject");
    let bad_cases: Vec<(String, SectionAction)> = vec![
        (
            "".to_owned(),
            SectionAction::ChargeCorrectionRequest {
                entry_id: String::new(),
                reason: "Wrong minibar charge".to_owned(),
            },
        ),
        (
            "".to_owned(),
            SectionAction::ChargeCorrectionRequest {
                entry_id: "e1".to_owned(),
                reason: "ab".to_owned(),
            },
        ),
        (
            "".to_owned(),
            SectionAction::ChargeCorrectionRequest {
                entry_id: "e1".to_owned(),
                reason: "x".repeat(2001),
            },
        ),
        (
            "".to_owned(),
            SectionAction::ChargeCorrectionReview {
                correction_id: String::new(),
                expected_version: 1,
                approve: true,
                reason: "Confirmed wrong charge".to_owned(),
            },
        ),
        (
            "".to_owned(),
            SectionAction::ChargeCorrectionReview {
                correction_id: "c1".to_owned(),
                expected_version: 0,
                approve: true,
                reason: "Confirmed wrong charge".to_owned(),
            },
        ),
        (
            "".to_owned(),
            SectionAction::ChargeCorrectionReview {
                correction_id: "c1".to_owned(),
                expected_version: 1,
                approve: false,
                reason: "no".to_owned(),
            },
        ),
        ("e1".to_owned(), correction_request()),
    ];
    for (target, action) in bad_cases {
        let built = build_section_command("prop1", 1, None, &intent(&target, action));
        assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
    }
}

#[test]
fn correction_intent_reuse_rules_hold() {
    let prev = intent("", correction_request());
    let same = next_section_intent(Some(prev.clone()), "", correction_request(), true).expect("same terms reuse");
    assert_eq!(same, prev);
    let changed = SectionAction::ChargeCorrectionRequest {
        entry_id: "e1".to_owned(),
        reason: "Different reason".to_owned(),
    };
    assert_eq!(next_section_intent(Some(prev.clone()), "", changed.clone(), true), None);
    assert!(section_terms_changed(Some(&prev), "", &changed, true));
    assert!(!section_terms_changed(Some(&prev), "", &changed, false));
    let fresh = next_section_intent(Some(prev.clone()), "", changed, false).expect("certain change mints");
    assert_ne!(fresh.key, prev.key);
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    detail_body_text: String,
    post_status: u16,
    post_body: String,
}

impl RouteRec {
    fn new(detail_body_text: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            detail_body_text: detail_body_text.to_owned(),
            post_status: 200,
            post_body: r#"{"data":{"ok":true},"context":{}}"#.to_owned(),
        }
    }

    fn reply(detail_body_text: &str, post_body: &str) -> Self {
        Self {
            post_body: post_body.to_owned(),
            ..Self::new(detail_body_text)
        }
    }

    fn denied(detail_body_text: &str) -> Self {
        Self {
            post_status: 403,
            ..Self::new(detail_body_text)
        }
    }

    fn stale(detail_body_text: &str) -> Self {
        Self {
            post_status: 409,
            ..Self::new(detail_body_text)
        }
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for RouteRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Ok(TransportResponse {
            status: 200,
            body: self.detail_body_text.clone(),
        })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        if self.post_status == 200 {
            return Ok(TransportResponse {
                status: 200,
                body: self.post_body.clone(),
            });
        }
        Ok(TransportResponse {
            status: self.post_status,
            body: if self.post_status == 409 {
                r#"{"error":{"code":"PMS_VERSION_CONFLICT","message":"stale version"}}"#.to_owned()
            } else {
                r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#.to_owned()
            },
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("unused".to_owned())
    }
}

fn http(rec: RouteRec) -> HttpPmsPort<RouteRec> {
    let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
    HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec).with_context(ctx)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn account_detail_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"state":"open"}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn http_account_actions_use_facts() {
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    let data = run(port.section_action(&intent("", create()))).expect("create");
    assert_eq!(data.get("ok").and_then(Value::as_bool), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=guest-accounts"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"guest_account.create""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""guestId":"g1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reservationId":"res1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""name":"Ada bill""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    run(port.section_action(&intent("ga1", transfer()))).expect("transfer");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"guest_account.transfer""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""entryId":"e1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""toGuestAccountId":"ga2""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reason":"Split bill""#), "{}", calls[1].0);
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    run(port.section_action(&intent(
        "ga1",
        SectionAction::GuestAccountClose {
            account_id: "ga1".to_owned(),
        },
    )))
    .expect("close");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"guest_account.close""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"ga1""#), "{}", calls[1].0);
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    run(port.section_action(&intent(
        "ga1",
        SectionAction::GuestAccountMerge {
            account_id: "ga1".to_owned(),
            to_account_id: "ga2".to_owned(),
        },
    )))
    .expect("merge");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"guest_account.merge""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""toGuestAccountId":"ga2""#), "{}", calls[1].0);
}

#[test]
fn http_account_validation_posts_nothing() {
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    let bad = intent(
        "ga1",
        SectionAction::GuestAccountTransfer {
            account_id: "ga1".to_owned(),
            entry_id: "e1".to_owned(),
            to_account_id: "ga1".to_owned(),
            reason: "Split bill".to_owned(),
        },
    );
    let err = run(port.section_action(&bad)).expect_err("must reject");
    assert!(matches!(err, PmsError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_account_denied_maps_to_forbidden() {
    let rec = RouteRec::denied(&account_detail_body());
    let port = http(rec);
    let err = run(port.section_action(&intent(
        "ga1",
        SectionAction::GuestAccountClose {
            account_id: "ga1".to_owned(),
        },
    )))
    .expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);
}

#[test]
fn http_account_stale_version_conflicts_once() {
    let rec = RouteRec::stale(&account_detail_body());
    let port = http(rec.clone());
    let err = run(port.section_action(&intent(
        "ga1",
        SectionAction::GuestAccountClose {
            account_id: "ga1".to_owned(),
        },
    )))
    .expect_err("stale version must conflict");
    assert!(
        matches!(&err, PmsError::Conflict(message) if message.contains("PMS_VERSION_CONFLICT")),
        "{err:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
    assert!(
        calls[1].0.contains(r#""operation":"guest_account.close""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"ga1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(calls.iter().filter(|call| call.0.starts_with("POST")).count(), 1);
}

#[test]
fn http_adjustment_actions_use_account_facts() {
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    run(port.section_action(&intent("ga1", adjustment(None)))).expect("manual adjustment");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
    assert!(
        calls[1].0.contains(r#""operation":"guest_account.adjustment""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""guestAccountId":"ga1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""net":-900"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""service":-100"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""tax":-53"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""total":-1053"#), "{}", calls[1].0);
    assert!(!calls[1].0.contains("originalEntryId"), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    run(port.section_action(&intent("ga1", adjustment(Some("e1"))))).expect("reversal");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""originalEntryId":"e1""#), "{}", calls[1].0);
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    let bad = intent(
        "ga1",
        SectionAction::GuestAccountAdjustment {
            account_id: "ga1".to_owned(),
            original_entry_id: None,
            description: "Goodwill".to_owned(),
            net_minor: -900,
            service_minor: -100,
            tax_minor: -53,
            total_minor: -1000,
        },
    );
    let err = run(port.section_action(&bad)).expect_err("must reject");
    assert!(matches!(err, PmsError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
}

fn corrections_body() -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1","chargeCorrections":[{"id":"c1","entry_id":"e1","guest_account_id":"ga1","status":"pending","version":1,"reason":"Charged twice","requested_by":"u2","reviewed_by":null,"review_reason":null,"reversal_entry_id":null,"created_at":100,"entry_kind":"charge","entry_description":"Minibar","entry_total":1053}]},"context":{}}"#.to_owned()
}

#[test]
fn http_list_charge_corrections_parses_page() {
    let rec = RouteRec::new(&corrections_body());
    let port = http(rec.clone());
    let page = run(port.list_charge_corrections()).expect("corrections page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "c1");
    assert_eq!(item.entry_id, "e1");
    assert_eq!(item.guest_account_id, "ga1");
    assert_eq!(item.status, "pending");
    assert_eq!(item.version, 1);
    assert_eq!(item.reason, "Charged twice");
    assert_eq!(item.requested_by, "u2");
    assert_eq!(item.entry_kind, "charge");
    assert_eq!(item.entry_description, "Minibar");
    assert_eq!(item.entry_total_minor, 1053);
    assert_eq!(item.currency, "THB");
    assert_eq!(page.user_id, "u1");
    assert_eq!(page.property_state, "open");
    assert!(page.permissions.iter().any(|perm| perm == "pms.approve"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.contains("section=guest-accounts"), "{}", calls[0].1);
    let malformed = corrections_body().replace("\"entry_total\":1053", "\"entry_total\":\"1053\"");
    let rec = RouteRec::new(&malformed);
    let port = http(rec);
    let err = run(port.list_charge_corrections()).expect_err("malformed must fail");
    assert!(matches!(err, PmsError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_correction_actions_use_facts_and_receipts() {
    let rec = RouteRec::reply(
        &corrections_body(),
        r#"{"data":{"id":"pms-correction-abc123","propertyId":"prop1","version":2,"status":"pending","correctionVersion":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let data = run(port.section_action(&intent("", correction_request()))).expect("request");
    assert_eq!(data.get("id").and_then(Value::as_str), Some("pms-correction-abc123"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=guest-accounts"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"charge.correction.request""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"e1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reason":"Wrong minibar charge""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::reply(
        &corrections_body(),
        r#"{"data":{"id":"c1","propertyId":"prop1","version":2,"status":"approved","correctionVersion":2,"reversalEntryId":"e9"},"context":{}}"#,
    );
    let port = http(rec.clone());
    run(port.section_action(&intent("", correction_review(true)))).expect("approve");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"charge.correction.review""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"c1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""action":"approve""#), "{}", calls[1].0);
    let rec = RouteRec::reply(
        &corrections_body(),
        r#"{"data":{"id":"c1","propertyId":"prop1","version":2,"status":"rejected","correctionVersion":2,"reversalEntryId":null},"context":{}}"#,
    );
    let port = http(rec);
    run(port.section_action(&intent("", correction_review(false)))).expect("reject");
}

#[test]
fn http_correction_bad_receipt_and_validation_hold() {
    let rec = RouteRec::reply(
        &corrections_body(),
        r#"{"data":{"id":"c1","propertyId":"prop1","version":2,"status":"approved","correctionVersion":1,"reversalEntryId":"e9"},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.section_action(&intent("", correction_review(true)))).expect_err("stale receipt must fail");
    assert!(
        matches!(&err, PmsError::Conflict(message) if message.contains("receipt could not be verified")),
        "{err:?}"
    );
    let rec = RouteRec::new(&corrections_body());
    let port = http(rec.clone());
    let bad = intent(
        "",
        SectionAction::ChargeCorrectionRequest {
            entry_id: "e1".to_owned(),
            reason: "ab".to_owned(),
        },
    );
    let err = run(port.section_action(&bad)).expect_err("must reject");
    assert!(matches!(err, PmsError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
    let rec = RouteRec::denied(&corrections_body());
    let port = http(rec);
    let err = run(port.section_action(&intent("", correction_review(true)))).expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);
}

struct BarePort;

impl PmsPort for BarePort {
    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            Ok(RoomPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_room<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<crate::port::Room>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move {
            Ok(StayPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<crate::port::Stay>> {
        Box::pin(async move { Ok(None) })
    }
}

#[test]
fn bare_port_corrections_fail_closed() {
    let err = run(BarePort.list_charge_corrections()).expect_err("must fail closed");
    assert_eq!(
        err,
        PmsError::Invalid("charge corrections are not supported by this port".to_owned())
    );
}

struct RenderPort {
    permissions: Vec<String>,
}

fn guest() -> Guest {
    Guest {
        id: "g1".to_owned(),
        name: "Ada Lovelace".to_owned(),
        email: "ada@example.com".to_owned(),
        phone: "0812345678".to_owned(),
        nationality: "TH".to_owned(),
        document_ref: String::new(),
        notes: String::new(),
        preferred_language: String::new(),
        room_preference: String::new(),
        requests: Vec::new(),
    }
}

fn reservation() -> Reservation {
    Reservation {
        id: "res1".to_owned(),
        number: "R-1".to_owned(),
        guest_id: "g1".to_owned(),
        guest_name: "Ada Lovelace".to_owned(),
        source: "direct".to_owned(),
        state: "confirmed".to_owned(),
        external_ref: String::new(),
        group_name: String::new(),
        campaign_code: String::new(),
        notes: String::new(),
        has_booking_policy: false,
    }
}

impl PmsPort for RenderPort {
    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            Ok(RoomPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_room<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<crate::port::Room>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move {
            Ok(StayPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<crate::port::Stay>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_cashier<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CashierPage> {
        let permissions = self.permissions.clone();
        Box::pin(async move {
            Ok(CashierPage {
                items: Vec::new(),
                next_cursor: None,
                permissions,
                user_id: "u1".to_owned(),
                business_date: "2026-01-01".to_owned(),
                property_state: "open".to_owned(),
                currency: "THB".to_owned(),
                staff: Vec::new(),
            })
        })
    }

    fn list_guest_accounts_in<'a>(
        &'a self,
        _filter: &'a AccountFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestAccountPage> {
        let permissions = self.permissions.clone();
        Box::pin(async move {
            Ok(GuestAccountPage {
                items: vec![
                    account("ga1", "open", Some(1500), Some(500), Some(200)),
                    account("ga2", "open", Some(0), Some(0), Some(0)),
                ],
                next_cursor: None,
                permissions,
            })
        })
    }

    fn get_guest_account<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<GuestAccountDetail>> {
        let found = (id == "ga1").then(|| GuestAccountDetail {
            account: account("ga1", "open", Some(1500), Some(500), Some(200)),
            entries: vec![entry("e1", "charge", 1053)],
        });
        Box::pin(async move { Ok(found) })
    }

    fn list_guests_in<'a>(
        &'a self,
        _filter: &'a GuestFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestPage> {
        Box::pin(async move {
            Ok(GuestPage {
                items: vec![guest()],
                next_cursor: None,
                permissions: vec!["pms.cashier".to_owned()],
                property_state: "open".to_owned(),
            })
        })
    }

    fn list_reservations_in<'a>(
        &'a self,
        _filter: &'a ReservationFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, ReservationPage> {
        Box::pin(async move {
            Ok(ReservationPage {
                items: vec![reservation()],
                next_cursor: None,
                stays: Vec::new(),
                guests: Vec::new(),
                room_types: Vec::new(),
                rates: Vec::new(),
                blocks: Vec::new(),
                permissions: vec!["pms.cashier".to_owned()],
                business_date: "2026-01-01".to_owned(),
                property_state: "open".to_owned(),
            })
        })
    }

    fn list_charge_corrections<'a>(&'a self) -> Fut<'a, ChargeCorrectionPage> {
        let permissions = self.permissions.clone();
        Box::pin(async move {
            Ok(ChargeCorrectionPage {
                items: vec![Self::corrections()],
                permissions,
                user_id: "u1".to_owned(),
                property_state: "open".to_owned(),
                currency: "THB".to_owned(),
            })
        })
    }

    fn list_transfers<'a>(&'a self) -> Fut<'a, TransferPage> {
        let permissions = self.permissions.clone();
        Box::pin(async move {
            Ok(TransferPage {
                items: Vec::new(),
                bank_evidence: Vec::new(),
                permissions,
                user_id: "u1".to_owned(),
                business_date: "2026-01-01".to_owned(),
                property_state: "open".to_owned(),
                currency: "THB".to_owned(),
            })
        })
    }
}

impl RenderPort {
    fn corrections() -> ChargeCorrection {
        ChargeCorrection {
            id: "c1".to_owned(),
            entry_id: "e1".to_owned(),
            guest_account_id: "ga1".to_owned(),
            status: "pending".to_owned(),
            version: 1,
            reason: "Charged twice".to_owned(),
            requested_by: "u2".to_owned(),
            entry_kind: "charge".to_owned(),
            entry_description: "Wrong minibar charge".to_owned(),
            entry_total_minor: 1053,
            currency: "THB".to_owned(),
        }
    }
}

#[derive(Clone)]
struct RootProps {
    port: Arc<dyn PmsPort>,
    slug: String,
}

fn root(props: RootProps) -> Element {
    GuestAccounts(props.port, props.slug)
}

fn mutation_text(mutations: &Mutations) -> String {
    let mut out = String::new();
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                if !value.starts_with(".pms-root") {
                    out.push_str(value);
                    out.push('\n');
                }
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => {
                out.push_str(value);
                out.push('\n');
            }
            _ => {}
        }
    }
    out
}

fn render_text(mut dom: VirtualDom) -> String {
    let mut out = String::new();
    out.push_str(&mutation_text(&dom.rebuild_to_vec()));
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        out.push_str(&mutation_text(&mutations));
        if done {
            break;
        }
    }
    out
}

fn guest_accounts_text(permissions: Vec<String>) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(RenderPort { permissions });
    let dom = VirtualDom::new_with_props(root, RootProps {
        port,
        slug: "acme".to_owned(),
    });
    render_text(dom)
}

#[test]
fn rendered_guest_account_create_form_by_role() {
    let allowed = guest_accounts_text(vec!["pms.cashier".to_owned()]);
    assert!(allowed.contains("New guest account"), "{allowed}");
    assert!(allowed.contains("Create guest account"), "{allowed}");
    assert!(allowed.contains("Ada Lovelace"), "{allowed}");
    let denied = guest_accounts_text(vec!["pms.frontdesk".to_owned()]);
    assert!(denied.contains("New guest account"), "{denied}");
    assert!(
        denied.contains("New guest accounts need the cashier permission"),
        "{denied}"
    );
}

#[test]
fn rendered_correction_queue_by_role() {
    let approver = guest_accounts_text(vec!["pms.cashier".to_owned(), "pms.approve".to_owned()]);
    assert!(approver.contains("Charge corrections"), "{approver}");
    assert!(approver.contains("Wrong minibar charge"), "{approver}");
    assert!(approver.contains("Awaiting independent review"), "{approver}");
    assert!(approver.contains("Approve reversal"), "{approver}");
    assert!(approver.contains("Return request"), "{approver}");
    let cashier = guest_accounts_text(vec!["pms.cashier".to_owned()]);
    assert!(cashier.contains("Charge corrections"), "{cashier}");
    assert!(
        cashier.contains("Reviewing a charge correction needs the approve permission"),
        "{cashier}"
    );
    let requester = guest_accounts_text(vec!["pms.approve".to_owned(), "pms.cashier".to_owned()]);
    assert!(requester.contains("Approve reversal"), "{requester}");
}
