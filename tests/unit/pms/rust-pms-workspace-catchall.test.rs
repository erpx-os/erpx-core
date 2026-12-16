//! Bare-workspace catch-all (`GET|POST /pms`) owner pins: query parsing
//! for every selection view, refusal of the native-elsewhere list
//! sections, and the POST operation registry (loader, permission and
//! native disposition for every retained TS operation). No database,
//! browser or gateway acceptance is inferred.
use erpx_pms_server::public::pms_http::{PmsWorkspaceView, parse_workspace_query};
use erpx_pms_server::public::pms_workspace::{
    OPERATIONS, PmsWorkspaceCommandDisposition as D, PmsWorkspaceCommandLoader as L, classify,
    permission,
};

#[test]
fn get_views_parse_to_owner_selections() {
    let complete = parse_workspace_query(None).expect("complete");
    assert!(matches!(complete.view, PmsWorkspaceView::Complete));
    let with_property =
        parse_workspace_query(Some("property=prop-1&dayControls=1")).expect("property");
    assert_eq!(with_property.property_id.as_deref(), Some("prop-1"));
    assert!(with_property.day_controls);
    for (query, want) in [
        ("view=dashboard", "dashboard"),
        ("view=setup", "setup"),
        ("view=report", "report"),
    ] {
        let selection = parse_workspace_query(Some(query)).expect(query);
        assert_eq!(
            format!("{:?}", selection.view).to_lowercase(),
            want,
            "{query}"
        );
    }
    let choices = parse_workspace_query(Some("view=choices&kind=guest&q=ann")).expect("choices");
    assert!(matches!(choices.view, PmsWorkspaceView::Choices { .. }));
    let calendar = parse_workspace_query(Some("view=calendar&from=2026-03-01&to=2026-03-31"))
        .expect("calendar");
    assert!(matches!(calendar.view, PmsWorkspaceView::Calendar { .. }));
    let detail = parse_workspace_query(Some("view=detail&id=rec-1")).expect("detail");
    assert!(matches!(detail.view, PmsWorkspaceView::Detail { .. }));
    for section in [
        "reservations",
        "guest-accounts",
        "cashier",
        "inventory",
        "guests",
        "night-audit",
    ] {
        let query = format!("view=list&section={section}");
        let selection = parse_workspace_query(Some(&query)).expect(&query);
        assert!(
            matches!(selection.view, PmsWorkspaceView::List { .. }),
            "{query}"
        );
    }
}

#[test]
fn get_refuses_native_elsewhere_sections_and_malformed_queries() {
    for section in ["rooms", "housekeeping", "front-desk"] {
        let query = format!("view=list&section={section}");
        assert!(parse_workspace_query(Some(&query)).is_err(), "{query}");
    }
    for query in [
        "view=bogus",
        "view=list",
        "view=choices",
        "view=calendar&from=2026-03-01",
        "view=detail",
        "unknown=1",
        "view=dashboard&view=setup",
    ] {
        assert!(parse_workspace_query(Some(query)).is_err(), "{query}");
    }
}

#[test]
fn post_registry_covers_retained_operations() {
    // Every pms-engine.ts case plus the pms.ts application branches,
    // canonical guest aliases and the permission-only operation.
    let retained = [
        "accounting.approve",
        "accounting.bootstrap",
        "accounting.save",
        "block.create",
        "block.release",
        "booking.cancellation_fee",
        "booking.retry_email",
        "booking.save",
        "booking_fees.approve",
        "booking_fees.prepare",
        "cash.move",
        "charge.add",
        "charge.correction.request",
        "charge.correction.review",
        "charge.import_pos",
        "charge.reverse",
        "credit.approve",
        "credit.reject",
        "credit.request",
        "guest_account.adjustment",
        "guest_account.close",
        "guest_account.create",
        "guest_account.credit",
        "guest_account.merge",
        "guest_account.transfer",
        "guest_account.update",
        "guest.save",
        "guest.service_request",
        "item.save",
        "linen.clean",
        "linen.issue",
        "linen.loss",
        "linen.receive",
        "linen.return",
        "linen.wash",
        "lost.release",
        "lost.save",
        "maintenance.close",
        "maintenance.open",
        "minibar.charge",
        "night.resume",
        "night.start",
        "night.step",
        "online_accounting.approve",
        "online_accounting.prepare",
        "ota.settle",
        "payment.apply_deposit",
        "payment.deposit",
        "payment.receive",
        "payment.refund_liability",
        "payment.refund_reserve",
        "payment.refund_settle",
        "payment.stripe",
        "payment.stripe_deposit",
        "payment.stripe_deposit_refund",
        "payment.stripe_refund",
        "payment.unallocated",
        "payment.verify_transfer",
        "property.create",
        "property.enable",
        "property.save",
        "rate.calendar",
        "rate.save",
        "refund.approve",
        "refund.pay",
        "refund.reject",
        "refund.request",
        "reservation.cancel",
        "reservation.create",
        "reservation.no_show",
        "room_type.save",
        "room.dnd",
        "room.observe",
        "room.save",
        "shift.close",
        "shift.open",
        "shift.review",
        "stay.assign",
        "stay.cancel",
        "stay.change_dates",
        "stay.check_in",
        "stay.check_out",
        "stay.guest",
        "stay.move",
        "stay.no_show",
        "stay.preview_checkout",
        "stay.replace",
        "stay.route_guest_account",
        "stay.upgrade",
        "supply.consume",
        "task.assign",
        "task.complete",
        "task.create",
        "task.inspect",
        "task.start",
    ];
    assert_eq!(OPERATIONS.len(), retained.len());
    for operation in retained {
        let command = classify(operation).unwrap_or_else(|| panic!("missing {operation}"));
        assert_eq!(command.permission(), permission(operation), "{operation}");
    }
    assert!(classify("night.pause").is_none());
    assert!(
        classify("folio.create").is_none(),
        "legacy alias is canonicalized before classify"
    );
}

#[test]
fn post_registry_dispositions_match_native_subpaths() {
    for operation in [
        "guest_account.create",
        "guest_account.update",
        "guest_account.adjustment",
        "guest_account.transfer",
        "charge.add",
    ] {
        assert_eq!(
            classify(operation).unwrap().disposition,
            D::GuestAccountNative,
            "{operation}"
        );
    }
    for operation in ["reservation.create", "reservation.cancel"] {
        assert_eq!(
            classify(operation).unwrap().disposition,
            D::ReservationNative,
            "{operation}"
        );
    }
    for operation in ["stay.assign", "stay.move"] {
        assert_eq!(
            classify(operation).unwrap().disposition,
            D::StayRoomNative,
            "{operation}"
        );
    }
    for operation in [
        "room_type.save",
        "room.save",
        "room.dnd",
        "room.observe",
        "task.create",
        "task.assign",
        "task.start",
        "task.complete",
        "task.inspect",
        "maintenance.open",
        "maintenance.close",
        "block.create",
        "block.release",
    ] {
        assert_eq!(
            classify(operation).unwrap().disposition,
            D::RoomCommandNative,
            "{operation}"
        );
    }
    for operation in ["night.start", "night.resume"] {
        assert_eq!(
            classify(operation).unwrap().disposition,
            D::NightAuditNative,
            "{operation}"
        );
    }
    assert_eq!(
        classify("payment.stripe").unwrap().disposition,
        D::StripePaymentSibling
    );
    assert_eq!(
        classify("payment.stripe_refund").unwrap().disposition,
        D::StripeRefundSibling
    );
    assert_eq!(
        classify("charge.import_pos").unwrap().disposition,
        D::ExactRejection("PMS_INTERNAL_COMMAND")
    );
    assert_eq!(
        classify("charge.reverse").unwrap().disposition,
        D::ExactRejection("PMS_CORRECTION_REQUEST_REQUIRED")
    );
    let step = classify("night.step").unwrap();
    assert_eq!(step.disposition, D::ExactRejection("PMS_WORKER_ONLY"));
    assert!(step.worker_only);
    assert_eq!(
        classify("stay.replace").unwrap().disposition,
        D::ProviderInternal
    );
    // Guest-account entry refunds and cashier/shift/stay lifecycle ops
    // have no Rust owner yet (booking-refunds is a different surface).
    for operation in [
        "refund.request",
        "refund.approve",
        "refund.pay",
        "shift.open",
        "cash.move",
        "payment.receive",
        "guest_account.close",
        "stay.check_in",
        "stay.check_out",
        "reservation.no_show",
        "rate.save",
        "guest.save",
        "property.create",
        "charge.correction.review",
        "accounting.bootstrap",
        "linen.issue",
    ] {
        assert_eq!(
            classify(operation).unwrap().disposition,
            D::NotYetNative,
            "{operation}"
        );
    }
}

#[test]
fn post_registry_loaders_match_retained_dispatch() {
    assert_eq!(
        classify("property.create").unwrap().loader,
        L::PropertyCreate
    );
    assert_eq!(classify("guest.save").unwrap().loader, L::Guest);
    assert_eq!(classify("rate.calendar").unwrap().loader, L::Inventory);
    assert_eq!(
        classify("reservation.create").unwrap().loader,
        L::Reservation
    );
    assert_eq!(classify("stay.check_out").unwrap().loader, L::Stay);
    assert_eq!(classify("refund.approve").unwrap().loader, L::Cashier);
    assert_eq!(classify("night.start").unwrap().loader, L::Night);
    assert_eq!(classify("task.complete").unwrap().loader, L::Housekeeping);
    assert_eq!(classify("ota.settle").unwrap().loader, L::Generic);
}

#[test]
fn permission_mirror_follows_retained_order() {
    for (operation, want) in [
        ("guest.service_request", "pms.frontdesk"),
        ("booking_fees.prepare", "pms.accounting.prepare"),
        ("online_accounting.approve", "pms.accounting.approve"),
        ("payment.verify_transfer", "finance.approve"),
        ("charge.correction.request", "pms.cashier"),
        ("charge.correction.review", "pms.approve"),
        ("charge.reverse", "pms.approve"),
        ("property.create", "pms.configure"),
        ("rate.save", "pms.configure"),
        ("accounting.bootstrap", "pms.accounting.prepare"),
        ("accounting.approve", "pms.accounting.approve"),
        ("refund.approve", "pms.approve"),
        ("shift.review", "pms.approve"),
        ("credit.request", "pms.cashier"),
        ("night.start", "pms.audit"),
        ("task.inspect", "pms.inspect"),
        ("maintenance.open", "pms.maintenance"),
        ("linen.wash", "pms.housekeeping"),
        ("supply.consume", "pms.housekeeping"),
        ("payment.receive", "pms.cashier"),
        ("minibar.charge", "pms.cashier"),
        ("ota.settle", "pms.cashier"),
        ("stay.check_in", "pms.frontdesk"),
        ("reservation.create", "pms.reservations"),
        ("guest.save", "pms.reservations"),
    ] {
        assert_eq!(permission(operation), want, "{operation}");
    }
}
