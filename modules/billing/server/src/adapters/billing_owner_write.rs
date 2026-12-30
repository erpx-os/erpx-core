//! Authoritative SQL for every native Billing owner write kind.
//!
//! The SQL and its exact positional argument order live here, in the Billing
//! owner crate. A transport calls [`billing_owner_statement`] with a typed kind
//! and caller-supplied values; the caller executes the returned statement in
//! its own serializable unit together with receipt/audit/outbox effects.
//! No TypeScript SQL copy and no fallback writer remain for a retired kind.

use crate::domain::billing_owner_write::*;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};

pub use crate::domain::billing_owner_write::{BillingOwnerStatement, BillingOwnerWriteInput};

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "BILLING_OWNER_WRITE_INVALID",
        "Review the Billing owner write request.",
    )
}

// r37: the two retired Commercial owner-read subqueries for these reads are
// now authored by this owner, byte-for-byte, so the consumer composes no SQL.
// The caller still executes these on its own serializable PoolClient, so the
// snapshot `FOR UPDATE` and the advisory locks stay in the caller's unit.
const TARGET_SNAPSHOT_LOCK_SQL: &str = r####"SELECT snapshot_id FROM (SELECT "holding_id","month","snapshot_id","refreshed_at","source_count","ai_coverage","storage_coverage","unreconciled_originals","seat_coverage","seat_source_count","active_seat_count","active_seat_observed_at" FROM billing_usage_snapshots) billing_usage_snapshots WHERE holding_id=$1 AND month=$2 FOR UPDATE"####;
const ADVISORY_XACT_LOCK_SQL: &str = r####"SELECT pg_advisory_xact_lock(hashtextextended($1,0))"####;
const ADVISORY_UNLOCK_SQL: &str = r####"SELECT pg_advisory_unlock(hashtextextended($1,0))"####;
const INCREMENT_ACCOUNT_VERSION_CAS_SQL: &str = r####"UPDATE billing_accounts SET version=version+1 WHERE holding_id=$1 AND version=$2 RETURNING version"####;

/// Return the authoritative SQL for an allow-listed owner write kind.
fn sql(kind: &str) -> Option<&'static str> {
    Some(match kind {
        BETA_RETAIN_CUSTOMER => r####"UPDATE beta_billing SET customer_id=?,updated_at=? WHERE holding_id=? AND customer_id IS NULL"####,
        BETA_ENQUEUE_EVENT => r####"INSERT INTO stripe_inbox(id,event_type,created_at,payload_json) VALUES(?,?,?,?) ON CONFLICT DO NOTHING"####,
        BETA_IGNORE_EVENT => r####"UPDATE stripe_inbox SET state='ignored',applied_at=? WHERE id=?"####,
        BETA_APPLY_SUBSCRIPTION => r####"UPDATE beta_billing SET subscription_id=?,status=?,current_period_end=?,last_event_at=?,updated_at=? WHERE holding_id=? AND last_event_at<=?"####,
        BETA_APPLY_EVENT => r####"UPDATE stripe_inbox SET state='applied',applied_at=? WHERE id=?"####,
        BETA_PREPARE_BILLING => r####"INSERT INTO beta_billing(holding_id,updated_at) VALUES(?,?) ON CONFLICT DO NOTHING"####,
        BETA_MANAGEMENT_BILLING_STATUS => r####"SELECT status FROM beta_billing WHERE holding_id=?"####,
        BETA_CUSTOMER => r####"SELECT customer_id FROM beta_billing WHERE holding_id=?"####,
        BETA_INBOX_STATE => r####"SELECT state FROM stripe_inbox WHERE id=?"####,
        BETA_LEGACY_CUSTOMER => r####"SELECT holding_id FROM beta_billing WHERE customer_id=?"####,
        APPROVED_RATED_PERIOD => r####"SELECT 1 FROM billing_target_rated_periods WHERE holding_id=$1 AND month=$2 AND state='approved'"####,
        ACTIVE_TARGET_ENROLLMENT => r####"SELECT * FROM billing_enrollments WHERE holding_id=$1 AND plan_id='platform_usage' AND ended_at IS NULL"####,
        SELECTED_TARGET_PRICE => r####"SELECT * FROM billing_target_prices WHERE id=$1 AND effective_month<=$2"####,
        TARGET_STATEMENTS => r####"SELECT * FROM billing_target_statements WHERE holding_id=$1 AND month=$2"####,
        APP_FINANCE_PROJECTION => r####"SELECT invoice_satang,receivable_satang,received_satang,reversed_satang,credited_satang,stripe_status,synced_at FROM billing_test_finance_projection WHERE billing_invoice_id=$1 AND customer_holding_id=$2"####,
        RECONCILIATION_RUN => r####"INSERT INTO billing_evidence_reconciliation_runs(id,mode,upload_frozen,checksums_verified,scanner_engine,scanner_definition_at,ready,report_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"####,
        MIRROR_INVOICE_STATE => r####"UPDATE billing_invoices SET status=$2,hosted_url=$3,pdf_url=$4,due_at=$5,payment_state=$6,updated_at=$7 WHERE id=$1"####,
        RELEASE_VOIDED_COSTS => r####"UPDATE billing_costs SET invoice_id=NULL WHERE invoice_id=$1"####,
        MARK_VOIDED_PERIOD_INCOMPLETE => r####"UPDATE billing_periods SET costs_complete=FALSE WHERE id=$1"####,
        RETAIN_TEST_FINANCE_PROJECTION => r####"INSERT INTO billing_test_finance_projection
      (billing_invoice_id,stripe_invoice_id,customer_holding_id,company_id,invoice_satang,
       receivable_satang,received_satang,reversed_satang,credited_satang,stripe_status,synced_at)
      VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
      ON CONFLICT(billing_invoice_id) DO UPDATE SET
        receivable_satang=EXCLUDED.receivable_satang,
        received_satang=EXCLUDED.received_satang,
        reversed_satang=EXCLUDED.reversed_satang,
        credited_satang=EXCLUDED.credited_satang,
        stripe_status=EXCLUDED.stripe_status,synced_at=EXCLUDED.synced_at"####,
        RETAIN_JOB_PROGRESS => r####"UPDATE billing_jobs SET progress_json=$2 WHERE id=$1"####,
        RETAIN_STRIPE_INVOICE => r####"UPDATE billing_invoices SET stripe_id=$2,status='draft' WHERE id=$1"####,
        RETAIN_INVOICE_MODE => r####"UPDATE billing_invoices SET payment_mode=$2 WHERE id=$1"####,
        COMPLETE_JOB => r####"UPDATE billing_jobs SET state='done',last_error=NULL WHERE id=$1"####,
        RETAIN_CURRENT_CARD => r####"UPDATE billing_accounts SET card_json=$2 WHERE holding_id=$1"####,
        RESCHEDULE_JOB => r####"UPDATE billing_jobs SET attempts=attempts+1,state=$2,next_at=$3,last_error=$4 WHERE id=$1"####,
        RETAIN_SETUP_STATE => r####"UPDATE billing_accounts SET setup_state=$2 WHERE holding_id=$1"####,
        RETAIN_SETUP_CARD => r####"UPDATE billing_accounts SET card_json=$2 WHERE holding_id=$1"####,
        APPLY_STRIPE_EVENT => r####"UPDATE stripe_inbox SET state='applied',applied_at=$2,last_error=NULL WHERE id=$1"####,
        RESCHEDULE_STRIPE_EVENT => r####"UPDATE stripe_inbox SET attempts=attempts+1,next_at=$2,last_error=$3 WHERE id=$1"####,
        JOBS_RETRY_LEGACY_EVENT => r####"UPDATE stripe_inbox SET attempts=attempts+1,next_at=?,last_error=? WHERE id=?"####,
        RECORD_RATING_RUN => r####"INSERT INTO billing_target_rating_runs
     (id,holding_id,month,price_id,meter_snapshot_id,state,missing_json,
      lines_json,total_satang,actor,reason,created_at)
     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)"####,
        RETAIN_RATED_PERIOD => r####"INSERT INTO billing_target_rated_periods
     (holding_id,month,price_id,assignment_month,mode,meter_snapshot_id,
      service_start,service_end,state,missing_json,lines_json,total_satang,rated_at)
     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
     ON CONFLICT(holding_id,month) DO UPDATE SET
       price_id=excluded.price_id, assignment_month=excluded.assignment_month,
       mode=excluded.mode, meter_snapshot_id=excluded.meter_snapshot_id,
       service_start=excluded.service_start, service_end=excluded.service_end,
       state=excluded.state, missing_json=excluded.missing_json,
       lines_json=excluded.lines_json, total_satang=excluded.total_satang,
       rated_at=excluded.rated_at
     WHERE billing_target_rated_periods.state<>'approved'"####,
        RECORD_SCHEDULED_CHANGE => r####"INSERT INTO billing_audit VALUES($1,$2,$3,$4,$5,$6,$7)"####,
        END_ENROLLMENT => r####"UPDATE billing_enrollments SET ended_at=effective_at,pending_end=FALSE,effective_at=NULL WHERE id=$1"####,
        ACTIVATE_PENDING_PLAN => r####"UPDATE billing_enrollments SET plan_id=$2,pending_plan=NULL,effective_at=NULL WHERE id=$1"####,
        CREATE_BILLING_PERIOD => r####"INSERT INTO billing_periods(id,holding_id,enrollment_id,month,start_at,end_at,plan_id,plan_revision,support_satang) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING"####,
        CLOSE_ELAPSED_PERIODS => r####"UPDATE billing_periods SET closed_at=$2 WHERE holding_id=$1 AND end_at<=$2 AND closed_at IS NULL"####,
        ENSURE_ACCOUNT => r####"INSERT INTO billing_accounts(holding_id,customer_id,created_at) SELECT $1,(SELECT customer_id FROM beta_billing WHERE holding_id=$1),$2 ON CONFLICT DO NOTHING"####,
        RETAIN_CUSTOMER => r####"UPDATE billing_accounts SET customer_id=$2 WHERE holding_id=$1"####,
        ENROLL => r####"INSERT INTO billing_enrollments(id,holding_id,plan_id,started_at) VALUES($1,$2,$3,$4)"####,
        RETAIN_CONSENTED_CARD => r####"UPDATE billing_accounts SET card_json=$2,consent_at=$3,consent_actor=$4 WHERE holding_id=$1"####,
        QUEUE_MANUAL_INVOICE => r####"INSERT INTO billing_jobs(id,holding_id,invoice_id,kind,next_at,created_at) VALUES($1,$2,$3,'manual',$4,$4) ON CONFLICT DO NOTHING"####,
        WITHDRAW_CONSENT => r####"UPDATE billing_accounts SET consent_at=NULL,consent_actor=NULL WHERE holding_id=$1"####,
        SET_PAYMENT_MODE => r####"UPDATE billing_accounts SET payment_mode=$2 WHERE holding_id=$1"####,
        ENROLL_TARGET => r####"INSERT INTO billing_enrollments(id,holding_id,plan_id,started_at) VALUES($1,$2,'platform_usage',$3)"####,
        INSERT_TARGET_INVOICE => r####"INSERT INTO billing_invoices
           (id,holding_id,period_id,kind,total_satang,lines_json,payment_mode,created_at,
            approved_by,original_invoice_id,updated_at,rating_model)
           VALUES($1,$2,$3,'main',$4,$5,$6,$7,$8,NULL,$7,'target')"####,
        APPROVE_TARGET_RATING => r####"UPDATE billing_target_rated_periods SET state='approved', approved_by=$3,
           approved_at=$4,approval_reason=$5,invoice_id=$6
           WHERE holding_id=$1 AND month=$2 AND state='ready'"####,
        QUEUE_TARGET_ISSUE => r####"INSERT INTO billing_jobs(id,holding_id,invoice_id,kind,next_at,created_at) VALUES($1,$2,$3,'issue',$4,$4)"####,
        INCREMENT_ACCOUNT_VERSION => r####"UPDATE billing_accounts SET version=version+1 WHERE holding_id=$1"####,
        RECORD_COMMAND_AUDIT => r####"INSERT INTO billing_audit VALUES($1,$2,$3,$4,$5,$6,$7)"####,
        RECORD_COMMAND_RECEIPT => r####"INSERT INTO billing_receipts VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING"####,
        BILLING_RD_TARGET_SNAPSHOT_LOCK => TARGET_SNAPSHOT_LOCK_SQL,
        BILLING_RD_ADVISORY_XACT_LOCK => ADVISORY_XACT_LOCK_SQL,
        BILLING_RD_ADVISORY_UNLOCK => ADVISORY_UNLOCK_SQL,
        BILLING_RD_TX_BEGIN => r####"BEGIN"####,
        BILLING_RD_TX_COMMIT => r####"COMMIT"####,
        BILLING_RD_TX_ROLLBACK => r####"ROLLBACK"####,
        BILLING_RD_ACTIVE_ENROLLMENT_LOCK => r####"SELECT * FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL FOR UPDATE"####,
        BILLING_RD_LOCKED_ACCOUNT => r####"SELECT * FROM billing_accounts WHERE holding_id=$1 FOR UPDATE"####,
        BILLING_RD_RECEIPT => r####"SELECT * FROM billing_receipts WHERE id=$1"####,
        BILLING_RD_LATEST_ENROLLMENT_PERIOD => r####"SELECT * FROM billing_periods WHERE enrollment_id=$1 ORDER BY month DESC LIMIT 1"####,
        BILLING_RD_EFFECTIVE_PLAN => r####"SELECT * FROM billing_plans WHERE id=$1 AND effective_month<=$2 ORDER BY revision DESC LIMIT 1"####,
        BILLING_RD_ACTIVE_ENROLLMENT => r####"SELECT * FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL"####,
        BILLING_RD_AUTOMATIC_OPEN_INVOICES => r####"SELECT * FROM billing_invoices WHERE holding_id=$1 AND status='open' AND payment_mode='auto'"####,
        BILLING_RD_TARGET_ROLLOUT_ELIGIBLE => r####"SELECT 1 FROM billing_target_sandbox_holdings WHERE holding_id=$1
     UNION ALL SELECT 1 FROM billing_target_rollout_approvals
     WHERE holding_id=$1 AND effective_month<=$2 LIMIT 1"####,
        BILLING_RD_LEGACY_ENROLLMENT_OVERLAP => r####"SELECT 1 FROM billing_enrollments WHERE holding_id=$1 AND plan_id<>'platform_usage'
     AND started_at<$3 AND COALESCE(ended_at,effective_at,9223372036854775807)>$2"####,
        BILLING_RD_MONTH_INVOICE_EXISTS => r####"SELECT 1 FROM billing_invoices i JOIN billing_periods p ON p.id=i.period_id
     WHERE i.holding_id=$1 AND p.month=$2 AND i.status<>'void'"####,
        BILLING_RD_TARGET_PERIOD => r####"SELECT * FROM billing_periods WHERE enrollment_id=$1 AND month=$2"####,
        BILLING_RD_TARGET_OPERATING_COSTS => r####"SELECT o.category,o.amount_satang,e.source_state
      FROM billing_target_operating_costs o
      JOIN billing_evidence e ON e.id=o.evidence_id
      WHERE o.holding_id=$1 AND o.month=$2"####,
        BILLING_RD_TARGET_ASSIGNMENT => r####"SELECT * FROM billing_target_assignments WHERE holding_id=$1
     AND effective_month<=$2 ORDER BY effective_month DESC LIMIT 1"####,
        BILLING_RD_TARGET_APPROVED_RATING => r####"SELECT * FROM billing_target_rated_periods WHERE holding_id=$1 AND month=$2 AND state='approved'"####,
        BILLING_RD_TARGET_APPROVED_INVOICE => r####"SELECT id,total_satang,status,stripe_id FROM billing_invoices WHERE id=$1"####,
        BILLING_RD_TARGET_PAYMENT_CONSENT => r####"SELECT payment_mode,consent_at,card_json FROM billing_accounts WHERE holding_id=$1"####,
        BILLING_RD_TARGET_PROVIDER_COSTS => r####"SELECT * FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2"####,
        BILLING_RD_TARGET_APPROVED_EXTRAS => r####"SELECT id,kind,description,amount_satang,evidence_id FROM billing_target_extras WHERE holding_id=$1 AND month=$2 ORDER BY approved_at,id"####,
        BILLING_RD_USAGE_SNAPSHOT_IDENTITY => r####"SELECT snapshot_id,refreshed_at,source_count,ai_coverage,storage_coverage,
      unreconciled_originals,seat_coverage,seat_source_count FROM (SELECT "holding_id","month","snapshot_id","refreshed_at","source_count","ai_coverage","storage_coverage","unreconciled_originals","seat_coverage","seat_source_count","active_seat_count","active_seat_observed_at" FROM billing_usage_snapshots) billing_usage_snapshots WHERE holding_id=$1 AND month=$2"####,
        BILLING_RD_USAGE_SNAPSHOT_SEATS => r####"SELECT active_seat_count,active_seat_observed_at FROM (SELECT "holding_id","month","snapshot_id","refreshed_at","source_count","ai_coverage","storage_coverage","unreconciled_originals","seat_coverage","seat_source_count","active_seat_count","active_seat_observed_at" FROM billing_usage_snapshots) billing_usage_snapshots WHERE holding_id=$1 AND month=$2"####,
        BILLING_RD_USAGE_MEASURED_METERS => r####"SELECT source_key,meter_kind,company_id,branch_id,funding_source,quantity,
      input_tokens,output_tokens,request_status,gateway_status,provider,model,units_json,
      cost_status,verified_cost_satang,cost_evidence_key,cost_reconciled_at,
      active_from,active_until,active_at_period_end,snapshot_id,
      byte_milliseconds::text AS byte_milliseconds
     FROM (SELECT "holding_id","month","source_key","company_id","company_name","branch_id","branch_name","meter_kind","funding_source","pricing_status","quantity","input_tokens","output_tokens","average_daily_bytes","active_at_period_end","snapshot_id","request_status","gateway_status","provider","model","units_json","cost_status","verified_cost_satang","cost_evidence_key","cost_reconciled_at","active_from","active_until","byte_milliseconds" FROM billing_usage_meters) billing_usage_meters WHERE holding_id=$1 AND month=$2 ORDER BY source_key"####,
        BILLING_RD_USAGE_MEASURED_SEAT_INTERVALS => r####"SELECT intervals_json,snapshot_id FROM (SELECT "holding_id","month","user_key","intervals_json","snapshot_id" FROM billing_seat_usage) billing_seat_usage
     WHERE holding_id=$1 AND month=$2"####,
        BILLING_RD_USAGE_RATING_SNAPSHOT => r####"SELECT * FROM (SELECT "holding_id","month","snapshot_id","refreshed_at","source_count","ai_coverage","storage_coverage","unreconciled_originals","seat_coverage","seat_source_count","active_seat_count","active_seat_observed_at" FROM billing_usage_snapshots) billing_usage_snapshots WHERE holding_id=$1 AND month=$2"####,
        BILLING_RD_USAGE_RATING_METERS => r####"SELECT source_key,meter_kind,company_id,branch_id,funding_source,quantity,
      input_tokens,output_tokens,request_status,gateway_status,provider,model,units_json,
      cost_status,verified_cost_satang,cost_evidence_key,cost_reconciled_at,
      active_from,active_until
     FROM (SELECT "holding_id","month","source_key","company_id","company_name","branch_id","branch_name","meter_kind","funding_source","pricing_status","quantity","input_tokens","output_tokens","average_daily_bytes","active_at_period_end","snapshot_id","request_status","gateway_status","provider","model","units_json","cost_status","verified_cost_satang","cost_evidence_key","cost_reconciled_at","active_from","active_until","byte_milliseconds" FROM billing_usage_meters) billing_usage_meters WHERE holding_id=$1 AND month=$2 ORDER BY source_key"####,
        BILLING_RD_USAGE_RATING_SEAT_INTERVALS => r####"SELECT user_key,intervals_json,snapshot_id FROM (SELECT "holding_id","month","user_key","intervals_json","snapshot_id" FROM billing_seat_usage) billing_seat_usage WHERE holding_id=$1 AND month=$2 ORDER BY user_key"####,
        BILLING_RD_INVOICE_BY_ID => r####"SELECT * FROM billing_invoices WHERE id=$1"####,
        BILLING_RD_ACCOUNT => r####"SELECT * FROM billing_accounts WHERE holding_id=$1"####,
        BILLING_RD_ACCOUNT_CUSTOMER => r####"SELECT customer_id FROM billing_accounts WHERE holding_id=$1"####,
        BILLING_RD_PENDING_JOBS => r####"SELECT * FROM billing_jobs WHERE holding_id=$1 AND state='pending' AND next_at<=$2 ORDER BY created_at,id LIMIT 10"####,
        BILLING_RD_PENDING_EVENTS => r####"SELECT * FROM stripe_inbox WHERE state='pending' AND next_at<=$1 AND payload_json::jsonb #>> '{data,object,customer}'=(SELECT customer_id FROM billing_accounts WHERE holding_id=$2) ORDER BY created_at,id LIMIT 50"####,
        BILLING_RD_EVENT_INVOICES => r####"SELECT id FROM billing_invoices WHERE holding_id=$1 AND stripe_id=$2"####,
        BILLING_RD_STALE_INVOICES => r####"SELECT id FROM billing_invoices WHERE holding_id=$1 AND status IN ('open','draft') AND stripe_id IS NOT NULL AND updated_at<$2 LIMIT 10"####,
        BILLING_RD_ACCOUNT_HOLDINGS => r####"SELECT holding_id FROM billing_accounts"####,
        BILLING_RD_PLATFORM_ACCOUNTS => r####"SELECT h.holding_id,h.slug,h.display_name,a.version,a.payment_mode FROM holding_bindings h LEFT JOIN (SELECT "holding_id","version","payment_mode" FROM billing_accounts) a ON a.holding_id=h.holding_id WHERE h.holding_id <> 'h003' ORDER BY h.display_name"####,
        BILLING_RD_LEGACY_EVENTS => r####"SELECT * FROM stripe_inbox WHERE state='pending' AND next_at<=$1 AND NOT EXISTS(SELECT 1 FROM billing_accounts a WHERE a.customer_id=stripe_inbox.payload_json::jsonb #>> '{data,object,customer}') LIMIT 20"####,
        BILLING_RD_ADVISORY_TRY_LOCK => r####"SELECT pg_try_advisory_lock(hashtextextended($1,0)) AS locked"####,
        BILLING_RD_EVIDENCE_READINESS_COUNTS => r####"SELECT count(*) FILTER (WHERE source_state IN ('legacy_unscanned','quarantined','scanning','scan_error'))::bigint pending,count(*) FILTER (WHERE source_state='malware_rejected')::bigint sealed_malware FROM billing_evidence"####,
        BILLING_RD_EVIDENCE_LATEST_FINAL_RECONCILIATION => r####"SELECT ready,created_at FROM billing_evidence_reconciliation_runs WHERE mode='final' AND upload_frozen=true AND checksums_verified=true ORDER BY created_at DESC,id DESC LIMIT 1"####,
        BILLING_RD_EVIDENCE_SOURCES => r####"SELECT id,holding_id,object_key,size,sha256,source_state FROM billing_evidence ORDER BY id"####,
        BILLING_RD_EVIDENCE_SOURCES_PAGE => r####"SELECT id,holding_id,object_key,size,sha256,source_state FROM billing_evidence WHERE ($1::text IS NULL OR id>$1) ORDER BY id LIMIT 500"####,
        BILLING_RD_EVIDENCE_SOURCES_SNAPSHOT => r####"SELECT count(*)::bigint AS source_count,COALESCE(md5(string_agg(md5(concat_ws(chr(31),id,holding_id,object_key,size::text,sha256,source_state)),'' ORDER BY id)),'') AS digest FROM billing_evidence"####,
        BILLING_RD_EVIDENCE_SOURCE_LEDGER => r####"SELECT bytes FROM billing_evidence_storage_ledger WHERE evidence_id=$1 AND holding_id=$2 AND object_key=$3 AND state='stored'"####,
        BILLING_RD_EVIDENCE_STORED_TOTALS => r####"SELECT COALESCE(sum(bytes),0)::bigint stored_bytes,(SELECT count(*)::bigint FROM (SELECT object_key FROM billing_evidence_storage_ledger WHERE state='stored' GROUP BY object_key HAVING count(*)>1) duplicate_objects) AS duplicate_objects FROM billing_evidence_storage_ledger WHERE state='stored'"####,
        BILLING_RD_EVIDENCE_PENDING_SCANS => r####"SELECT count(*) FILTER (WHERE source_state IN ('legacy_unscanned','quarantined','scanning','scan_error'))::bigint pending FROM billing_evidence"####,
        BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_STATUS => r####"WITH subscriptions AS (
        SELECT e.id,COALESCE(p.name,e.plan_id) plan,CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status
        FROM billing_enrollments e
        LEFT JOIN LATERAL (SELECT name FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1) p ON TRUE
        WHERE e.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL
          AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)
        UNION ALL
        SELECT b.holding_id id,'Legacy subscription' plan,b.status
        FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')
          AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)
      ) SELECT status label,count(*)::text value FROM subscriptions GROUP BY 1 ORDER BY 1"####,
        BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_PLAN => r####"WITH subscriptions AS (
        SELECT e.id,COALESCE(p.name,e.plan_id) plan,CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status
        FROM billing_enrollments e
        LEFT JOIN LATERAL (SELECT name FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1) p ON TRUE
        WHERE e.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL
          AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)
        UNION ALL
        SELECT b.holding_id id,'Legacy subscription' plan,b.status
        FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')
          AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)
      ) SELECT plan label,count(*)::text value FROM subscriptions GROUP BY 1 ORDER BY 1"####,
        BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_DEFAULT => r####"WITH subscriptions AS (
        SELECT e.id,COALESCE(p.name,e.plan_id) plan,CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status
        FROM billing_enrollments e
        LEFT JOIN LATERAL (SELECT name FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1) p ON TRUE
        WHERE e.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL
          AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)
        UNION ALL
        SELECT b.holding_id id,'Legacy subscription' plan,b.status
        FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')
          AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)
      ) SELECT 'Active subscriptions' label,count(*)::text value FROM subscriptions GROUP BY 1 ORDER BY 1"####,
        BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_MONTH => r####"SELECT to_char(to_timestamp(i.due_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM billing_invoices i
      WHERE i.holding_id=? AND i.status IN ('open','uncollectible') AND i.due_at>=? AND i.due_at<? AND i.due_at<?
      GROUP BY 1 ORDER BY 1"####,
        BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_STATUS => r####"SELECT i.status label,count(*)::text value FROM billing_invoices i
      WHERE i.holding_id=? AND i.status IN ('open','uncollectible') AND i.due_at>=? AND i.due_at<? AND i.due_at<?
      GROUP BY 1 ORDER BY 1"####,
        BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_DEFAULT => r####"SELECT 'Overdue subscription invoices' label,count(*)::text value FROM billing_invoices i
      WHERE i.holding_id=? AND i.status IN ('open','uncollectible') AND i.due_at>=? AND i.due_at<? AND i.due_at<?
      GROUP BY 1 ORDER BY 1"####,
        BILLING_RD_PAID_TARGET_INVOICES => r####"SELECT i.id FROM billing_invoices i
         LEFT JOIN billing_test_finance_projection f ON f.billing_invoice_id=i.id
         WHERE i.holding_id=$1 AND i.rating_model='target' AND i.status='paid'
           AND (f.synced_at IS NULL OR f.synced_at<$2)
         ORDER BY i.updated_at DESC LIMIT 10"####,
        _ => return None,
    })
}

/// Count `?` or the highest `$N` placeholder. Owner SQL is fixed-shape, so
/// the caller value count must match exactly before a statement is returned.
fn placeholder_count(sql: &str) -> usize {
    let mut max = 0usize;
    let bytes = sql.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let mut j = i + 1;
            let mut n = 0usize;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                n = n * 10 + (bytes[j] - b'0') as usize;
                j += 1;
            }
            if j > i + 1 && n > max { max = n; }
            i = j;
        } else { i += 1; }
    }
    if max > 0 { max } else { sql.matches('?').count() }
}

fn literal_free(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\'' {
            out.push(character);
            continue;
        }
        out.push('\'');
        while let Some(next) = chars.next() {
            if next != '\'' {
                out.push(' ');
                continue;
            }
            if chars.peek() == Some(&'\'') {
                chars.next();
                out.push_str("  ");
                continue;
            }
            out.push('\'');
            break;
        }
    }
    out
}

fn placeholder_index(sql: &str, at: usize) -> Option<usize> {
    let bytes = sql.as_bytes();
    match bytes.get(at) {
        Some(b'$') => {
            let mut number = 0usize;
            let mut cursor = at + 1;
            while let Some(digit) = bytes.get(cursor).filter(|byte| byte.is_ascii_digit()) {
                number = number * 10 + (*digit - b'0') as usize;
                cursor += 1;
            }
            if cursor > at + 1 && number > 0 {
                Some(number - 1)
            } else {
                None
            }
        }
        Some(b'?') => Some(sql[..at].bytes().filter(|byte| *byte == b'?').count()),
        _ => None,
    }
}

fn holding_value_indexes(kind: &str, raw_sql: &str) -> Vec<usize> {
    if matches!(kind, RECORD_COMMAND_AUDIT | RECORD_SCHEDULED_CHANGE) {
        return vec![1];
    }
    let sql = literal_free(raw_sql);
    let bytes = sql.as_bytes();
    let mut indexes = Vec::new();
    let mut search = 0usize;
    while let Some(found) = sql[search..].find("holding_id") {
        let after = search + found + "holding_id".len();
        let mut cursor = after;
        while bytes.get(cursor).is_some_and(|byte| byte.is_ascii_whitespace()) {
            cursor += 1;
        }
        if bytes.get(cursor) == Some(&b'=') {
            let mut at = cursor + 1;
            while bytes.get(at).is_some_and(|byte| byte.is_ascii_whitespace()) {
                at += 1;
            }
            if let Some(index) = placeholder_index(&sql, at) {
                indexes.push(index);
            }
        }
        search = after;
    }
    if let Some(insert_at) = sql.find("INSERT INTO") {
        let tail = &sql[insert_at..];
        if let (Some(open_rel), Some(values_rel)) = (tail.find('('), tail.find("VALUES"))
            && values_rel > open_rel
        {
            let open = insert_at + open_rel;
            if let Some(close_rel) = sql[open..].find(')') {
                let close = open + close_rel;
                let columns: Vec<&str> = sql[open + 1..close]
                    .split(',')
                    .map(|column| column.trim().trim_matches('"'))
                    .collect();
                let values_at = insert_at + values_rel + "VALUES".len();
                if let Some(vopen_rel) = sql[values_at..].find('(') {
                    let vopen = values_at + vopen_rel;
                    if let Some(vclose_rel) = sql[vopen..].find(')') {
                        let vclose = vopen + vclose_rel;
                        let mut token_starts = Vec::new();
                        let mut cursor = vopen + 1;
                        for token in sql[vopen + 1..vclose].split(',') {
                            let trimmed = token.trim();
                            let start = sql[cursor..vclose]
                                .find(trimmed)
                                .map(|rel| cursor + rel)
                                .unwrap_or(cursor);
                            token_starts.push(start);
                            cursor = start + trimmed.len();
                        }
                        for (position, column) in columns.iter().enumerate() {
                            if (*column == "holding_id" || *column == "customer_holding_id")
                                && let Some(start) = token_starts.get(position)
                                && let Some(index) = placeholder_index(&sql, *start)
                            {
                                indexes.push(index);
                            }
                        }
                    }
                }
            }
        }
    }
    indexes.sort_unstable();
    indexes.dedup();
    indexes
}

/// Build the owner statement. The kind is allow-listed in the domain, the SQL
/// is selected here, and only positional argument values come from the
/// transport - never statement text. The caller owns execution and effects.
pub fn billing_owner_statement(
    holding: &HoldingId,
    input: &BillingOwnerWriteInput,
) -> Result<BillingOwnerStatement, BusinessError> {
    let kind = OwnerWriteKind::parse(&input.kind)?;
    if holding.as_str().is_empty()
        || input.now <= 0
        || input.values.len() > 64
    {
        return Err(invalid());
    }
    let legacy = sql(kind.as_str()).ok_or_else(invalid)?;
    let statement = if kind.as_str() == INCREMENT_ACCOUNT_VERSION && input.values.len() == 2 {
        match input.values[1].as_i64() {
            Some(version) if version >= 0 => INCREMENT_ACCOUNT_VERSION_CAS_SQL,
            _ => return Err(invalid()),
        }
    } else {
        legacy
    };
    let expected = placeholder_count(statement);
    if input.values.len() != expected
        || (expected == 0 && !FIXED_STATEMENT_KINDS.contains(&kind.as_str()))
    {
        return Err(invalid());
    }
    for index in holding_value_indexes(kind.as_str(), statement) {
        if input.values[index].as_str() != Some(holding.as_str()) {
            return Err(invalid());
        }
    }
    Ok(BillingOwnerStatement {
        sql: statement.to_owned(),
        values: input.values.clone(),
    })
}

pub struct BillingOwnerStatementBuilder;

impl crate::application::billing_owner_write::BillingOwnerStatementPort
    for BillingOwnerStatementBuilder
{
    fn statement(
        &self,
        holding: &HoldingId,
        input: &BillingOwnerWriteInput,
    ) -> Result<BillingOwnerStatement, BusinessError> {
        billing_owner_statement(holding, input)
    }
}

pub fn build_owner_write(
    holding: &HoldingId,
    command: &BillingOwnerWriteInput,
) -> Result<BillingOwnerStatement, BusinessError> {
    crate::application::billing_owner_write::build_owner_write_with(
        &BillingOwnerStatementBuilder,
        holding,
        command,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_owner_sql_with_matching_placeholder_shape() {
        for kind in OWNER_WRITE_KINDS {
            let statement = sql(kind).unwrap_or_else(|| panic!("missing owner SQL: {kind}"));
            if FIXED_STATEMENT_KINDS.contains(kind) {
                assert_eq!(placeholder_count(statement), 0, "fixed statement must not bind: {kind}");
            } else {
                assert!(placeholder_count(statement) > 0, "write must be parameterized: {kind}");
            }
            assert!(OwnerWriteKind::parse(kind).is_ok());
        }
    }
    #[test]
    fn placeholder_counter_handles_question_and_dollar_forms() {
        assert_eq!(placeholder_count("UPDATE t SET a=?,b=? WHERE id=?"), 3);
        assert_eq!(placeholder_count("UPDATE t SET a=$2 WHERE id=$1"), 2);
    }
    #[test]
    fn retired_native_command_kinds_stay_rejected() {
        // Duplicates retired fail-closed when the native owner commands
        // (target provider/evidence, retry job, forecast read, native
        // evidence-scan drain) took over.
        let holding = HoldingId::new("h001").unwrap();
        for kind in [
            "available_evidence",
            "billing_rd_successful_platform_meter",
            "forecast_current_price",
            "forecast_future_price",
            "forecast_retained_storage_totals",
            "record_capacity_review",
            "record_operating_cost",
            "record_provider_cost",
            "record_provider_statement",
            "record_rollout_approval",
            "record_target_extra",
            "retry_job",
            "retry_legacy_event",
            "scan_claim",
            "scan_clean_attempt",
            "scan_clean_event",
            "scan_clean_evidence",
            "scan_error_attempt",
            "scan_error_event",
            "scan_error_evidence",
            "scan_infected_attempt",
            "scan_infected_event",
            "scan_infected_evidence",
            "scan_mark_scanning",
            "scan_retry_attempt",
            "scan_source",
            "assign_target_price",
            "billing_account_exists",
            "billing_rd_approved_rollout",
            "billing_rd_latest_plan_revision",
            "billing_rd_plan_revision_lock",
            "billing_rd_sandbox_holding",
            "current_target_price",
            "evidence_existing_read",
            "evidence_event_quarantined",
            "evidence_retain",
            "evidence_scan_attempt",
            "evidence_scoped_read",
            "evidence_storage_ledger",
            "forecast_usage_snapshot",
            "insert_plan_revision",
            "schedule_enrollment_change",
            "target_rollout_available_operating_costs",
            "target_rollout_capacity_review",
            "target_rollout_effective_price",
            "target_rollout_rated_shadow_period",
        ] {
            assert!(OwnerWriteKind::parse(kind).is_err(), "{kind}");
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(), values: vec![], now: 1,
            }).is_err(), "{kind}");
        }
    }
    #[test]
    fn statement_rejects_unknown_kind_and_wrong_value_count() {
        let holding = HoldingId::new("h001").unwrap();
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: "not_a_billing_write".into(), values: vec![serde_json::json!(1)], now: 1,
        }).is_err());
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: BETA_PREPARE_BILLING.into(), values: vec![serde_json::json!(1)], now: 1,
        }).is_err());
    }
    #[test]
    fn beta_management_billing_status_read_is_owner_authored_and_single_bound() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: BETA_MANAGEMENT_BILLING_STATUS.into(),
            values: vec![serde_json::json!("h001")],
            now: 1,
        })
        .expect("beta_management_billing_status is an allow-listed owner read kind");
        assert_eq!(statement.sql, "SELECT status FROM beta_billing WHERE holding_id=?");
        assert_eq!(statement.values, vec![serde_json::json!("h001")]);
        // The holding is the only bind; a missing bind cannot widen this read.
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: BETA_MANAGEMENT_BILLING_STATUS.into(),
            values: vec![],
            now: 1,
        })
        .is_err());
    }
    #[test]
    fn platform_accounts_read_is_owner_authored_fixed_statement() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: BILLING_RD_PLATFORM_ACCOUNTS.into(),
            values: vec![],
            now: 1,
        })
        .expect("billing_rd_platform_accounts is an allow-listed fixed owner read kind");
        assert_eq!(
            statement.sql,
            "SELECT h.holding_id,h.slug,h.display_name,a.version,a.payment_mode FROM holding_bindings h LEFT JOIN (SELECT \"holding_id\",\"version\",\"payment_mode\" FROM billing_accounts) a ON a.holding_id=h.holding_id WHERE h.holding_id <> 'h003' ORDER BY h.display_name"
        );
        assert!(statement.values.is_empty());
        // Fixed statement: any caller bind is rejected, never widened into SQL.
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: BILLING_RD_PLATFORM_ACCOUNTS.into(),
            values: vec![serde_json::json!("h001")],
            now: 1,
        })
        .is_err());
    }
    #[test]
    fn beta_webhook_reads_are_owner_authored_and_fully_bound() {
        let holding = HoldingId::new("h001").unwrap();
        for (kind, sql, value) in [
            (
                BETA_CUSTOMER,
                "SELECT customer_id FROM beta_billing WHERE holding_id=?",
                "h001",
            ),
            (
                BETA_INBOX_STATE,
                "SELECT state FROM stripe_inbox WHERE id=?",
                "evt-1",
            ),
            (
                BETA_LEGACY_CUSTOMER,
                "SELECT holding_id FROM beta_billing WHERE customer_id=?",
                "cus-1",
            ),
        ] {
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: vec![serde_json::json!(value)],
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is an allow-listed owner read kind"));
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.values, vec![serde_json::json!(value)]);
            // A missing witness bind cannot widen an owner read.
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: vec![],
                now: 1,
            })
            .is_err());
        }
    }
    #[test]
    fn approved_rated_period_read_is_owner_authored_and_fully_bound() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: APPROVED_RATED_PERIOD.into(),
            values: vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
            now: 1,
        })
        .expect("approved_rated_period is an allow-listed owner read kind");
        assert_eq!(
            statement.sql,
            "SELECT 1 FROM billing_target_rated_periods WHERE holding_id=$1 AND month=$2 AND state='approved'"
        );
        assert_eq!(
            statement.values,
            vec![serde_json::json!("h001"), serde_json::json!("2027-02")]
        );
        // A missing or widened bind cannot broaden an owner-local read.
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: APPROVED_RATED_PERIOD.into(),
            values: vec![serde_json::json!("h001")],
            now: 1,
        })
        .is_err());
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: APPROVED_RATED_PERIOD.into(),
            values: vec![serde_json::json!("h001"), serde_json::json!("2027-02"), serde_json::json!("extra")],
            now: 1,
        })
        .is_err());
    }
    #[test]
    fn active_target_enrollment_read_is_owner_authored_and_single_bound() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: ACTIVE_TARGET_ENROLLMENT.into(),
            values: vec![serde_json::json!("h001")],
            now: 1,
        })
        .expect("active_target_enrollment is an allow-listed owner read kind");
        assert_eq!(
            statement.sql,
            "SELECT * FROM billing_enrollments WHERE holding_id=$1 AND plan_id='platform_usage' AND ended_at IS NULL"
        );
        assert_eq!(statement.values, vec![serde_json::json!("h001")]);
        // The holding is the only bind and the plan/active predicates are
        // owner-authored; neither a missing nor a widened bind is accepted.
        for values in [vec![], vec![serde_json::json!("h001"), serde_json::json!("extra")]] {
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: ACTIVE_TARGET_ENROLLMENT.into(),
                values,
                now: 1,
            })
            .is_err());
        }
    }
    #[test]
    fn selected_target_price_reads_are_owner_authored_and_fully_bound() {
        let holding = HoldingId::new("h001").unwrap();
        {
            let (kind, sql, values, wrong) = (
                SELECTED_TARGET_PRICE,
                "SELECT * FROM billing_target_prices WHERE id=$1 AND effective_month<=$2",
                vec![serde_json::json!("price-1"), serde_json::json!("2027-02")],
                vec![serde_json::json!("price-1")],
            );
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: values.clone(),
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is an allow-listed owner read kind"));
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.values, values);
            // A missing or widened bind cannot broaden an owner-local price read.
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: vec![],
                now: 1,
            })
            .is_err());
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: wrong,
                now: 1,
            })
            .is_err());
        }
        assert_ne!(SELECTED_TARGET_PRICE, TARGET_STATEMENTS);
    }
    #[test]
    fn target_statements_read_is_owner_authored_and_fully_bound() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: TARGET_STATEMENTS.into(),
            values: vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
            now: 1,
        })
        .expect("target_statements is an allow-listed owner read kind");
        assert_eq!(
            statement.sql,
            "SELECT * FROM billing_target_statements WHERE holding_id=$1 AND month=$2"
        );
        assert_eq!(
            statement.values,
            vec![serde_json::json!("h001"), serde_json::json!("2027-02")]
        );
        // Both the holding and month must be bound; a partial bind cannot widen
        // an owner-local statements read.
        for values in [vec![serde_json::json!("h001")], vec![]] {
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: TARGET_STATEMENTS.into(),
                values,
                now: 1,
            })
            .is_err());
        }
    }
    #[test]
    fn app_finance_projection_read_is_owner_authored_and_holding_scoped() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: APP_FINANCE_PROJECTION.into(),
            values: vec![serde_json::json!("inv-1"), serde_json::json!("h001")],
            now: 1,
        })
        .expect("app_finance_projection is an allow-listed owner read kind");
        assert_eq!(
            statement.sql,
            "SELECT invoice_satang,receivable_satang,received_satang,reversed_satang,credited_satang,stripe_status,synced_at FROM billing_test_finance_projection WHERE billing_invoice_id=$1 AND customer_holding_id=$2"
        );
        assert_eq!(
            statement.values,
            vec![serde_json::json!("inv-1"), serde_json::json!("h001")]
        );
        // Both the invoice and its owning holding must be bound; a missing
        // scope or a single bind cannot widen this owner projection read.
        for values in [
            vec![serde_json::json!("inv-1")],
            vec![],
        ] {
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: APP_FINANCE_PROJECTION.into(),
                values,
                now: 1,
            })
            .is_err());
        }
    }
    #[test]
    fn fixed_transaction_kinds_are_owner_authored_and_unbound() {
        let holding = HoldingId::new("h001").unwrap();
        for (kind, sql) in [
            (BILLING_RD_TX_BEGIN, "BEGIN"),
            (BILLING_RD_TX_COMMIT, "COMMIT"),
            (BILLING_RD_TX_ROLLBACK, "ROLLBACK"),
        ] {
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: vec![],
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is a fixed owner statement"));
            assert_eq!(statement.sql, sql, "{kind}");
            assert!(statement.values.is_empty(), "{kind}");
            // A bind on a fixed statement cannot change its shape.
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: vec![serde_json::json!("extra")],
                now: 1,
            })
            .is_err());
        }
        // An unbound parameterized read stays rejected.
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: BILLING_RD_RECEIPT.into(),
            values: vec![],
            now: 1,
        })
        .is_err());
    }

    #[test]
    fn billing_read_family_kinds_are_owner_authored_and_fully_bound() {
        let holding = HoldingId::new("h001").unwrap();
        for (kind, sql, values, wrong) in [
            (
                BILLING_RD_ACTIVE_ENROLLMENT_LOCK,
                "SELECT * FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL FOR UPDATE",
                vec![serde_json::json!("h001")],
                vec![],
            ),
            (
                BILLING_RD_LOCKED_ACCOUNT,
                "SELECT * FROM billing_accounts WHERE holding_id=$1 FOR UPDATE",
                vec![serde_json::json!("h001")],
                vec![],
            ),
            (
                BILLING_RD_RECEIPT,
                "SELECT * FROM billing_receipts WHERE id=$1",
                vec![serde_json::json!("receipt-1")],
                vec![],
            ),
            (
                BILLING_RD_LATEST_ENROLLMENT_PERIOD,
                "SELECT * FROM billing_periods WHERE enrollment_id=$1 ORDER BY month DESC LIMIT 1",
                vec![serde_json::json!("enr-1")],
                vec![],
            ),
            (
                BILLING_RD_EFFECTIVE_PLAN,
                "SELECT * FROM billing_plans WHERE id=$1 AND effective_month<=$2 ORDER BY revision DESC LIMIT 1",
                vec![serde_json::json!("plan-1"), serde_json::json!("2027-02")],
                vec![serde_json::json!("plan-1")],
            ),
            (
                BILLING_RD_ACTIVE_ENROLLMENT,
                "SELECT * FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL",
                vec![serde_json::json!("h001")],
                vec![],
            ),
            (
                BILLING_RD_AUTOMATIC_OPEN_INVOICES,
                "SELECT * FROM billing_invoices WHERE holding_id=$1 AND status='open' AND payment_mode='auto'",
                vec![serde_json::json!("h001")],
                vec![],
            ),
            (
                BILLING_RD_TARGET_ROLLOUT_ELIGIBLE,
                "SELECT 1 FROM billing_target_sandbox_holdings WHERE holding_id=$1\n     UNION ALL SELECT 1 FROM billing_target_rollout_approvals\n     WHERE holding_id=$1 AND effective_month<=$2 LIMIT 1",
                vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
                vec![],
            ),
            (
                BILLING_RD_LEGACY_ENROLLMENT_OVERLAP,
                "SELECT 1 FROM billing_enrollments WHERE holding_id=$1 AND plan_id<>'platform_usage'\n     AND started_at<$3 AND COALESCE(ended_at,effective_at,9223372036854775807)>$2",
                vec![
                    serde_json::json!("h001"),
                    serde_json::json!("2027-02"),
                    serde_json::json!("2027-01"),
                ],
                vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
            ),
            (
                BILLING_RD_MONTH_INVOICE_EXISTS,
                "SELECT 1 FROM billing_invoices i JOIN billing_periods p ON p.id=i.period_id\n     WHERE i.holding_id=$1 AND p.month=$2 AND i.status<>'void'",
                vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
                vec![],
            ),
            (
                BILLING_RD_TARGET_PERIOD,
                "SELECT * FROM billing_periods WHERE enrollment_id=$1 AND month=$2",
                vec![serde_json::json!("enr-1"), serde_json::json!("2027-02")],
                vec![serde_json::json!("enr-1")],
            ),
        ] {
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: values.clone(),
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is an allow-listed owner read kind"));
            assert_eq!(statement.sql, sql, "{kind}");
            assert_eq!(statement.values, values, "{kind}");
            // A missing or widened bind cannot broaden an owner-local read.
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: wrong,
                now: 1,
            })
            .is_err(), "{kind} must reject a wrong bind count");
        }
    }
    #[test]
    fn target_and_job_read_tail_kinds_are_owner_authored_and_fully_bound() {
        let holding = HoldingId::new("h001").unwrap();
        for (kind, sql, values, wrong) in [
            (
                BILLING_RD_TARGET_OPERATING_COSTS,
                "SELECT o.category,o.amount_satang,e.source_state\n      FROM billing_target_operating_costs o\n      JOIN billing_evidence e ON e.id=o.evidence_id\n      WHERE o.holding_id=$1 AND o.month=$2",
                vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
                vec![serde_json::json!("h001")],
            ),
            (
                BILLING_RD_TARGET_ASSIGNMENT,
                "SELECT * FROM billing_target_assignments WHERE holding_id=$1\n     AND effective_month<=$2 ORDER BY effective_month DESC LIMIT 1",
                vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
                vec![serde_json::json!("h001")],
            ),
            (
                BILLING_RD_TARGET_APPROVED_RATING,
                "SELECT * FROM billing_target_rated_periods WHERE holding_id=$1 AND month=$2 AND state='approved'",
                vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
                vec![serde_json::json!("h001")],
            ),
            (
                BILLING_RD_TARGET_APPROVED_INVOICE,
                "SELECT id,total_satang,status,stripe_id FROM billing_invoices WHERE id=$1",
                vec![serde_json::json!("inv-1")],
                vec![serde_json::json!("inv-1"), serde_json::json!("extra")],
            ),
            (
                BILLING_RD_TARGET_PAYMENT_CONSENT,
                "SELECT payment_mode,consent_at,card_json FROM billing_accounts WHERE holding_id=$1",
                vec![serde_json::json!("h001")],
                vec![],
            ),
            (
                BILLING_RD_TARGET_PROVIDER_COSTS,
                "SELECT * FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2",
                vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
                vec![serde_json::json!("h001")],
            ),
            (
                BILLING_RD_TARGET_APPROVED_EXTRAS,
                "SELECT id,kind,description,amount_satang,evidence_id FROM billing_target_extras WHERE holding_id=$1 AND month=$2 ORDER BY approved_at,id",
                vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
                vec![serde_json::json!("h001")],
            ),
            (
                BILLING_RD_INVOICE_BY_ID,
                "SELECT * FROM billing_invoices WHERE id=$1",
                vec![serde_json::json!("inv-1")],
                vec![],
            ),
            (
                BILLING_RD_ACCOUNT,
                "SELECT * FROM billing_accounts WHERE holding_id=$1",
                vec![serde_json::json!("h001")],
                vec![],
            ),
            (
                BILLING_RD_ACCOUNT_CUSTOMER,
                "SELECT customer_id FROM billing_accounts WHERE holding_id=$1",
                vec![serde_json::json!("h001")],
                vec![],
            ),
            (
                BILLING_RD_PENDING_JOBS,
                "SELECT * FROM billing_jobs WHERE holding_id=$1 AND state='pending' AND next_at<=$2 ORDER BY created_at,id LIMIT 10",
                vec![serde_json::json!("h001"), serde_json::json!(1_764_326_400_000i64)],
                vec![serde_json::json!("h001")],
            ),
        ] {
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: values.clone(),
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is an allow-listed owner read kind"));
            assert_eq!(statement.sql, sql, "{kind}");
            assert_eq!(statement.values, values, "{kind}");
            // A missing or widened bind cannot broaden an owner-local read.
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: wrong,
                now: 1,
            })
            .is_err(), "{kind} must reject a wrong bind count");
        }
    }

    #[test]
    fn job_queue_and_event_read_tail_kinds_are_owner_authored_and_fully_bound() {
        let holding = HoldingId::new("h001").unwrap();
        for (kind, sql, values, wrong) in [
            (
                BILLING_RD_PENDING_EVENTS,
                r####"SELECT * FROM stripe_inbox WHERE state='pending' AND next_at<=$1 AND payload_json::jsonb #>> '{data,object,customer}'=(SELECT customer_id FROM billing_accounts WHERE holding_id=$2) ORDER BY created_at,id LIMIT 50"####,
                vec![serde_json::json!(1_764_326_400_000i64), serde_json::json!("h001")],
                vec![serde_json::json!(1_764_326_400_000i64)],
            ),
            (
                BILLING_RD_EVENT_INVOICES,
                "SELECT id FROM billing_invoices WHERE holding_id=$1 AND stripe_id=$2",
                vec![serde_json::json!("h001"), serde_json::json!("in_1")],
                vec![serde_json::json!("h001")],
            ),
            (
                BILLING_RD_STALE_INVOICES,
                "SELECT id FROM billing_invoices WHERE holding_id=$1 AND status IN ('open','draft') AND stripe_id IS NOT NULL AND updated_at<$2 LIMIT 10",
                vec![serde_json::json!("h001"), serde_json::json!(1_764_326_400_000i64)],
                vec![],
            ),
            (
                BILLING_RD_LEGACY_EVENTS,
                r####"SELECT * FROM stripe_inbox WHERE state='pending' AND next_at<=$1 AND NOT EXISTS(SELECT 1 FROM billing_accounts a WHERE a.customer_id=stripe_inbox.payload_json::jsonb #>> '{data,object,customer}') LIMIT 20"####,
                vec![serde_json::json!(1_764_326_400_000i64)],
                vec![],
            ),
        ] {
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: values.clone(),
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is an allow-listed owner read kind"));
            assert_eq!(statement.sql, sql, "{kind}");
            assert_eq!(statement.values, values, "{kind}");
            // A missing or widened bind cannot broaden an owner-local read.
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: wrong,
                now: 1,
            })
            .is_err(), "{kind} must reject a wrong bind count");
        }
        // The whole-account holding read is unbound by design; a caller bind
        // cannot change its shape.
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: BILLING_RD_ACCOUNT_HOLDINGS.into(),
            values: vec![],
            now: 1,
        })
        .expect("account holdings is a fixed owner read kind");
        assert_eq!(statement.sql, "SELECT holding_id FROM billing_accounts");
        assert!(statement.values.is_empty());
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: BILLING_RD_ACCOUNT_HOLDINGS.into(),
            values: vec![serde_json::json!("h001")],
            now: 1,
        })
        .is_err());
    }

    #[test]
    fn evidence_read_tail_and_try_lock_kinds_are_owner_authored_and_fully_bound() {
        let holding = HoldingId::new("h001").unwrap();
        for (kind, sql, values, wrong) in [
            (
                BILLING_RD_EVIDENCE_SOURCE_LEDGER,
                r####"SELECT bytes FROM billing_evidence_storage_ledger WHERE evidence_id=$1 AND holding_id=$2 AND object_key=$3 AND state='stored'"####,
                vec![
                    serde_json::json!("ev-1"),
                    serde_json::json!("h001"),
                    serde_json::json!("holding/quarantine/object"),
                ],
                vec![serde_json::json!("ev-1"), serde_json::json!("h001")],
            ),
            (
                BILLING_RD_ADVISORY_TRY_LOCK,
                r####"SELECT pg_try_advisory_lock(hashtextextended($1,0)) AS locked"####,
                vec![serde_json::json!("billing:h001")],
                vec![],
            ),
        ] {
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: values.clone(),
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is an allow-listed owner read kind"));
            assert_eq!(statement.sql, sql, "{kind}");
            assert_eq!(statement.values, values, "{kind}");
            // A missing bind cannot widen or unlock the owner-local read.
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: wrong,
                now: 1,
            })
            .is_err(), "{kind} must reject a wrong bind count");
        }
        // The remaining evidence reads are unbound by design; a caller bind
        // cannot change their shape.
        for (kind, sql) in [
            (
                BILLING_RD_EVIDENCE_READINESS_COUNTS,
                r####"SELECT count(*) FILTER (WHERE source_state IN ('legacy_unscanned','quarantined','scanning','scan_error'))::bigint pending,count(*) FILTER (WHERE source_state='malware_rejected')::bigint sealed_malware FROM billing_evidence"####,
            ),
            (
                BILLING_RD_EVIDENCE_LATEST_FINAL_RECONCILIATION,
                r####"SELECT ready,created_at FROM billing_evidence_reconciliation_runs WHERE mode='final' AND upload_frozen=true AND checksums_verified=true ORDER BY created_at DESC,id DESC LIMIT 1"####,
            ),
            (
                BILLING_RD_EVIDENCE_SOURCES,
                r####"SELECT id,holding_id,object_key,size,sha256,source_state FROM billing_evidence ORDER BY id"####,
            ),
            (
                BILLING_RD_EVIDENCE_STORED_TOTALS,
                r####"SELECT COALESCE(sum(bytes),0)::bigint stored_bytes,(SELECT count(*)::bigint FROM (SELECT object_key FROM billing_evidence_storage_ledger WHERE state='stored' GROUP BY object_key HAVING count(*)>1) duplicate_objects) AS duplicate_objects FROM billing_evidence_storage_ledger WHERE state='stored'"####,
            ),
            (
                BILLING_RD_EVIDENCE_PENDING_SCANS,
                r####"SELECT count(*) FILTER (WHERE source_state IN ('legacy_unscanned','quarantined','scanning','scan_error'))::bigint pending FROM billing_evidence"####,
            ),
        ] {
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: vec![],
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is a fixed owner read kind"));
            assert_eq!(statement.sql, sql, "{kind}");
            assert!(statement.values.is_empty(), "{kind}");
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: vec![serde_json::json!("h001")],
                now: 1,
            })
            .is_err(), "{kind} must reject a caller bind");
        }
    }

    #[test]
    fn evidence_sources_page_and_snapshot_kinds_are_owner_authored_and_bound() {
        let holding = HoldingId::new("h001").unwrap();
        let page = |values: Vec<serde_json::Value>| {
            billing_owner_statement(
                &holding,
                &BillingOwnerWriteInput {
                    kind: BILLING_RD_EVIDENCE_SOURCES_PAGE.into(),
                    values,
                    now: 1,
                },
            )
        };
        for values in [
            vec![serde_json::Value::Null],
            vec![serde_json::json!("ev-1")],
        ] {
            let statement = page(values.clone()).unwrap();
            assert_eq!(
                statement.sql,
                r####"SELECT id,holding_id,object_key,size,sha256,source_state FROM billing_evidence WHERE ($1::text IS NULL OR id>$1) ORDER BY id LIMIT 500"####
            );
            assert_eq!(statement.values, values);
        }
        for wrong in [
            vec![],
            vec![
                serde_json::json!("ev-1"),
                serde_json::json!("ev-2"),
            ],
        ] {
            assert!(page(wrong).is_err(), "page must reject a wrong bind count");
        }
        let snapshot = |values: Vec<serde_json::Value>| {
            billing_owner_statement(
                &holding,
                &BillingOwnerWriteInput {
                    kind: BILLING_RD_EVIDENCE_SOURCES_SNAPSHOT.into(),
                    values,
                    now: 1,
                },
            )
        };
        let statement = snapshot(vec![]).unwrap();
        assert_eq!(
            statement.sql,
            r####"SELECT count(*)::bigint AS source_count,COALESCE(md5(string_agg(md5(concat_ws(chr(31),id,holding_id,object_key,size::text,sha256,source_state)),'' ORDER BY id)),'') AS digest FROM billing_evidence"####
        );
        assert!(statement.values.is_empty());
        assert!(snapshot(vec![serde_json::json!("h001")]).is_err());
    }

    #[test]
    fn r37_read_kinds_are_owner_authored_fully_bound_and_lock_safe() {
        let holding = HoldingId::new("h001").unwrap();
        let snapshot_values = vec![
            serde_json::json!("h001"),
            serde_json::json!("2026-01"),
        ];
        let lock_values = vec![serde_json::json!("billing:h001")];
        for (kind, values, expected) in [
            (BILLING_RD_TARGET_SNAPSHOT_LOCK, snapshot_values.clone(), TARGET_SNAPSHOT_LOCK_SQL),
            (BILLING_RD_ADVISORY_XACT_LOCK, lock_values.clone(), ADVISORY_XACT_LOCK_SQL),
            (BILLING_RD_ADVISORY_UNLOCK, lock_values.clone(), ADVISORY_UNLOCK_SQL),
        ] {
            let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: kind.into(),
                values: values.clone(),
                now: 1,
            })
            .unwrap_or_else(|_| panic!("{kind} is an allow-listed owner read kind"));
            assert_eq!(statement.sql, expected, "{kind}");
            assert_eq!(statement.values, values, "{kind}");
            // A missing or widened bind cannot broaden an owner-local read or
            // move a lock off the caller's holding.
            for wrong in [vec![], {
                let mut widened = values.clone();
                widened.push(serde_json::json!("extra"));
                widened
            }] {
                assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                    kind: kind.into(),
                    values: wrong,
                    now: 1,
                })
                .is_err(), "{kind} must reject a wrong bind count");
            }
        }
        // The commercial subqueries are authored byte-for-byte by this owner;
        // the caller adds no SQL text of its own.
        assert!(TARGET_SNAPSHOT_LOCK_SQL.contains(r#"SELECT "holding_id","month","snapshot_id","refreshed_at","source_count","ai_coverage","storage_coverage","unreconciled_originals","seat_coverage","seat_source_count","active_seat_count","active_seat_observed_at" FROM billing_usage_snapshots"#));
        // The snapshot read keeps its lock in the owner SQL; advisory lock and
        // unlock are distinct kinds so a caller cannot swap their shapes.
        assert!(TARGET_SNAPSHOT_LOCK_SQL.contains("FOR UPDATE"));
        assert!(ADVISORY_XACT_LOCK_SQL.contains("pg_advisory_xact_lock"));
        assert!(ADVISORY_UNLOCK_SQL.contains("pg_advisory_unlock"));
        assert_ne!(BILLING_RD_ADVISORY_XACT_LOCK, BILLING_RD_ADVISORY_UNLOCK);
        assert_ne!(ADVISORY_XACT_LOCK_SQL, ADVISORY_UNLOCK_SQL);
    }

    #[test]
    fn holding_bind_must_match_authorized_holding() {
        let holding = HoldingId::new("h001").unwrap();
        let build = |kind: &str, values: Vec<serde_json::Value>| {
            billing_owner_statement(
                &holding,
                &BillingOwnerWriteInput {
                    kind: kind.into(),
                    values,
                    now: 1,
                },
            )
        };
        assert!(build(
            APPROVED_RATED_PERIOD,
            vec![serde_json::json!("h002"), serde_json::json!("2027-02")],
        )
        .is_err());
        assert!(build(
            APPROVED_RATED_PERIOD,
            vec![serde_json::json!("h001"), serde_json::json!("2027-02")],
        )
        .is_ok());
        assert!(build(
            BETA_RETAIN_CUSTOMER,
            vec![
                serde_json::json!("cus-1"),
                serde_json::json!(1),
                serde_json::json!("h002"),
            ],
        )
        .is_err());
        assert!(build(
            APP_FINANCE_PROJECTION,
            vec![serde_json::json!("inv-1"), serde_json::json!("h002")],
        )
        .is_err());
        assert!(build(
            BILLING_RD_PENDING_EVENTS,
            vec![serde_json::json!(1), serde_json::json!("h002")],
        )
        .is_err());
        assert!(build(
            RECORD_COMMAND_AUDIT,
            vec![
                serde_json::json!("a1"),
                serde_json::json!("h002"),
                serde_json::json!("u1"),
                serde_json::json!("act"),
                serde_json::json!("reason"),
                serde_json::json!("{}"),
                serde_json::json!(1),
            ],
        )
        .is_err());
        let mut rated = vec![serde_json::json!("h002")];
        rated.extend((0..12).map(|_| serde_json::json!(1)));
        assert!(build(RETAIN_RATED_PERIOD, rated).is_err());
        let mut rated_ok = vec![serde_json::json!("h001")];
        rated_ok.extend((0..12).map(|_| serde_json::json!(1)));
        assert!(build(RETAIN_RATED_PERIOD, rated_ok).is_ok());
        assert!(build(
            BILLING_RD_RECEIPT,
            vec![serde_json::json!("receipt-1")],
        )
        .is_ok());
    }
    #[test]
    fn increment_account_version_single_bind_keeps_legacy_sql() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: INCREMENT_ACCOUNT_VERSION.into(),
            values: vec![serde_json::json!("h001")],
            now: 1,
        })
        .expect("single-bind increment keeps the existing caller contract");
        assert_eq!(
            statement.sql,
            "UPDATE billing_accounts SET version=version+1 WHERE holding_id=$1"
        );
        assert_eq!(statement.values, vec![serde_json::json!("h001")]);
    }
    #[test]
    fn increment_account_version_two_binds_select_cas_sql() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: INCREMENT_ACCOUNT_VERSION.into(),
            values: vec![serde_json::json!("h001"), serde_json::json!(3)],
            now: 1,
        })
        .expect("two-bind increment selects the CAS statement");
        assert_eq!(
            statement.sql,
            "UPDATE billing_accounts SET version=version+1 WHERE holding_id=$1 AND version=$2 RETURNING version"
        );
        assert_eq!(
            statement.values,
            vec![serde_json::json!("h001"), serde_json::json!(3)]
        );
        for values in [
            vec![serde_json::json!("h002"), serde_json::json!(3)],
            vec![serde_json::json!("h001"), serde_json::json!(-1)],
            vec![serde_json::json!("h001"), serde_json::json!("3")],
            vec![serde_json::json!("h001"), serde_json::json!(3), serde_json::json!("extra")],
            vec![],
        ] {
            assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
                kind: INCREMENT_ACCOUNT_VERSION.into(),
                values,
                now: 1,
            })
            .is_err());
        }
    }
    #[test]
    fn record_command_receipt_insert_is_idempotent() {
        let holding = HoldingId::new("h001").unwrap();
        let values = vec![
            serde_json::json!("key-1"),
            serde_json::json!("digest-1"),
            serde_json::json!("{}"),
            serde_json::json!(1),
        ];
        let statement = billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: RECORD_COMMAND_RECEIPT.into(),
            values: values.clone(),
            now: 1,
        })
        .expect("record_command_receipt is an allow-listed owner write kind");
        assert_eq!(
            statement.sql,
            "INSERT INTO billing_receipts VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING"
        );
        assert_eq!(statement.values, values);
        assert!(billing_owner_statement(&holding, &BillingOwnerWriteInput {
            kind: RECORD_COMMAND_RECEIPT.into(),
            values: vec![serde_json::json!("key-1")],
            now: 1,
        })
        .is_err());
    }
}
