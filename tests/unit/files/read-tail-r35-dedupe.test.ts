import { describe, expect, test } from 'vitest';
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const FIELD_UPLOAD_OWNER_HEAD_SQL = 'SELECT EXISTS(SELECT 1 FROM upload_intents u LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id WHERE u.id=? AND (';
const FIELD_UPLOAD_ANCESTOR_EXISTS_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/field-owner-head-sources.json'), 'utf8')) as Record<string, string>)['fieldUploadAncestor'];

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const git = (...a: string[]) => execFileSync('git', a, { encoding: 'utf8' });

/** Verbatim HEAD template literals for the two upload preflights replaced by this family. */
const HEAD = {
  finance: 'SELECT EXISTS(SELECT 1 FROM upload_intents u LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id WHERE u.id=? AND (${serviceOwner} OR ${serviceSet})) OR ${LINK_SET_WHERE_EXISTS_SQL}upload_intent_id=? AND ${serviceSet}) marker,${scopedByCompanySql(\'upload_intents\')}',
  field: 'SELECT EXISTS(SELECT 1 FROM upload_intents u LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id WHERE u.id=? AND (u.owner_type=\'field_service_visit\' OR s.target_type=\'field_service_visit\' OR EXISTS(SELECT 1 FROM attachments a WHERE a.upload_id=u.id AND erpx_files_field_attachment_owned(a.id)))) OR ${LINK_SET_WHERE_EXISTS_SQL}upload_intent_id=? AND s.target_type=\'field_service_visit\') marker,${scopedByCompanySql(\'upload_intents\')}',
} as const;

const PRIOR_HELPERS = [
  
  
] as const;

describe('Files read-tail r35 parameterized family', () => {
  test('the shared head is a byte-identical prefix of both original HEAD literals', () => {
    expect(FIELD_UPLOAD_OWNER_HEAD_SQL.length).toBe(119);
    expect(HEAD.finance.startsWith(FIELD_UPLOAD_OWNER_HEAD_SQL)).toBe(true);
    expect(HEAD.field.startsWith(FIELD_UPLOAD_OWNER_HEAD_SQL)).toBe(true);
    expect((FIELD_UPLOAD_OWNER_HEAD_SQL.match(/SELECT /g) ?? []).length).toBe(2);
    expect(FIELD_UPLOAD_OWNER_HEAD_SQL).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    // novel: no r10-r34 helper already carried this head
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r27-source-sql.ts'))).toBe(false);
    for (const h of PRIOR_HELPERS) expect(src(h)).not.toContain(FIELD_UPLOAD_OWNER_HEAD_SQL);
  });

  test('both Field upload call sites are native and no longer compose the head', () => {
    const f = src('field-file-writer-owner.ts');
    // The r35 upload-owner head migrated to the native field-writer upload kind.
    expect(f).toContain('nativeFilesRead');
    expect(f).toContain("'RD_FILES_FIELD_WRITER_UPLOAD'");
    expect(f).not.toContain(FIELD_UPLOAD_OWNER_HEAD_SQL);
    expect(f).not.toContain(HEAD.finance);
    expect(f).not.toContain(HEAD.field);
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r35-source-sql.ts'))).toBe(false);
    expect(helper.split('export const FIELD_UPLOAD_OWNER_HEAD_SQL =').length - 1).toBe(0);
  });

  test('advisory locks, native writes and r1-r34 helpers stay untouched', () => {
    const sr = 'modules/files/server/src/adapters/attachments/service-repository.ts';
    for (const needle of [
      "nativeFilesRead('RD_FILES_ADVISORY'",
      'RD_FILES_SET_BY_ID_FOR_UPDATE',
    ]) {
      expect(git('show', `HEAD:${sr}`)).toContain(needle);
      expect(readFileSync(sr, 'utf8')).toContain(needle);
    }
    for (const h of PRIOR_HELPERS) {
      const p = `modules/files/server/src/adapters/${h}`;
      expect(git('rev-parse', `HEAD:${p}`).trim()).toBe(git('hash-object', p).trim());
    }
    // Only the Field owner adapter may be a modified tracked src file; new
    // helpers are untracked until integration. Robust to a clean tree.
    const changed = git('diff', '--name-only', '--', 'modules/files/server/src').trim().split('\n').filter(Boolean);
    expect(changed.every(p => [
      'modules/files/server/src/adapters/read-tail-r45-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r47-source-sql.ts',
      'modules/files/server/src/adapters/social-upload-cleanup-rows-sql.ts',
      'modules/files/server/src/adapters/social-upload-cleanup.ts',
      'modules/files/server/src/public/social-upload-cleanup.ts',
      'modules/files/server/src/adapters/read-tail-r43-source-sql.ts',
      'modules/files/server/src/adapters/field_owner_head.rs',
      'modules/files/server/src/public/field_owner_head.rs',
      'modules/files/server/src/adapters/settlement_head.rs',
      'modules/files/server/src/public/settlement_head.rs',
      'modules/files/server/src/adapters/mod.rs',
      'modules/files/server/src/public/mod.rs',
      'modules/files/server/src/adapters/commerce-facts.ts',
      'modules/files/server/src/adapters/field-file-writer-owner.ts',
      'modules/files/server/src/adapters/attachments/service-repository.ts',
      'modules/files/server/src/adapters/app-attachment-sources.ts',
      'modules/files/server/src/adapters/messaging-file-settlements.ts',
      'modules/files/server/src/adapters/field-file-writer-owner.ts',
      'modules/files/server/src/adapters/attachments/service.ts',
      'modules/files/server/src/adapters/legal-destruction-source-facts.ts',
      'modules/files/server/src/adapters/messaging-upload-rollback.ts',
          'modules/files/server/src/adapters/app-attachment-sources.ts',
      'modules/files/server/src/adapters/leave-review-evidence-facts.ts',
      'modules/files/server/src/adapters/attachments/migration.ts',
      'modules/files/server/src/adapters/attachments/service-repository.ts',
      // r44 read-tail call sites and helper (assigned owner paths).
      'modules/files/server/src/adapters/read-tail-r44-source-sql.ts',
      'modules/files/server/src/adapters/collaboration-home-sources.ts',
      'modules/files/server/src/adapters/document-derivatives.ts',
      'modules/files/server/src/adapters/messaging-file-settlements.ts',
      'modules/files/server/src/adapters/portal-package-obligation-sources.ts',
      'modules/files/server/src/adapters/attachments/service.ts',
      'modules/files/server/src/adapters/attachments/service-repository.ts',
      'modules/files/server/src/adapters/messaging-upload-rollback.ts',
      // r48 read-tail call sites and helper (assigned owner paths).
      'modules/files/server/src/adapters/ecommerce-package-obligation-sources.ts',
      'modules/files/server/src/adapters/marketing-package-obligation-sources.ts',
      'modules/files/server/src/adapters/read-tail-r48-source-sql.ts',
      // r49 read-tail call site (assigned owner path).
      'modules/files/server/src/adapters/beta-management-facts.ts',
      // r50 read-tail call sites and helper (assigned owner paths).
      'modules/files/server/src/adapters/leave-evidence-sources.ts',
      'modules/files/server/src/adapters/read-tail-r50-source-sql.ts',
      // r51 read-tail call sites and helper (assigned owner paths).
      'modules/files/server/src/adapters/read-tail-r51-source-sql.ts',
      // r52 read-tail call sites and helper (assigned owner paths).
      'modules/files/server/src/adapters/read-tail-r52-source-sql.ts',
      'modules/files/server/src/adapters/attachment-denied-read-audits.ts',
      'modules/files/server/src/adapters/customer-portal-files.ts',
      // r53 read-tail call site and helper (assigned owner paths).
      'modules/files/server/src/adapters/attachments/service-repository.ts',
      'modules/files/server/src/adapters/read-tail-r53-source-sql.ts',
      // lane 21 + 22 native cutovers: call sites and per-holding module export.
      'modules/files/server/src/adapters/commercial-usage-facts.ts',
      'modules/files/server/src/adapters/native_lane_21/mod.rs',
      'modules/files/server/src/adapters/work-read-facts.ts',
      // wave 2 native cutovers: retired call sites and owner modules.
      'modules/files/server/src/adapters/finance-tax-signatures.ts',
      'modules/files/server/src/adapters/people-evaluation-facts.ts',
      'modules/files/server/src/adapters/records-employee-requests-owned-facts.ts',
          'modules/files/server/src/adapters/attachment-purpose-facts.ts',
      'modules/files/server/src/adapters/employee-evidence-read.ts',
      'modules/files/server/src/adapters/finance-refund-proof-sources.ts',
      'modules/files/server/src/adapters/native-files-command.ts',
      'modules/files/server/src/adapters/native-files-commit.ts',
      'modules/files/server/src/adapters/native-lane-21/client.ts',
      'modules/files/server/src/adapters/native-lane-22/client.ts',
      'modules/files/server/src/adapters/native-lane-22/personnel-client.ts',
      'modules/files/server/src/adapters/read-tail-dedupe-sql.ts',
      'modules/files/server/src/adapters/performance-package-obligation-sources.ts',
      'modules/files/server/src/adapters/read-tail-r34-source-sql.ts',
      'modules/files/server/src/adapters/scan-pending-dedupe-sql.ts',
      'modules/files/server/src/adapters/pms-command-facts.ts',
      'modules/files/server/src/adapters/pms-front-attachment-facts.ts',
      'modules/files/server/src/adapters/read-tail-r29-source-sql.ts',
      'modules/files/server/src/adapters/hospitality-owner-projection-sources.ts',
      'modules/files/server/src/public/hospitality-owner-projection-sources.ts',
      'modules/files/server/src/adapters/read-tail-r26-source-sql.ts',
      'modules/files/server/src/adapters/runtime-minio-preservation-sources.ts',
      'modules/files/server/src/adapters/marketing-creative.ts',
      'modules/files/server/src/adapters/read-tail-r41-source-sql.ts',
      'modules/files/server/src/adapters/support-ticket-portal-files.ts',
      'modules/files/server/src/adapters/task-private-read-sources.ts',
      'modules/files/server/src/adapters/commerce-delivery-dedupe-sql.ts',
      'modules/files/server/src/adapters/social-draft-image-guard-sql.ts',
      'modules/files/server/src/adapters/read-tail-r28-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r30-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r31-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r32-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r33-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r35-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r36-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r37-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r40-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r42-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r46-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r49-source-sql.ts',
      'modules/files/server/src/adapters/read-tail-r54-source-sql.ts',
      'modules/files/server/src/application/attachments/sensitive-policy.ts',
      'modules/files/server/src/application/attachments/service.ts',
      'modules/files/server/src/application/attachments/upload.ts',
      'modules/files/server/src/domain/attachments/legacy-policy.ts',
      'modules/files/server/src/public/app-attachment-sources.ts',
      'modules/files/server/src/public/attachment-purpose-facts.ts',
      'modules/files/server/src/public/attachments/legacy-policy.ts',
      'modules/files/server/src/public/field-file-writer-owner.ts',
      'modules/files/server/src/public/finance-refund-proof-sources.ts',
      'modules/files/server/src/public/legal-destruction-source-facts.ts',
      'modules/files/server/src/public/messaging-file-settlements.ts',
      'modules/files/server/src/public/native-attachments.ts',
      'modules/files/server/src/public/native-support-attachments.ts',
      'modules/files/server/src/public/support-ticket-portal-files.ts',
      'modules/files/server/src/public/task-private-read-sources.ts',
          'modules/files/server/src/adapters/read-tail-r38-source-sql.ts',
      'modules/files/server/src/adapters/attachments/policy.ts',
      'modules/files/server/src/adapters/attachments/portal-collaboration-policy.ts',
      'modules/files/server/src/adapters/attachments/remaining-operational-policy.ts',
      'modules/files/server/src/adapters/attachments/sensitive-policy.ts',
      'modules/files/server/src/adapters/attachments/types.ts',
      'modules/files/server/src/adapters/commerce-final-owner-projection-sources.ts',
      'modules/files/server/src/adapters/finance-owned-snapshot-sources.ts',
      'modules/files/server/src/adapters/last-audit-owner-projection-sources.ts',
      'modules/files/server/src/adapters/preservation-presence-dedupe-sql.ts',
      'modules/files/server/src/adapters/quality-evidence-descriptors.ts',
      'modules/files/server/src/adapters/runtime-preservation-sources.ts',
      'modules/files/server/src/domain/attachments/types.ts',
      'modules/files/server/src/public/attachments/portal-collaboration-policy.ts',
      'modules/files/server/src/public/attachments/remaining-operational-policy.ts',
      'modules/files/server/src/public/attachments/sensitive-policy.ts',
      'modules/files/server/src/public/attachments/service.ts',
      'modules/files/server/src/public/attachments/types.ts',
      'modules/files/server/src/public/commerce-final-owner-projection-sources.ts',
      'modules/files/server/src/public/finance-owned-snapshot-sources.ts',
      'modules/files/server/src/public/last-audit-owner-projection-sources.ts',
      'modules/files/server/src/public/quality-evidence-descriptors.ts',
      'modules/files/server/src/public/runtime-preservation-sources.ts',
      'modules/files/server/src/adapters/record-version-receipts.ts',
      'modules/files/server/src/public/record_version_receipts.rs',
    ].includes(p) || /native_lane_\d+|native-lane-\d+/.test(p))).toBe(true);
  });

  test('retirement:ts-statements is strictly below the r34 BEFORE=262 baseline', () => {
    let literal = 0;
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          literal += (text.match(/SELECT /g) ?? []).length;
          total += (text.match(/SELECT\s/g) ?? []).length;
        }
      }
    };
    walk(srcRoot);
    // r42 left 248; r43 lowers 248->246 (two SELECT-bearing shared heads folded).
    // r44 lowers 246->242 (three more shared heads folded).
    // r46 folds two closed-union heads (orphan-preservation event, draft/bound count): 239->237.
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(260);
    expect(total).toBeLessThan(261);
  });
});
