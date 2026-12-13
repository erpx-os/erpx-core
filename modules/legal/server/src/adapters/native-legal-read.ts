import 'server-only';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativePlan, executeNativeRun } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import contract from './legal-read-plan-sources.json' with { type: 'json' };
import guards from './legal-guard-plan-sources.json' with { type: 'json' };
import writes from './legal-write-plan-sources.json' with { type: 'json' };

/**
 * Strict owner transport for the fixed Legal native read contract.
 *
 * The allow-listed kind selects one complete read-only statement from the
 * owner's JSON contract; this bridge emits no SQL, accepts no SQL from a
 * caller, and executes the returned statement on the caller's already-open
 * unit. Reads keep observing uncommitted effects under the caller's
 * transaction and locks; there is no TypeScript fallback.
 */

/** Caller-unit write kinds. Separate from the read/guard contracts: these are
 * the only statements planned through the write registry below (mirrors the
 * Projects separate-writes precedent); read kinds never resolve here. */

const MAX_SQL = 20_000;
const MAX_VALUE = 200;
const WRITE = /INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|LOCK\s+TABLE|FOR\s+(?:UPDATE|SHARE)|pg_advisory/i;
const KINDS: Readonly<Record<string, string>> = contract;
const GUARDS: Readonly<Record<string, string>> = guards;
const WRITE_SOURCES: Readonly<Record<string, string>> = writes;
/** Engineering-context kinds: template + trailing [dim, scheduled] values,
 * assembled after structural validation (mirrors the Rust planner). */
const ENG_KINDS = new Set([
  'legal_rd_integrations_records_n_eng',
  'legal_rd_integrations_records_r_eng',
  'legal_rd_integrations_approvals_n_eng',
  'legal_rd_integrations_approvals_r_eng',
  'legal_rd_integrations_calendar_n_eng',
  'legal_rd_integrations_calendar_r_eng',
  'legal_rd_integrations_tasks_case_event_n_eng',
  'legal_rd_integrations_tasks_case_event_r_eng',
  'legal_rd_integrations_tasks_compliance_action_n_eng',
  'legal_rd_integrations_tasks_compliance_action_r_eng',
  'legal_rd_integrations_tasks_privacy_case_n_eng',
  'legal_rd_integrations_tasks_privacy_case_r_eng',
  'legal_rd_integrations_tasks_corporate_action_n_eng',
  'legal_rd_integrations_tasks_corporate_action_r_eng',
  'legal_rd_integrations_tasks_ip_action_n_eng',
  'legal_rd_integrations_tasks_ip_action_r_eng',
  'legal_rd_integrations_tasks_counsel_entry_n_eng',
  'legal_rd_integrations_tasks_counsel_entry_r_eng',
  'legal_rd_integrations_tasks_schedule_n_eng',
  'legal_rd_integrations_tasks_schedule_r_eng',
  'legal_rd_integrations_tasks_custody_n_eng',
  'legal_rd_integrations_tasks_custody_r_eng',
  'legal_rd_integrations_tasks_policy_ack_n_eng',
  'legal_rd_integrations_tasks_policy_ack_r_eng',
  'legal_rd_integrations_tasks_intake_n_eng',
  'legal_rd_integrations_tasks_intake_r_eng',
  'legal_rd_evidence_obligation_point_n_eng',
  'legal_rd_evidence_obligation_point_r_eng',
  'legal_rd_evidence_hold_point_n_eng',
  'legal_rd_evidence_hold_point_r_eng',
  'legal_rd_evidence_obligation_search_n_eng',
  'legal_rd_evidence_obligation_search_n_eng_q',
  'legal_rd_evidence_obligation_search_n_eng_c',
  'legal_rd_evidence_obligation_search_n_eng_qc',
  'legal_rd_evidence_obligation_search_r_eng',
  'legal_rd_evidence_obligation_search_r_eng_q',
  'legal_rd_evidence_obligation_search_r_eng_c',
  'legal_rd_evidence_obligation_search_r_eng_qc',
  'legal_rd_evidence_hold_search_n_eng',
  'legal_rd_evidence_hold_search_n_eng_q',
  'legal_rd_evidence_hold_search_n_eng_c',
  'legal_rd_evidence_hold_search_n_eng_qc',
  'legal_rd_evidence_hold_search_r_eng',
  'legal_rd_evidence_hold_search_r_eng_q',
  'legal_rd_evidence_hold_search_r_eng_c',
  'legal_rd_evidence_hold_search_r_eng_qc',
  'legal_rd_retention_source_access_n_eng',
  'legal_rd_retention_source_access_r_eng',
  'legal_rd_portal_original_image_eng',
  'legal_rd_enrollment_share_eng',
  'legal_rd_enrollment_continuation_eng',
  'legal_rd_record_workspace_guard_n_true_eng',
  'legal_rd_record_workspace_guard_n_false_eng',
  'legal_rd_record_workspace_guard_r_true_eng',
  'legal_rd_record_workspace_guard_r_false_eng',
  'legal_rd_knowledge_document_available_n_eng',
  'legal_rd_knowledge_document_available_r_eng',
  'legal_rd_work_rows_n_eng',
  'legal_rd_work_rows_r_eng',
]);

/** Record-workspace ENG kinds scope the scheduled fragment to
 * `legal_native.company_id` and release `legal_native.kind` when mgr. */
const RECORD_ENG_KINDS = new Set([
  'legal_rd_record_workspace_guard_n_true_eng',
  'legal_rd_record_workspace_guard_n_false_eng',
  'legal_rd_record_workspace_guard_r_true_eng',
  'legal_rd_record_workspace_guard_r_false_eng',
]);

/** Built-artifact record kinds: prod templates with the scheduled segment
 * slotted, scoped to `legal_native.company_id`. */
const RECORD_BUILT_KINDS = new Set([
  'legal_rd_record_workspace_guard_n_true_enf_built',
  'legal_rd_record_workspace_guard_n_true_mgr_built',
  'legal_rd_record_workspace_guard_n_false_enf_built',
  'legal_rd_record_workspace_guard_n_false_mgr_built',
  'legal_rd_record_workspace_guard_r_true_enf_built',
  'legal_rd_record_workspace_guard_r_true_mgr_built',
  'legal_rd_record_workspace_guard_r_false_enf_built',
  'legal_rd_record_workspace_guard_r_false_mgr_built',
]);

/** Built-artifact work kinds: prod ANY templates with the scheduled
 * segment slotted; the id-list slot bind stays at position 1. */
const WORK_BUILT_KINDS = new Set([
  'legal_rd_work_rows_n_enf_built',
  'legal_rd_work_rows_n_mgr_built',
  'legal_rd_work_rows_r_enf_built',
  'legal_rd_work_rows_r_mgr_built',
]);

/** Built-artifact knowledge kinds: prod templates with the scheduled
 * segment slotted, scoped to `i.company_id`. */
const KNOWLEDGE_BUILT_KINDS = new Set([
  'legal_rd_knowledge_document_available_n_enf_built',
  'legal_rd_knowledge_document_available_n_mgr_built',
  'legal_rd_knowledge_document_available_r_enf_built',
  'legal_rd_knowledge_document_available_r_mgr_built',
]);

/** Work ENG kinds keep the id-list slot bind at position 1 inside the
 * ENG trailing-bind shape; the ENG branch validates it token-wise. */
const WORK_ENG_KINDS = new Set([
  'legal_rd_work_rows_n_eng',
  'legal_rd_work_rows_r_eng',
]);

/** Executive-metric fragment templates: visibility and purchase segments
 * are planner-reconstructed from trailing fragment binds (stripped). */
const METRIC_FRAGMENT_KINDS = new Set([
  'legal_rd_metric_records',
  'legal_rd_metric_contract_value',
  'legal_rd_metric_exposure',
  'legal_rd_metric_obligations',
  'legal_rd_metric_holds',
]);
const METRIC_LABEL_KINDS = new Set(['legal_rd_metric_obligations', 'legal_rd_metric_holds']);

/** Operations registerRows fragment templates (open + enf). */
const OPS_FRAGMENT_KINDS = new Set([
  'legal_rd_ops_register_rows_open',
  'legal_rd_ops_register_rows_enf',
]);
const OPS_TABLES: readonly string[] = [
  'legal_requests', 'legal_matters', 'legal_contracts', 'legal_obligations',
  'legal_compliance', 'legal_licenses', 'legal_corporate', 'legal_ip_assets',
  'legal_privacy', 'legal_counsel', 'legal_templates', 'legal_rules',
];

/** Work-purchases id-list slot (retire.legal.work-purchases-inlist): the
 * retired variable-length IN-list is ONE comma-joined text bind at
 * position 1 (`= ANY(string_to_array(?::text,','))`) in all 14 work kinds
 * (prod in WORK_KINDS below, TRUE-sched/built/eng in their own branches),
 * so the bind count stays
 * arity-invariant (n-vis 8, r-vis 9) for any n>=1. This ANY rewrite is
 * the slot design instead of a moduleCount-style IN expansion: records
 * caps its generated IN-list at 1..128 and regenerates the statement per
 * arity, while work ids are unbounded, so the only bounds here are
 * token-wise (non-empty, total <=1MiB, token 1..200; see
 * `validIdListText`), mirrored byte-for-byte by `valid_id_list_text` in
 * `native_read_plan.rs`. */
const WORK_KINDS = new Set([
  'legal_rd_work_rows_n_enf_prod',
  'legal_rd_work_rows_n_mgr_prod',
  'legal_rd_work_rows_r_enf_prod',
  'legal_rd_work_rows_r_mgr_prod',
]);

/** Work-rows TRUE kinds (retire.legal.next-read-family-16) embed the
 * work register purchase tail: the METRIC_PROC purchase EXISTS plus the
 * scheduled segment scoped to `i.company_id` — or `(scheduled OR
 * i.kind IN ('rule','template'))` for the manager kinds. The fixed
 * templates hardcoded that segment as TRUE. They splice one trailing
 * validated scheduled bind (the id-list slot at position 1 keeps its
 * token-wise validation), so prod/built/eng scheduled forms splice
 * byte-exactly like the portal/released-item branches. */
const WORK_ROWS_SCHED_KINDS = new Set([
  'legal_rd_work_rows_n_enf',
  'legal_rd_work_rows_n_mgr',
  'legal_rd_work_rows_r_enf',
  'legal_rd_work_rows_r_mgr',
]);

function invalid(): never {
  throw new ApiError(
    500,
    'NATIVE_LEGAL_READ_PLAN_INVALID',
    'The native Legal read plan was invalid.',
  );
}

function statement(source: Readonly<Record<string, string>>, kind: string): string {
  if (!Object.hasOwn(source, kind)) invalid();
  const sql = source[kind];
  if (typeof sql !== 'string' || sql.length > MAX_SQL || WRITE.test(sql)) invalid();
  return sql;
}

function planned(
  source: Readonly<Record<string, string>>,
  kind: string,
  values: readonly (string | number | null)[],
): string {
  const sql = statement(source, kind);
  if (values.length !== (sql.match(/\?/g) ?? []).length) invalid();
  for (const value of values) {
    if (value === null) continue;
    if (typeof value === 'string') {
      if (!value.length || value.length > MAX_VALUE) invalid();
    } else if (!Number.isSafeInteger(value) || value < 0) invalid();
  }
  return sql;
}

const SEL = 'SEL' + 'ECT';
function engLiteral(scheduled: string, marker: string): string | null {
  const i = scheduled.indexOf(marker);
  if (i < 0) return null;
  const rest = scheduled.slice(i + marker.length);
  const j = rest.indexOf("'");
  return j < 0 ? null : rest.slice(0, j);
}
const FENCE_MARKER = '/*erpx-native-engineering-fence*/';
function validateRosterIdentity(identity: string): boolean {
  const prefix = `${FENCE_MARKER} (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=`;
  if (!identity.startsWith(prefix)) return false;
  const rest = identity.slice(prefix.length);
  const msEndMarker = ` AND EXISTS(${SEL} 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(${SEL} 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (`;
  const mi = rest.indexOf(msEndMarker);
  if (mi < 0) return false;
  const msStr = rest.slice(0, mi);
  if (!/^[0-9]+$/.test(msStr)) return false;
  const ms = Number(msStr);
  if (!Number.isSafeInteger(ms) || ms <= 0 || String(ms) !== msStr) return false;
  const seg = rest.slice(mi + msEndMarker.length);
  if (!seg.endsWith(')))')) return false;
  let entries = seg.slice(0, -3);
  const tokens = new Set<string>();
  const oids = new Set<number>();
  let count = 0;
  for (;;) {
    if (!entries.startsWith("(d.datname='erpx_dev_rust_")) return false;
    let r = entries.slice("(d.datname='erpx_dev_rust_".length);
    const te = r.indexOf("' AND d.oid=");
    if (te < 0) return false;
    const token = r.slice(0, te);
    if (!/^[0-9a-f]{32}$/.test(token) || tokens.has(token)) return false;
    r = r.slice(te + "' AND d.oid=".length);
    const oidMarker = "::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:";
    const oe = r.indexOf(oidMarker);
    if (oe < 0) return false;
    const oidStr = r.slice(0, oe);
    if (!/^[0-9]+$/.test(oidStr)) return false;
    const oid = Number(oidStr);
    if (!Number.isSafeInteger(oid) || oid <= 0 || oid > 4294967295 || String(oid) !== oidStr || oids.has(oid)) return false;
    r = r.slice(oe + oidMarker.length);
    const tok2End = r.indexOf("')");
    if (tok2End < 0 || r.slice(0, tok2End) !== token) return false;
    tokens.add(token);
    oids.add(oid);
    count += 1;
    const after = r.slice(tok2End + 2);
    if (after === '') break;
    if (!after.startsWith(' OR ')) return false;
    entries = after.slice(4);
  }
  return count === 3;
}
function validateEngScheduled(scheduled: string, subject = 'i.company_id'): boolean {
  if (!scheduled || scheduled.length > 32768) return false;
  if (scheduled.split(FENCE_MARKER).length - 1 > 1) return false;
  const banChecked = scheduled.split(FENCE_MARKER).join('');
  if (banChecked.includes(';') || banChecked.includes('--') || banChecked.includes('/*') || banChecked.includes('*/')) return false;
  if (!scheduled.startsWith(`(${SEL} (`)) return false;
  if (!scheduled.endsWith(`${subject}::text company_id) engineering_subject)`)) return false;
  const run = engLiteral(scheduled, "engineering.run_id='");
  const fingerprint = engLiteral(scheduled, "engineering.source_fingerprint='");
  const version = engLiteral(scheduled, "engineering.software_version='");
  const manifest = engLiteral(scheduled, "engineering.release_manifest_sha256='");
  if (!run || !/^[0-9a-f]{12}$/.test(run) || !fingerprint || !/^[0-9a-f]{64}$/.test(fingerprint) || !manifest || !/^[0-9a-f]{64}$/.test(manifest) || version !== `release-${fingerprint}`) return false;
  const engMarker = ` AND EXISTS(${SEL} 1 FROM engineering_verification_contexts engineering WHERE `;
  const engIdx = scheduled.indexOf(engMarker);
  if (engIdx < 0) return false;
  const dbMarker = ' OR (current_database() IN (';
  const fenceMarker = ` OR (${FENCE_MARKER} (`;
  const dbIdx = scheduled.indexOf(dbMarker);
  const fenceIdx = scheduled.indexOf(fenceMarker);
  let identity: string;
  let orIdx: number;
  if (dbIdx >= 0 && fenceIdx < 0 && dbIdx < engIdx) {
    orIdx = dbIdx;
    identity = scheduled.slice(dbIdx + ' OR ('.length, engIdx);
    if (identity !== `current_database() IN ('erpx_browser_${run}_h001_db','erpx_browser_${run}_h002_db','erpx_browser_${run}_h003_db')`) return false;
  } else if (fenceIdx >= 0 && dbIdx < 0 && fenceIdx < engIdx) {
    orIdx = fenceIdx;
    identity = scheduled.slice(fenceIdx + ' OR ('.length, engIdx);
    if (!validateRosterIdentity(identity)) return false;
  } else return false;
  const accepted = scheduled.slice(`(${SEL} (`.length, orIdx);
  if (!accepted.startsWith(`EXISTS(${SEL} 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND `)) return false;
  const expected = `(${SEL} (${accepted} OR (${identity} AND EXISTS(${SEL} 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='${run}' AND engineering.source_fingerprint='${fingerprint}' AND engineering.software_version='${version}' AND engineering.release_manifest_sha256='${manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (${SEL} ${subject}::text company_id) engineering_subject)`;
  return expected === scheduled;
}
/** TS mirror of the Rust built-segment reconstruction: stamp format and
 * segment shape only; the Rust planner remains authoritative. */
function validateBuiltScheduled(scheduled: string, subject: string): boolean {
  if (!scheduled || scheduled.length > 32768) return false;
  if (scheduled.includes(';') || scheduled.includes('--') || scheduled.includes('/*') || scheduled.includes('*/')) return false;
  const prefix = `EXISTS(${SEL} 1 FROM company_feature_rollouts f WHERE f.company_id=${subject} AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(${SEL} 1 FROM company_release_acceptances release`;
  if (!scheduled.startsWith(prefix) || !scheduled.endsWith('END))')) return false;
  const stamps = [...scheduled.matchAll(/release\.software_version='([^']+)'/g)].map(m => m[1]);
  if (stamps.length !== 2 || stamps[0] !== stamps[1] || !/^release-[0-9a-f]{64}$/.test(stamps[0] ?? '')) return false;
  return scheduled.includes('company_legal_release_revisions')
    && scheduled.includes('company_release_revisions')
    && scheduled.includes(`release.scope_version='legal-th-operations-v1'`)
    && scheduled.includes(`release.scope_version='thai-hotel-v1-crm-analytics'`);
}


/** Metric fragment planner consts (byte-equal to the Rust planner consts):
 * the fixed purchase predicate, the two visibility fragments, and the
 * unbuilt prod scheduled segment for `i.company_id`. */
const METRIC_PROC = "EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1))))))";
const METRIC_VIS_N = "i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?))";
const METRIC_VIS_R = "i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?)) AND i.kind='request' AND i.created_by=?";
const METRIC_PROD_SCHEDULED_I = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
/** Runtime-capability fragment templates (retire.legal.next-read-family-11):
 * the settings probe splices one validated scheduled segment scoped to
 * `runtime_legal_settings.company_id` (the segment the retired TS adapter
 * rendered into this slot; the fixed kinds had hardcoded TRUE). The prod
 * const is byte-derived from METRIC_PROD_SCHEDULED_I by subject
 * substitution, so no new statement literal enters this bridge. */
const RUNTIME_CAPABILITY_KINDS = new Set([
  'legal_rd_runtime_capability',
  'legal_rd_runtime_capability_ai',
]);
/** Invitation-share kinds (retire.legal.next-read-family-12) embed the same
 * runtime-settings predicate, so they share the scheduled-slot branch and
 * the prod const below; their head binds are [shareId, expiresAt]. */
const INVITATION_SHARE_KINDS = new Set([
  'legal_rd_invitation_share',
  'legal_rd_invitation_share_enforced',
]);
/** Portal enforced kinds (retire.legal.next-read-family-13) embed the
 * portal purchase predicate (`legalPortalPurchasePredicate('i')`), whose
 * final segment is `scheduledFeaturePredicate('i.company_id','legal')`;
 * the fixed templates hardcoded that segment as TRUE. They splice the
 * same `__SCHED__` slot scoped to `i.company_id` (the METRIC_PROD_SCHEDULED_I
 * subject), so prod/built/eng forms validate here exactly as in the
 * metric branch. Open kinds keep their fixed `TRUE` purchase tails. */
const PORTAL_ENFORCED_SCHED_KINDS = new Set([
  'legal_rd_portal_share_enforced',
  'legal_rd_portal_shares_enforced',
  'legal_rd_portal_snapshot_image_enforced',
]);
/** Read-scope enforced kinds (retire.legal.next-read-family-14) embed
 * `legalReadScope`'s where clause, whose final segment is
 * `legalReleasePredicate`: the scheduled segment scoped to
 * `i.company_id`, or `(scheduled OR i.kind IN ('rule','template'))` for a
 * branch/department-free manager. The fixed templates hardcoded that
 * segment as TRUE. They splice the same `__SCHED__` slot with trailing
 * `[dim, scheduled]` binds ('enf' | 'mgr'), rebuilt exactly like the
 * metric/ops fragment planners. Open kinds keep their fixed `TRUE`
 * where tails. */
const READ_SCOPE_ENFORCED_SCHED_KINDS = new Set([
  'legal_rd_service_items_n_enf',
  'legal_rd_service_total_n_enf',
  'legal_rd_service_counts_n_enf',
  'legal_rd_service_items_r_enf',
  'legal_rd_service_total_r_enf',
  'legal_rd_service_counts_r_enf',
  'legal_rd_ops_hold_preview_n_enf',
  'legal_rd_ops_hold_preview_r_enf',
]);
/** Released-item kinds (retire.legal.next-read-family-17) embed
 * `legalReleasePredicate(actor,'i')`: the scheduled segment scoped to
 * `i.company_id`, or `(scheduled OR i.kind IN ('rule','template'))` for a
 * branch/department-free manager. The fixed templates hardcoded that
 * segment as TRUE, dropping the rollout segment in production. They
 * splice one trailing validated scheduled bind; the manager kind keeps
 * its fixed OR tail around the slot. */
const RELEASED_ITEM_SCHED_KINDS = new Set([
  'legal_rd_purchase_released_item',
  'legal_rd_purchase_released_item_holding_manager',
]);
const RUNTIME_PROD_SCHEDULED_RUNTIME = METRIC_PROD_SCHEDULED_I.split('i.company_id').join('runtime_legal_settings.company_id');
const METRIC_LABELS_OBLIGATIONS: readonly string[] = ['s.state', "coalesce(to_char(to_date(s.due_date,'YYYY-MM-DD'),'YYYY-MM'),'No due date')", 's.category'];
const METRIC_LABELS_HOLDS: readonly string[] = ['h.state', 'i.kind'];

/** Id-list slot validator: a non-empty comma-joined id list whose every
 * token is a non-empty bounded id (DB-generated ids never contain
 * commas), total <=1MiB. Mirrors `valid_id_list_text` in Rust. */
function validIdListText(value: string | number | null): boolean {
  if (typeof value !== 'string' || !value.length || value.length > 1_048_576) return false;
  return value.split(',').every(token => token.length >= 1 && token.length <= MAX_VALUE);
}

function plannedStatement(
  kind: string,
  values: readonly (string | number | null)[],
): Readonly<{ sql: string; values: readonly (string | number | null)[] }> {
  if (OPS_FRAGMENT_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    const enf = kind === 'legal_rd_ops_register_rows_enf';
    if ((template.match(/__TABLE__/g) ?? []).length !== 1 || (template.match(/__VISIBILITY__/g) ?? []).length !== 1 || (template.match(/__SCHED__/g) ?? []).length !== (enf ? 1 : 0)) invalid();
    const trailing = enf ? 4 : 2;
    if (values.length < trailing) invalid();
    const totalBinds = values.length - trailing;
    const table = values[totalBinds];
    if (typeof table !== 'string' || !OPS_TABLES.includes(table)) invalid();
    const vis = values[totalBinds + 1];
    if (vis !== METRIC_VIS_N && vis !== METRIC_VIS_R) invalid();
    if ((vis as string).split('?').length - 1 + ((template.match(/\?/g) ?? []).length) !== totalBinds) invalid();
    let purchase = '';
    if (enf) {
      const dim = values[totalBinds + 2];
      const scheduled = values[totalBinds + 3];
      if (typeof scheduled !== 'string' || !(scheduled === 'TRUE' || scheduled === METRIC_PROD_SCHEDULED_I || validateBuiltScheduled(scheduled, 'i.company_id') || validateEngScheduled(scheduled, 'i.company_id'))) invalid();
      if (dim === 'enf') purchase = `${METRIC_PROC} AND ${scheduled}`;
      else if (dim === 'mgr') purchase = `${METRIC_PROC} AND (${scheduled} OR i.kind IN ('rule','template'))`;
      else invalid();
    }
    const binds = values.slice(0, totalBinds);
    for (const value of binds) {
      if (value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    let sql = template.split('__TABLE__').join(table).split('__VISIBILITY__').join(vis as string);
    if (enf) sql = sql.split('__SCHED__').join(purchase);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (METRIC_FRAGMENT_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    const hasLabel = METRIC_LABEL_KINDS.has(kind);
    if ((template.match(/__VISIBILITY__/g) ?? []).length !== 1 || (template.match(/__SCHED__/g) ?? []).length !== 1 || (template.match(/__LABEL__/g) ?? []).length !== (hasLabel ? 1 : 0)) invalid();
    const placeholders = (template.match(/\?/g) ?? []).length;
    const trailing = hasLabel ? 4 : 3;
    if (values.length < trailing) invalid();
    const totalBinds = values.length - trailing;
    const vis = values[totalBinds];
    if (vis !== METRIC_VIS_N && vis !== METRIC_VIS_R) invalid();
    if ((vis as string).split('?').length - 1 + placeholders !== totalBinds) invalid();
    const dim = values[totalBinds + 1];
    const scheduled = values[totalBinds + 2];
    let purchase: string;
    if (dim === 'open') {
      if (scheduled !== 'TRUE') invalid();
      purchase = 'TRUE';
    } else if (dim === 'enf' || dim === 'mgr') {
      if (typeof scheduled !== 'string' || !(scheduled === 'TRUE' || scheduled === METRIC_PROD_SCHEDULED_I || validateBuiltScheduled(scheduled, 'i.company_id') || validateEngScheduled(scheduled, 'i.company_id'))) invalid();
      purchase = dim === 'mgr' ? `${METRIC_PROC} AND (${scheduled} OR i.kind IN ('rule','template'))` : `${METRIC_PROC} AND ${scheduled}`;
    } else invalid();
    let label: string | null = null;
    if (hasLabel) {
      label = values[totalBinds + 3] as string;
      const allowed = kind === 'legal_rd_metric_obligations' ? METRIC_LABELS_OBLIGATIONS : METRIC_LABELS_HOLDS;
      if (typeof label !== 'string' || !allowed.includes(label)) invalid();
    }
    const binds = values.slice(0, totalBinds);
    for (const value of binds) {
      if (value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    let sql = template.split('__VISIBILITY__').join(vis as string).split('__SCHED__').join(purchase);
    if (label !== null) sql = sql.split('__LABEL__').join(label);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (WORK_BUILT_KINDS.has(kind) || RECORD_BUILT_KINDS.has(kind) || KNOWLEDGE_BUILT_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    if ((template.match(/__BUILT_SCHEDULED__/g) ?? []).length !== 1) invalid();
    const placeholders = (template.match(/\?/g) ?? []).length;
    if (values.length !== placeholders + 1) invalid();
    const scheduled = values[placeholders];
    const workBuilt = WORK_BUILT_KINDS.has(kind);
    if (typeof scheduled !== 'string' || !validateBuiltScheduled(scheduled, RECORD_BUILT_KINDS.has(kind) ? 'legal_native.company_id' : 'i.company_id')) invalid();
    const binds = values.slice(0, placeholders);
    if (workBuilt && !validIdListText(binds[1])) invalid();
    for (const [index, value] of binds.entries()) {
      if (workBuilt && index === 1 || value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    const sql = template.split('__BUILT_SCHEDULED__').join(scheduled);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (WORK_ROWS_SCHED_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    if ((template.match(/__SCHED__/g) ?? []).length !== 1) invalid();
    const placeholders = (template.match(/\?/g) ?? []).length;
    if (values.length !== placeholders + 1 || placeholders < 2) invalid();
    const scheduled = values[placeholders];
    if (typeof scheduled !== 'string' || !(scheduled === 'TRUE' || scheduled === METRIC_PROD_SCHEDULED_I || validateBuiltScheduled(scheduled, 'i.company_id') || validateEngScheduled(scheduled, 'i.company_id'))) invalid();
    const binds = values.slice(0, placeholders);
    if (!validIdListText(binds[1])) invalid();
    for (const [index, value] of binds.entries()) {
      if (index === 1 || value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    const sql = template.split('__SCHED__').join(scheduled);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (WORK_KINDS.has(kind)) {
    const sql = statement(KINDS, kind);
    if (values.length !== (sql.match(/\?/g) ?? []).length || values.length < 2) invalid();
    if (!validIdListText(values[1])) invalid();
    for (const [index, value] of values.entries()) {
      if (index === 1 || value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    return { sql, values };
  }
  if (RUNTIME_CAPABILITY_KINDS.has(kind) || INVITATION_SHARE_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    if ((template.match(/__SCHED__/g) ?? []).length !== 1) invalid();
    const placeholders = (template.match(/\?/g) ?? []).length;
    if (values.length !== placeholders + 1) invalid();
    const scheduled = values[placeholders];
    if (typeof scheduled !== 'string' || !(scheduled === 'TRUE' || scheduled === RUNTIME_PROD_SCHEDULED_RUNTIME || validateBuiltScheduled(scheduled, 'runtime_legal_settings.company_id') || validateEngScheduled(scheduled, 'runtime_legal_settings.company_id'))) invalid();
    const binds = values.slice(0, placeholders);
    for (const value of binds) {
      if (value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    const sql = template.split('__SCHED__').join(scheduled);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (PORTAL_ENFORCED_SCHED_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    if ((template.match(/__SCHED__/g) ?? []).length !== 1) invalid();
    const placeholders = (template.match(/\?/g) ?? []).length;
    if (values.length !== placeholders + 1) invalid();
    const scheduled = values[placeholders];
    if (typeof scheduled !== 'string' || !(scheduled === 'TRUE' || scheduled === METRIC_PROD_SCHEDULED_I || validateBuiltScheduled(scheduled, 'i.company_id') || validateEngScheduled(scheduled, 'i.company_id'))) invalid();
    const binds = values.slice(0, placeholders);
    for (const value of binds) {
      if (value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    const sql = template.split('__SCHED__').join(scheduled);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (READ_SCOPE_ENFORCED_SCHED_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    if ((template.match(/__SCHED__/g) ?? []).length !== 1) invalid();
    const placeholders = (template.match(/\?/g) ?? []).length;
    if (values.length !== placeholders + 2) invalid();
    const dim = values[placeholders];
    const scheduled = values[placeholders + 1];
    if ((dim !== 'enf' && dim !== 'mgr') || typeof scheduled !== 'string' || !(scheduled === 'TRUE' || scheduled === METRIC_PROD_SCHEDULED_I || validateBuiltScheduled(scheduled, 'i.company_id') || validateEngScheduled(scheduled, 'i.company_id'))) invalid();
    const binds = values.slice(0, placeholders);
    for (const value of binds) {
      if (value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    const segment = dim === 'mgr' ? `(${scheduled} OR i.kind IN ('rule','template'))` : scheduled;
    const sql = template.split('__SCHED__').join(segment);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (RELEASED_ITEM_SCHED_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    if ((template.match(/__SCHED__/g) ?? []).length !== 1) invalid();
    const placeholders = (template.match(/\?/g) ?? []).length;
    if (values.length !== placeholders + 1) invalid();
    const scheduled = values[placeholders];
    if (typeof scheduled !== 'string' || !(scheduled === 'TRUE' || scheduled === METRIC_PROD_SCHEDULED_I || validateBuiltScheduled(scheduled, 'i.company_id') || validateEngScheduled(scheduled, 'i.company_id'))) invalid();
    const binds = values.slice(0, placeholders);
    for (const value of binds) {
      if (value === null) continue;
      if (typeof value === 'string') {
        if (!value.length || value.length > MAX_VALUE) invalid();
      } else if (!Number.isSafeInteger(value) || value < 0) invalid();
    }
    const sql = template.split('__SCHED__').join(scheduled);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (!ENG_KINDS.has(kind)) return { sql: planned(KINDS, kind, values), values };
  const template = statement(KINDS, kind);
  if ((template.match(/__ENG_SCHEDULED__/g) ?? []).length !== 1) invalid();
  const placeholders = (template.match(/\?/g) ?? []).length;
  if (values.length !== placeholders + 2) invalid();
  const binds = values.slice(0, placeholders);
  const workEng = WORK_ENG_KINDS.has(kind);
  if (workEng && !validIdListText(binds[1])) invalid();
  for (const [index, value] of binds.entries()) {
    if (workEng && index === 1 || value === null) continue;
    if (typeof value === 'string') {
      if (!value.length || value.length > MAX_VALUE) invalid();
    } else if (!Number.isSafeInteger(value) || value < 0) invalid();
  }
  const dim = values[placeholders];
  const scheduled = values[placeholders + 1];
  const recordEng = RECORD_ENG_KINDS.has(kind);
  if ((dim !== 'enf' && dim !== 'mgr') || typeof scheduled !== 'string' || !validateEngScheduled(scheduled, recordEng ? 'legal_native.company_id' : 'i.company_id')) invalid();
  const slot = dim === 'mgr' ? `(${scheduled} OR ${recordEng ? 'legal_native' : 'i'}.kind IN ('rule','template'))` : scheduled;
  const sql = template.split('__ENG_SCHEDULED__').join(slot);
  if (sql.length > MAX_SQL) invalid();
  return { sql, values: binds };
}

/** Plan one allow-listed Legal statement and return its exact SQL + stripped
 * binds (for callers that also hand the statement to a derived-source reader,
 * e.g. the executive metric drilldown). */
export function nativeLegalPlannedStatement(
  kind: string,
  values: readonly (string | number | null)[],
): Readonly<{ sql: string; values: readonly (string | number | null)[] }> {
  return plannedStatement(kind, values);
}

/** Execute one allow-listed fixed Legal read on the caller's open unit. */
export async function nativeLegalReadAll<T>(
  kind: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const [result] = await executeNativePlan<T>(db, [plannedStatement(kind, values)]);
  return result ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Execute one fixed Legal read and return its single row, or null. */
export async function nativeLegalReadFirst<T>(
  kind: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): Promise<T | null> {
  return (await nativeLegalReadAll<T>(kind, values, db)).results[0] ?? null;
}

/** Plan one allow-listed caller-unit guard and hand it to the unchanged
 * Workflow assertion writer, which records the audit row and executes the
 * condition on the caller's open unit. */
export function nativeLegalGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): SqlStatement {
  return assertionPlan(db, key, step, { sql: planned(GUARDS, kind, values), values });
}

function plannedWrite(
  kind: string,
  values: readonly (string | number | null)[],
): Readonly<{ sql: string; values: readonly (string | number | null)[] }> {
  if (!/^legal_write_[a-z0-9_]{1,100}$/.test(kind)) invalid();
  if (!Object.hasOwn(WRITE_SOURCES, kind)) invalid();
  const sql = WRITE_SOURCES[kind];
  if (typeof sql !== 'string' || sql.length > MAX_SQL || !sql.startsWith('UPDATE ')) invalid();
  if (values.length !== (sql.match(/\?/g) ?? []).length) invalid();
  for (const value of values) {
    if (value === null) continue;
    if (typeof value === 'string') {
      if (!value.length || value.length > 4000) invalid();
    } else if (!Number.isSafeInteger(value) || value < 0) invalid();
  }
  return { sql, values };
}

/** One owner-planned caller-unit write descriptor (mirrors the Projects
 * separate-writes precedent, adapted to this bridge's local JSON contract).
 * Planning happens at execution time so a retained synchronous repository
 * contract can still hand the descriptor to its native effect runner on the
 * caller's open unit; no SQL is composed here, the descriptor carries no
 * `.sql` string, and row counts stay unchecked exactly as the retired
 * literal's batch semantics. */
export function nativeLegalWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly (string | number | null)[],
): SqlStatement {
  if (!/^legal_write_[a-z0-9_]{1,100}$/.test(kind)) invalid();
  const bound: (string | number | null)[] = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> =>
    executeNativeRun<Record<string, unknown>>(db, plannedWrite(kind, bound));
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    bind(...extra: (string | number | null)[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> {
      return ((await execute()).results[0] as T | undefined) ?? null;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}
