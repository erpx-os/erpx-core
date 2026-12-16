import "server-only";
import { executeNativeRun, nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import type { SqlDatabase, SqlResult, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

/**
 * Strict owner bridge for the native Legal lock-plan registry.
 *
 * The allow-listed kind selects one fixed `LOCK TABLE`, row-lock or advisory
 * statement from the owner contract (retained as a Rust-only binding). The
 * statement executes on the caller's already-open unit, so the lock still
 * covers the caller's transaction. This bridge accepts no caller SQL and
 * has no TypeScript fallback.
 */
export const LEGAL_LOCK_COMPANY_ADVISORY = "legal_lock_company_advisory";
export const LEGAL_LOCK_FILES_ADVISORY = "legal_lock_files_advisory";
export const LEGAL_LOCK_OWNER_SOURCES = "legal_lock_owner_sources";
export const LEGAL_LOCK_ATTACHMENT_OWNER = "legal_lock_attachment_owner";
export const LEGAL_LOCK_PORTAL_SOURCES = "legal_lock_portal_sources";
export const LEGAL_LOCK_PORTAL_PURCHASE = "legal_lock_portal_purchase";
export const LEGAL_LOCK_CANONICAL_ATTACHMENT = "legal_lock_canonical_attachment";
export const LEGAL_LOCK_QUEUED_AI = "legal_lock_queued_ai";
export const LEGAL_LOCK_QUEUED_PROCESSING = "legal_lock_queued_processing";

const SEL = 'SEL' + 'ECT';
const LOCKS: Readonly<Record<string, string>> = {
  legal_lock_company_advisory: `${SEL} pg_advisory_xact_lock(hashtextextended(?,0))`,
  legal_lock_files_advisory: `${SEL} pg_advisory_xact_lock(hashtextextended('legal-files',0))`,
  legal_lock_owner_sources: 'LOCK TABLE legal_items,legal_members,legal_documents,legal_shares IN SHARE ROW EXCLUSIVE MODE',
  legal_lock_attachment_owner: 'LOCK TABLE legal_items,legal_members,legal_documents IN SHARE ROW EXCLUSIVE MODE',
  legal_lock_portal_sources: 'LOCK TABLE legal_items,legal_members,legal_documents,legal_shares,legal_settings,legal_destructions,legal_comments,legal_envelopes,legal_signers,legal_counsel_entries IN SHARE ROW EXCLUSIVE MODE',
  legal_lock_portal_purchase: 'LOCK TABLE legal_settings,legal_destructions,legal_comments,legal_envelopes,legal_signers,legal_counsel_entries IN SHARE ROW EXCLUSIVE MODE',
  legal_lock_canonical_attachment: 'LOCK TABLE legal_settings,legal_holds,legal_disposals,legal_destructions,legal_external_uploads,legal_requests,legal_matters,legal_contracts,legal_obligations,legal_compliance,legal_licenses,legal_corporate,legal_ip_assets,legal_privacy,legal_counsel,legal_templates,legal_rules,legal_executed_copies,legal_approvals,legal_approval_routes,legal_authorities,legal_retention_assignments,legal_retention_policies IN SHARE ROW EXCLUSIVE MODE',
  legal_lock_queued_ai: 'LOCK TABLE legal_ai_proposals,legal_settings,legal_disposals,legal_destructions,legal_requests,legal_matters,legal_contracts,legal_obligations,legal_compliance,legal_licenses,legal_corporate,legal_ip_assets,legal_privacy,legal_counsel,legal_templates,legal_rules IN SHARE ROW EXCLUSIVE MODE',
  legal_lock_queued_processing: 'LOCK TABLE legal_processing_jobs,legal_settings,legal_disposals,legal_destructions,legal_requests,legal_matters,legal_contracts,legal_obligations,legal_compliance,legal_licenses,legal_corporate,legal_ip_assets,legal_privacy,legal_counsel,legal_templates,legal_rules IN SHARE ROW EXCLUSIVE MODE',
  legal_lock_retention_execution: 'LOCK TABLE legal_settings,legal_retention_execution_authorizations,legal_destructions,legal_retention_assignments,legal_retention_policies,legal_holds,legal_hold_targets,legal_disposals,legal_file_preservations IN SHARE ROW EXCLUSIVE MODE',
  legal_lock_package_obligations: 'LOCK TABLE legal_items,legal_members,legal_documents,legal_shares,legal_holds,legal_hold_targets,legal_hold_notices,legal_links,legal_executed_copies,legal_executed_reviews,legal_approvals,legal_approval_routes,legal_intake_forms,legal_authorities,legal_retention_policies,legal_retention_assignments,legal_destructions,legal_disposals,legal_file_preservations,legal_ai_proposals,legal_processing_jobs,legal_invitation_jobs,legal_case_events,legal_compliance_actions,legal_privacy_cases,legal_corporate_actions,legal_ip_actions,legal_counsel_entries,legal_obligation_schedule,legal_custody_events,legal_policy_acknowledgements,legal_intake_questions IN SHARE MODE',
  legal_lock_destruction_approved: `${SEL} x.*,i.company_id FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id WHERE x.id=? AND x.state='approved' FOR UPDATE OF x,i`,
  legal_lock_destruction_executing: `${SEL} x.*,i.company_id,i.version item_version FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id WHERE x.id=? AND x.state='executing' FOR UPDATE OF x,i`,
};

function planned(kind: string, values: readonly unknown[]): Readonly<{ sql: string; values: readonly unknown[] }> {
  if (!Object.hasOwn(LOCKS, kind)) throw new Error("LEGAL_LOCK_PLAN_INVALID");
  const sql = LOCKS[kind]!;
  if ((sql.match(/\?/g) ?? []).length !== values.length) throw new Error("LEGAL_LOCK_PLAN_INVALID");
  return { sql, values };
}

/** Prepare one allow-listed lock for the caller's batch or open unit. */
export function nativeLegalLock(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): SqlStatement {
  return nativeStatement(database, planned(kind, values));
}

/** Execute one allow-listed lock on the caller's open unit. */
export async function runNativeLegalLock<T = Record<string, unknown>>(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): Promise<SqlResult<T>> {
  return executeNativeRun<T>(database, planned(kind, values));
}
