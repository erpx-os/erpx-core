import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect } from 'vitest';

/** Lane 534 (P1 cutover round 7, legal): the 24 non-KEEP bridge consts are
 * literalized at their sole prod call sites and deleted from
 * native-legal-read.ts. Lane 727 (P1): the last 15 consts (12
 * LEGAL_RD_RETENTION_* + 3 runtime) are likewise literalized at their prod
 * call sites and deleted; zero LEGAL_RD or LEGAL_GUARD consts remain. */

/** Deleted bridge symbol -> [kind literal, sole prod consumer]. */
const deleted = new Map<string, [string, string]>([
  ['LEGAL_RD_ATTACHMENT_FILE_PRESERVATIONS', ['legal_rd_attachment_file_preservations', 'attachments-service-facts.ts']],
  ['LEGAL_RD_BACKFILL_ATTACHMENT_DOCUMENTS', ['legal_rd_backfill_attachment_documents', 'attachment-migration-facts.ts']],
  ['LEGAL_RD_BACKFILL_ATTACHMENT_EXTERNAL', ['legal_rd_backfill_attachment_external', 'attachment-migration-facts.ts']],
  ['LEGAL_RD_ATTACHMENT_PURCHASE_SOURCE', ['legal_rd_attachment_purchase_source', 'attachment-purchases.ts']],
  ['LEGAL_RD_INVITATION_SHARE', ['legal_rd_invitation_share', 'legal/invitations.ts']],
  ['LEGAL_RD_INVITATION_SHARE_ENFORCED', ['legal_rd_invitation_share_enforced', 'legal/invitations.ts']],
  ['LEGAL_RD_SIGNING_ENVELOPE', ['legal_rd_signing_envelope', 'legal/signing.ts']],
  ['LEGAL_RD_LAW_SOURCE', ['legal_rd_law_source', 'legal/law-source-worker.ts']],
  ['LEGAL_RD_LAW_SOURCE_CHECK_UNCHANGED', ['legal_rd_law_source_check_unchanged', 'legal/law-source-worker.ts']],
  ['LEGAL_RD_SETTINGS_ENABLED_FLAG', ['legal_rd_settings_enabled_flag', 'pms-rollout-facts.ts']],
  ['LEGAL_RD_EVIDENCE_ATTACHMENT_LINK', ['legal_rd_evidence_attachment_link', 'evidence-attachment-read.ts']],
  ['LEGAL_RD_EVIDENCE_DOCUMENT_AVAILABLE', ['legal_rd_evidence_document_available', 'legal/citations.ts']],
  ['LEGAL_RD_RUNTIME_MINIO_HELD', ['legal_rd_runtime_minio_held', 'runtime-minio-mutation-authority.ts']],
  ['LEGAL_GUARD_ATTACHMENT_OWNER_VERSION', ['legal_guard_attachment_owner_version', 'attachments-service-facts.ts']],
  ['LEGAL_GUARD_ATTACHMENT_PURCHASE_SOURCE', ['legal_guard_attachment_purchase_source', 'attachment-purchases.ts']],
  ['LEGAL_GUARD_RETENTION_POLICY_VERSION', ['legal_guard_retention_policy_version', 'legal/retention.ts']],
  ['LEGAL_GUARD_RETENTION_NO_HOLD', ['legal_guard_retention_no_hold', 'legal/retention.ts']],
  ['LEGAL_GUARD_SIGNING_ENVELOPE', ['legal_guard_signing_envelope', 'legal/signing.ts']],
  ['LEGAL_GUARD_TRUST_VERSION', ['legal_guard_trust_version', 'legal/trust.ts']],
  ['LEGAL_GUARD_MEMBER_PRESENT', ['legal_guard_member_present', 'legal/executed-copies.ts']],
  ['LEGAL_GUARD_TRUST_LIMIT', ['legal_guard_trust_limit', 'legal/trust.ts']],
  ['LEGAL_GUARD_REFERENCE_LIMIT', ['legal_guard_reference_limit', 'legal/references.ts']],
  ['LEGAL_GUARD_PROCESSING_RATE', ['legal_guard_processing_rate', 'legal/processing.ts']],
  ['LEGAL_GUARD_EXECUTED_CURRENT', ['legal_guard_executed_current', 'legal/executed-copies.ts']],
  ['LEGAL_RD_RUNTIME_CAPABILITY', ['legal_rd_runtime_capability', 'legal/runtime-gate.ts']],
  ['LEGAL_RD_RUNTIME_CAPABILITY_AI', ['legal_rd_runtime_capability_ai', 'legal/runtime-gate.ts']],
  ['LEGAL_RD_RUNTIME_HEALTH', ['legal_rd_runtime_health', 'legal/runtime-gate.ts']],
  ['LEGAL_RD_RETENTION_SAME_PERSON', ['legal_rd_retention_same_person', 'retention-execution.ts']],
  ['LEGAL_RD_RETENTION_POLICY', ['legal_rd_retention_policy', 'legal/retention.ts']],
  ['LEGAL_RD_RETENTION_POLICY_APPROVED', ['legal_rd_retention_policy_approved', 'legal/retention.ts']],
  ['LEGAL_RD_RETENTION_ASSIGNMENT_ELIGIBLE', ['legal_rd_retention_assignment_eligible', 'legal/retention.ts']],
  ['LEGAL_RD_RETENTION_DESTRUCTION', ['legal_rd_retention_destruction', 'legal/retention.ts']],
  ['LEGAL_RD_RETENTION_EXECUTION_SOURCE', ['legal_rd_retention_execution_source', 'retention-execution.ts']],
  ['LEGAL_RD_RETENTION_SOURCE_ACCESS_N', ['legal_rd_retention_source_access_n', 'retention-execution.ts']],
  ['LEGAL_RD_RETENTION_SOURCE_ACCESS_R', ['legal_rd_retention_source_access_r', 'retention-execution.ts']],
  ['LEGAL_RD_RETENTION_SOURCE_ACCESS_N_PROD', ['legal_rd_retention_source_access_n_prod', 'retention-execution.ts']],
  ['LEGAL_RD_RETENTION_SOURCE_ACCESS_R_PROD', ['legal_rd_retention_source_access_r_prod', 'retention-execution.ts']],
  ['LEGAL_RD_RETENTION_SOURCE_ACCESS_N_ENG', ['legal_rd_retention_source_access_n_eng', 'retention-execution.ts']],
  ['LEGAL_RD_RETENTION_SOURCE_ACCESS_R_ENG', ['legal_rd_retention_source_access_r_eng', 'retention-execution.ts']],
]);

const adaptersRoot = resolve(__dirname, '../../../modules/legal/server/src/adapters');
const src = (name: string) => readFile(resolve(adaptersRoot, name), 'utf8');
const deletedPattern = new RegExp(`\\b(?:${[...deleted.keys()].join('|')})\\b`);

async function walkTs(dir: string, skipTests: boolean): Promise<string[]> {
  const out: string[] = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    if (entry.name === 'node_modules' || entry.name === '.cache' || entry.name === 'target') continue;
    const p = resolve(dir, entry.name);
    if (entry.isDirectory()) out.push(...(await walkTs(p, skipTests)));
    else if (/\.tsx$|\.ts$/.test(entry.name)) {
      if (skipTests && (/\.test\.tsx?$|\.spec\.tsx?$/.test(entry.name) || p.includes(`${resolve(__dirname, '../../..')}/tests/`))) continue;
      out.push(p);
    }
  }
  return out;
}

describe('legal native-read bridge literalization (lane 534)', () => {
  it('keeps zero LEGAL_RD_/LEGAL_GUARD_ consts in the bridge (lane 727)', async () => {
    const bridge = await src('native-legal-read.ts');
    const found = new Map([...bridge.matchAll(/export const (LEGAL_(?:RD|GUARD)_[A-Z0-9_]+) = '([^']+)'/g)].map(m => [m[1], m[2]]));
    expect(found).toEqual(new Map());
    expect(bridge).not.toMatch(/\bLEGAL_(?:RD|GUARD)_[A-Z0-9_]+\b/);
  });

  it('literalizes each deleted kind at its sole prod consumer', async () => {
    for (const [name, [literal, file]] of deleted) {
      const text = await src(file);
      expect(text, `${name} in ${file}`).toContain(`'${literal}'`);
      expect(text, `${name} in ${file}`).not.toMatch(new RegExp(`\\b${name}\\b`));
    }
  });

  it('literalizes the former KEEP consumers (lane 727)', async () => {
    const execution = await src('retention-execution.ts');
    for (const name of [
      'LEGAL_RD_RETENTION_EXECUTION_SOURCE', 'LEGAL_RD_RETENTION_SAME_PERSON',
      'LEGAL_RD_RETENTION_SOURCE_ACCESS_N', 'LEGAL_RD_RETENTION_SOURCE_ACCESS_R',
      'LEGAL_RD_RETENTION_SOURCE_ACCESS_N_PROD', 'LEGAL_RD_RETENTION_SOURCE_ACCESS_R_PROD',
      'LEGAL_RD_RETENTION_SOURCE_ACCESS_N_ENG', 'LEGAL_RD_RETENTION_SOURCE_ACCESS_R_ENG',
    ]) expect(execution).not.toContain(name);
    for (const literal of [
      'legal_rd_retention_execution_source', 'legal_rd_retention_same_person',
      'legal_rd_retention_source_access_n', 'legal_rd_retention_source_access_r',
      'legal_rd_retention_source_access_n_prod', 'legal_rd_retention_source_access_r_prod',
      'legal_rd_retention_source_access_n_eng', 'legal_rd_retention_source_access_r_eng',
    ]) expect(execution).toContain(`'${literal}'`);
    const retention = await src('legal/retention.ts');
    for (const name of [
      'LEGAL_RD_RETENTION_POLICY', 'LEGAL_RD_RETENTION_POLICY_APPROVED',
      'LEGAL_RD_RETENTION_ASSIGNMENT_ELIGIBLE', 'LEGAL_RD_RETENTION_DESTRUCTION',
    ]) expect(retention).not.toContain(name);
    for (const literal of [
      'legal_rd_retention_policy', 'legal_rd_retention_policy_approved',
      'legal_rd_retention_assignment_eligible', 'legal_rd_retention_destruction',
    ]) expect(retention).toContain(`'${literal}'`);
    const gate = await src('legal/runtime-gate.ts');
    for (const name of ['LEGAL_RD_RUNTIME_CAPABILITY', 'LEGAL_RD_RUNTIME_CAPABILITY_AI', 'LEGAL_RD_RUNTIME_HEALTH']) {
      expect(gate).not.toContain(name);
    }
    for (const literal of ['legal_rd_runtime_capability', 'legal_rd_runtime_capability_ai', 'legal_rd_runtime_health']) {
      expect(gate).toContain(`'${literal}'`);
    }
  });

  it('has zero prod consumers of deleted symbols across modules/legal', async () => {
    const files = await walkTs(resolve(__dirname, '../../../modules/legal/server/src'), true);
    for (const file of files) {
      const text = await readFile(file, 'utf8');
      expect(text, file).not.toMatch(deletedPattern);
    }
  });

  it('has zero prod consumers of deleted symbols repo-wide (TS prod scan)', async () => {
    const repoRoots = ['modules', 'apps', 'platform', 'packages'].map(d => resolve(__dirname, `../../../${d}`)).filter(d => existsSync(d));
    for (const rootDir of repoRoots) {
      const files = await walkTs(rootDir, true);
      for (const file of files) {
        const text = await readFile(file, 'utf8');
        expect(text, file).not.toMatch(deletedPattern);
      }
    }
  });
});
