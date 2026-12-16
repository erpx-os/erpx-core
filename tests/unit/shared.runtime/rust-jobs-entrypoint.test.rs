//! Native jobs entrypoint contracts: the reviewed jobs-role manifest exposes
//! its explicit Holding partition in order, and the retained TypeScript
//! `runOne` loop excludes exactly the families the native projection
//! supervisor claims. No database is opened.
#![allow(dead_code)]

use erpx_platform_runtime_server::public::postgres::{
    DatabaseManifest, projection_owned_predicate,
};

const PMS_SOCIAL: [&str; 18] = [
    "pms.reservation.create",
    "pms.reservation.cancel",
    "pms.stay.check_in",
    "pms.stay.check_out",
    "pms.task.complete",
    "pms.task.inspect",
    "pms.payment.request_transfer",
    "pms.payment.verify_transfer",
    "pms.payment.cancel_transfer",
    "pms.charge.correction.request",
    "pms.charge.correction.review",
    "pms.refund.request",
    "pms.refund.approve",
    "pms.refund.reject",
    "pms.refund.pay",
    "pms.shift.close",
    "pms.shift.review",
    "pms.night.step",
];

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn source(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).expect("repository source must exist")
}

fn manifest() -> serde_json::Value {
    serde_json::json!({
        "version": 1,
        "databases": {
            "CONTROL_DB": "postgres://jobs:private@localhost/control",
            "CONTROL_READ_DB": "postgres://jobs:private@localhost/control_read",
            "H001_DB": "postgres://jobs:private@localhost/h001",
            "H001_READ_DB": "postgres://jobs:private@localhost/h001_read",
            "H002_DB": "postgres://jobs:private@localhost/h002",
            "H002_READ_DB": "postgres://jobs:private@localhost/h002_read",
            "H003_DB": "postgres://jobs:private@localhost/h003",
            "H003_READ_DB": "postgres://jobs:private@localhost/h003_read"
        },
        "slots": [
            {"id": "h001", "write": "H001_DB", "read": "H001_READ_DB", "files": "H001_FILES"},
            {"id": "h002", "write": "H002_DB", "read": "H002_READ_DB", "files": "H002_FILES"},
            {"id": "h003", "write": "H003_DB", "read": "H003_READ_DB", "files": "H003_FILES", "beta": true}
        ]
    })
}

#[test]
fn jobs_manifest_partition_is_explicit_and_ordered() {
    let manifest = DatabaseManifest::parse(&manifest().to_string()).unwrap();
    assert_eq!(
        manifest.holdings().collect::<Vec<_>>(),
        ["h001", "h002", "h003"],
        "worker targets come only from reviewed slots, in manifest order"
    );
    assert!(!manifest.holding_is_beta("h001"));
    assert!(manifest.holding_is_beta("h003"));
    assert!(!manifest.holding_is_beta("unknown"));
}

#[test]
fn native_projection_predicate_matches_the_ts_runone_exclusion() {
    let predicate = projection_owned_predicate(&PMS_SOCIAL).unwrap();
    let ts_families = source("platform/runtime/server/src/domain/outbox-families.ts");
    let ts_jobs = source("scripts/local/jobs.ts");

    for label in PMS_SOCIAL {
        assert!(
            ts_families.contains(&format!("'{label}'")),
            "{label} is missing from the TS native-family exclusion"
        );
    }
    for fragment in [
        "e.event_type LIKE 'task.%'",
        "e.event_type = 'routine.run'",
        "e.event_type NOT LIKE 'leave.policy.%'",
        "e.event_type <> 'overtime.eligibility'",
        "e.event_type LIKE 'people.payroll.%'",
    ] {
        assert!(
            predicate.contains(fragment),
            "missing Rust fragment: {fragment}"
        );
    }
    assert!(
        ts_jobs.contains("await runOne(env,slot.id,undefined,nativeOutboxQuarantine)"),
        "the retained loop must keep the reviewed exclusion argument"
    );
    assert!(
        ts_jobs.contains("nativeProjectionPredicate"),
        "the retained loop must exclude the native projection families"
    );
    assert!(
        !ts_jobs.contains("customerNotificationWork"),
        "native jobs owns sales-notification and portal-invitation sweeps"
    );
    for ported in [
        "commerce.customer-notification.queue",
        "commerce.customer-notification.retry",
        "commerce.customer-notification.reconcile",
        "request.ai.prepare",
    ] {
        assert!(
            predicate.contains(ported),
            "{ported} has a native generic projection handler"
        );
        assert!(
            ts_families.contains(ported),
            "{ported} is missing from the TS native-family exclusion"
        );
    }
    for retained in ["finance.ai.prepare", "expense.ai.prepare", "legal.ai.queue"] {
        assert!(
            !predicate.contains(retained),
            "{retained} has no native projection handler and must stay with TS"
        );
    }
}

#[test]
fn runone_failure_record_warns_by_name_and_still_logs_job_failed() {
    let jobs = source("platform/runtime/server/src/adapters/runtime/jobs.ts");

    let failed_call = "runtimeJobEffects(write, undefined, holdingId).failed(Date.now()+Math.min(60_000,1000*2**Math.min(row.attempts,6)),String(code).slice(0,64),row.attempts>=6?Date.now():null,row.id,row.lease_token)";
    let failed_at = jobs
        .find(failed_call)
        .expect("failure-record call must be retained");
    let ack_warn = jobs
        .find("event:'job_failure_record_failed',holdingId,eventId:row.id")
        .expect("failure-record failure must warn by name");
    let job_failed = jobs
        .find("event:'job_failed',holdingId,eventId:row.id,attempt:row.attempts,code")
        .expect("original job_failed log must be retained");
    assert!(
        failed_at < ack_warn && ack_warn < job_failed,
        "a failed failure-record warns by name and never loses the job_failed log"
    );
    assert!(
        jobs.contains("await handler(env,message);"),
        "handler execution must be retained"
    );
    assert!(
        jobs.contains("runtimeJobEffects(write, undefined, holdingId).complete(Date.now(),Date.now(),row.id,row.lease_token)"),
        "completion ack must be retained"
    );
}

#[test]
fn scheduled_sweep_isolates_each_named_drain() {
    let jobs = source("platform/runtime/server/src/adapters/runtime/jobs.ts");

    assert!(
        jobs.contains("const drain=async(event:string,holdingId:string,task:()=>Promise<unknown>)"),
        "scheduledWork must isolate drains through one named helper"
    );
    for event in [
        "people_lifecycle_failed",
        "finance_due_drafts_failed",
        "payroll_schedules_failed",
        "payroll_scheduled_previews_failed",
        "roster_coverage_failed",
        "calendar_reminders_failed",
        "beta_cleanup_failed",
    ] {
        assert!(
            jobs.contains(&format!("drain('{event}',slot.id")),
            "{event} drain must warn by name instead of aborting the sweep"
        );
    }
    for retained in [
        "leave_accruals_failed",
        "evaluation_ai_failed",
        "finance_ai_failed",
        "social_agent_failed",
    ] {
        assert!(
            jobs.contains(retained),
            "{retained} isolation must be retained"
        );
    }
    for call in [
        "drainPeopleLifecycle(registeredResources(env,slot.id).write as PostgresDatabase)",
        "drainFinanceDueDrafts(write,slot.id)",
        "drainPayrollSchedules(write)",
        "drainPayrollScheduledPreviews(write)",
        "escalateRosterCoverage(write)",
        "drainCalendarReminders(write as PostgresDatabase)",
        "cleanupBetaResources(write,files,slot.id)",
    ] {
        assert!(jobs.contains(call), "drain call changed: {call}");
    }
    // Drains deleted when their native worker landed (or, for inbox, when
    // the collaboration public surface stopped exporting them and every
    // call threw) must not be resurrected in the TS sweep: two loops
    // claiming the same work would split ownership.
    for removed in [
        "inbox_notices_failed",
        "inbox_metrics_failed",
        "web_push_work_failed",
        "executive_generation_failed",
        "drainInboxNotices(write)",
        "inboxOperationalMetrics(write,inboxFailedScope(slot.id))",
    ] {
        assert!(
            !jobs.contains(removed),
            "{removed} must stay out of the TS sweep (native-owned or dead drain)"
        );
    }
}

#[test]
fn remaining_sweeps_isolate_each_named_drain() {
    let jobs = source("platform/runtime/server/src/adapters/runtime/jobs.ts");

    assert!(
        jobs.contains("async function isolate(event:string,holdingId:string|undefined,task:()=>Promise<unknown>)"),
        "remaining sweeps must isolate drains through one named helper"
    );
    for event in [
        "account_invitation_promotion_failed",
        "account_invitation_delivery_failed",
        "account_recovery_delivery_failed",
        "directory_operations_failed",
        "provisioning_failed",
        "pos_queue_failed",
        "expense_ai_failed",
        "billing_failed",
        "billing_evidence_scans_failed",
        "pms_failed",
        "pms_booking_payments_failed",
        "pms_stripe_payments_failed",
        "pms_booking_emails_failed",
    ] {
        assert!(
            jobs.contains(&format!("isolate('{event}',")),
            "{event} drain must warn by name instead of aborting the sweep"
        );
    }
    for call in [
        "promoteAccountInvitationDeliveries(control,registeredResources(env,slot.id).write,slot.id)",
        "deliverAccountInvitation(control,env)",
        "deliverAccountRecovery(control,env as JobEnv&{BETTER_AUTH_SECRET:string})",
        "drainDirectoryOperations(db)",
        "drainProvisioning(db)",
        "drainPos(registeredResources(env,slot.id).write as PostgresDatabase,slot.id)",
        "drainExpenseAi(write, files, env)",
        "drainBilling(env as import(\"@erpx/billing-server/public/billing-jobs\").BillingJobEnv)",
        "drainPms(db)",
        "drainPmsStripePayments(db)",
        "deliverBookingEmails(db,",
    ] {
        assert!(jobs.contains(call), "drain call changed: {call}");
    }
}

#[test]
fn sweep_perimeters_warn_by_name_and_continue() {
    let jobs = source("platform/runtime/server/src/adapters/runtime/jobs.ts");
    let launcher = source("scripts/local/jobs.ts");

    // Slot resolution: one beta slot's control-DB check warns and skips only
    // that slot instead of aborting every sweep that resolves slots.
    assert!(
        jobs.contains("event:'beta_slot_check_failed',holdingId:slot.id"),
        "beta slot check must warn by name"
    );
    // Per-Holding setup outside each drain is isolated by name.
    for event in [
        "directory_holding_failed",
        "scheduled_holding_failed",
        "pms_holding_failed",
    ] {
        assert!(
            jobs.contains(&format!("isolate('{event}',slot.id"))
                || jobs.contains(&format!("event:'{event}',holdingId:slot.id")),
            "{event} perimeter must warn by name instead of aborting the sweep"
        );
    }
    // The billing heartbeat tail is a named drain like the billing drains.
    assert!(
        jobs.contains("isolate('billing_heartbeat_failed',undefined,"),
        "billing heartbeat must warn by name instead of aborting the sweep"
    );
    // Attachment cleanup only advances its hourly cadence when every due
    // cleanup succeeded, so a failed Holding retries on the next pulse.
    assert!(
        jobs.contains(
            "if (cleanupDue && cleaned && !cleanupFailed) attachmentCleanupAt = Date.now();"
        ),
        "attachment cleanup cadence must not skip a failed Holding"
    );
    // Expense-AI resource resolution happens inside the named isolation.
    assert!(
        jobs.contains("await isolate('expense_ai_failed',slot.id,async()=>{const { write, files } = registeredResources(env, slot.id);await drainExpenseAi(write, files, env);});"),
        "expense AI resources must resolve inside the named drain"
    );
    // Launcher main loop: a failed scheduled sweep keeps its cadence and
    // never skips the slot loop; one slot's claim failure never starves
    // the slots behind it.
    assert!(
        launcher.contains("event:'scheduled_iteration_failed'"),
        "scheduled sweep failure must warn by name in the launcher"
    );
    assert!(
        launcher.contains("try{await scheduledWork(env);}catch"),
        "scheduled sweep must be isolated from the slot loop"
    );
    assert!(
        launcher.contains("event:'slot_iteration_failed',holdingId:slot.id"),
        "slot failure must warn by name in the launcher"
    );
    assert!(
        launcher.contains("await runOne(env,slot.id,undefined,nativeOutboxQuarantine)"),
        "the retained loop must keep the reviewed exclusion argument"
    );
}

#[test]
fn sweep_imports_and_launcher_pulses_warn_with_code() {
    let jobs = source("platform/runtime/server/src/adapters/runtime/jobs.ts");
    let launcher = source("scripts/local/jobs.ts");

    // The directory control-block import must not abort the per-Holding
    // directory drains below it.
    assert!(
        jobs.contains("isolate('account_invitation_import_failed',undefined,"),
        "directory delivery import must warn by name instead of aborting the sweep"
    );
    // Recovery delivery must sit outside the invitation-import isolation, so
    // a failed invitation-module load warns once and recovery still runs.
    let import_block_end = jobs
        .find("deliverAccountInvitation(control,env);});\n    });")
        .expect("invitation delivery drain must stay inside the import isolation");
    let recovery = jobs
        .find("isolate('account_recovery_delivery_failed',undefined,")
        .expect("recovery delivery must warn by name");
    assert!(
        recovery > import_block_end,
        "recovery delivery must run outside the invitation-import isolation"
    );
    // PMS routing-origin resolution happens inside the per-Holding isolation.
    assert!(
        jobs.contains("async()=>{const holdingOrigins="),
        "PMS origins must resolve inside the named Holding isolation"
    );
    // A failed attachment-service load warns by name and ends that pulse
    // instead of escaping as an unnamed iteration failure.
    assert!(
        jobs.contains("event:'attachment_import_failed'"),
        "attachment import must warn by name"
    );
    // Every launcher pulse reports the failure code, never a bare event.
    for event in [
        "legal_iteration_failed",
        "attachment_iteration_failed",
        "expense_ai_iteration_failed",
        "jobs_heartbeat_failed",
    ] {
        assert!(
            launcher.contains(&format!("event:'{event}',code:")),
            "{event} pulse must report the failure code"
        );
        assert!(
            !launcher.contains(&format!("{{\"event\":\"{event}\"}}")),
            "{event} pulse must not swallow the failure code"
        );
    }
}
