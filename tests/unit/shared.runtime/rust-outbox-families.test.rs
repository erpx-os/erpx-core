//! Canonical native outbox family partition. Locks the reconciled inventory:
//! which families the native supervisor owns, which stay with the TS runOne
//! loop, and that the claim predicate is static and fail-closed. No database.
#![allow(dead_code)]

use erpx_platform_runtime_server::public::postgres::{
    CUSTOMER_NOTIFICATION_QUEUE, CUSTOMER_NOTIFICATION_RECONCILE, CUSTOMER_NOTIFICATION_RETRY,
    FamilyClass, NativeFamily, REQUEST_AI_PREPARE, classify, owned_predicate,
    projection_owned_predicate,
};

const PMS: [&str; 3] = [
    "pms.reservation.create",
    "pms.stay.check_in",
    "pms.task.complete",
];

#[test]
fn every_native_ready_family_is_classified_native() {
    let cases = [
        ("task.created", NativeFamily::Task),
        ("task.assigned", NativeFamily::Task),
        ("routine.run", NativeFamily::Routine),
        ("leave.requested", NativeFamily::Leave),
        ("leave.approved", NativeFamily::Leave),
        ("overtime.logged", NativeFamily::Overtime),
        ("people.payroll.scheduled", NativeFamily::Payroll),
        ("pms.reservation.create", NativeFamily::PmsSocial),
        ("pms.stay.check_in", NativeFamily::PmsSocial),
        ("pms.task.complete", NativeFamily::PmsSocial),
        (
            CUSTOMER_NOTIFICATION_QUEUE,
            NativeFamily::CustomerNotification,
        ),
        (
            CUSTOMER_NOTIFICATION_RETRY,
            NativeFamily::CustomerNotification,
        ),
        (
            CUSTOMER_NOTIFICATION_RECONCILE,
            NativeFamily::CustomerNotification,
        ),
        (REQUEST_AI_PREPARE, NativeFamily::RequestAi),
    ];
    for (event_type, family) in cases {
        assert_eq!(
            classify(event_type, &PMS),
            FamilyClass::Native(family),
            "{event_type} must stay in the native partition"
        );
    }
}

#[test]
fn projector_exclusions_and_retained_pulses_stay_with_ts_runone() {
    // Exact exclusions mirrored from the composition owned predicate.
    for event_type in ["leave.policy.changed", "overtime.eligibility"] {
        assert_eq!(
            classify(event_type, &PMS),
            FamilyClass::RetainedTs,
            "{event_type} is explicitly retained by the TS projector"
        );
    }
    // AI families other than Records `request.ai.prepare` still need TS
    // side-effect drains before a generic native projection can acknowledge
    // them.
    assert_eq!(
        classify("finance.ai.prepare", &PMS),
        FamilyClass::RetainedTs
    );
    assert_eq!(
        classify("expense.ai.prepare", &PMS),
        FamilyClass::RetainedTs
    );
    // The remaining runOne families from inventory.runtime are not native-ready.
    for event_type in [
        "support.sla.due",
        "legal.reminder.due",
        "pms.booking.payment",
        "pos.stripe.pending",
        "attachment.scan.due",
        "billing.cycle.due",
        "directory.provisioning",
        "finance.due_draft",
        "inventory.count.observed",
        "field.order.created",
    ] {
        assert_eq!(
            classify(event_type, &PMS),
            FamilyClass::RetainedTs,
            "{event_type} must not be claimed by the native supervisor"
        );
    }
}

#[test]
fn classification_is_fail_closed_on_empty_or_unreviewed_input() {
    assert!(FamilyClass::Native(NativeFamily::Task).is_native());
    assert!(FamilyClass::Native(NativeFamily::Leave).is_native());
    assert!(!FamilyClass::RetainedTs.is_native());
    for event_type in ["", " ", "pms.reservation.unknown", &"x".repeat(257)] {
        assert_eq!(classify(event_type, &PMS), FamilyClass::RetainedTs);
    }
}

#[test]
fn predicate_is_the_exact_static_native_family_clause() {
    let predicate = owned_predicate(&PMS).unwrap();
    for fragment in [
        "e.event_type LIKE 'task.%'",
        "e.event_type = 'routine.run'",
        "(e.event_type LIKE 'leave.%' AND e.event_type NOT LIKE 'leave.policy.%')",
        "(e.event_type LIKE 'overtime.%' AND e.event_type <> 'overtime.eligibility')",
        "e.event_type LIKE 'people.payroll.%'",
        "e.event_type IN ('pms.reservation.create','pms.stay.check_in','pms.task.complete')",
        "e.event_type IN ('commerce.customer-notification.queue','commerce.customer-notification.retry','commerce.customer-notification.reconcile','request.ai.prepare')",
    ] {
        assert!(
            predicate.contains(fragment),
            "missing predicate fragment: {fragment}"
        );
    }
    assert!(predicate.starts_with('(') && predicate.ends_with(')'));
    assert!(!predicate.contains("support."));
    assert!(!predicate.contains("legal."));
    assert!(!predicate.contains("billing."));

    // No PMS labels drops only the PMS IN clause; the static
    // customer-notification clause and the prefix families remain.
    let without_pms = owned_predicate(&[]).unwrap();
    assert!(!without_pms.contains("'pms.reservation.create'"));
    assert!(without_pms.contains("e.event_type LIKE 'people.payroll.%'"));
    assert!(without_pms.contains("'commerce.customer-notification.queue'"));
}

#[test]
fn projection_predicate_claims_the_ported_generic_rows_only() {
    let projection = projection_owned_predicate(&PMS).unwrap();
    for included in [
        CUSTOMER_NOTIFICATION_QUEUE,
        CUSTOMER_NOTIFICATION_RETRY,
        CUSTOMER_NOTIFICATION_RECONCILE,
        REQUEST_AI_PREPARE,
    ] {
        assert!(
            projection.contains(included),
            "{included} has a native generic projection handler"
        );
    }
    for retained in ["finance.ai.prepare", "expense.ai.prepare", "legal.ai.queue"] {
        assert!(
            !projection.contains(retained),
            "{retained} still needs a TS side-effect drain"
        );
    }
    assert_eq!(
        projection_owned_predicate(&["pms.x' OR 1=1 --"])
            .unwrap_err()
            .code,
        "OUTBOX_FAMILY_PREDICATE_INVALID"
    );
}

#[test]
fn customer_notification_family_is_native_and_fail_closed_on_siblings() {
    assert!(NativeFamily::ALL.contains(&NativeFamily::CustomerNotification));
    assert_eq!(
        NativeFamily::CustomerNotification.as_str(),
        "commerce.customer-notification"
    );
    for label in [
        CUSTOMER_NOTIFICATION_QUEUE,
        CUSTOMER_NOTIFICATION_RETRY,
        CUSTOMER_NOTIFICATION_RECONCILE,
    ] {
        assert_eq!(
            classify(label, &PMS),
            FamilyClass::Native(NativeFamily::CustomerNotification)
        );
    }
    for sibling in [
        "commerce.customer-notification.settings.update",
        "commerce.customer-notification.unknown",
    ] {
        assert_eq!(
            classify(sibling, &PMS),
            FamilyClass::RetainedTs,
            "{sibling} has no native projection handler"
        );
    }
}

#[test]
fn request_ai_prepare_is_the_only_native_ai_projection_family() {
    assert!(NativeFamily::ALL.contains(&NativeFamily::RequestAi));
    assert_eq!(NativeFamily::RequestAi.as_str(), "request.ai");
    assert_eq!(
        classify(REQUEST_AI_PREPARE, &PMS),
        FamilyClass::Native(NativeFamily::RequestAi)
    );
    for retained in [
        "request.ai.cancel",
        "request.ai.unknown",
        "finance.ai.prepare",
        "expense.ai.prepare",
    ] {
        assert_eq!(
            classify(retained, &PMS),
            FamilyClass::RetainedTs,
            "{retained} has no native projection handler"
        );
    }
}

#[test]
fn predicate_rejects_request_shaped_label_input() {
    for label in ["", "pms.x' OR 1=1 --", &"x".repeat(257), "pms bad"] {
        assert_eq!(
            owned_predicate(&[label]).unwrap_err().code,
            "OUTBOX_FAMILY_PREDICATE_INVALID",
            "unsafe label must fail closed"
        );
    }
}
