import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import type { PostgresDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { featureSpecs } from '@erpx/legal-ui/lib/legal/features';
import contract from '../../../modules/legal/server/src/adapters/package-obligation-plan-sources.json' with {
  type: 'json',
};
import reads from '../../../modules/legal/server/src/adapters/legal-read-plan-sources.json' with {
  type: 'json',
};
import guards from '../../../modules/legal/server/src/adapters/legal-guard-plan-sources.json' with {
  type: 'json',
};
import writes from '../../../modules/legal/server/src/adapters/legal-write-plan-sources.json' with {
  type: 'json',
};
import {nativeLegalPlannedStatement, nativeLegalGuard, nativeLegalReadAll, nativeLegalReadFirst, nativeLegalWriteStatement} from '../../../modules/legal/server/src/adapters/native-legal-read';

vi.mock('server-only', () => ({}));

// Fetch oracle: ports the retired TypeScript planner assembly (validation +
// splices) over the JSON contracts above, served as the owner read-plan
// route. The authoritative planner is Rust (cargo legal tests); this oracle
// only stands in for the HTTP transport in bridge tests.
const oracle = (() => {
const KINDS = reads as unknown as Readonly<Record<string, string>>;
const GUARDS = guards as unknown as Readonly<Record<string, string>>;
const WRITE_SOURCES = writes as unknown as Readonly<Record<string, string>>;
const MAX_SQL = 20_000;
const MAX_VALUE = 200;
const WRITE = /INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|LOCK\s+TABLE|FOR\s+(?:UPDATE|SHARE)|pg_advisory/i;
const KINDS_TYPED: Readonly<Record<string, string>> = reads as unknown as Readonly<Record<string, string>>;
void KINDS_TYPED;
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
 * are trailing binds, validated and stripped by the planner. */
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
  throw { code: 'NATIVE_LEGAL_READ_PLAN_INVALID' };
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
  if (!bindsOk(values)) invalid();
  return sql;
}

/** Positional bind bounds shared by every planner branch: null passes,
 * strings are 1..MAX_VALUE, numbers are safe non-negative integers.
 * `skip` exempts a slot under its own rule (the id-list slot). */
function bindsOk(values: readonly (string | number | null)[], skip?: (index: number) => boolean): boolean {
  for (const [index, value] of values.entries()) {
    if (value === null || skip?.(index)) continue;
    if (typeof value === 'string') {
      if (!value.length || value.length > MAX_VALUE) return false;
    } else if (!Number.isSafeInteger(value) || value < 0) return false;
  }
  return true;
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


/** Visibility and prod-scheduled validation (retire.legal.next-read-
 * family-22): callers pass already-rendered segments (the visibility
 * helper and the scheduled feature predicate); the closed forms are
 * rebuilt here from SEL-built pieces and compared byte-exact, mirroring
 * the Rust planner consts, which remain the byte authority. The metric
 * purchase segment left in family-21 (`validPurchaseSegment` below)
 * follows the same split. */
function validVis(vis: unknown): boolean {
  if (typeof vis !== 'string') return false;
  const head = `i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(${SEL} 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?))`;
  return vis === head || vis === `${head} AND i.kind='request' AND i.created_by=?`;
}
function validProd(scheduled: string, subject: string): boolean {
  return scheduled === `EXISTS(${SEL} 1 FROM company_feature_rollouts f WHERE f.company_id=${subject} AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))`;
}
/** Purchase-segment validation (retire.legal.next-read-family-21): the
 * segment is `TRUE` (metric open only) or the fixed purchase predicate
 * plus a validated scheduled tail, in enforced or manager form.
 * Shape-only here, mirroring `validateBuiltScheduled`; the Rust planner
 * remains authoritative and byte-validates against its METRIC_PROC. */
const PURCHASE_HEAD_PREFIX = `EXISTS(WITH legal_purchase_clock AS MATERIALIZED (${SEL} floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) ${SEL} 1 FROM legal_purchase_clock WHERE ((`;
function schedOk(scheduled: string, subject: string): boolean {
  return scheduled === 'TRUE' || validProd(scheduled, subject) || validateBuiltScheduled(scheduled, subject) || validateEngScheduled(scheduled, subject);
}
function validFragmentScheduled(scheduled: string): boolean {
  return schedOk(scheduled, 'i.company_id');
}
function validPurchaseSegment(segment: unknown, allowTrue: boolean): boolean {
  if (typeof segment !== 'string' || !segment.length || segment.length > 32768) return false;
  if (segment === 'TRUE') return allowTrue;
  const head = (part: string): boolean => part.startsWith(PURCHASE_HEAD_PREFIX) && part.endsWith('))))))');
  const mgrTail = " OR i.kind IN ('rule','template'))";
  if (segment.endsWith(mgrTail)) {
    for (let i = segment.lastIndexOf(' AND ('); i >= 0; i = segment.lastIndexOf(' AND (', i - 1)) {
      if (head(segment.slice(0, i)) && validFragmentScheduled(segment.slice(i + 6, -mgrTail.length))) return true;
    }
    return false;
  }
  for (let i = segment.lastIndexOf(' AND '); i >= 0; i = segment.lastIndexOf(' AND ', i - 1)) {
    if (head(segment.slice(0, i)) && validFragmentScheduled(segment.slice(i + 5))) return true;
  }
  return false;
}
/** Runtime-capability fragment templates (retire.legal.next-read-family-11):
 * the settings probe splices one validated scheduled segment scoped to
 * `runtime_legal_settings.company_id` (the segment the retired TS adapter
 * rendered into this slot; the fixed kinds had hardcoded TRUE). The prod
 * form is validated by subject (`validProd`), so no new statement
 * literal enters this bridge. */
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
 * same `__SCHED__` slot scoped to `i.company_id` (the prod-scheduled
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
const METRIC_LABELS_OBLIGATIONS: readonly string[] = ['s.state', "coalesce(to_char(to_date(s.due_date,'YYYY-MM-DD'),'YYYY-MM'),'No due date')", 's.category'];
const METRIC_LABELS_HOLDS: readonly string[] = ['h.state', 'i.kind'];

/** Id-list slot validator: a non-empty comma-joined id list whose every
 * token is a non-empty bounded id (DB-generated ids never contain
 * commas), total <=1MiB. Mirrors `valid_id_list_text` in Rust. */
function validIdListText(value: string | number | null): boolean {
  if (typeof value !== 'string' || !value.length || value.length > 1_048_576) return false;
  return value.split(',').every(token => token.length >= 1 && token.length <= MAX_VALUE);
}

/** One trailing validated scheduled slot spliced into a `__SCHED__`
 * template (runtime-capability, invitation-share, portal-enforced,
 * released-item and work-rows kinds). `idList` kinds keep the
 * comma-joined id-list slot at position 1 under its token-wise rule. */
function schedPlan(
  kind: string,
  values: readonly (string | number | null)[],
  subject: string,
  idList = false,
): Readonly<{ sql: string; values: readonly (string | number | null)[] }> {
  const template = statement(KINDS, kind);
  if ((template.match(/__SCHED__/g) ?? []).length !== 1) invalid();
  const placeholders = (template.match(/\?/g) ?? []).length;
  if (values.length !== placeholders + 1 || (idList && placeholders < 2)) invalid();
  const scheduled = values[placeholders];
  if (typeof scheduled !== 'string' || !schedOk(scheduled, subject)) invalid();
  const binds = values.slice(0, placeholders);
  if (idList && !validIdListText(binds[1])) invalid();
  if (!bindsOk(binds, index => idList && index === 1)) invalid();
  const sql = template.split('__SCHED__').join(scheduled);
  if (sql.length > MAX_SQL) invalid();
  return { sql, values: binds };
}

function plannedStatement(
  kind: string,
  values: readonly (string | number | null)[],
): Readonly<{ sql: string; values: readonly (string | number | null)[] }> {
  if (OPS_FRAGMENT_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    const enf = kind === 'legal_rd_ops_register_rows_enf';
    if ((template.match(/__TABLE__/g) ?? []).length !== 1 || (template.match(/__VISIBILITY__/g) ?? []).length !== 1 || (template.match(/__SCHED__/g) ?? []).length !== (enf ? 1 : 0)) invalid();
    const trailing = enf ? 3 : 2;
    if (values.length < trailing) invalid();
    const totalBinds = values.length - trailing;
    const table = values[totalBinds];
    if (typeof table !== 'string' || !OPS_TABLES.includes(table)) invalid();
    const vis = values[totalBinds + 1];
    if (!validVis(vis)) invalid();
    if ((vis as string).split('?').length - 1 + ((template.match(/\?/g) ?? []).length) !== totalBinds) invalid();
    let purchase = '';
    if (enf) {
      const segment = values[totalBinds + 2];
      if (!validPurchaseSegment(segment, false)) invalid();
      purchase = segment as string;
    }
    const binds = values.slice(0, totalBinds);
    if (!bindsOk(binds)) invalid();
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
    const trailing = hasLabel ? 3 : 2;
    if (values.length < trailing) invalid();
    const totalBinds = values.length - trailing;
    const vis = values[totalBinds];
    if (!validVis(vis)) invalid();
    if ((vis as string).split('?').length - 1 + placeholders !== totalBinds) invalid();
    const segment = values[totalBinds + 1];
    if (!validPurchaseSegment(segment, true)) invalid();
    const purchase = segment as string;
    let label: string | null = null;
    if (hasLabel) {
      label = values[totalBinds + 2] as string;
      const allowed = kind === 'legal_rd_metric_obligations' ? METRIC_LABELS_OBLIGATIONS : METRIC_LABELS_HOLDS;
      if (typeof label !== 'string' || !allowed.includes(label)) invalid();
    }
    const binds = values.slice(0, totalBinds);
    if (!bindsOk(binds)) invalid();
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
    if (!bindsOk(binds, index => workBuilt && index === 1)) invalid();
    const sql = template.split('__BUILT_SCHEDULED__').join(scheduled);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (WORK_ROWS_SCHED_KINDS.has(kind)) return schedPlan(kind, values, 'i.company_id', true);
  if (WORK_KINDS.has(kind)) {
    const sql = statement(KINDS, kind);
    if (values.length !== (sql.match(/\?/g) ?? []).length || values.length < 2) invalid();
    if (!validIdListText(values[1])) invalid();
    if (!bindsOk(values, index => index === 1)) invalid();
    return { sql, values };
  }
  if (RUNTIME_CAPABILITY_KINDS.has(kind) || INVITATION_SHARE_KINDS.has(kind)) return schedPlan(kind, values, 'runtime_legal_settings.company_id');
  if (PORTAL_ENFORCED_SCHED_KINDS.has(kind)) return schedPlan(kind, values, 'i.company_id');
  if (READ_SCOPE_ENFORCED_SCHED_KINDS.has(kind)) {
    const template = statement(KINDS, kind);
    if ((template.match(/__SCHED__/g) ?? []).length !== 1) invalid();
    const placeholders = (template.match(/\?/g) ?? []).length;
    if (values.length !== placeholders + 2) invalid();
    const dim = values[placeholders];
    const scheduled = values[placeholders + 1];
    if ((dim !== 'enf' && dim !== 'mgr') || typeof scheduled !== 'string' || !schedOk(scheduled, 'i.company_id')) invalid();
    const binds = values.slice(0, placeholders);
    if (!bindsOk(binds)) invalid();
    const segment = dim === 'mgr' ? `(${scheduled} OR i.kind IN ('rule','template'))` : scheduled;
    const sql = template.split('__SCHED__').join(segment);
    if (sql.length > MAX_SQL) invalid();
    return { sql, values: binds };
  }
  if (RELEASED_ITEM_SCHED_KINDS.has(kind)) return schedPlan(kind, values, 'i.company_id');
  if (!ENG_KINDS.has(kind)) return { sql: planned(KINDS, kind, values), values };
  const template = statement(KINDS, kind);
  if ((template.match(/__ENG_SCHEDULED__/g) ?? []).length !== 1) invalid();
  const placeholders = (template.match(/\?/g) ?? []).length;
  if (values.length !== placeholders + 2) invalid();
  const binds = values.slice(0, placeholders);
  const workEng = WORK_ENG_KINDS.has(kind);
  if (workEng && !validIdListText(binds[1])) invalid();
  if (!bindsOk(binds, index => workEng && index === 1)) invalid();
  const dim = values[placeholders];
  const scheduled = values[placeholders + 1];
  const recordEng = RECORD_ENG_KINDS.has(kind);
  if ((dim !== 'enf' && dim !== 'mgr') || typeof scheduled !== 'string' || !validateEngScheduled(scheduled, recordEng ? 'legal_native.company_id' : 'i.company_id')) invalid();
  const slot = dim === 'mgr' ? `(${scheduled} OR ${recordEng ? 'legal_native' : 'i'}.kind IN ('rule','template'))` : scheduled;
  const sql = template.split('__ENG_SCHEDULED__').join(slot);
  if (sql.length > MAX_SQL) invalid();
  return { sql, values: binds };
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
return {
  planRead(kind: string, values: readonly (string | number | null)[]) {
    if (kind === 'legal_package_obligations') {
      if (values.length !== 2) invalid();
      const c = values[0], n = values[1];
      if (typeof c !== 'string' || !c.length || c.length > 200) invalid();
      if (typeof n !== 'number' || !Number.isSafeInteger(n) || n < 0) invalid();
      return { sql: contract.sql, values: [...values] };
    }
    return plannedStatement(kind, values);
  },
  planGuard(kind: string, values: readonly (string | number | null)[]) {
    return { sql: planned(GUARDS, kind, values), values: [...values] };
  },
  planWrite(kind: string, values: readonly (string | number | null)[]) {
    return plannedWrite(kind, values);
  },
};
})();

const wave3Bodies: { kind?: unknown; values?: unknown }[] = [];
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

beforeAll(() => {
  process.env.ERPX_NATIVE_LEGAL_READ_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44995',
    timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
  });
  process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44995',
    timeoutMs: 1000,
    systemHoldingId: 'h001',
  });
  vi.stubGlobal('fetch', async (input: unknown, init?: { body?: unknown }) => {
    const url = String(input);
    const body = JSON.parse(String(init?.body ?? '{}')) as { kind: string; values: (string | number | null)[] };
    if (url.includes('wave3-execute')) {
      wave3Bodies.push(body);
      return jsonResponse({ data: { changes: 1 } });
    }
    const branch = url.includes('guard-plan') ? 'guard' : url.includes('write-plan') ? 'write' : 'read';
    try {
      const planned = branch === 'guard'
        ? oracle.planGuard(body.kind, body.values)
        : branch === 'write'
          ? oracle.planWrite(body.kind, body.values)
          : oracle.planRead(body.kind, body.values);
      return jsonResponse({ data: { kind: body.kind, statement: planned } });
    } catch {
      return jsonResponse(
        { error: { code: 'NATIVE_LEGAL_READ_PLAN_INVALID', message: 'The native Legal read plan was invalid.' } },
        422,
      );
    }
  });
});

afterAll(() => {
  vi.unstubAllGlobals();
  delete process.env.ERPX_NATIVE_LEGAL_READ_CONFIG;
  delete process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG;
});

type Call = { sql: string; binds: unknown[] };

function fake(facts: unknown[]) {
  const calls: Call[] = [];
  const result = () => ({ results: facts, success: true, meta: { changes: 0, duration: 0 } });
  const statement = (sql: string) => ({
    run: async () => {
      calls.push({ sql, binds: [] });
      return { success: true };
    },
    all: async () => {
      calls.push({ sql, binds: [] });
      return result();
    },
    first: async () => {
      calls.push({ sql, binds: [] });
      return facts[0] ?? null;
    },
    bind: (...binds: unknown[]) => ({
      run: async () => {
        calls.push({ sql, binds });
        return { success: true };
      },
      all: async () => {
        calls.push({ sql, binds });
        return result();
      },
      first: async () => {
        calls.push({ sql, binds });
        return facts[0] ?? null;
      },
    }),
  });
  return { database: { prepare: statement } as unknown as SqlDatabase, calls };
}

function owner(database: SqlDatabase): PostgresDatabase {
  return {
    assertActiveTransaction() {},
    transaction: async <T>(run: (transaction: SqlDatabase) => Promise<T>) => run(database),
  } as unknown as PostgresDatabase;
}

const input = (now: number) => ({
  companyId: 'company-a',
  packageId: 'legal',
  packageVersion: 1,
  moduleId: 'legal',
  now,
});

describe('native Legal package-obligation cutover', () => {
  it('returns the owner contract and binds only the Company and clock', async () => {
    const { nativeLegalPackageObligationPlan } = await import(
      '../../../modules/legal/server/src/adapters/native-legal-package-obligations'
    );
    const plan = await nativeLegalPackageObligationPlan('company-a', 123);
    expect(plan).toEqual({ sql: contract.sql, values: ['company-a', 123] });
    expect(plan.sql.startsWith('WITH scope AS(')).toBe(true);
    expect(plan.sql.endsWith('ORDER BY kind,id,fact')).toBe(true);
    expect(plan.sql.match(/\?/g) ?? []).toHaveLength(2);
    expect(plan.sql).toContain('legal_intake_questions');
    expect(plan.sql).toContain("'retention-policy'");
    expect(plan.sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE \w+ SET|LOCK TABLE|FOR UPDATE|FOR SHARE/i);
  });

  it('matches the retired TypeScript statement after whitespace normalization', () => {
    const features = Object.values(featureSpecs)
      .map(
        spec =>
          `SELECT '${spec.table}' kind,f.id,to_jsonb(f)::text fact FROM ${spec.table} f LEFT JOIN legal_items i ON i.id=f.item_id,scope WHERE (i.company_id=scope.company_id OR i.id IS NULL) AND (i.id IS NULL OR f.state NOT IN ('completed','closed','cancelled','acknowledged','waived','accepted','billed') AND NOT(f.category='custody' AND f.state='received'))`,
      )
      .join(' UNION ALL ');
    const retired = `WITH scope AS(SELECT ?::text company_id,?::bigint now_ms)
 SELECT 'item' kind,i.id,to_jsonb(i)::text fact FROM legal_items i,scope WHERE i.company_id=scope.company_id AND i.state NOT IN ('archived','closed','completed','expired','terminated','cancelled','rejected')
 UNION ALL ${features}
 UNION ALL SELECT 'hold',h.id,to_jsonb(h)::text FROM legal_holds h LEFT JOIN legal_items i ON i.id=h.item_id,scope WHERE (i.company_id=scope.company_id OR i.id IS NULL) AND h.state<>'released'
 UNION ALL SELECT 'share',s.id,to_jsonb(s)::text FROM legal_shares s LEFT JOIN legal_items i ON i.id=s.item_id LEFT JOIN legal_documents d ON d.id=s.document_id AND d.item_id=s.item_id,scope WHERE (i.company_id=scope.company_id OR i.id IS NULL) AND (i.id IS NULL OR d.id IS NULL OR s.revoked_at IS NULL AND s.expires_at>scope.now_ms)
 UNION ALL SELECT 'executed-review',e.id,to_jsonb(e)::text FROM legal_executed_copies e LEFT JOIN legal_items i ON i.id=e.item_id LEFT JOIN legal_documents d ON d.id=e.document_id AND d.item_id=e.item_id,scope WHERE (i.company_id=scope.company_id OR i.id IS NULL) AND (i.id IS NULL OR d.id IS NULL OR e.state<>'confirmed')
 UNION ALL SELECT 'approval',r.item_id,to_jsonb(r)::text FROM legal_approval_routes r LEFT JOIN legal_items i ON i.id=r.item_id,scope WHERE (i.company_id=scope.company_id OR i.id IS NULL) AND (i.id IS NULL OR i.state IN ('review','approval','signing'))
 UNION ALL SELECT 'ai-job',j.id,to_jsonb(j)::text FROM legal_ai_proposals j LEFT JOIN legal_items i ON i.id=j.item_id,scope WHERE (i.company_id=scope.company_id OR i.id IS NULL) AND (i.id IS NULL OR j.state IN ('queued','running','proposed'))
 UNION ALL SELECT 'processing-job',j.id,to_jsonb(j)::text FROM legal_processing_jobs j LEFT JOIN legal_items i ON i.id=j.item_id,scope WHERE (j.company_id=scope.company_id OR i.company_id=scope.company_id) AND (i.id IS NULL OR i.company_id<>j.company_id OR j.state IN ('queued','running'))
 UNION ALL SELECT 'invitation-job',j.id,to_jsonb(j)::text FROM legal_invitation_jobs j LEFT JOIN legal_shares s ON s.id=j.share_id LEFT JOIN legal_items i ON i.id=s.item_id,scope WHERE (i.company_id=scope.company_id OR i.id IS NULL) AND (i.id IS NULL OR j.state IN ('queued','running'))
 UNION ALL SELECT 'destruction',d.id,to_jsonb(d)::text FROM legal_destructions d LEFT JOIN legal_items i ON i.id=d.item_id,scope WHERE (i.company_id=scope.company_id OR i.id IS NULL) AND (i.id IS NULL OR d.state NOT IN ('completed','cancelled','rejected'))
 UNION ALL SELECT 'intake-form',f.id,to_jsonb(f)::text FROM legal_intake_forms f,scope WHERE f.company_id=scope.company_id AND f.state='draft'
 UNION ALL SELECT 'retention-policy',p.id,to_jsonb(p)::text FROM legal_retention_policies p,scope WHERE p.company_id=scope.company_id AND p.state='draft'
 ORDER BY kind,id,fact`;
    const normalize = (sql: string) => sql.replace(/\s+/g, ' ').trim();
    expect(normalize(contract.sql)).toBe(normalize(retired));
  });

  it('executes the owner contract on the caller unit and keeps the retained evidence shape', async () => {
    const facts = [{ kind: 'retention-policy', id: 'policy-one', fact: '{"id":"policy-one"}' }];
    const { database, calls } = fake(facts);
    const db = owner(database);
    const { legalPackageObligations } = await import(
      '../../../modules/legal/server/src/public/package-obligations'
    );
    const { lockLegalPackageObligationSources } = await import(
      '../../../modules/legal/server/src/adapters/package-obligations'
    );
    const { withPackageSettlementSources } = await import(
      '../../../modules/commercial/server/src/public/package-settlement-sources'
    );
    const result = await withPackageSettlementSources(
      db,
      'company-a',
      [lock => lockLegalPackageObligationSources(db, lock)],
      transaction => legalPackageObligations(db, transaction, input(123)),
    );
    expect(Object.keys(result).sort()).toEqual(
      ['companyId', 'moduleId', 'observedAt', 'outstanding', 'packageId', 'revision'].sort(),
    );
    expect(result).toMatchObject({
      companyId: 'company-a',
      moduleId: 'legal',
      packageId: 'legal',
      observedAt: 123,
      outstanding: 1,
    });
    expect(result.revision).toBe(
      createHash('sha256')
        .update(
          JSON.stringify({
            companyId: 'company-a',
            packageId: 'legal',
            packageVersion: 1,
            facts,
          }),
        )
        .digest('hex'),
    );
    expect(calls).toContainEqual({ sql: contract.sql, binds: ['company-a', 123] });
  });

  it('fails closed on an invalid scope', async () => {
    const { nativeLegalPackageObligationPlan } = await import(
      '../../../modules/legal/server/src/adapters/native-legal-package-obligations'
    );
    for (const [company, now] of [
      ['', 1],
      ['x'.repeat(201), 1],
      ['company-a', -1],
      ['company-a', Number.MAX_SAFE_INTEGER + 1],
    ] as const)
      await expect(nativeLegalPackageObligationPlan(company, now)).rejects.toMatchObject({
        status: 422,
        code: 'LEGAL_PACKAGE_OBLIGATION_SCOPE_REQUIRED',
      });
  });

  it('refuses the read without the settlement source lock', async () => {
    const { database } = fake([]);
    const db = owner(database);
    const { legalPackageObligations } = await import(
      '../../../modules/legal/server/src/public/package-obligations'
    );
    await expect(legalPackageObligations(db, database, input(123))).rejects.toThrow(
      'LEGAL_PACKAGE_OBLIGATION_SOURCE_REQUIRED',
    );
  });

  it('keeps the statement in the native owner contract and out of TypeScript', async () => {
    const [plan, sources] = await Promise.all([
      readFile(
        new URL(
          '../../../modules/legal/server/src/adapters/native_read_plan.rs',
          import.meta.url,
        ),
        'utf8',
      ),
      readFile(
        new URL(
          '../../../modules/legal/server/src/adapters/package-obligation-plan-sources.json',
          import.meta.url,
        ),
        'utf8',
      ),
    ]);
    expect(plan).toContain('pub const RD_PACKAGE_OBLIGATIONS');
    expect(plan).toContain('include_str!("package-obligation-plan-sources.json")');
    expect(plan).toContain('package_obligation_plan_sql');
    for (const table of [
      'legal_case_events',
      'legal_compliance_actions',
      'legal_privacy_cases',
      'legal_corporate_actions',
      'legal_ip_actions',
      'legal_counsel_entries',
      'legal_obligation_schedule',
      'legal_custody_events',
      'legal_policy_acknowledgements',
      'legal_intake_questions',
    ])
      expect(sources).toContain(table);
    expect(sources).toContain("'retention-policy'");
    expect(sources).toContain(' ORDER BY kind,id,fact');
  });

  it('retirement:ts-statements is BEFORE=41 -> AFTER=15', async () => {
    const [adapter, client] = await Promise.all([
      readFile(
        new URL('../../../modules/legal/server/src/adapters/package-obligations.ts', import.meta.url),
        'utf8',
      ),
      readFile(
        new URL(
          '../../../modules/legal/server/src/adapters/native-legal-package-obligations.ts',
          import.meta.url,
        ),
        'utf8',
      ),
    ]);
    expect(adapter.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(client.match(/SELECT /g) ?? []).toHaveLength(0);
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(path);
        else if (entry.name.endsWith('.ts'))
          total += ((await readFile(path, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(resolve(__dirname, '../../../modules/legal/server/src'));
    expect(total).toBeLessThan(41);
    // Fam22 removed the visibility/prod-scheduled planner consts from
    // native-legal-read.ts; the legal TS census now reads zero.
    expect(total).toBe(0);
  });
});

const fixedKinds = [
  'legal_rd_portal_document_summary',
  'legal_rd_portal_comments',
  'legal_rd_portal_envelopes',
  'legal_rd_portal_billing',
  'legal_rd_portal_document',
  'legal_rd_portal_receipt',
  'legal_rd_portal_enabled',
  'legal_rd_portal_actionable_envelope',
  'legal_rd_portal_upload_receipt',
  'legal_rd_portal_item',
  'legal_rd_portal_retention_frozen',
  'legal_rd_service_documents',
  'legal_rd_service_events',
  'legal_rd_service_members',
  'legal_rd_service_comments',
  'legal_rd_service_envelopes',
  'legal_rd_service_signers',
  'legal_rd_service_shares',
  'legal_rd_law_inspection_ocr',
  'legal_rd_law_source_active',
  'legal_rd_law_source_check_pending',
  'legal_rd_law_revision_approved',
  'legal_rd_law_applicability_point',
  'legal_rd_ops_documents',
  'legal_rd_ops_events',
  'legal_rd_ops_accesses',
  'legal_rd_ops_retention',
  'legal_rd_next_document_version',
  'legal_rd_approved_version',
  'legal_rd_document',
  'legal_rd_document_disposed',
  'legal_rd_document_destroying',
  'legal_rd_item_image',
  'legal_rd_settings_enabled',
  'legal_rd_service_submissions',
  'legal_rd_member_edit_point',
  'legal_rd_eligible_probe',
  'legal_rd_ops_envelopes',
  'legal_rd_ops_feature_history',
  'legal_rd_ops_proposed_ai',
  'legal_rd_document_submission',
  'legal_rd_command_receipt',
  'legal_rd_law_review',
  'legal_rd_law_text_review',
  'legal_rd_retention_policy',
  'legal_rd_retention_policy_approved',
  'legal_rd_retention_assignment_eligible',
  'legal_rd_retention_destruction',
  'legal_rd_signing_envelope',
  'legal_rd_destruction_assignment_eligible',
  'legal_rd_law_source',
  'legal_rd_law_source_check_unchanged',
  'legal_rd_runtime_preservation',
  'legal_rd_runtime_minio_preservation',
  'legal_rd_settings_ai_enabled',
  'legal_rd_settings_enabled_ai',
  'legal_rd_fact_request',
  'legal_rd_fact_matter',
  'legal_rd_fact_contract',
  'legal_rd_fact_obligation',
  'legal_rd_fact_compliance',
  'legal_rd_fact_license',
  'legal_rd_fact_corporate',
  'legal_rd_fact_ip',
  'legal_rd_fact_privacy',
  'legal_rd_fact_counsel',
  'legal_rd_fact_template',
  'legal_rd_fact_rule',
  'legal_rd_configuration_settings',
  'legal_rd_configuration_intake_form',
  'legal_rd_configuration_retention_policy',
  'legal_rd_member_present',
  'legal_rd_document_item_pair',
  'legal_rd_counsel_conflict',
  'legal_rd_counsel_fees',
  'legal_rd_intake_form',
  'legal_rd_intake_form_approved',
  'legal_rd_authority',
  'legal_rd_item_kind',
  'legal_rd_record_workspace_guard_n_true_enf_prod',
  'legal_rd_record_workspace_guard_r_true_enf_prod',
  'legal_rd_record_workspace_guard_n_true_mgr_prod',
  'legal_rd_record_workspace_guard_r_true_mgr_prod',
  'legal_rd_record_workspace_guard_n_false_enf_prod',
  'legal_rd_record_workspace_guard_r_false_enf_prod',
  'legal_rd_record_workspace_guard_n_false_mgr_prod',
  'legal_rd_record_workspace_guard_r_false_mgr_prod',
  'legal_rd_record_workspace_guard_n_true_eng',
  'legal_rd_record_workspace_guard_r_true_eng',
  'legal_rd_record_workspace_guard_n_false_eng',
  'legal_rd_record_workspace_guard_r_false_eng',
  'legal_rd_work_rows_n_enf',
  'legal_rd_work_rows_n_mgr',
  'legal_rd_work_rows_r_enf',
  'legal_rd_work_rows_r_mgr',
  'legal_rd_work_rows_n_enf_prod',
  'legal_rd_work_rows_n_mgr_prod',
  'legal_rd_work_rows_r_enf_prod',
  'legal_rd_work_rows_r_mgr_prod',
  'legal_rd_work_rows_n_enf_built',
  'legal_rd_work_rows_n_mgr_built',
  'legal_rd_work_rows_r_enf_built',
  'legal_rd_work_rows_r_mgr_built',
  'legal_rd_knowledge_document_available_n_enf_prod',
  'legal_rd_knowledge_document_available_r_enf_prod',
  'legal_rd_knowledge_document_available_n_mgr_prod',
  'legal_rd_knowledge_document_available_r_mgr_prod',
  'legal_rd_knowledge_document_available_n_enf_built',
  'legal_rd_knowledge_document_available_r_enf_built',
  'legal_rd_knowledge_document_available_n_mgr_built',
  'legal_rd_knowledge_document_available_r_mgr_built',
  'legal_rd_knowledge_document_available_n_eng',
  'legal_rd_knowledge_document_available_r_eng',
  'legal_rd_work_rows_n_eng',
  'legal_rd_work_rows_r_eng',
  'legal_rd_metric_records',
  'legal_rd_metric_contract_value',
  'legal_rd_metric_exposure',
  'legal_rd_metric_obligations',
  'legal_rd_metric_holds',
  'legal_rd_ops_register_rows_open',
  'legal_rd_ops_register_rows_enf',
  'legal_rd_record_workspace_guard_n_true_enf_built',
  'legal_rd_record_workspace_guard_n_true_mgr_built',
  'legal_rd_record_workspace_guard_n_false_enf_built',
  'legal_rd_record_workspace_guard_n_false_mgr_built',
  'legal_rd_record_workspace_guard_r_true_enf_built',
  'legal_rd_record_workspace_guard_r_true_mgr_built',
  'legal_rd_record_workspace_guard_r_false_enf_built',
  'legal_rd_record_workspace_guard_r_false_mgr_built',
  'legal_rd_settings_enabled_flag',
  'legal_rd_retention_execution_source',
  'legal_rd_destruction_drain',
  'legal_rd_evidence_attachment_link',
  'legal_rd_portal_access_audit',
  'legal_rd_manager_available',
  'legal_rd_retention_same_person',
  'legal_rd_retention_authorization',
  'legal_rd_retention_hold_active',
  'legal_rd_destruction_documents',
  'legal_rd_destruction_uploads',
  'legal_rd_destruction_document_current',
  'legal_rd_destruction_upload_current',
  'legal_rd_portal_snapshot_image_open',
  'legal_rd_portal_snapshot_image_enforced',
  'legal_rd_portal_share_source',
  'legal_rd_portal_receipt_owner',
  'legal_rd_portal_release_probe',
  'legal_rd_feature_count_case_events',
  'legal_rd_feature_list_case_events',
  'legal_rd_feature_row_case_events',
  'legal_rd_feature_owner_case_events',
  'legal_rd_feature_count_compliance_actions',
  'legal_rd_feature_list_compliance_actions',
  'legal_rd_feature_row_compliance_actions',
  'legal_rd_feature_owner_compliance_actions',
  'legal_rd_feature_count_privacy_cases',
  'legal_rd_feature_list_privacy_cases',
  'legal_rd_feature_row_privacy_cases',
  'legal_rd_feature_owner_privacy_cases',
  'legal_rd_feature_count_corporate_actions',
  'legal_rd_feature_list_corporate_actions',
  'legal_rd_feature_row_corporate_actions',
  'legal_rd_feature_owner_corporate_actions',
  'legal_rd_feature_count_ip_actions',
  'legal_rd_feature_list_ip_actions',
  'legal_rd_feature_row_ip_actions',
  'legal_rd_feature_owner_ip_actions',
  'legal_rd_feature_count_counsel_entries',
  'legal_rd_feature_list_counsel_entries',
  'legal_rd_feature_row_counsel_entries',
  'legal_rd_feature_owner_counsel_entries',
  'legal_rd_feature_count_obligation_schedule',
  'legal_rd_feature_list_obligation_schedule',
  'legal_rd_feature_row_obligation_schedule',
  'legal_rd_feature_owner_obligation_schedule',
  'legal_rd_feature_count_custody_events',
  'legal_rd_feature_list_custody_events',
  'legal_rd_feature_row_custody_events',
  'legal_rd_feature_owner_custody_events',
  'legal_rd_feature_count_policy_acknowledgements',
  'legal_rd_feature_list_policy_acknowledgements',
  'legal_rd_feature_row_policy_acknowledgements',
  'legal_rd_feature_owner_policy_acknowledgements',
  'legal_rd_feature_count_intake_questions',
  'legal_rd_feature_list_intake_questions',
  'legal_rd_feature_row_intake_questions',
  'legal_rd_feature_owner_intake_questions',
  'legal_rd_attachment_file_preservations',
  'legal_rd_backfill_attachment_documents',
  'legal_rd_backfill_attachment_external',
  'legal_rd_queued_job_ai',
  'legal_rd_queued_job_processing',
  'legal_rd_queued_processing_source_guard',
  'legal_rd_runtime_capability',
  'legal_rd_runtime_capability_ai',
  'legal_rd_runtime_health',
  'legal_rd_visible_item',
  'legal_rd_visible_item_request',
  'legal_rd_portal_share_open',
  'legal_rd_portal_share_enforced',
  'legal_rd_portal_shares_open',
  'legal_rd_portal_shares_enforced',
  'legal_rd_attachment_purchase_source',
  'legal_rd_canonical_attachment_image',
  'legal_rd_canonical_current_scope_base',
  'legal_rd_canonical_current_scope_auth',
  'legal_rd_canonical_current_scope_hr',
  'legal_rd_canonical_current_scope_both',
  'legal_rd_invitation_share',
  'legal_rd_invitation_share_enforced',
  'legal_rd_service_items_n_open',
  'legal_rd_service_items_n_enf',
  'legal_rd_service_total_n_open',
  'legal_rd_service_total_n_enf',
  'legal_rd_service_counts_n_open',
  'legal_rd_service_counts_n_enf',
  'legal_rd_service_holds_n',
  'legal_rd_service_links_n',
  'legal_rd_service_items_r_open',
  'legal_rd_service_items_r_enf',
  'legal_rd_service_total_r_open',
  'legal_rd_service_total_r_enf',
  'legal_rd_service_counts_r_open',
  'legal_rd_service_counts_r_enf',
  'legal_rd_service_holds_r',
  'legal_rd_service_links_r',
  'legal_rd_ops_hold_preview_n_open',
  'legal_rd_ops_hold_preview_n_enf',
  'legal_rd_ops_hold_preview_r_open',
  'legal_rd_ops_hold_preview_r_enf',
  'legal_rd_evidence_document_available',
  'legal_rd_ops_signer_access',
  'legal_rd_purchase_released_item',
  'legal_rd_purchase_released_item_holding_manager',
  'legal_rd_purchase_authority_ai',
  'legal_rd_purchase_authority_approve',
  'legal_rd_purchase_authority_create',
  'legal_rd_purchase_authority_destroy',
  'legal_rd_purchase_authority_edit',
  'legal_rd_purchase_authority_hold',
  'legal_rd_purchase_authority_hold_release',
  'legal_rd_purchase_authority_manage',
  'legal_rd_purchase_authority_read',
  'legal_rd_purchase_authority_review',
  'legal_rd_purchase_authority_share',
  'legal_rd_purchase_source_witness_request',
  'legal_rd_purchase_source_witness_matter',
  'legal_rd_purchase_source_witness_contract',
  'legal_rd_purchase_source_witness_obligation',
  'legal_rd_purchase_source_witness_compliance',
  'legal_rd_purchase_source_witness_license',
  'legal_rd_purchase_source_witness_corporate',
  'legal_rd_purchase_source_witness_ip',
  'legal_rd_purchase_source_witness_privacy',
  'legal_rd_purchase_source_witness_counsel',
  'legal_rd_purchase_source_witness_template',
  'legal_rd_purchase_source_witness_rule',
  'legal_rd_integrations_records_n_open',
  'legal_rd_integrations_records_n_enf',
  'legal_rd_integrations_records_n_mgr',
  'legal_rd_integrations_records_r_open',
  'legal_rd_integrations_records_r_enf',
  'legal_rd_integrations_records_r_mgr',
  'legal_rd_integrations_approvals_n_open',
  'legal_rd_integrations_approvals_n_enf',
  'legal_rd_integrations_approvals_n_mgr',
  'legal_rd_integrations_approvals_r_open',
  'legal_rd_integrations_approvals_r_enf',
  'legal_rd_integrations_approvals_r_mgr',
  'legal_rd_integrations_calendar_n_open',
  'legal_rd_integrations_calendar_n_enf',
  'legal_rd_integrations_calendar_n_mgr',
  'legal_rd_integrations_calendar_r_open',
  'legal_rd_integrations_calendar_r_enf',
  'legal_rd_integrations_calendar_r_mgr',
  'legal_rd_evidence_obligation_search_n_open',
  'legal_rd_evidence_obligation_search_n_open_q',
  'legal_rd_evidence_obligation_search_n_open_c',
  'legal_rd_evidence_obligation_search_n_open_qc',
  'legal_rd_evidence_obligation_search_n_enf',
  'legal_rd_evidence_obligation_search_n_enf_q',
  'legal_rd_evidence_obligation_search_n_enf_c',
  'legal_rd_evidence_obligation_search_n_enf_qc',
  'legal_rd_evidence_obligation_search_n_mgr',
  'legal_rd_evidence_obligation_search_n_mgr_q',
  'legal_rd_evidence_obligation_search_n_mgr_c',
  'legal_rd_evidence_obligation_search_n_mgr_qc',
  'legal_rd_evidence_obligation_search_r_open',
  'legal_rd_evidence_obligation_search_r_open_q',
  'legal_rd_evidence_obligation_search_r_open_c',
  'legal_rd_evidence_obligation_search_r_open_qc',
  'legal_rd_evidence_obligation_search_r_enf',
  'legal_rd_evidence_obligation_search_r_enf_q',
  'legal_rd_evidence_obligation_search_r_enf_c',
  'legal_rd_evidence_obligation_search_r_enf_qc',
  'legal_rd_evidence_obligation_search_r_mgr',
  'legal_rd_evidence_obligation_search_r_mgr_q',
  'legal_rd_evidence_obligation_search_r_mgr_c',
  'legal_rd_evidence_obligation_search_r_mgr_qc',
  'legal_rd_evidence_obligation_point_n_open',
  'legal_rd_evidence_obligation_point_n_enf',
  'legal_rd_evidence_obligation_point_n_mgr',
  'legal_rd_evidence_obligation_point_r_open',
  'legal_rd_evidence_obligation_point_r_enf',
  'legal_rd_evidence_obligation_point_r_mgr',
  'legal_rd_evidence_hold_search_n_open',
  'legal_rd_evidence_hold_search_n_open_q',
  'legal_rd_evidence_hold_search_n_open_c',
  'legal_rd_evidence_hold_search_n_open_qc',
  'legal_rd_evidence_hold_search_n_enf',
  'legal_rd_evidence_hold_search_n_enf_q',
  'legal_rd_evidence_hold_search_n_enf_c',
  'legal_rd_evidence_hold_search_n_enf_qc',
  'legal_rd_evidence_hold_search_n_mgr',
  'legal_rd_evidence_hold_search_n_mgr_q',
  'legal_rd_evidence_hold_search_n_mgr_c',
  'legal_rd_evidence_hold_search_n_mgr_qc',
  'legal_rd_evidence_hold_search_r_open',
  'legal_rd_evidence_hold_search_r_open_q',
  'legal_rd_evidence_hold_search_r_open_c',
  'legal_rd_evidence_hold_search_r_open_qc',
  'legal_rd_evidence_hold_search_r_enf',
  'legal_rd_evidence_hold_search_r_enf_q',
  'legal_rd_evidence_hold_search_r_enf_c',
  'legal_rd_evidence_hold_search_r_enf_qc',
  'legal_rd_evidence_hold_search_r_mgr',
  'legal_rd_evidence_hold_search_r_mgr_q',
  'legal_rd_evidence_hold_search_r_mgr_c',
  'legal_rd_evidence_hold_search_r_mgr_qc',
  'legal_rd_evidence_hold_point_n_open',
  'legal_rd_evidence_hold_point_n_enf',
  'legal_rd_evidence_hold_point_n_mgr',
  'legal_rd_evidence_hold_point_r_open',
  'legal_rd_evidence_hold_point_r_enf',
  'legal_rd_evidence_hold_point_r_mgr',
  'legal_rd_integrations_tasks_case_event_n_open',
  'legal_rd_integrations_tasks_case_event_r_open',
  'legal_rd_integrations_tasks_compliance_action_n_open',
  'legal_rd_integrations_tasks_compliance_action_r_open',
  'legal_rd_integrations_tasks_privacy_case_n_open',
  'legal_rd_integrations_tasks_privacy_case_r_open',
  'legal_rd_integrations_tasks_corporate_action_n_open',
  'legal_rd_integrations_tasks_corporate_action_r_open',
  'legal_rd_integrations_tasks_ip_action_n_open',
  'legal_rd_integrations_tasks_ip_action_r_open',
  'legal_rd_integrations_tasks_counsel_entry_n_open',
  'legal_rd_integrations_tasks_counsel_entry_r_open',
  'legal_rd_integrations_tasks_schedule_n_open',
  'legal_rd_integrations_tasks_schedule_r_open',
  'legal_rd_integrations_tasks_custody_n_open',
  'legal_rd_integrations_tasks_custody_r_open',
  'legal_rd_integrations_tasks_policy_ack_n_open',
  'legal_rd_integrations_tasks_policy_ack_r_open',
  'legal_rd_integrations_tasks_intake_n_open',
  'legal_rd_integrations_tasks_intake_r_open',
  'legal_rd_integrations_tasks_case_event_n_enf',
  'legal_rd_integrations_tasks_case_event_r_enf',
  'legal_rd_integrations_tasks_compliance_action_n_enf',
  'legal_rd_integrations_tasks_compliance_action_r_enf',
  'legal_rd_integrations_tasks_privacy_case_n_enf',
  'legal_rd_integrations_tasks_privacy_case_r_enf',
  'legal_rd_integrations_tasks_corporate_action_n_enf',
  'legal_rd_integrations_tasks_corporate_action_r_enf',
  'legal_rd_integrations_tasks_ip_action_n_enf',
  'legal_rd_integrations_tasks_ip_action_r_enf',
  'legal_rd_integrations_tasks_counsel_entry_n_enf',
  'legal_rd_integrations_tasks_counsel_entry_r_enf',
  'legal_rd_integrations_tasks_schedule_n_enf',
  'legal_rd_integrations_tasks_schedule_r_enf',
  'legal_rd_integrations_tasks_custody_n_enf',
  'legal_rd_integrations_tasks_custody_r_enf',
  'legal_rd_integrations_tasks_policy_ack_n_enf',
  'legal_rd_integrations_tasks_policy_ack_r_enf',
  'legal_rd_integrations_tasks_intake_n_enf',
  'legal_rd_integrations_tasks_intake_r_enf',
  'legal_rd_integrations_tasks_case_event_n_mgr',
  'legal_rd_integrations_tasks_case_event_r_mgr',
  'legal_rd_integrations_tasks_compliance_action_n_mgr',
  'legal_rd_integrations_tasks_compliance_action_r_mgr',
  'legal_rd_integrations_tasks_privacy_case_n_mgr',
  'legal_rd_integrations_tasks_privacy_case_r_mgr',
  'legal_rd_integrations_tasks_corporate_action_n_mgr',
  'legal_rd_integrations_tasks_corporate_action_r_mgr',
  'legal_rd_integrations_tasks_ip_action_n_mgr',
  'legal_rd_integrations_tasks_ip_action_r_mgr',
  'legal_rd_integrations_tasks_counsel_entry_n_mgr',
  'legal_rd_integrations_tasks_counsel_entry_r_mgr',
  'legal_rd_integrations_tasks_schedule_n_mgr',
  'legal_rd_integrations_tasks_schedule_r_mgr',
  'legal_rd_integrations_tasks_custody_n_mgr',
  'legal_rd_integrations_tasks_custody_r_mgr',
  'legal_rd_integrations_tasks_policy_ack_n_mgr',
  'legal_rd_integrations_tasks_policy_ack_r_mgr',
  'legal_rd_integrations_tasks_intake_n_mgr',
  'legal_rd_integrations_tasks_intake_r_mgr',
  'legal_rd_integrations_records_n_enf_prod',
  'legal_rd_integrations_records_n_mgr_prod',
  'legal_rd_integrations_records_r_enf_prod',
  'legal_rd_integrations_records_r_mgr_prod',
  'legal_rd_integrations_approvals_n_enf_prod',
  'legal_rd_integrations_approvals_n_mgr_prod',
  'legal_rd_integrations_approvals_r_enf_prod',
  'legal_rd_integrations_approvals_r_mgr_prod',
  'legal_rd_integrations_calendar_n_enf_prod',
  'legal_rd_integrations_calendar_n_mgr_prod',
  'legal_rd_integrations_calendar_r_enf_prod',
  'legal_rd_integrations_calendar_r_mgr_prod',
  'legal_rd_integrations_tasks_case_event_n_enf_prod',
  'legal_rd_integrations_tasks_case_event_r_enf_prod',
  'legal_rd_integrations_tasks_compliance_action_n_enf_prod',
  'legal_rd_integrations_tasks_compliance_action_r_enf_prod',
  'legal_rd_integrations_tasks_privacy_case_n_enf_prod',
  'legal_rd_integrations_tasks_privacy_case_r_enf_prod',
  'legal_rd_integrations_tasks_corporate_action_n_enf_prod',
  'legal_rd_integrations_tasks_corporate_action_r_enf_prod',
  'legal_rd_integrations_tasks_ip_action_n_enf_prod',
  'legal_rd_integrations_tasks_ip_action_r_enf_prod',
  'legal_rd_integrations_tasks_counsel_entry_n_enf_prod',
  'legal_rd_integrations_tasks_counsel_entry_r_enf_prod',
  'legal_rd_integrations_tasks_schedule_n_enf_prod',
  'legal_rd_integrations_tasks_schedule_r_enf_prod',
  'legal_rd_integrations_tasks_custody_n_enf_prod',
  'legal_rd_integrations_tasks_custody_r_enf_prod',
  'legal_rd_integrations_tasks_policy_ack_n_enf_prod',
  'legal_rd_integrations_tasks_policy_ack_r_enf_prod',
  'legal_rd_integrations_tasks_intake_n_enf_prod',
  'legal_rd_integrations_tasks_intake_r_enf_prod',
  'legal_rd_integrations_tasks_case_event_n_mgr_prod',
  'legal_rd_integrations_tasks_case_event_r_mgr_prod',
  'legal_rd_integrations_tasks_compliance_action_n_mgr_prod',
  'legal_rd_integrations_tasks_compliance_action_r_mgr_prod',
  'legal_rd_integrations_tasks_privacy_case_n_mgr_prod',
  'legal_rd_integrations_tasks_privacy_case_r_mgr_prod',
  'legal_rd_integrations_tasks_corporate_action_n_mgr_prod',
  'legal_rd_integrations_tasks_corporate_action_r_mgr_prod',
  'legal_rd_integrations_tasks_ip_action_n_mgr_prod',
  'legal_rd_integrations_tasks_ip_action_r_mgr_prod',
  'legal_rd_integrations_tasks_counsel_entry_n_mgr_prod',
  'legal_rd_integrations_tasks_counsel_entry_r_mgr_prod',
  'legal_rd_integrations_tasks_schedule_n_mgr_prod',
  'legal_rd_integrations_tasks_schedule_r_mgr_prod',
  'legal_rd_integrations_tasks_custody_n_mgr_prod',
  'legal_rd_integrations_tasks_custody_r_mgr_prod',
  'legal_rd_integrations_tasks_policy_ack_n_mgr_prod',
  'legal_rd_integrations_tasks_policy_ack_r_mgr_prod',
  'legal_rd_integrations_tasks_intake_n_mgr_prod',
  'legal_rd_integrations_tasks_intake_r_mgr_prod',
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
  'legal_rd_evidence_obligation_point_n_enf_prod',
  'legal_rd_evidence_obligation_point_n_mgr_prod',
  'legal_rd_evidence_obligation_point_r_enf_prod',
  'legal_rd_evidence_obligation_point_r_mgr_prod',
  'legal_rd_evidence_hold_point_n_enf_prod',
  'legal_rd_evidence_hold_point_n_mgr_prod',
  'legal_rd_evidence_hold_point_r_enf_prod',
  'legal_rd_evidence_hold_point_r_mgr_prod',
  'legal_rd_evidence_obligation_search_n_enf_prod',
  'legal_rd_evidence_obligation_search_n_enf_prod_q',
  'legal_rd_evidence_obligation_search_n_enf_prod_c',
  'legal_rd_evidence_obligation_search_n_enf_prod_qc',
  'legal_rd_evidence_obligation_search_r_enf_prod',
  'legal_rd_evidence_obligation_search_r_enf_prod_q',
  'legal_rd_evidence_obligation_search_r_enf_prod_c',
  'legal_rd_evidence_obligation_search_r_enf_prod_qc',
  'legal_rd_evidence_obligation_search_n_mgr_prod',
  'legal_rd_evidence_obligation_search_n_mgr_prod_q',
  'legal_rd_evidence_obligation_search_n_mgr_prod_c',
  'legal_rd_evidence_obligation_search_n_mgr_prod_qc',
  'legal_rd_evidence_obligation_search_r_mgr_prod',
  'legal_rd_evidence_obligation_search_r_mgr_prod_q',
  'legal_rd_evidence_obligation_search_r_mgr_prod_c',
  'legal_rd_evidence_obligation_search_r_mgr_prod_qc',
  'legal_rd_evidence_hold_search_n_enf_prod',
  'legal_rd_evidence_hold_search_n_enf_prod_q',
  'legal_rd_evidence_hold_search_n_enf_prod_c',
  'legal_rd_evidence_hold_search_n_enf_prod_qc',
  'legal_rd_evidence_hold_search_r_enf_prod',
  'legal_rd_evidence_hold_search_r_enf_prod_q',
  'legal_rd_evidence_hold_search_r_enf_prod_c',
  'legal_rd_evidence_hold_search_r_enf_prod_qc',
  'legal_rd_evidence_hold_search_n_mgr_prod',
  'legal_rd_evidence_hold_search_n_mgr_prod_q',
  'legal_rd_evidence_hold_search_n_mgr_prod_c',
  'legal_rd_evidence_hold_search_n_mgr_prod_qc',
  'legal_rd_evidence_hold_search_r_mgr_prod',
  'legal_rd_evidence_hold_search_r_mgr_prod_q',
  'legal_rd_evidence_hold_search_r_mgr_prod_c',
  'legal_rd_evidence_hold_search_r_mgr_prod_qc',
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
  'legal_rd_runtime_mutation_held',
  'legal_rd_runtime_minio_held',
  'legal_rd_retention_source_access_n',
  'legal_rd_retention_source_access_r',
  'legal_rd_retention_source_access_n_prod',
  'legal_rd_retention_source_access_r_prod',
  'legal_rd_retention_source_access_n_eng',
  'legal_rd_retention_source_access_r_eng',
  'legal_rd_portal_original_image_open',
  'legal_rd_portal_original_image_enf',
  'legal_rd_portal_original_image_prod',
  'legal_rd_portal_original_image_eng',
  'legal_rd_record_workspace_guard_n_true_enf',
  'legal_rd_record_workspace_guard_r_true_enf',
  'legal_rd_record_workspace_guard_n_true_mgr',
  'legal_rd_record_workspace_guard_r_true_mgr',
  'legal_rd_record_workspace_guard_n_false_enf',
  'legal_rd_record_workspace_guard_r_false_enf',
  'legal_rd_record_workspace_guard_n_false_mgr',
  'legal_rd_record_workspace_guard_r_false_mgr',
  'legal_rd_destruction_held',
  'legal_rd_enrollment_share_open',
  'legal_rd_enrollment_share_enf',
  'legal_rd_enrollment_share_prod',
  'legal_rd_enrollment_share_eng',
  'legal_rd_enrollment_continuation_open',
  'legal_rd_enrollment_continuation_enf',
  'legal_rd_enrollment_continuation_prod',
  'legal_rd_enrollment_continuation_eng',
  'legal_rd_knowledge_document_available_n_open',
  'legal_rd_knowledge_document_available_n_enf',
  'legal_rd_knowledge_document_available_n_mgr',
  'legal_rd_knowledge_document_available_n_false',
  'legal_rd_knowledge_document_available_r_open',
  'legal_rd_knowledge_document_available_r_enf',
  'legal_rd_knowledge_document_available_r_mgr',
  'legal_rd_knowledge_document_available_r_false',
  'legal_rd_hospitality_projection_legal_documents',
  'legal_rd_hospitality_projection_legal_file_preservations',
  'legal_rd_hospitality_projection_legal_hold_targets',
  'legal_rd_hospitality_projection_legal_holds',
];

describe('native Legal fixed read cutover', () => {
  it('registers every retired read as one complete read-only kind', () => {
    expect(Object.keys(reads).sort()).toEqual([...fixedKinds].sort());
    for (const kind of fixedKinds) {
      const sql = reads[kind as keyof typeof reads];
      expect(sql.startsWith('SELECT ') || sql.startsWith('WITH ')).toBe(true);
      expect(sql).not.toMatch(
        /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|LOCK TABLE|FOR\s+(?:UPDATE|SHARE)|pg_advisory/i,
      );
      const binds = (sql.match(/\?/g) ?? []).length;
      if (kind === 'legal_rd_destruction_drain' || kind === 'legal_rd_backfill_attachment_documents' || kind === 'legal_rd_backfill_attachment_external' || kind === 'legal_rd_runtime_health' || kind === 'legal_rd_metric_obligations' || kind === 'legal_rd_metric_holds' || kind.startsWith('legal_rd_hospitality_projection_')) expect(binds).toBe(0);
      else expect(binds).toBeGreaterThanOrEqual(1);
      if (
        kind === 'legal_rd_portal_snapshot_image_open' ||
        kind === 'legal_rd_portal_snapshot_image_enforced'
      )
        expect(binds).toBe(6);
      else if (kind === 'legal_rd_canonical_attachment_image') expect(binds).toBe(3);
      else if (kind === 'legal_rd_canonical_current_scope_base') expect(binds).toBe(19);
      else if (kind === 'legal_rd_canonical_current_scope_auth') expect(binds).toBe(25);
      else if (kind === 'legal_rd_canonical_current_scope_hr') expect(binds).toBe(23);
      else if (kind === 'legal_rd_canonical_current_scope_both') expect(binds).toBe(29);
      else if (kind === 'legal_rd_visible_item') expect(binds).toBe(7);
      else if (kind === 'legal_rd_visible_item_request') expect(binds).toBe(8);
      else if (kind === 'legal_rd_service_items_n_open' || kind === 'legal_rd_service_items_n_enf') expect(binds).toBe(17);
      else if (kind === 'legal_rd_service_items_r_open' || kind === 'legal_rd_service_items_r_enf') expect(binds).toBe(18);
      else if (kind === 'legal_rd_service_total_n_open' || kind === 'legal_rd_service_total_n_enf') expect(binds).toBe(16);
      else if (kind === 'legal_rd_service_total_r_open' || kind === 'legal_rd_service_total_r_enf') expect(binds).toBe(17);
      else if (kind === 'legal_rd_service_counts_n_open' || kind === 'legal_rd_service_counts_n_enf') expect(binds).toBe(6);
      else if (kind === 'legal_rd_service_counts_r_open' || kind === 'legal_rd_service_counts_r_enf') expect(binds).toBe(7);
      else if (kind === 'legal_rd_service_holds_n') expect(binds).toBe(9);
      else if (kind === 'legal_rd_service_holds_r') expect(binds).toBe(10);
      else if (kind === 'legal_rd_service_links_n') expect(binds).toBe(7);
      else if (kind === 'legal_rd_service_links_r') expect(binds).toBe(8);
      else if (kind === 'legal_rd_ops_hold_preview_n_open' || kind === 'legal_rd_ops_hold_preview_n_enf') expect(binds).toBe(7);
      else if (kind === 'legal_rd_ops_hold_preview_r_open' || kind === 'legal_rd_ops_hold_preview_r_enf') expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_integrations_records_n_')) expect(binds).toBe(10);
      else if (kind.startsWith('legal_rd_integrations_records_r_')) expect(binds).toBe(11);
      else if (kind.startsWith('legal_rd_integrations_approvals_n_')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_integrations_approvals_r_')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_integrations_calendar_n_')) expect(binds).toBe(13);
      else if (kind.startsWith('legal_rd_integrations_calendar_r_')) expect(binds).toBe(14);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_n_open')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_r_open')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_n_enf')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_r_enf')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_n_mgr')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_r_mgr')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_n_enf_prod')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_r_enf_prod')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_n_mgr_prod')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_r_mgr_prod')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_n_eng')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_integrations_tasks_') && kind.endsWith('_r_eng')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_purchase_authority_')) expect(binds).toBe(6);
      else if (kind.startsWith('legal_rd_evidence_') && kind.includes('_search_r_') && kind.endsWith('_qc')) expect(binds).toBe(10);
      else if (kind.startsWith('legal_rd_evidence_') && kind.includes('_search_') && kind.endsWith('_qc')) expect(binds).toBe(9);
      else if (kind.startsWith('legal_rd_evidence_') && kind.includes('_search_r_') && (kind.endsWith('_q') || kind.endsWith('_c'))) expect(binds).toBe(9);
      else if (kind.startsWith('legal_rd_evidence_') && kind.includes('_search_') && (kind.endsWith('_q') || kind.endsWith('_c'))) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_evidence_') && kind.includes('_search_r_')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_evidence_') && kind.includes('_search_n_')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_evidence_') && kind.includes('_point_r_')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_evidence_') && kind.includes('_point_n_')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_retention_source_access_r')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_retention_source_access_n')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_knowledge_document_available_r_')) expect(binds).toBe(8);
      else if (kind.startsWith('legal_rd_knowledge_document_available_n_')) expect(binds).toBe(7);
      else if (kind.startsWith('legal_rd_record_workspace_guard_r_')) expect(binds).toBe(11);
      else if (kind.startsWith('legal_rd_record_workspace_guard_n_')) expect(binds).toBe(10);
      else if (kind.startsWith('legal_rd_metric_obligations')||kind.startsWith('legal_rd_metric_holds')) expect(binds).toBe(0);
      else if (kind.startsWith('legal_rd_metric_contract')||kind.startsWith('legal_rd_metric_exposure')) expect(binds).toBe(3);
      else if (kind.startsWith('legal_rd_metric_records')) expect(binds).toBe(2);
      else if (kind.startsWith('legal_rd_work_rows_r_')) expect(binds).toBe(9);
      else if (kind.startsWith('legal_rd_work_rows_n_')) expect(binds).toBe(8);
      else expect(binds).toBeLessThanOrEqual(5);
      expect(sql).not.toContain(';');
    }
  });

  it('keeps the retired portal and service statements byte-identical', () => {
    expect(reads['legal_rd_portal_retention_frozen']).toBe(
      "SELECT 1 FROM legal_destructions WHERE item_id=? AND state IN ('executing','completed')",
    );
    expect(reads['legal_rd_portal_document_summary']).toBe(
      'SELECT id,name,body,version,checksum,media_type FROM legal_documents WHERE id=?',
    );
    expect(reads['legal_rd_portal_comments']).toBe(
      "SELECT body,created_at,created_by FROM legal_comments WHERE item_id=? AND document_id=? AND visibility='external' ORDER BY created_at LIMIT 100",
    );
    expect(reads['legal_rd_portal_envelopes']).toBe(
      'SELECT e.id,e.state,e.consent,e.expires_at,s.state signer_state,s.viewed_at FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id WHERE e.item_id=? AND e.document_id=? AND s.user_id=? ORDER BY e.created_at DESC LIMIT 10',
    );
    expect(reads['legal_rd_portal_billing']).toBe(
      'SELECT id,title,state,data,version FROM legal_counsel_entries WHERE item_id=? AND created_by=? ORDER BY updated_at DESC LIMIT 100',
    );
    expect(reads['legal_rd_portal_document']).toBe('SELECT * FROM legal_documents WHERE id=?');
    expect(reads['legal_rd_portal_receipt']).toBe('SELECT * FROM legal_portal_receipts WHERE id=?');
    expect(reads['legal_rd_portal_enabled']).toBe(
      'SELECT 1 FROM legal_settings WHERE company_id=? AND enabled',
    );
    expect(reads['legal_rd_portal_actionable_envelope']).toBe(
      "SELECT e.*,s.ordinal,s.viewed_at FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id WHERE e.id=? AND e.item_id=? AND e.document_id=? AND s.user_id=? AND e.state='sent' AND s.state='pending' AND e.expires_at>?",
    );
    expect(reads['legal_rd_portal_upload_receipt']).toBe(
      'SELECT request_hash,result_json FROM legal_portal_receipts WHERE id=? AND user_id=?',
    );
    expect(reads['legal_rd_portal_item']).toBe(
      'SELECT company_id,branch_id,department_id,version FROM legal_items WHERE id=?',
    );
    expect(reads['legal_rd_service_documents']).toBe(
      'SELECT * FROM legal_documents WHERE item_id=? ORDER BY version DESC LIMIT 100',
    );
    expect(reads['legal_rd_service_events']).toBe(
      'SELECT * FROM legal_events WHERE item_id=? ORDER BY created_at DESC,id DESC LIMIT 100',
    );
    expect(reads['legal_rd_service_members']).toBe(
      'SELECT user_id,access FROM legal_members WHERE item_id=?',
    );
    expect(reads['legal_rd_service_comments']).toBe(
      'SELECT id,body,visibility,created_by,created_at FROM legal_comments WHERE item_id=? ORDER BY created_at DESC LIMIT 100',
    );
    expect(reads['legal_rd_service_envelopes']).toBe(
      'SELECT id,state,document_id,expires_at,consent FROM legal_envelopes WHERE item_id=? ORDER BY created_at DESC LIMIT 20',
    );
    expect(reads['legal_rd_service_signers']).toBe(
      'SELECT user_id,ordinal,state,signed_at FROM legal_signers WHERE envelope_id=? ORDER BY ordinal',
    );
    expect(reads['legal_rd_service_shares']).toBe(
      'SELECT id,email,document_id,user_id,expires_at,revoked_at FROM legal_shares WHERE item_id=? ORDER BY created_at DESC LIMIT 100',
    );
    expect(reads['legal_rd_member_edit_point']).toBe(
      "SELECT 1 FROM legal_members WHERE item_id=? AND user_id=? AND access='edit'",
    );
    expect(reads['legal_rd_eligible_probe']).toBe('SELECT 1 WHERE legal_person_eligible(?,?,?,?,?)');
    expect(reads['legal_rd_ops_envelopes']).toBe(
      'SELECT e.*,s.user_id,s.ordinal,s.state signer_state,s.signed_at,s.evidence FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id WHERE e.item_id=? ORDER BY e.created_at,s.ordinal',
    );
    expect(reads['legal_rd_ops_feature_history']).toBe(
      'SELECT * FROM legal_feature_history WHERE item_id=? ORDER BY created_at,id',
    );
    expect(reads['legal_rd_ops_proposed_ai']).toBe(
      "SELECT source_version,source_hash,proposal FROM legal_ai_proposals WHERE id=? AND item_id=? AND created_by=? AND state='proposed'",
    );
    expect(reads['legal_rd_document_submission']).toBe(
      'SELECT u.*,s.item_id FROM legal_external_uploads u JOIN legal_shares s ON s.id=u.share_id WHERE u.id=?',
    );
    expect(reads['legal_rd_command_receipt']).toBe(
      "SELECT operation FROM command_receipts WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?",
    );
    expect(reads['legal_rd_law_review']).toBe(
      'SELECT * FROM legal_law_revisions WHERE id=? AND rule_id=? AND company_id=?',
    );
    expect(reads['legal_rd_law_text_review']).toBe(
      'SELECT * FROM legal_text_reviews WHERE id=? AND item_id=? AND company_id=?',
    );
    expect(reads['legal_rd_retention_policy']).toBe(
      'SELECT * FROM legal_retention_policies WHERE id=? AND company_id=?',
    );
    expect(reads['legal_rd_retention_policy_approved']).toBe(
      "SELECT * FROM legal_retention_policies WHERE id=? AND company_id=? AND state='approved'",
    );
    expect(reads['legal_rd_retention_assignment_eligible']).toBe(
      "SELECT r.* FROM legal_retention_assignments r JOIN legal_retention_policies p ON p.id=r.policy_id AND p.version=r.policy_version AND p.state='approved' WHERE r.item_id=? AND r.eligible_at<=?",
    );
    expect(reads['legal_rd_retention_destruction']).toBe(
      'SELECT * FROM legal_destructions WHERE id=? AND item_id=?',
    );
    expect(reads['legal_rd_signing_envelope']).toBe(
      'SELECT e.*,s.ordinal,s.state signer_state,s.viewed_at FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id WHERE e.id=? AND e.item_id=? AND s.user_id=?',
    );
    expect(reads['legal_rd_destruction_assignment_eligible']).toBe(
      "SELECT 1 FROM legal_retention_assignments a JOIN legal_retention_policies p ON p.id=a.policy_id JOIN legal_items i ON i.id=a.item_id WHERE a.item_id=? AND a.policy_id=? AND a.policy_version=? AND p.version=a.policy_version AND p.state='approved' AND a.eligible_at<=? AND i.state IN ('archived','closed','completed','expired','terminated') AND NOT EXISTS(SELECT 1 FROM legal_hold_targets t JOIN legal_holds h ON h.id=t.hold_id WHERE t.item_id=i.id AND h.state!='released')",
    );
    expect(reads['legal_rd_law_source']).toBe(
      "SELECT source_url FROM legal_law_sources WHERE id=? AND company_id=? AND state='active'",
    );
    expect(reads['legal_rd_law_source_check_unchanged']).toBe(
      "SELECT 1 FROM legal_law_source_checks WHERE source_id=? AND id<>? AND checksum=? AND state IN ('unchanged','pending_review','reviewed') LIMIT 1",
    );
    expect(reads['legal_rd_runtime_preservation']).toBe(
      "SELECT x.manifest,x.item_id,item.company_id FROM legal_destructions x JOIN legal_items item ON item.id=x.item_id WHERE x.id=? AND x.state='executing' AND x.approved_by IS NOT NULL AND NOT EXISTS(SELECT 1 FROM legal_hold_targets target JOIN legal_holds hold ON hold.id=target.hold_id WHERE target.item_id=x.item_id AND hold.state<>'released')",
    );
    expect(reads['legal_rd_runtime_minio_preservation']).toBe(
      "SELECT x.manifest FROM legal_destructions x WHERE x.id=? AND x.state='executing' AND NOT EXISTS(SELECT 1 FROM legal_hold_targets t JOIN legal_holds h ON h.id=t.hold_id WHERE t.item_id=x.item_id AND h.state!='released')",
    );
    expect(reads['legal_rd_settings_ai_enabled']).toBe(
      'SELECT 1 FROM legal_settings WHERE company_id=? AND ai_enabled AND enabled',
    );
    expect(reads['legal_rd_settings_enabled_ai']).toBe(
      'SELECT 1 FROM legal_settings WHERE company_id=? AND enabled AND ai_enabled',
    );
    expect(reads['legal_rd_fact_request']).toBe('SELECT data FROM legal_requests WHERE item_id=?');
    expect(reads['legal_rd_fact_matter']).toBe('SELECT data FROM legal_matters WHERE item_id=?');
    expect(reads['legal_rd_fact_contract']).toBe('SELECT data FROM legal_contracts WHERE item_id=?');
    expect(reads['legal_rd_fact_obligation']).toBe('SELECT data FROM legal_obligations WHERE item_id=?');
    expect(reads['legal_rd_fact_compliance']).toBe('SELECT data FROM legal_compliance WHERE item_id=?');
    expect(reads['legal_rd_fact_license']).toBe('SELECT data FROM legal_licenses WHERE item_id=?');
    expect(reads['legal_rd_fact_corporate']).toBe('SELECT data FROM legal_corporate WHERE item_id=?');
    expect(reads['legal_rd_fact_ip']).toBe('SELECT data FROM legal_ip_assets WHERE item_id=?');
    expect(reads['legal_rd_fact_privacy']).toBe('SELECT data FROM legal_privacy WHERE item_id=?');
    expect(reads['legal_rd_fact_counsel']).toBe('SELECT data FROM legal_counsel WHERE item_id=?');
    expect(reads['legal_rd_fact_template']).toBe('SELECT data FROM legal_templates WHERE item_id=?');
    expect(reads['legal_rd_fact_rule']).toBe('SELECT data FROM legal_rules WHERE item_id=?');
    expect(reads['legal_rd_configuration_settings']).toBe(
      'SELECT to_jsonb(configuration)::text image FROM legal_settings configuration WHERE company_id=? AND company_id=?',
    );
    expect(reads['legal_rd_configuration_intake_form']).toBe(
      'SELECT to_jsonb(configuration)::text image FROM legal_intake_forms configuration WHERE id=? AND company_id=?',
    );
    expect(reads['legal_rd_configuration_retention_policy']).toBe(
      'SELECT to_jsonb(configuration)::text image FROM legal_retention_policies configuration WHERE id=? AND company_id=?',
    );
    expect(reads['legal_rd_member_present']).toBe(
      'SELECT 1 FROM legal_members WHERE item_id=? AND user_id=?',
    );
    expect(reads['legal_rd_document_item_pair']).toBe(
      'SELECT 1 FROM legal_documents WHERE id=? AND item_id=?',
    );
    expect(reads['legal_rd_counsel_conflict']).toBe(
      "SELECT 1 FROM legal_counsel_entries WHERE item_id=? AND data->>'entryType'='conflict' AND state IN ('approved','closed')",
    );
    expect(reads['legal_rd_counsel_fees']).toBe(
      "SELECT coalesce(sum(coalesce(nullif(data->>'amount',''),'0')::bigint),0) amount FROM legal_counsel_entries WHERE item_id=? AND id<>? AND state IN ('approved','billed','closed') AND data->>'entryType' IN ('fee','invoice')",
    );
    expect(reads['legal_rd_intake_form']).toBe(
      'SELECT * FROM legal_intake_forms WHERE id=? AND company_id=?',
    );
    expect(reads['legal_rd_intake_form_approved']).toBe(
      "SELECT fields,sla_days FROM legal_intake_forms WHERE id=? AND company_id=? AND state='approved'",
    );
    expect(reads['legal_rd_authority']).toBe(
      'SELECT * FROM legal_authorities WHERE id=? AND item_id=?',
    );
    expect(reads['legal_rd_item_kind']).toBe('SELECT kind FROM legal_items WHERE id=?');
    for (const [kind,digest] of [
      ['legal_rd_record_workspace_guard_n_true_enf_prod','16ea7f25f10fb531ca8b801ae34d0ad177fb3c2c146915780bf2382dc5751051'],
      ['legal_rd_record_workspace_guard_n_true_mgr_prod','aebf846b47007a92ddb453dceafb0242b111a1d5efdf83ef8b9aa779e3b2f229'],
      ['legal_rd_record_workspace_guard_n_false_enf_prod','38fff66e6bde72c9f594cb9d48fb643fded48c877e15846775cb0aa5567ff263'],
      ['legal_rd_record_workspace_guard_n_false_mgr_prod','93f57b9d725a9cbb7f82d454b361e694e43166a3fe3cf25d3a0f77eea7976b76'],
      ['legal_rd_record_workspace_guard_r_true_enf_prod','f492f55cedbc5fb3942e78921c58e424c09946b4645abdb73325d86f46ed4c2d'],
      ['legal_rd_record_workspace_guard_r_true_mgr_prod','b3d7f132ccb0a1d473a4c628f97e60d5825a3ebea4e8ab238740e7f5738ec0c1'],
      ['legal_rd_record_workspace_guard_r_false_enf_prod','d1f1d9c8a5ee2fcafc31eb121c3109718a8da8a35f9bed841bd2e2af5cb87268'],
      ['legal_rd_record_workspace_guard_r_false_mgr_prod','163c6eae802d993b97785d1f352882bd19cd0e0a48f994eef33847845f70695e'],
    ] as const) {
      expect(createHash('sha256').update(reads[kind]).digest('hex')).toBe(digest);
      expect(reads[kind]).toContain("FROM company_feature_rollouts f WHERE f.company_id=legal_native.company_id AND f.module_id='legal'");
      expect(reads[kind]).toContain('AND FALSE ELSE');
    }
    for (const [kind,digest] of [
      ['legal_rd_work_rows_n_enf','83ddf9da51858f1c75ac5288edec3953be28d6a6bf9788bf43ff2c8394cc2495'],
      ['legal_rd_work_rows_n_mgr','237c70c88620269f53a8884acecb0f9eaed631ca43d0036f6f071c0b53be6b9c'],
      ['legal_rd_work_rows_r_enf','fc897b946168fb026b2378b1621345b089f546020a92d9736406c3761fa21cf0'],
      ['legal_rd_work_rows_r_mgr','c1cba04642adb47637aeb8ec068e7fd345a85a966762c4889d4df27eadd36076'],
      ['legal_rd_work_rows_n_enf_prod','bad41ae45f68e4788c2de4cb8e185eadefc108327663abe59f06271af42a6554'],
      ['legal_rd_work_rows_n_mgr_prod','67dcaf552a91b312cc8dc8a00bb8d0d79be243b8d820abf1af0468653a96b0ba'],
      ['legal_rd_work_rows_r_enf_prod','dc65e00c497bbd215ba02ed4360f1a4880ad0c2f149a1a46750f2cb913586f11'],
      ['legal_rd_work_rows_r_mgr_prod','0e9a01932c1caa7a7f94f2d5781f273f441ac825249342da4d2dbc1d5a53cd5d'],
    ] as const) {
      expect(createHash('sha256').update(reads[kind]).digest('hex')).toBe(digest);
      expect(reads[kind]).toContain("source.work_id = ANY(string_to_array(?::text,','))");
    }
    for (const [kind,digest] of [
      ['legal_rd_record_workspace_guard_n_true_eng','6bce9ac255e962c2ddcde4283635aef2b63382e61449faa73b25451ea24953ca'],
      ['legal_rd_record_workspace_guard_n_false_eng','8fd3da9c8572b23ca2288b9f97ad2e8f4fdbfecb629b77fb6350d46a7db3a9c6'],
      ['legal_rd_record_workspace_guard_r_true_eng','6f9f2d78a5e9fb6cff637f3025ce206ded5b94b805e06f307611d1c4d8d1f78c'],
      ['legal_rd_record_workspace_guard_r_false_eng','cbbe0194cc08e3baa4b65ea7608f5103bde76285e0699e0e1cece79c0d1aea3a'],
    ] as const) {
      expect(createHash('sha256').update(reads[kind]).digest('hex')).toBe(digest);
      expect((reads[kind].match(/__ENG_SCHEDULED__/g) ?? []).length).toBe(1);
    }
    for (const [kind,digest] of [
      ['legal_rd_work_rows_n_enf_built','c5e51a253c8c99298dd6f383854d5e55e1d822d92425734f2ea57d195f35d06c'],
      ['legal_rd_work_rows_n_mgr_built','69f81e022aa76e21f06355eea218ef69bcf2f56c3919728aff84f953b146c7f0'],
      ['legal_rd_work_rows_r_enf_built','ba1cbb25092d88ab5bd3dca785b672f91e3f5a8b70b5270b7a8b895688bfae9c'],
      ['legal_rd_work_rows_r_mgr_built','8be3d23fcc3928b31e56c5ba367effe74f76525ff80f89e5b6b10a0ed6bd1fe0'],
      ['legal_rd_record_workspace_guard_n_true_enf_built','312e3b65b2b70b6d7311bb04582bd2c76ed744940007fcb44f9e8f8e3b7818b9'],
      ['legal_rd_record_workspace_guard_n_true_mgr_built','b6067408906b89fec629083afea48d3858f516224936b1b7343338a084b32dc5'],
      ['legal_rd_record_workspace_guard_n_false_enf_built','5f2235cb138ac5affaa4d00bc53804a51c1e03c4ad45e765031783e45fe1ce10'],
      ['legal_rd_record_workspace_guard_n_false_mgr_built','05cf4546850ddff359354dde0e8dc4296000ee70f4c314186067154824aae28d'],
      ['legal_rd_record_workspace_guard_r_true_enf_built','b79106e96cb359c390fba5dda9997952976b3290e62881bac52d8110ac47611b'],
      ['legal_rd_record_workspace_guard_r_true_mgr_built','d2f5089f4d00e9af83ca3bca288e6ddcd83761ee77a3d2487a2a45054ead50fe'],
      ['legal_rd_record_workspace_guard_r_false_enf_built','fbf2b5b7ee7e5a5cc5f0c2b306e4537eecd2c24ef41a74f16456b8c7db037947'],
      ['legal_rd_record_workspace_guard_r_false_mgr_built','00ea75681f29a8a8254743ea7df19ff476a6306b9830fe1a520ba14f5583bc38'],
    ] as const) {
      expect(createHash('sha256').update(reads[kind]).digest('hex')).toBe(digest);
      expect((reads[kind].match(/__BUILT_SCHEDULED__/g) ?? []).length).toBe(1);
    }
    for (const [kind,digest] of [
      ['legal_rd_knowledge_document_available_n_enf_prod','93b7556409f2d5a8b92a3c6a85ce16824ace0299d7c7254f558f5a6c95309398'],
      ['legal_rd_knowledge_document_available_n_mgr_prod','f88d1f81b1893f4a2f7fa9cd9464d5a87a9fd5e3177a99e27688a16c633f6051'],
      ['legal_rd_knowledge_document_available_r_enf_prod','07bf11cbe9cd112c7d6e0b87d152b9b13dd5ab08a4e59df3bc226b8be4c5a8b2'],
      ['legal_rd_knowledge_document_available_r_mgr_prod','6c8f6dd02560a08f25c2a55e0a473b83b5769b547e9272cba081af787cae4ce2'],
      ['legal_rd_knowledge_document_available_n_enf_built','16ce919608e46704a8fa9ba285cf0bb0df4f332c3d185ffadafb9c2f2b09a5bf'],
      ['legal_rd_knowledge_document_available_n_mgr_built','ac1828c96fb735d83668095881b8fb601f8c22efe87008c5ba125e40c57cb9e4'],
      ['legal_rd_knowledge_document_available_r_enf_built','0ba2212b57f850a15dc9ebc645a3cd64594820fd7535b44c27c11c4a022772c9'],
      ['legal_rd_knowledge_document_available_r_mgr_built','c4e75cc474dc608f9b4dcf7bc85a3025876612004f68215c7a8b50a87c2f5dae'],
      ['legal_rd_knowledge_document_available_n_eng','eaa2d1e6331d0c48e3da3a8b1a54e5bd1b6055fc81977c9751bc595317ba1add'],
      ['legal_rd_knowledge_document_available_r_eng','de6a899f376594645ec94d7675df9be471a05f6cebe7e0642d87feab74a56535'],
      ['legal_rd_work_rows_n_eng','40a1d47403764ede30a99c54a46850da470d80002f8a0df397b1ec17d907164d'],
      ['legal_rd_work_rows_r_eng','83ad808a48fdfe3340b78c530820d587074572ee6bba6d8c4301f1ecd4aed0ec'],
    ] as const) {
      expect(createHash('sha256').update(reads[kind]).digest('hex')).toBe(digest);
    }
    for (const [kind,digest] of [
      ['legal_rd_metric_records','f6756e400c2a30d94f084ba4294959b3f58c4f2d630d142ca2cf641116243f3d'],
      ['legal_rd_metric_contract_value','e37e8b2e93d9d0973028abd81e38fa1102331a21ece3fcc314c2221ec4befcd5'],
      ['legal_rd_metric_exposure','9059afc347651b71d9525703afd67cb247ef757e332d24d647ca31adff6372c0'],
      ['legal_rd_metric_obligations','8a6abcd6e5103eddb707f367a1664b110857d597bc79a77b77ffa18680419b4d'],
      ['legal_rd_metric_holds','a7341c2630422a85d7b700b695f52340af0e5e35c128d9c22311f9bac45858f3'],
    ] as const) {
      expect(createHash('sha256').update(reads[kind]).digest('hex')).toBe(digest);
      expect((reads[kind].match(/__VISIBILITY__/g) ?? []).length).toBe(1);
      expect((reads[kind].match(/__SCHED__/g) ?? []).length).toBe(1);
    }
    for (const [kind,digest] of [
      ['legal_rd_ops_register_rows_open','da705c955e4ba62f500cbe7ad8f7d966b08fc5f6dea4efb8bbc3a11ebe9bec5a'],
      ['legal_rd_ops_register_rows_enf','ed160f2b9a07edd519e53b9f8d300a5cefa7be01db202dfe603ddc42ef9857c0'],
    ] as const) {
      expect(createHash('sha256').update(reads[kind]).digest('hex')).toBe(digest);
      expect((reads[kind].match(/__TABLE__/g) ?? []).length).toBe(1);
      expect((reads[kind].match(/__VISIBILITY__/g) ?? []).length).toBe(1);
    }
    expect((reads['legal_rd_ops_register_rows_open'].match(/__SCHED__/g) ?? []).length).toBe(0);
    expect((reads['legal_rd_ops_register_rows_enf'].match(/__SCHED__/g) ?? []).length).toBe(1);
    expect(reads['legal_rd_settings_enabled_flag']).toBe(
      'SELECT 1 FROM legal_settings WHERE company_id=? AND enabled',
    );
    expect(reads['legal_rd_retention_execution_source']).toBe(
      "SELECT x.id,x.item_id,i.company_id,i.kind,i.version item_version,x.requested_by,x.approved_by,jsonb_build_object('request',x.id,'item',i.id,'company',i.company_id,'branch',i.branch_id,'department',i.department_id,'kind',i.kind,'classification',i.classification,'state',i.state,'version',i.version,'requester',x.requested_by,'approver',x.approved_by,'manifest',x.manifest,'policyId',x.policy_id,'policyVersion',x.policy_version,'policy',to_jsonb(p))::text image FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id JOIN legal_retention_policies p ON p.id=x.policy_id AND p.company_id=i.company_id WHERE x.id=?",
    );
    expect(reads['legal_rd_destruction_drain']).toBe(
      "SELECT x.id,i.company_id FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id WHERE x.state IN ('approved','executing') AND x.attempts<6 ORDER BY x.created_at LIMIT 1",
    );
    expect(reads['legal_rd_evidence_attachment_link']).toBe(
      'SELECT 1 FROM attachment_links l JOIN attachments a ON a.id=l.attachment_id WHERE l.id=? AND a.id=? AND a.company_id=? AND a.owner_type=? AND a.owner_id=?',
    );
    expect(reads['legal_rd_portal_access_audit']).toBe(
      'SELECT id,outcome,reason,to_jsonb(event)::text image FROM attachment_access_events event WHERE actor_id=? AND link_id=? ORDER BY id',
    );
  });

  it('plans a caller-unit guard from the owner contract and rejects wrong arity', async () => {
    const { database } = fake([]);
    wave3Bodies.length = 0;
    const guard = nativeLegalGuard(
      'legal_guard_law_source_current',
      'key',
      'step',
      ['id', 'company', 'rule'],
      database,
    ) as unknown as { sql?: unknown; run(): Promise<unknown> };
    expect(guard.sql).toBeUndefined();
    await guard.run();
    expect(wave3Bodies).toHaveLength(1);
    expect(wave3Bodies[0]!.values).toEqual([
      'key',
      'step',
      'id',
      'company',
      'rule',
      guards.legal_guard_law_source_current,
    ]);
    await expect(
      nativeLegalGuard('legal_guard_law_source_current', 'key', 'step', ['id'], database).run(),
    ).rejects.toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    expect(guards.legal_guard_executed_approval).toBe(
      "EXISTS(SELECT 1 FROM legal_approvals WHERE item_id=? AND cycle=? AND document_id=? AND document_hash=? AND decision='approved') AND NOT EXISTS(SELECT 1 FROM legal_approvals WHERE item_id=? AND cycle>?)",
    );
    expect(guards.legal_guard_destruction_active).toBe(
      "NOT EXISTS(SELECT 1 FROM legal_destructions WHERE item_id=? AND state IN ('executing','completed'))",
    );
    expect(guards.legal_guard_law_applicability_current).toBe(
      'EXISTS(SELECT 1 FROM legal_law_applicability WHERE id=? AND version=? AND state=\'pending\' AND NOT iam_same_person(created_by,?,company_id))',
    );
    expect(guards.legal_guard_retention_policy_version).toBe(
      'EXISTS(SELECT 1 FROM legal_retention_policies WHERE id=? AND version=?)',
    );
    expect(guards.legal_guard_retention_no_hold).toBe(
      "NOT EXISTS(SELECT 1 FROM legal_hold_targets t JOIN legal_holds h ON h.id=t.hold_id WHERE t.item_id=? AND h.state!='released')",
    );
    expect(guards.legal_guard_signing_envelope).toBe(
      "EXISTS(SELECT 1 FROM legal_envelopes WHERE id=? AND state='sent' AND expires_at>?)",
    );
    expect(guards.legal_guard_law_review_retiring).toBe(
      'EXISTS(SELECT 1 FROM legal_law_revisions WHERE id=? AND version=? AND state=? )',
    );
    expect(guards.legal_guard_law_review_current).toBe(
      'EXISTS(SELECT 1 FROM legal_law_revisions WHERE id=? AND version=? AND state=? AND NOT iam_same_person(created_by,?,company_id))',
    );
    expect(guards.legal_guard_text_review_retiring).toBe(
      'EXISTS(SELECT 1 FROM legal_text_reviews WHERE id=? AND version=? AND state=? )',
    );
    expect(guards.legal_guard_text_review_current).toBe(
      'EXISTS(SELECT 1 FROM legal_text_reviews WHERE id=? AND version=? AND state=? AND NOT iam_same_person(created_by,?,company_id))',
    );
    expect(guards.legal_guard_form_draft).toBe(
      "EXISTS(SELECT 1 FROM legal_intake_forms WHERE id=? AND version=? AND state='draft')",
    );
    expect(guards.legal_guard_authority_version).toBe(
      'EXISTS(SELECT 1 FROM legal_authorities WHERE id=? AND version=?)',
    );
    expect(guards['legal_guard_trust_version']).toBe(
      'EXISTS(SELECT 1 FROM legal_trust_material WHERE id=? AND version=?)',
    );
    expect(guards['legal_guard_member_present']).toBe(
      'EXISTS(SELECT 1 FROM legal_members WHERE item_id=? AND user_id=?)',
    );
    expect(guards['legal_guard_trust_limit']).toBe(
      "(SELECT count(*) FROM legal_trust_material WHERE company_id=? AND state!='retired')<100",
    );
    expect(guards['legal_guard_reference_limit']).toBe(
      '(SELECT count(*) FROM legal_native_references WHERE item_id=?)<50',
    );
    expect(guards['legal_guard_processing_rate']).toBe(
      '(SELECT count(*) FROM legal_processing_jobs WHERE company_id=? AND created_at>?)<20',
    );
    expect(guards['legal_guard_ai_limit']).toBe(
      '(SELECT count(*) FROM legal_ai_proposals p JOIN legal_items i ON i.id=p.item_id WHERE i.company_id=? AND p.created_at>?)<10',
    );
    expect(createHash('sha256').update(guards['legal_guard_executed_current']).digest('hex')).toBe(
      '0cb2b88336ed2c0a415911e856db8ab1e80f47ef3e188177b50a83f4d7b6f60f',
    );
    expect((guards['legal_guard_executed_current'].match(/\?/g) ?? []).length).toBe(6);
    expect(writes['legal_write_law_review_update']).toBe(
      'UPDATE legal_law_revisions SET state=?,reviewed_by=?,reviewed_at=?,review_reason=?,version=version+1 WHERE id=?',
    );
    expect(writes['legal_write_doc_review_update']).toBe(
      'UPDATE legal_text_reviews SET state=?,reviewed_by=?,reviewed_at=?,review_reason=?,version=version+1 WHERE id=?',
    );
    expect(Object.keys(writes)).toHaveLength(2);
    expect((reads as Record<string, string>)['legal_write_law_review_update']).toBeUndefined();
    expect((guards as Record<string, string>)['legal_write_law_review_update']).toBeUndefined();
    const executed = nativeLegalGuard(
      'legal_guard_executed_approval',
      'key',
      'step',
      ['item', 1, 'document', 'hash', 'item', 1],
      database,
    ) as unknown as { run(): Promise<unknown> };
    await executed.run();
    expect(wave3Bodies.at(-1)!.values).toEqual([
      'key',
      'step',
      'item',
      1,
      'document',
      'hash',
      'item',
      1,
      guards.legal_guard_executed_approval,
    ]);
    await expect(
      nativeLegalGuard('legal_guard_executed_approval', 'key', 'step', ['item'], database).run(),
    ).rejects.toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    const executedCurrent = nativeLegalGuard(
      'legal_guard_executed_current',
      'key',
      'legal-executed-current',
      ['copy', 2, 'doc', 'approved-doc', 'item', 3],
      database,
    ) as unknown as { run(): Promise<unknown> };
    await executedCurrent.run();
    expect(wave3Bodies.at(-1)!.values).toEqual([
      'key',
      'legal-executed-current',
      'copy',
      2,
      'doc',
      'approved-doc',
      'item',
      3,
      guards['legal_guard_executed_current'],
    ]);
    await expect(
      nativeLegalGuard('legal_guard_executed_current', 'key', 'step', ['copy'], database).run(),
    ).rejects.toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
  });

  it('plans a caller-unit write from the separate write contract and rejects read/guard kinds', async () => {
    const { database, calls } = fake([]);
    const descriptor = nativeLegalWriteStatement(
      database,
      'legal_write_law_review_update',
      ['approved', 'user-one', 1700000000000, 'x'.repeat(300), 'rev-one'],
    ) as unknown as { sql?: unknown; run(): Promise<unknown> };
    expect(descriptor.sql).toBeUndefined();
    await descriptor.run();
    expect(calls).toEqual([
      {
        sql: writes['legal_write_law_review_update'],
        binds: ['approved', 'user-one', 1700000000000, 'x'.repeat(300), 'rev-one'],
      },
    ]);
    const docDescriptor = nativeLegalWriteStatement(
      database,
      'legal_write_doc_review_update',
      ['retired', 'user-one', 1700000000000, 'reason', 'rev-two'],
    );
    await docDescriptor.run();
    expect(calls[1]).toEqual({
      sql: writes['legal_write_doc_review_update'],
      binds: ['retired', 'user-one', 1700000000000, 'reason', 'rev-two'],
    });
    await expect(
      nativeLegalWriteStatement(database, 'legal_write_law_review_update', ['approved']).run(),
    ).rejects.toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    for (const bad of ['legal_rd_service_events', 'legal_guard_trust_limit', 'legal_write_unknown']) {
      let thrown: unknown;
      try {
        await nativeLegalWriteStatement(database, bad, ['x']).run();
      } catch (error) {
        thrown = error;
      }
      expect(thrown).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    }
    expect(calls).toHaveLength(2);
  });

  it('plans work ANY kinds with one long comma-joined id bind and rejects bad tokens', async () => {
    const { database, calls } = fake([]);
    const longIds = Array.from({ length: 40 }, (_, i) => `id-${i}`).join(',');
    await nativeLegalReadAll('legal_rd_work_rows_n_enf', ['user-one', longIds, 'c', 'b', 'b', 'd', 'd', 'user-one', 'TRUE'], database);
    expect(calls).toEqual([{ sql: reads['legal_rd_work_rows_n_enf'].split('__SCHED__').join('TRUE'), binds: ['user-one', longIds, 'c', 'b', 'b', 'd', 'd', 'user-one'] }]);
    for (const bad of ['', 'a,,b', 'a,', 'x'.repeat(201)]) {
      let thrown: unknown;
      try {
        await nativeLegalReadAll('legal_rd_work_rows_n_enf', ['user-one', bad, 'c', 'b', 'b', 'd', 'd', 'user-one', 'TRUE'], database);
      } catch (error) {
        thrown = error;
      }
      expect(thrown).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    }
    expect(calls).toHaveLength(1);
  });

  it('keeps the work id-list slot arity-invariant across all 14 purchase shapes', async () => {
    // Slot design (retire.legal.work-purchases-inlist): ONE comma-joined
    // text bind at position 1 in every work kind, so bind count and
    // statement are invariant for any n>=1. This ANY rewrite replaces a
    // moduleCount-style IN expansion (records caps at 1..128); work ids
    // are unbounded, so only token-wise bounds apply (non-empty, total
    // <=1MiB, token 1..200), mirrored by the Rust planner test.
    const ANY_SLOT = "source.work_id = ANY(string_to_array(?::text,','))";
    const idsText = (n: number) => Array.from({ length: n }, (_, i) => `id-${i}`).join(',');
    const binds = (kind: string, ids: string): (string | number | null)[] =>
      kind.includes('_r_')
        ? ['user-one', ids, 'c', 'b', 'b', 'd', 'd', 'user-one', 'user-one']
        : ['user-one', ids, 'c', 'b', 'b', 'd', 'd', 'user-one'];
    const width = (kind: string) => (kind.includes('_r_') ? 9 : 8);
    const trueProd = [
      'legal_rd_work_rows_n_enf_prod', 'legal_rd_work_rows_n_mgr_prod', 'legal_rd_work_rows_r_enf_prod', 'legal_rd_work_rows_r_mgr_prod',
    ];
    const schedTrue = [
      'legal_rd_work_rows_n_enf', 'legal_rd_work_rows_n_mgr', 'legal_rd_work_rows_r_enf', 'legal_rd_work_rows_r_mgr',
    ];
    const built = ['legal_rd_work_rows_n_enf_built', 'legal_rd_work_rows_n_mgr_built', 'legal_rd_work_rows_r_enf_built', 'legal_rd_work_rows_r_mgr_built'];
    const eng = ['legal_rd_work_rows_n_eng', 'legal_rd_work_rows_r_eng'];
    for (const kind of [...trueProd, ...schedTrue, ...built, ...eng]) {
      expect(reads[kind as keyof typeof reads].match(/ANY\(string_to_array\(\?::text,','\)\)/g)).toHaveLength(1);
      expect(reads[kind as keyof typeof reads].match(/\?/g)).toHaveLength(width(kind));
    }
    for (const n of [1, 2, 50, 51, 500]) {
      for (const kind of trueProd) {
        const planned = await nativeLegalPlannedStatement(kind, binds(kind, idsText(n)));
        expect(planned.sql).toBe(reads[kind as keyof typeof reads]);
        expect(planned.sql).toContain(ANY_SLOT);
        expect(planned.values).toHaveLength(width(kind));
        expect(planned.values[1]).toBe(idsText(n));
      }
      // retire.legal.next-read-family-16: TRUE kinds take the trailing
      // scheduled bind ('TRUE' on the dev path) and strip it.
      for (const kind of schedTrue) {
        const planned = await nativeLegalPlannedStatement(kind, [...binds(kind, idsText(n)), 'TRUE']);
        expect(planned.sql).toBe(reads[kind as keyof typeof reads].split('__SCHED__').join('TRUE'));
        expect(planned.sql).toContain(ANY_SLOT);
        expect(planned.sql).not.toContain('__SCHED__');
        expect(planned.values).toHaveLength(width(kind));
        expect(planned.values[1]).toBe(idsText(n));
      }
    }
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const seg = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    for (const n of [1, 50, 500]) {
      for (const kind of built) {
        const planned = await nativeLegalPlannedStatement(kind, [...binds(kind, idsText(n)), seg]);
        expect(planned.sql).toContain(ANY_SLOT);
        expect(planned.sql).toContain(seg);
        expect(planned.sql).not.toContain('__BUILT_SCHEDULED__');
        expect(planned.values).toHaveLength(width(kind));
        expect(planned.values[1]).toBe(idsText(n));
      }
    }
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const sched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    for (const n of [1, 50, 500]) {
      for (const kind of eng) {
        const planned = await nativeLegalPlannedStatement(kind, [...binds(kind, idsText(n)), 'enf', sched]);
        expect(planned.values).toHaveLength(width(kind));
        expect(planned.values[1]).toBe(idsText(n));
        expect(planned.sql).toContain(ANY_SLOT);
        expect(planned.sql).toContain(sched);
        expect(planned.sql).not.toContain('__ENG_SCHEDULED__');
      }
    }
    const mgr = await nativeLegalPlannedStatement('legal_rd_work_rows_n_eng', [...binds('legal_rd_work_rows_n_eng', idsText(3)), 'mgr', sched]);
    expect(mgr.sql).toContain(`(${sched} OR i.kind IN ('rule','template'))`);
    // Slot bounds fail closed beyond the TRUE family covered above.
    const thrownCode = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    const oversizedTotal = Array.from({ length: 6000 }, () => 'x'.repeat(200)).join(',');
    for (const bad of ['', 'a,,b', 'a,', ',a', 'x'.repeat(201), oversizedTotal]) {
      expect(await thrownCode(async () => nativeLegalPlannedStatement('legal_rd_work_rows_r_enf_prod', binds('legal_rd_work_rows_r_enf_prod', bad)))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await thrownCode(async () => nativeLegalPlannedStatement('legal_rd_work_rows_n_enf_built', [...binds('legal_rd_work_rows_n_enf_built', bad), seg]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await thrownCode(async () => nativeLegalPlannedStatement('legal_rd_work_rows_r_eng', [...binds('legal_rd_work_rows_r_eng', bad), 'enf', sched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
    await expect(nativeLegalPlannedStatement('legal_rd_work_rows_n_enf', [...binds('legal_rd_work_rows_n_enf', 'x'.repeat(200)), 'TRUE'])).resolves.toBeTruthy();
    const numeric = binds('legal_rd_work_rows_n_enf', 'a');
    numeric[1] = 7;
    expect(await thrownCode(async () => nativeLegalPlannedStatement('legal_rd_work_rows_n_enf', [...numeric, 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
  });

  it('plans record workspace ENG kinds scoped to legal_native', async () => {
    const { database, calls } = fake([{ present: 1 }]);
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const scheduledRecord = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT legal_native.company_id::text company_id) engineering_subject)`;
    const binds = ['row-1', 'c1', 'b1', 'b1', 'd1', 'd1', 'u1', 'asg-1', 'u1', 'legal_counsel'];
    await nativeLegalReadFirst('legal_rd_record_workspace_guard_n_true_eng', [...binds, 'mgr', scheduledRecord], database);
    expect(calls[0].sql).toContain(`(${scheduledRecord} OR legal_native.kind IN ('rule','template'))`);
    expect(calls[0].binds).toEqual(binds);
    const scheduledI = scheduledRecord.replace('legal_native.company_id::text', 'i.company_id::text');
    let thrown: unknown;
    try {
      await nativeLegalReadFirst('legal_rd_record_workspace_guard_n_true_eng', [...binds, 'enf', scheduledI], database);
    } catch (error) {
      thrown = error;
    }
    expect(thrown).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    // Regression: the old double-paren fixture form (unbalanced) is rejected;
    // the producer emits single-paren `(SELECT (${accepted} OR ...`.
    let thrownDouble: unknown;
    try {
      await nativeLegalReadFirst('legal_rd_record_workspace_guard_n_true_eng', [...binds, 'enf', scheduledRecord.replace('(SELECT (', '(SELECT ((')], database);
    } catch (error) {
      thrownDouble = error;
    }
    expect(thrownDouble).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    expect(calls).toHaveLength(1);
  });

  it('plans built kinds from the PMS rollout template and rejects bad stamps', async () => {
    const { database, calls } = fake([{ present: 1 }]);
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSeg = (expr: string) => `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=${expr} AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const binds = ['row-1', 'c1', 'b1', 'b1', 'd1', 'd1', 'u1', 'asg-1', 'u1', 'legal_counsel'];
    await nativeLegalReadFirst('legal_rd_record_workspace_guard_n_true_enf_built', [...binds, builtSeg('legal_native.company_id')], database);
    expect(createHash('sha256').update(calls[0].sql).digest('hex')).toBe('6a4306cd3e1c67a79652c4bdb673b6dc6fcb9b69acff3126357059ecd6e2e385');
    expect(calls[0].binds).toEqual(binds);
    const longIds = Array.from({ length: 20 }, (_, i) => `id-${i}`).join(',');
    await nativeLegalReadAll('legal_rd_work_rows_n_enf_built', ['user-one', longIds, 'c', 'b', 'b', 'd', 'd', 'user-one', builtSeg('i.company_id')], database);
    expect(createHash('sha256').update(calls[1].sql).digest('hex')).toBe('60e2af1997f6985501d80688e2f3822660d9ee3ef8f9b04ebed18acdebb764cd');
    expect(calls[1].binds).toEqual(['user-one', longIds, 'c', 'b', 'b', 'd', 'd', 'user-one']);
    for (const bad of [`${builtSeg('legal_native.company_id')}; DROP TABLE legal_items`, builtSeg('legal_native.company_id').split(stamp).join('release-XYZ'), builtSeg('i.company_id')]) {
      let thrown: unknown;
      try {
        await nativeLegalReadFirst('legal_rd_record_workspace_guard_n_true_enf_built', [...binds, bad], database);
      } catch (error) {
        thrown = error;
      }
      expect(thrown).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    }
    expect(calls).toHaveLength(2);
  });

  it('plans knowledge eng/built and work eng kinds with producer-form scheduleds', async () => {
    const { database, calls } = fake([{ present: 1 }]);
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSeg = (expr: string) => `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=${expr} AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const kbinds = ['doc-1', 'c1', 'b1', 'b1', 'd1', 'd1', 'u1'];
    await nativeLegalReadFirst('legal_rd_knowledge_document_available_n_eng', [...kbinds, 'mgr', engSched], database);
    expect(calls[0].sql).toContain(`(${engSched} OR i.kind IN ('rule','template'))`);
    expect(calls[0].binds).toEqual(kbinds);
    await nativeLegalReadFirst('legal_rd_knowledge_document_available_n_enf_built', [...kbinds, builtSeg('i.company_id')], database);
    expect(createHash('sha256').update(calls[1].sql).digest('hex')).toBe('42199725e7fa3f60c5db63b88cee40c2c53031021ad89da50e12d6ca73a26e32');
    expect(calls[1].binds).toEqual(kbinds);
    const longIds = Array.from({ length: 20 }, (_, i) => `id-${i}`).join(',');
    await nativeLegalReadAll('legal_rd_work_rows_n_eng', ['user-one', longIds, 'c', 'b', 'b', 'd', 'd', 'user-one', 'enf', engSched], database);
    expect(calls[2].sql).toContain("source.work_id = ANY(string_to_array(?::text,','))");
    expect(calls[2].sql).toContain(engSched);
    expect(calls[2].binds).toEqual(['user-one', longIds, 'c', 'b', 'b', 'd', 'd', 'user-one']);
    let thrown: unknown;
    try {
      await nativeLegalReadAll('legal_rd_work_rows_n_eng', ['user-one', 'a,,b', 'c', 'b', 'b', 'd', 'd', 'user-one', 'enf', engSched], database);
    } catch (error) {
      thrown = error;
    }
    expect(thrown).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    expect(calls).toHaveLength(3);
  });

  it('plans metric fragment kinds with stripped trailing fragments', async () => {
    const { database, calls } = fake([{ present: 1 }]);
    const rustSrc = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const proc = rustSrc.match(/const METRIC_PROC: &str = r#"([\s\S]*?)"#;/)![1];
    const VIS_N = "i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?))";
    const VIS_R = `${VIS_N} AND i.kind='request' AND i.created_by=?`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const openPlan = await nativeLegalPlannedStatement('legal_rd_metric_records', ['c', 'b', 'b', 'd', 'd', 'u', 1767225600000, 1767312000000, VIS_N, 'TRUE']);
    expect(createHash('sha256').update(openPlan.sql).digest('hex')).toBe('66658ade6550b3c9ab884af27079fe29e39c846c11bb226d7a8a71188c2504ed');
    expect(openPlan.values).toEqual(['c', 'b', 'b', 'd', 'd', 'u', 1767225600000, 1767312000000]);
    await nativeLegalReadAll('legal_rd_metric_obligations', ['c', 'b', 'b', 'd', 'd', 'u', 'u', VIS_R, `${proc} AND (${engSched} OR i.kind IN ('rule','template'))`, "coalesce(to_char(to_date(s.due_date,'YYYY-MM-DD'),'YYYY-MM'),'No due date')"], database);
    expect(createHash('sha256').update(calls[0].sql).digest('hex')).toBe('2283650e52906cf800e7b717bb1e3be3e01a7f1baf2c986e28eaa4ace5194113');
    expect(calls[0].binds).toEqual(['c', 'b', 'b', 'd', 'd', 'u', 'u']);
    for (const badValues of [
      ['c', 'b', 'b', 'd', 'd', 'u', 1, 2, 'i.company_id=?', 'TRUE'],
      ['c', 'b', 'b', 'd', 'd', 'u', 1, 2, VIS_N, 'TRUE; DROP'],
      ['c', 'b', 'b', 'd', 'd', 'u', 1, 2, VIS_N, 'bogus'],
      ['c', 'b', 'b', 'd', 'd', 'u', 1, 2, VIS_N, `${proc} AND TRUE; DROP`],
    ]) {
      let thrown: unknown;
      try {
        await nativeLegalPlannedStatement('legal_rd_metric_records', badValues as (string|number|null)[]);
      } catch (error) {
        thrown = error;
      }
      expect(thrown).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    }
    expect(calls).toHaveLength(1);
  });

  it('plans ops registerRows fragment kinds and rejects bad fragments', async () => {
    const { database, calls } = fake([{ present: 1 }]);
    const VIS_N = "i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?))";
    await nativeLegalReadAll('legal_rd_ops_register_rows_open', ['c', 'b', 'b', 'd', 'd', 'u', 'request', 'legal_requests', VIS_N], database);
    expect(createHash('sha256').update(calls[0].sql).digest('hex')).toBe('d0e47a2c5702ee7c760975852de9140ca3490c5fde81a382ad65c089c6a73672');
    expect(calls[0].binds).toEqual(['c', 'b', 'b', 'd', 'd', 'u', 'request']);
    let thrown: unknown;
    try {
      await nativeLegalReadAll('legal_rd_ops_register_rows_enf', ['c', 'b', 'b', 'd', 'd', 'u', 'request', 'legal_evil', VIS_N, 'TRUE'], database);
    } catch (error) {
      thrown = error;
    }
    expect(thrown).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    let thrown2: unknown;
    try {
      await nativeLegalReadAll('legal_rd_ops_register_rows_enf', ['c', 'b', 'b', 'd', 'd', 'u', 'request', 'legal_requests', VIS_N, 'TRUE; DROP'], database);
    } catch (error) {
      thrown2 = error;
    }
    expect(thrown2).toMatchObject({ code: 'NATIVE_LEGAL_READ_PLAN_INVALID' });
    expect(calls).toHaveLength(1);
  });

  it('plans all 112 metric caller shapes (144 planner shapes) by fragment composition', async () => {
    // Fragment census (retire.legal.remaining-misc-sites): 5 kinds x 2 vis
    // x (open + enf/mgr x prod/built/eng), labels obligations x3 / holds x2
    // = 112 caller shapes; TRUE-scheduled enf/mgr adds 32 planner shapes.
    // Expected SQL is the template spliced with the validated fragments
    // (PROC extracted from the Rust planner const), binds stripped.
    const rust = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const proc = rust.match(/const METRIC_PROC: &str = r#"([\s\S]*?)"#;/)![1];
    const prodSched = rust.match(/const METRIC_PROD_SCHEDULED_I: &str = r#"([\s\S]*?)"#;/)![1];
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSched = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const VIS_N = "i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?))";
    const VIS_R = `${VIS_N} AND i.kind='request' AND i.created_by=?`;
    const visCases: [string, string[]][] = [[VIS_N, ['c', 'b', 'b', 'd', 'd', 'u']], [VIS_R, ['c', 'b', 'b', 'd', 'd', 'u', 'u']]];
    const dates: (string | number)[] = [1767225600000, 1767312000000];
    const kindCases: [string, (string | number)[], (string | null)[]][] = [
      ['legal_rd_metric_records', dates, [null]],
      ['legal_rd_metric_contract_value', [...dates, 'THB'], [null]],
      ['legal_rd_metric_exposure', [...dates, 'THB'], [null]],
      ['legal_rd_metric_obligations', [], ['s.state', "coalesce(to_char(to_date(s.due_date,'YYYY-MM-DD'),'YYYY-MM'),'No due date')", 's.category']],
      ['legal_rd_metric_holds', [], ['h.state', 'i.kind']],
    ];
    const schedCases: [string, boolean][] = [['TRUE', false], [prodSched, true], [builtSched, true], [engSched, true]];
    const purchaseFor = (dim: string, sched: string) =>
      dim === 'open' ? 'TRUE' : dim === 'mgr' ? `${proc} AND (${sched} OR i.kind IN ('rule','template'))` : `${proc} AND ${sched}`;
    let caller = 0, total = 0;
    for (const [kind, extra, labels] of kindCases) {
      for (const [vis, visVals] of visCases) {
        for (const label of labels) {
          const original = [...visVals, ...extra];
          const tail = (dim: string, sched: string) => [vis, purchaseFor(dim, sched), ...(label ? [label] : [])];
          const expected = (dim: string, sched: string) => {
            let sql = reads[kind as keyof typeof reads].split('__VISIBILITY__').join(vis).split('__SCHED__').join(purchaseFor(dim, sched));
            if (label) sql = sql.split('__LABEL__').join(label);
            return sql;
          };
          const open = await nativeLegalPlannedStatement(kind, [...original, ...tail('open', 'TRUE')]);
          expect(open.sql).toBe(expected('open', 'TRUE'));
          expect(open.values).toEqual(original);
          caller++; total++;
          for (const dim of ['enf', 'mgr']) {
            for (const [sched, isCaller] of schedCases) {
              const planned = await nativeLegalPlannedStatement(kind, [...original, ...tail(dim, sched)]);
              expect(planned.sql).toBe(expected(dim, sched));
              expect(planned.values).toEqual(original);
              total++;
              if (isCaller) caller++;
            }
          }
        }
      }
    }
    expect(caller).toBe(112);
    expect(total).toBe(144);
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    expect(await code(async () => nativeLegalPlannedStatement('legal_rd_metric_records', ['c', 'b', 'b', 'd', 'd', 'u', 1, 2, VIS_N, prodSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    expect(await code(async () => nativeLegalPlannedStatement('legal_rd_metric_holds', ['c', 'b', 'b', 'd', 'd', 'u', VIS_N, `${proc} AND TRUE; DROP`, 'i.kind']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    expect(await code(async () => nativeLegalPlannedStatement('legal_rd_metric_holds', ['c', 'b', 'b', 'd', 'd', 'u', VIS_N, 'TRUE', 'i.id']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
  });

  it('plans all 168 ops caller shapes (216 planner shapes) by fragment composition', async () => {
    // Fragment census (retire.legal.remaining-misc-sites): 12 tables x 2 vis
    // x (open + enf/mgr x prod/built/eng) = 168 caller shapes; TRUE-scheduled
    // enf/mgr adds 48 planner shapes (mirrors the Rust 216-combo census).
    const rust = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const proc = rust.match(/const METRIC_PROC: &str = r#"([\s\S]*?)"#;/)![1];
    const prodSched = rust.match(/const METRIC_PROD_SCHEDULED_I: &str = r#"([\s\S]*?)"#;/)![1];
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSched = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const VIS_N = "i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?))";
    const VIS_R = `${VIS_N} AND i.kind='request' AND i.created_by=?`;
    const visCases: [string, string[]][] = [[VIS_N, ['c', 'b', 'b', 'd', 'd', 'u']], [VIS_R, ['c', 'b', 'b', 'd', 'd', 'u', 'u']]];
    const tables = ['legal_requests', 'legal_matters', 'legal_contracts', 'legal_obligations', 'legal_compliance', 'legal_licenses', 'legal_corporate', 'legal_ip_assets', 'legal_privacy', 'legal_counsel', 'legal_templates', 'legal_rules'];
    const schedCases: [string, boolean][] = [['TRUE', false], [prodSched, true], [builtSched, true], [engSched, true]];
    const direct = (table: string, vis: string, purchase: string) =>
      `SELECT i.*,t.data FROM legal_items i JOIN ${table} t ON t.item_id=i.id WHERE ${vis} AND ${purchase} AND i.kind=? ORDER BY i.id LIMIT 10001`;
    let caller = 0, total = 0;
    for (const table of tables) {
      for (const [vis, visVals] of visCases) {
        const open = await nativeLegalPlannedStatement('legal_rd_ops_register_rows_open', [...visVals, 'request', table, vis]);
        expect(open.sql).toBe(direct(table, vis, 'TRUE'));
        expect(open.values).toEqual([...visVals, 'request']);
        caller++; total++;
        for (const dim of ['enf', 'mgr']) {
          for (const [sched, isCaller] of schedCases) {
            const purchase = dim === 'mgr' ? `${proc} AND (${sched} OR i.kind IN ('rule','template'))` : `${proc} AND ${sched}`;
            const planned = await nativeLegalPlannedStatement('legal_rd_ops_register_rows_enf', [...visVals, 'request', table, vis, purchase]);
            expect(planned.sql).toBe(direct(table, vis, purchase));
            expect(planned.values).toEqual([...visVals, 'request']);
            total++;
            if (isCaller) caller++;
          }
        }
      }
    }
    expect(caller).toBe(168);
    expect(total).toBe(216);
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    expect(await code(async () => nativeLegalPlannedStatement('legal_rd_ops_register_rows_enf', ['c', 'b', 'b', 'd', 'd', 'u', 'request', 'legal_evil', VIS_N, 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    expect(await code(async () => nativeLegalPlannedStatement('legal_rd_ops_register_rows_enf', ['c', 'b', 'b', 'd', 'd', 'u', 'request', 'legal_requests', VIS_R, 'bogus']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    expect(await code(async () => nativeLegalPlannedStatement('legal_rd_ops_register_rows_enf', ['c', 'b', 'b', 'd', 'd', 'u', 'request', 'legal_requests', VIS_N, `${proc} AND (${builtSched}; DROP OR i.kind IN ('rule','template'))`]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
  });

  it('plans all 8 knowledge prod/eng purchase shapes exactly', async () => {
    // Census (retire.legal.remaining-misc-sites): 4 prod static kinds +
    // 2 eng kinds x {enf,mgr} dims = 8 shapes; eng trailing binds are
    // stripped and the mgr slot releases rule/template kinds.
    const prodKinds = [
      'legal_rd_knowledge_document_available_n_enf_prod',
      'legal_rd_knowledge_document_available_n_mgr_prod',
      'legal_rd_knowledge_document_available_r_enf_prod',
      'legal_rd_knowledge_document_available_r_mgr_prod',
    ];
    const bindsFor = (kind: string): string[] =>
      Array.from({ length: (reads[kind as keyof typeof reads].match(/\?/g) ?? []).length }, (_, i) => `b${i}`);
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    for (const kind of prodKinds) {
      const binds = bindsFor(kind);
      const planned = await nativeLegalPlannedStatement(kind, binds);
      expect(planned.sql).toBe(reads[kind as keyof typeof reads]);
      expect(planned.values).toEqual(binds);
      expect(planned.sql).toContain("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'");
      expect(planned.sql).toContain('AND FALSE ELSE');
      expect(await code(async () => nativeLegalPlannedStatement(kind, binds.slice(0, -1)))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'extra']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const wrongScope = engSched.replace('SELECT i.company_id::text company_id', 'SELECT legal_native.company_id::text company_id');
    for (const kind of ['legal_rd_knowledge_document_available_n_eng', 'legal_rd_knowledge_document_available_r_eng']) {
      expect((reads[kind as keyof typeof reads].match(/__ENG_SCHEDULED__/g) ?? []).length).toBe(1);
      const binds = bindsFor(kind);
      const enf = await nativeLegalPlannedStatement(kind, [...binds, 'enf', engSched]);
      expect(enf.values).toEqual(binds);
      expect(enf.sql).toContain(engSched);
      expect(enf.sql).not.toContain('__ENG_SCHEDULED__');
      const mgr = await nativeLegalPlannedStatement(kind, [...binds, 'mgr', engSched]);
      expect(mgr.values).toEqual(binds);
      expect(mgr.sql).toContain(`(${engSched} OR i.kind IN ('rule','template'))`);
      expect(mgr.sql).not.toContain('__ENG_SCHEDULED__');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'open', engSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'enf', wrongScope]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'enf']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
  });

  it('plans runtime-capability scheduled forms exactly and fails closed (retire.legal.next-read-family-11)', async () => {
    const rust = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const prodSched = rust.match(/const RUNTIME_PROD_SCHEDULED: &str = r#"([\s\S]*?)"#;/)![1];
    const wrongProdSched = rust.match(/const METRIC_PROD_SCHEDULED_I: &str = r#"([\s\S]*?)"#;/)![1];
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSched = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=runtime_legal_settings.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT runtime_legal_settings.company_id::text company_id) engineering_subject)`;
    const wrongEng = engSched.replace('SELECT runtime_legal_settings.company_id::text company_id', 'SELECT i.company_id::text company_id');
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    for (const kind of ['legal_rd_runtime_capability', 'legal_rd_runtime_capability_ai']) {
      expect((reads[kind as keyof typeof reads].match(/__SCHED__/g) ?? []).length).toBe(1);
      expect((reads[kind as keyof typeof reads].match(/\?/g) ?? []).length).toBe(1);
      for (const sched of ['TRUE', prodSched, builtSched, engSched]) {
        const planned = await nativeLegalPlannedStatement(kind, ['company-1', sched]);
        expect(planned.values).toEqual(['company-1']);
        expect(planned.sql).toBe(reads[kind as keyof typeof reads].split('__SCHED__').join(sched));
        expect(planned.sql).not.toContain('__SCHED__');
      }
      // Dev byte parity with the retired fixed template tail.
      expect((await nativeLegalPlannedStatement(kind, ['company-1', 'TRUE'])).sql).toContain('AND TRUE)');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['company-1']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['company-1', 'TRUE', 'extra']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['company-1', 'FALSE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['company-1', 'TRUE; DROP TABLE legal_settings']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['company-1', wrongProdSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['company-1', wrongEng]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['', 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
  });

  it('plans invitation-share scheduled forms exactly and fails closed (retire.legal.next-read-family-12)', async () => {
    const rust = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const prodSched = rust.match(/const RUNTIME_PROD_SCHEDULED: &str = r#"([\s\S]*?)"#;/)![1];
    const wrongProdSched = rust.match(/const METRIC_PROD_SCHEDULED_I: &str = r#"([\s\S]*?)"#;/)![1];
    const invitations = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/invitations.ts', import.meta.url), 'utf8');
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSched = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=runtime_legal_settings.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT runtime_legal_settings.company_id::text company_id) engineering_subject)`;
    const wrongEng = engSched.replace('SELECT runtime_legal_settings.company_id::text company_id', 'SELECT i.company_id::text company_id');
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    expect(invitations).toContain("scheduledFeaturePredicate('runtime_legal_settings.company_id','legal')");
    expect(rust).toContain('INVITATION_SHARE_KINDS');
    for (const kind of ['legal_rd_invitation_share', 'legal_rd_invitation_share_enforced']) {
      const template = reads[kind as keyof typeof reads];
      expect((template.match(/__SCHED__/g) ?? []).length).toBe(1);
      expect((template.match(/\?/g) ?? []).length).toBe(2);
      expect(template).toContain('runtime_legal_settings.enabled AND __SCHED__)');
      for (const sched of ['TRUE', prodSched, builtSched, engSched]) {
        const planned = await nativeLegalPlannedStatement(kind, ['share-1', 1700000000000, sched]);
        expect(planned.values).toEqual(['share-1', 1700000000000]);
        expect(planned.sql).toBe(template.split('__SCHED__').join(sched));
        expect(planned.sql).not.toContain('__SCHED__');
      }
      // Dev byte parity: settings segment is the retired fixed TRUE form;
      // open keeps its purchase tail, enforced keeps the queued EXISTS.
      const dev = (await nativeLegalPlannedStatement(kind, ['share-1', 1700000000000, 'TRUE'])).sql;
      expect(dev).toContain('runtime_legal_settings.enabled AND TRUE)');
      if (kind === 'legal_rd_invitation_share') expect(dev.endsWith('AND TRUE')).toBe(true);
      else expect(dev).toContain('legal_queued_clock');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['share-1', 1700000000000]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['share-1', 1700000000000, 'TRUE', 'extra']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['share-1', 1700000000000, 'FALSE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['share-1', 1700000000000, 'TRUE; DROP TABLE legal_settings']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['share-1', 1700000000000, wrongProdSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['share-1', 1700000000000, wrongEng]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['', 1700000000000, 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['share-1', -1, 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
  });

  it('plans portal-enforced scheduled forms exactly and fails closed (retire.legal.next-read-family-13)', async () => {
    const rust = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const prodSched = rust.match(/const METRIC_PROD_SCHEDULED_I: &str = r#"([\s\S]*?)"#;/)![1];
    const wrongProdSched = rust.match(/const RUNTIME_PROD_SCHEDULED: &str = r#"([\s\S]*?)"#;/)![1];
    const portal = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/portal.ts', import.meta.url), 'utf8');
    const portalPurchases = await readFile(new URL('../../../modules/legal/server/src/adapters/portal-purchases.ts', import.meta.url), 'utf8');
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSched = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const wrongEng = engSched.replace('SELECT i.company_id::text company_id', 'SELECT runtime_legal_settings.company_id::text company_id');
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    expect(portal).toContain("scheduledFeaturePredicate('i.company_id','legal')");
    expect(portalPurchases).toContain("scheduledFeaturePredicate('i.company_id','legal')");
    expect(rust).toContain('PORTAL_ENFORCED_SCHED_KINDS');
    const cases: [string, (string | number | null)[]][] = [
      ['legal_rd_portal_share_enforced', ['share-1', 'a@b.c', 'user-1', 1700000000000]],
      ['legal_rd_portal_shares_enforced', ['a@b.c', 'user-1', 1700000000000]],
      ['legal_rd_portal_snapshot_image_enforced', ['user-1', 'user-1', 'a@b.c', 'user-1', null, 'share-1']],
    ];
    for (const [kind, binds] of cases) {
      const template = reads[kind as keyof typeof reads];
      expect((template.match(/__SCHED__/g) ?? []).length).toBe(1);
      expect((template.match(/\?/g) ?? []).length).toBe(binds.length);
      expect(template).toContain('AND __SCHED__)');
      expect(template).toContain('legal_portal_purchase_clock');
      for (const sched of ['TRUE', prodSched, builtSched, engSched]) {
        const planned = await nativeLegalPlannedStatement(kind, [...binds, sched]);
        expect(planned.values).toEqual(binds);
        expect(planned.sql).toBe(template.split('__SCHED__').join(sched));
        expect(planned.sql).not.toContain('__SCHED__');
      }
      // Dev byte parity: the purchase tail is the retired fixed TRUE form.
      const dev = (await nativeLegalPlannedStatement(kind, [...binds, 'TRUE'])).sql;
      expect(dev).toContain('AND TRUE)');
      expect(await code(async () => nativeLegalPlannedStatement(kind, binds))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'TRUE', 'extra']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'FALSE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'TRUE; DROP TABLE legal_shares']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, wrongProdSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, wrongEng]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['', ...binds.slice(1), 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
  });

  it('plans read-scope enforced scheduled forms exactly and fails closed (retire.legal.next-read-family-14)', async () => {
    const rust = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const prodSched = rust.match(/const METRIC_PROD_SCHEDULED_I: &str = r#"([\s\S]*?)"#;/)![1];
    const wrongProdSched = rust.match(/const RUNTIME_PROD_SCHEDULED: &str = r#"([\s\S]*?)"#;/)![1];
    const service = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/service.ts', import.meta.url), 'utf8');
    const operations = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/operations.ts', import.meta.url), 'utf8');
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSched = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const wrongEng = engSched.replace('SELECT i.company_id::text company_id', 'SELECT runtime_legal_settings.company_id::text company_id');
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    expect(service).toContain("scheduledFeaturePredicate('i.company_id','legal')");
    expect(operations).toContain("scheduledFeaturePredicate('i.company_id','legal')");
    expect(rust).toContain('READ_SCOPE_ENFORCED_SCHED_KINDS');
    expect(rust).toContain('plan_read_scope_enforced_scheduled');
    const cases: [string, number][] = [
      ['legal_rd_service_items_n_enf', 17],
      ['legal_rd_service_total_n_enf', 16],
      ['legal_rd_service_counts_n_enf', 6],
      ['legal_rd_service_items_r_enf', 18],
      ['legal_rd_service_total_r_enf', 17],
      ['legal_rd_service_counts_r_enf', 7],
      ['legal_rd_ops_hold_preview_n_enf', 7],
      ['legal_rd_ops_hold_preview_r_enf', 8],
    ];
    for (const [kind, bindCount] of cases) {
      const template = reads[kind as keyof typeof reads];
      const binds = Array.from({ length: bindCount }, (_, i) => `b${i}`);
      expect((template.match(/__SCHED__/g) ?? []).length).toBe(1);
      expect((template.match(/\?/g) ?? []).length).toBe(bindCount);
      expect(template).toContain('AND __SCHED__');
      expect(template).not.toContain('AND TRUE');
      expect(template).toContain('legal_purchase_clock');
      for (const [dim, sched] of [['enf', 'TRUE'], ['mgr', 'TRUE'], ['enf', prodSched], ['mgr', prodSched], ['enf', builtSched], ['mgr', builtSched], ['enf', engSched], ['mgr', engSched]] as const) {
        const segment = dim === 'mgr' ? `(${sched} OR i.kind IN ('rule','template'))` : sched;
        const planned = await nativeLegalPlannedStatement(kind, [...binds, dim, sched]);
        expect(planned.values).toEqual(binds);
        expect(planned.sql).toBe(template.split('__SCHED__').join(segment));
        expect(planned.sql).not.toContain('__SCHED__');
      }
      // Dev byte parity: enf/TRUE is the retired fixed TRUE release tail.
      const dev = (await nativeLegalPlannedStatement(kind, [...binds, 'enf', 'TRUE'])).sql;
      expect(dev).toContain('AND TRUE');
      expect((await nativeLegalPlannedStatement(kind, [...binds, 'mgr', 'TRUE'])).sql).toContain("AND (TRUE OR i.kind IN ('rule','template'))");
      expect(await code(async () => nativeLegalPlannedStatement(kind, binds))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'enf']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'enf', 'TRUE', 'extra']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'open', 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'enf', 'FALSE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'enf', 'TRUE; DROP TABLE legal_items']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'enf', wrongProdSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'mgr', wrongProdSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'enf', wrongEng]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['', ...binds.slice(1), 'enf', 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
  });

  it('plans released-item scheduled forms exactly and fails closed (retire.legal.next-read-family-17)', async () => {
    const rust = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const prodSched = rust.match(/const METRIC_PROD_SCHEDULED_I: &str = r#"([\s\S]*?)"#;/)![1];
    const wrongProdSched = rust.match(/const RUNTIME_PROD_SCHEDULED: &str = r#"([\s\S]*?)"#;/)![1];
    const purchases = await readFile(new URL('../../../modules/legal/server/src/adapters/purchases.ts', import.meta.url), 'utf8');
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSched = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const wrongEng = engSched.replace('SELECT i.company_id::text company_id', 'SELECT runtime_legal_settings.company_id::text company_id');
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    expect(purchases).toContain("scheduledFeaturePredicate('i.company_id','legal')");
    expect(rust).toContain('RELEASED_ITEM_SCHED_KINDS');
    expect(rust).toContain('plan_released_item_scheduled');
    const cases: [string, (string | number | null)[], string][] = [
      ['legal_rd_purchase_released_item', ['item-1', 'company-1'], 'AND __SCHED__'],
      ['legal_rd_purchase_released_item_holding_manager', ['item-1', 'company-1'], "AND (__SCHED__ OR i.kind IN ('rule','template'))"],
    ];
    for (const [kind, binds, slotTail] of cases) {
      const template = reads[kind as keyof typeof reads];
      expect((template.match(/__SCHED__/g) ?? []).length).toBe(1);
      expect((template.match(/\?/g) ?? []).length).toBe(binds.length);
      expect(template).toContain(slotTail);
      expect(template).not.toContain('AND TRUE');
      for (const sched of ['TRUE', prodSched, builtSched, engSched]) {
        const planned = await nativeLegalPlannedStatement(kind, [...binds, sched]);
        expect(planned.values).toEqual(binds);
        expect(planned.sql).toBe(template.split('__SCHED__').join(sched));
        expect(planned.sql).not.toContain('__SCHED__');
      }
      // Dev byte parity: TRUE is the retired fixed release tail.
      const dev = (await nativeLegalPlannedStatement(kind, [...binds, 'TRUE'])).sql;
      if (kind.endsWith('holding_manager')) expect(dev).toContain("AND (TRUE OR i.kind IN ('rule','template'))");
      else expect(dev).toContain('AND TRUE');
      expect(await code(async () => nativeLegalPlannedStatement(kind, binds))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'TRUE', 'extra']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'FALSE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'TRUE; DROP TABLE legal_items']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, wrongProdSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, wrongEng]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['', ...binds.slice(1), 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
  });

  it('plans work-rows scheduled forms exactly and fails closed (retire.legal.next-read-family-16)', async () => {
    const rust = await readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8');
    const prodSched = rust.match(/const METRIC_PROD_SCHEDULED_I: &str = r#"([\s\S]*?)"#;/)![1];
    const wrongProdSched = rust.match(/const RUNTIME_PROD_SCHEDULED: &str = r#"([\s\S]*?)"#;/)![1];
    const workPurchases = await readFile(new URL('../../../modules/legal/server/src/adapters/work-purchases.ts', import.meta.url), 'utf8');
    const pmsRs = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
    const caseTpl = pmsRs.match(/pub const ROLLOUT_ACTIVE: &str = r#"([\s\S]*?)"#;\n/)![1];
    const stamp = `release-${'f'.repeat(64)}`;
    const builtSched = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND ${caseTpl.split('__PMS_RELEASE__').join(stamp)})`;
    const accepted = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
    const fp = 'a'.repeat(64), mf = 'b'.repeat(64);
    const engSched = `(SELECT (${accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)`;
    const wrongEng = engSched.replace('SELECT i.company_id::text company_id', 'SELECT runtime_legal_settings.company_id::text company_id');
    const code = async (run: () => Promise<unknown>): Promise<string | null> => {
      try { await run(); return null; } catch (error) { return (error as { code?: string }).code ?? null; }
      };
    expect(workPurchases).toContain('...scope.values,scheduledWork]');
    expect(rust).toContain('WORK_ROWS_SCHED_KINDS');
    expect(rust).toContain('plan_work_rows_scheduled');
    const cases: [string, (string | number | null)[], string][] = [
      ['legal_rd_work_rows_n_enf', ['user-one', 'a,b', 'c', 'b', 'b', 'd', 'd', 'user-one'], 'AND __SCHED__'],
      ['legal_rd_work_rows_n_mgr', ['user-one', 'a,b', 'c', 'b', 'b', 'd', 'd', 'user-one'], "AND (__SCHED__ OR i.kind IN ('rule','template'))"],
      ['legal_rd_work_rows_r_enf', ['user-one', 'a,b', 'c', 'b', 'b', 'd', 'd', 'user-one', 'user-one'], 'AND __SCHED__'],
      ['legal_rd_work_rows_r_mgr', ['user-one', 'a,b', 'c', 'b', 'b', 'd', 'd', 'user-one', 'user-one'], "AND (__SCHED__ OR i.kind IN ('rule','template'))"],
    ];
    for (const [kind, binds, slotTail] of cases) {
      const template = reads[kind as keyof typeof reads];
      expect((template.match(/__SCHED__/g) ?? []).length).toBe(1);
      expect((template.match(/\?/g) ?? []).length).toBe(binds.length);
      if (kind.endsWith('_mgr')) expect(template).toContain(slotTail);
      else expect(template.endsWith(slotTail)).toBe(true);
      expect(template).not.toContain('AND TRUE');
      for (const sched of ['TRUE', prodSched, builtSched, engSched]) {
        const planned = await nativeLegalPlannedStatement(kind, [...binds, sched]);
        expect(planned.values).toEqual(binds);
        expect(planned.sql).toBe(template.split('__SCHED__').join(sched));
        expect(planned.sql).not.toContain('__SCHED__');
      }
      // Dev byte parity: TRUE is the retired fixed work tail.
      const dev = (await nativeLegalPlannedStatement(kind, [...binds, 'TRUE'])).sql;
      if (kind.endsWith('_mgr')) expect(dev).toContain("AND (TRUE OR i.kind IN ('rule','template'))");
      else expect(dev.endsWith('AND TRUE')).toBe(true);
      expect(await code(async () => nativeLegalPlannedStatement(kind, binds))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'TRUE', 'extra']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'FALSE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, 'TRUE; DROP TABLE legal_items']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, wrongProdSched]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [...binds, wrongEng]))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, ['', ...binds.slice(1), 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(await code(async () => nativeLegalPlannedStatement(kind, [binds[0], 'a,,b', ...binds.slice(2), 'TRUE']))).toBe('NATIVE_LEGAL_READ_PLAN_INVALID');
    }
  });

  it('executes the owner statement on the caller unit with the original binds', async () => {
    const rows = [{ id: 'row-one' }];
    const { database, calls } = fake(rows);
    const all = await nativeLegalReadAll('legal_rd_service_events', ['item-one'], database);
    expect(all.results).toEqual(rows);
    expect(calls).toEqual([{ sql: reads['legal_rd_service_events'], binds: ['item-one'] }]);

    const first = await nativeLegalReadFirst('legal_rd_portal_item', ['item-one'], database);
    expect(first).toEqual(rows[0]);
    expect(calls[1]).toEqual({ sql: reads['legal_rd_portal_item'], binds: ['item-one'] });

    await nativeLegalReadFirst('legal_rd_configuration_settings', ['company-a', 'company-a'], database);
    expect(calls[2]).toEqual({
      sql: reads['legal_rd_configuration_settings'],
      binds: ['company-a', 'company-a'],
    });
    await nativeLegalReadFirst('legal_rd_retention_execution_source', ['destruction-one'], database);
    expect(calls[3]).toEqual({
      sql: reads['legal_rd_retention_execution_source'],
      binds: ['destruction-one'],
    });
    wave3Bodies.length = 0;
    const guard = nativeLegalGuard(
      'legal_guard_member_present',
      'key',
      'legal-executed-reviewer',
      ['item-one', 'user-one'],
      database,
    ) as unknown as { run(): Promise<unknown> };
    await guard.run();
    expect(wave3Bodies.at(-1)!.values).toEqual([
      'key',
      'legal-executed-reviewer',
      'item-one',
      'user-one',
      guards['legal_guard_member_present'],
    ]);
  });

  it('returns null for a missing first row without changing the statement', async () => {
    const { database, calls } = fake([]);
    expect(await nativeLegalReadFirst('legal_rd_portal_receipt', ['key-one'], database)).toBeNull();
    expect(calls).toEqual([{ sql: reads['legal_rd_portal_receipt'], binds: ['key-one'] }]);
  });

  it('fails closed on an unknown kind, wrong arity or invalid value', async () => {
    const { database, calls } = fake([]);
    for (const run of [
      () => nativeLegalReadAll('legal_rd_unknown', [], database),
      () => nativeLegalReadAll('legal_rd_portal_item', [], database),
      () => nativeLegalReadAll('legal_rd_portal_item', ['', 1], database),
      () => nativeLegalReadAll('legal_rd_portal_item', [-1], database),
      () => nativeLegalReadAll('legal_rd_portal_item', [Number.MAX_SAFE_INTEGER + 1], database),
    ])
      await expect(run()).rejects.toMatchObject({
        code: 'NATIVE_LEGAL_READ_PLAN_INVALID',
      });
    expect(calls).toEqual([]);
  });

  it('removes the retired statements from the TypeScript callers', async () => {
    const [portal, service] = await Promise.all([
      readFile(
        new URL('../../../modules/legal/server/src/adapters/legal/portal.ts', import.meta.url),
        'utf8',
      ),
      readFile(
        new URL('../../../modules/legal/server/src/adapters/legal/service.ts', import.meta.url),
        'utf8',
      ),
    ]);
    for (const text of [portal, service]) {
      expect(text).not.toContain('legalPointByIdSql(');
      expect(text).not.toContain('legalItemKeyHeadSql(');
      expect(text).not.toContain('legalEnvelopeSignerReadHead(');
      expect(text).not.toContain('legalRecentItemListSql(');
      expect(text).not.toContain('legalItemOrderedSql(');
      expect(text).not.toContain('legalPointByKeySql(');
      expect(text).not.toContain('legalOrderedKeyHeadSql(');
      expect(text).not.toContain('legalDocumentByIdSql');
      expect(text).not.toContain('legalDestructionActiveSql');
      expect(text).not.toContain('legalEventsByItemSql');
    }
    expect(portal).not.toContain('legalSettingsEnabledSql');
    for (const kind of fixedKinds.slice(0, 11)) { expect(portal).toContain(kind); expect(portal).not.toContain(kind.toUpperCase()); }
    for (const kind of fixedKinds.filter(kind => kind.startsWith('legal_rd_service_')))
      expect(service).toContain(kind);
    const [corpus, documents, operations, purchases, access] = await Promise.all([
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/law-corpus.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/documents.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/operations.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/purchases.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/access.ts', import.meta.url), 'utf8'),
    ]);
    for (const kind of fixedKinds.filter(kind => [
      'legal_rd_law_inspection_ocr',
      'legal_rd_law_source_active',
      'legal_rd_law_source_check_pending',
      'legal_rd_law_revision_approved',
      'legal_rd_law_applicability_point',
      'legal_rd_law_review',
      'legal_rd_law_text_review',
    ].includes(kind)))
      expect(corpus).toContain(kind);
    for (const kind of fixedKinds.filter(kind => kind.startsWith('legal_rd_ops_') && kind !== 'legal_rd_ops_signer_access'))
      { expect(operations).toContain(kind); expect(operations).not.toContain(kind.toUpperCase()); }
    for (const kind of ['legal_rd_approved_version', 'legal_rd_next_document_version', 'legal_rd_document', 'legal_rd_document_disposed', 'legal_rd_document_destroying'])
      { expect(documents).toContain(kind); expect(documents).not.toContain(kind.toUpperCase()); }
    expect(purchases).toContain('legal_rd_item_image');
    expect(purchases).toContain('legal_rd_purchase_released_item');
    expect(purchases).toContain('legal_rd_purchase_released_item_holding_manager');
    for (const kind of fixedKinds.filter(kind => kind.startsWith('legal_rd_purchase_authority_') || kind.startsWith('legal_rd_purchase_source_witness_')))
      expect(purchases).toContain(kind);
    expect(access).toContain('legal_rd_settings_enabled');
    expect(access).not.toContain('LEGAL_RD_SETTINGS_ENABLED');
    const [retention, signing, jobs, sourceWorker, destruction, readPlan] = await Promise.all([
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/retention.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/signing.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/jobs.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/law-source-worker.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/native-legal-read.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url), 'utf8'),
    ]);
    for (const kind of ['legal_rd_retention_policy', 'legal_rd_retention_policy_approved', 'legal_rd_retention_assignment_eligible', 'legal_rd_retention_destruction'])
      { expect(retention).toContain(kind); expect(retention).not.toContain(kind.toUpperCase()); }
    expect(retention).toContain('legal_guard_retention_policy_version'); expect(retention).not.toContain('LEGAL_GUARD_RETENTION_POLICY_VERSION');
    expect(retention).toContain('legal_guard_retention_no_hold'); expect(retention).not.toContain('LEGAL_GUARD_RETENTION_NO_HOLD');
    expect(signing).toContain('legal_rd_signing_envelope');
    expect(signing).toContain('legal_guard_signing_envelope');
    expect(jobs).toContain('legal_rd_settings_ai_enabled'); expect(jobs).not.toContain('LEGAL_RD_SETTINGS_AI_ENABLED');
    expect(jobs).toContain('legal_rd_settings_enabled_ai'); expect(jobs).not.toContain('LEGAL_RD_SETTINGS_ENABLED_AI');
    expect(jobs).toContain('legal_guard_ai_limit'); expect(jobs).not.toContain('LEGAL_GUARD_AI_LIMIT');
    const references = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/references.ts', import.meta.url), 'utf8');
    const processing = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/processing.ts', import.meta.url), 'utf8');
    expect(references).toContain('legal_guard_reference_limit');
    expect(processing).toContain('legal_guard_processing_rate');
    expect(readPlan).toContain('LEGAL_RD_DESTRUCTION_ASSIGNMENT_ELIGIBLE');
    expect(sourceWorker).toContain('legal_rd_law_source');
    expect(sourceWorker).toContain('legal_rd_law_source_check_unchanged');
    expect(readPlan).toContain('LEGAL_RD_RUNTIME_PRESERVATION');
    expect(readPlan).toContain('LEGAL_RD_RUNTIME_MINIO_PRESERVATION');
    for (const kind of ['legal_guard_law_review_retiring', 'legal_guard_law_review_current', 'legal_guard_text_review_retiring', 'legal_guard_text_review_current'])
      expect(corpus).toContain(kind);
    expect(corpus).toContain('legal_write_law_review_update');
    expect(corpus).not.toContain('LEGAL_WRITE_LAW_REVIEW_UPDATE');
    expect(corpus).toContain('legal_write_doc_review_update');
    expect(corpus).not.toContain('LEGAL_WRITE_DOC_REVIEW_UPDATE');
    expect(corpus).toContain('nativeLegalWriteStatement');
    const [features, governance, trust, executed, record, rollout, execution] = await Promise.all([
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/features.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/governance.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/trust.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/executed-copies.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/record-purchases.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/pms-rollout-facts.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/retention-execution.ts', import.meta.url), 'utf8'),
    ]);
    for (const kind of ['legal_rd_member_present', 'legal_rd_document_item_pair', 'legal_rd_counsel_conflict', 'legal_rd_counsel_fees'])
      { expect(features).toContain(kind); expect(features).not.toContain(kind.toUpperCase()); }
    for (const kind of ['legal_rd_intake_form', 'legal_rd_intake_form_approved', 'legal_rd_member_present', 'legal_rd_document_item_pair', 'legal_rd_authority', 'legal_guard_form_draft', 'legal_guard_authority_version', 'legal_rd_ops_signer_access'])
      { expect(governance).toContain(kind); expect(governance).not.toContain(kind.toUpperCase()); }
    expect(trust).toContain('legal_guard_trust_version');
    expect(trust).toContain('legal_guard_trust_limit');
    expect(executed).toContain('legal_guard_member_present');
    expect(executed).toContain('legal_guard_executed_current');
    expect(record).not.toContain('legal_rd_item_kind');
    for (const kind of ['legal_rd_record_workspace_guard_n_true_enf_prod','legal_rd_record_workspace_guard_r_true_enf_prod','legal_rd_record_workspace_guard_n_true_mgr_prod','legal_rd_record_workspace_guard_r_true_mgr_prod','legal_rd_record_workspace_guard_n_false_enf_prod','legal_rd_record_workspace_guard_r_false_enf_prod','legal_rd_record_workspace_guard_n_false_mgr_prod','legal_rd_record_workspace_guard_r_false_mgr_prod'])
      { expect(record).not.toContain(kind); expect(record).not.toContain(kind.toUpperCase()); }
    for (const kind of ['legal_rd_record_workspace_guard_n_true_eng','legal_rd_record_workspace_guard_r_true_eng','legal_rd_record_workspace_guard_n_false_eng','legal_rd_record_workspace_guard_r_false_eng'])
      { expect(record).not.toContain(kind); expect(record).not.toContain(kind.toUpperCase()); }
    for (const kind of ['legal_rd_record_workspace_guard_n_true_enf_built','legal_rd_record_workspace_guard_n_true_mgr_built','legal_rd_record_workspace_guard_n_false_enf_built','legal_rd_record_workspace_guard_n_false_mgr_built','legal_rd_record_workspace_guard_r_true_enf_built','legal_rd_record_workspace_guard_r_true_mgr_built','legal_rd_record_workspace_guard_r_false_enf_built','legal_rd_record_workspace_guard_r_false_mgr_built'])
      { expect(record).not.toContain(kind); expect(record).not.toContain(kind.toUpperCase()); }
    expect(record).not.toContain('contract.workspaceGuard');
    const work = await readFile(new URL('../../../modules/legal/server/src/adapters/work-purchases.ts', import.meta.url), 'utf8');
    for (const kind of ['legal_rd_work_rows_n_enf','legal_rd_work_rows_n_mgr','legal_rd_work_rows_r_enf','legal_rd_work_rows_r_mgr','legal_rd_work_rows_n_enf_prod','legal_rd_work_rows_n_mgr_prod','legal_rd_work_rows_r_enf_prod','legal_rd_work_rows_r_mgr_prod','legal_rd_work_rows_n_enf_built','legal_rd_work_rows_n_mgr_built','legal_rd_work_rows_r_enf_built','legal_rd_work_rows_r_mgr_built','legal_rd_work_rows_n_eng','legal_rd_work_rows_r_eng'])
      { expect(work).toContain(kind); expect(work).not.toContain(kind.toUpperCase()); }
    expect(work).not.toContain('database.prepare');
    // Consumer feeds the whole list through the single slot bind in all
    // three branches (TRUE/prod, built, eng); never per-id binds.
    expect(work.match(/ids\.join\(','\)/g)).toHaveLength(3);
    expect(work).not.toContain('...ids');
    const knowledge = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/knowledge.ts', import.meta.url), 'utf8');
    for (const kind of ['legal_rd_knowledge_document_available_n_enf_prod','legal_rd_knowledge_document_available_n_mgr_prod','legal_rd_knowledge_document_available_r_enf_prod','legal_rd_knowledge_document_available_r_mgr_prod','legal_rd_knowledge_document_available_n_enf_built','legal_rd_knowledge_document_available_n_mgr_built','legal_rd_knowledge_document_available_r_enf_built','legal_rd_knowledge_document_available_r_mgr_built','legal_rd_knowledge_document_available_n_eng','legal_rd_knowledge_document_available_r_eng'])
      expect(knowledge).toContain(kind);
    expect(knowledge).not.toContain('legalCorpusSourceCleanHead(`${v.sql}');
    const metric = await readFile(new URL('../../../modules/legal/server/src/adapters/executive-metric-projections.ts', import.meta.url), 'utf8');
    for (const kind of ['legal_rd_metric_records','legal_rd_metric_contract_value','legal_rd_metric_exposure','legal_rd_metric_obligations','legal_rd_metric_holds'])
      { expect(metric).toContain(kind); expect(metric).not.toContain(kind.toUpperCase()); }
    expect(metric).not.toContain('database.prepare');
    expect(metric).toContain('nativeLegalPlannedStatement');
    const opsFile = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/operations.ts', import.meta.url), 'utf8');
    for (const kind of ['legal_rd_ops_register_rows_open','legal_rd_ops_register_rows_enf'])
      { expect(opsFile).toContain(kind); expect(opsFile).not.toContain(kind.toUpperCase()); }
    expect(opsFile).not.toContain('database.prepare');
    expect(opsFile).not.toContain('contract.registerRows');
    const [integrations, evidenceSources] = await Promise.all([
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/integrations.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/executive-main-evidence-sources.ts', import.meta.url), 'utf8'),
    ]);
    for (const kind of fixedKinds.filter(kind => kind.startsWith('legal_rd_integrations_')))
      expect(integrations).toContain(`'${kind}'`);
    for (const kind of fixedKinds.filter(kind => kind.startsWith('legal_rd_evidence_obligation_') || kind.startsWith('legal_rd_evidence_hold_')))
      expect(evidenceSources).toContain(`'${kind}'`);
    for (const kind of fixedKinds.filter(kind => kind.startsWith('legal_rd_integrations_') || kind.startsWith('legal_rd_evidence_obligation_') || kind.startsWith('legal_rd_evidence_hold_')))
      expect(destruction).not.toContain(kind.toUpperCase());
    expect(rollout).toContain('legal_rd_settings_enabled_flag');
    expect(execution).toContain('legal_rd_retention_execution_source'); expect(execution).not.toContain('LEGAL_RD_RETENTION_EXECUTION_SOURCE');
    for (const kind of Object.values(reads))
      expect(kind).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|LOCK TABLE|FOR\s+(?:UPDATE|SHARE)|pg_advisory/i);
    const factCallers = await readFile(new URL('../../../modules/legal/server/src/adapters/legal/access.ts', import.meta.url), 'utf8');
    expect(factCallers).toContain('factReads[kind]');
    expect(factCallers).not.toContain('legalFactDataSql');
    expect(purchases).not.toContain('contract.configurationImage');
    expect(purchases).toContain('legal_rd_configuration_settings');
  });

  it('keeps the SQL contract in the native owner and out of TypeScript', async () => {
    const [plan, publicRead, helper] = await Promise.all([
      readFile(
        new URL('../../../modules/legal/server/src/adapters/native_read_plan.rs', import.meta.url),
        'utf8',
      ),
      readFile(
        new URL('../../../modules/legal/server/src/public/legal_read_plan.rs', import.meta.url),
        'utf8',
      ),
      readFile(
        new URL('../../../modules/legal/server/src/adapters/native-legal-read.ts', import.meta.url),
        'utf8',
      ),
    ]);
    expect(plan).toContain('include_str!("legal-read-plan-sources.json")');
    expect(plan).toContain('include_str!("legal-write-plan-sources.json")');
    expect(plan).toContain('pub fn plan_legal_write');
    expect(plan).toContain('pub const LEGAL_RD_KINDS: [&str; 575]');
    expect(plan).toContain('pub fn legal_read_plan_sql');
    expect(publicRead).toContain('LEGAL_RD_PORTAL_DOCUMENT_SUMMARY');
    expect(publicRead).toContain('legal_read_plan_sql');
    // Write-plan branch re-exported through the public contract
    // (retire.legal.remaining-misc-sites), not crate-visibility only.
    expect(publicRead).toContain('LEGAL_WRITE_KINDS');
    expect(publicRead).toContain('LEGAL_WRITE_LAW_REVIEW_UPDATE');
    expect(publicRead).toContain('LEGAL_WRITE_DOC_REVIEW_UPDATE');
    expect(publicRead).toContain('LEGAL_WRITE_PLAN_SOURCES_JSON');
    expect(publicRead).toContain('LegalWriteStatement');
    expect(publicRead).toContain('legal_write_plan_sql');
    expect(publicRead).toContain('legal_write_plan_bind_count');
    expect(publicRead).toContain('plan_legal_write');
    // The bridge holds no visibility/prod-scheduled planner consts
    // (fam22; METRIC_PROC left in fam21); the purchase-head prefix plus
    // the visibility validator head are the only legal-table fragments
    // left in the bridge text.
    expect(helper).not.toContain('const METRIC_PROC');
    expect(helper).not.toContain('const METRIC_VIS_N');
    expect(helper).not.toContain('const METRIC_VIS_R');
    expect(helper).not.toContain('const METRIC_PROD_SCHEDULED_I');
    expect((helper.match(/FROM legal_/g) ?? []).length).toBe(0);
    expect(helper).toContain('ERPX_NATIVE_LEGAL_READ_CONFIG');
    expect(helper).toContain('read-plan');
    expect(helper).not.toContain('-sources.json');
  });

  it('keeps sync fragment builders byte-identical to the owner contracts', async () => {
    const accessJson = JSON.parse(
      await readFile(new URL('../../../modules/legal/server/src/adapters/legal-access-sources.json', import.meta.url), 'utf8'),
    ) as Record<string, string>;
    const runtimeJson = JSON.parse(
      await readFile(new URL('../../../modules/legal/server/src/adapters/legal-runtime-gate-sources.json', import.meta.url), 'utf8'),
    ) as Record<string, string>;
    const r29Json = JSON.parse(
      await readFile(new URL('../../../modules/legal/server/src/adapters/legal-read-tail-r29-sources.json', import.meta.url), 'utf8'),
    ) as Record<string, string>;
    const lockJson = JSON.parse(
      await readFile(new URL('../../../modules/legal/server/src/adapters/legal-lock-plan-sources.json', import.meta.url), 'utf8'),
    ) as Record<string, string>;
    const fill = (template: string, values: Record<string, string>) => {
      let rendered = template;
      for (const [name, value] of Object.entries(values)) rendered = rendered.split(`{${name}}`).join(value);
      return rendered;
    };
    const { visibility } = await import('../../../modules/legal/server/src/adapters/legal/access');
    const { legalRuntimePredicate } = await import('../../../modules/legal/server/src/adapters/legal/runtime-gate');
    const { legalPurchaseClockExistsSql } = await import('../../../modules/legal/server/src/adapters/legal-read-tail-r29-sources');
    const { runNativeLegalLock } = await import('../../../modules/legal/server/src/adapters/native-legal-lock');
    const { scheduledFeaturePredicate } = await import('@erpx/pms-server/public/feature-availability');
    const actor = {
      companyId: 'c1', branchId: 'b1', departmentId: 'd1', userId: 'u1', role: 'legal_manager',
      modules: [], assignmentId: 'a1',
    } as never;
    const guardI = fill(accessJson.visibilityMemberGuard!, { alias: 'i' });
    expect(visibility(actor).sql).toContain(guardI);
    expect(visibility(actor, 'legal_native').sql).toContain(fill(accessJson.visibilityMemberGuard!, { alias: 'legal_native' }));
    expect(visibility({ ...(actor as object), role: 'legal_requester' } as never, 't').sql)
      .toContain(fill(accessJson.visibilityMemberGuard!, { alias: 't' }));
    for (const capability of ['operations', 'ai'] as const) {
      const expected = fill(runtimeJson.settingsPredicate!, {
        companyExpression: 'x.company_id',
        aiEnabled: capability === 'ai' ? ' AND runtime_legal_settings.ai_enabled' : '',
        scheduledFeaturePredicate: scheduledFeaturePredicate('runtime_legal_settings.company_id', 'legal'),
      });
      expect(legalRuntimePredicate('x.company_id', capability)).toBe(expected);
    }
    expect(legalPurchaseClockExistsSql('legal_purchase_clock', 'PRED'))
      .toBe(fill(r29Json.purchaseClockExists!, {
        purchaseClockCte: r29Json.purchaseClockCte!, clock: 'legal_purchase_clock', separator: ' ', predicate: 'PRED',
      }));
    expect(legalPurchaseClockExistsSql('legal_queued_clock', 'PRED', ''))
      .toBe(fill(r29Json.purchaseClockExists!, {
        purchaseClockCte: r29Json.purchaseClockCte!, clock: 'legal_queued_clock', separator: '', predicate: 'PRED',
      }));
    for (const [kind, sql] of Object.entries(lockJson)) {
      const { database, calls } = fake([]);
      const binds = Array.from({ length: (sql.match(/\?/g) ?? []).length }, (_, i) => `b${i}`);
      await runNativeLegalLock(database, kind, binds);
      expect(calls).toEqual([{ sql, binds }]);
    }
    const { hospitalityOwnerProjectionSources } = await import(
      '../../../modules/legal/server/src/adapters/hospitality-owner-projection-sources'
    );
    const hospitality = await hospitalityOwnerProjectionSources();
    expect(hospitality).toEqual({
      legal_documents: reads['legal_rd_hospitality_projection_legal_documents'],
      legal_file_preservations: reads['legal_rd_hospitality_projection_legal_file_preservations'],
      legal_hold_targets: reads['legal_rd_hospitality_projection_legal_hold_targets'],
      legal_holds: reads['legal_rd_hospitality_projection_legal_holds'],
    });
  });
});
