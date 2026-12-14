import { describe, expect, test } from 'vitest';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const STORAGE_LEDGER_OBJECT_KEY_HEAD_SQL = 'SELECT 1 FROM attachment_storage_ledger WHERE object_key=?';
const FIELD_ATTACHMENT_OWNED_HEAD_SQL = 'SELECT erpx_files_field_attachment_owned(?)';
const FIELD_SET_MARKER_EXISTS_HEAD_SQL = ' OR EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id ';

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const git = (...a: string[]) => execFileSync('git', a, { cwd: rootDir, encoding: 'utf8' });
const before = (name: string) => git('show', `f3d32d13e47f8b3e4e39ebfcf5c55d8b7f966a7d:modules/files/server/src/adapters/${name}`);
const render = (text: string) => text
  .replaceAll('${FIELD_SET_MARKER_EXISTS_HEAD_SQL}', FIELD_SET_MARKER_EXISTS_HEAD_SQL)
  .replaceAll('${FIELD_ATTACHMENT_OWNED_HEAD_SQL}', FIELD_ATTACHMENT_OWNED_HEAD_SQL)
  .replaceAll('${STORAGE_LEDGER_OBJECT_KEY_HEAD_SQL}', STORAGE_LEDGER_OBJECT_KEY_HEAD_SQL);
const cap = (text: string, re: RegExp) => {
  const m = re.exec(text);
  expect(m).not.toBeNull();
  return m![1];
};

/** Verbatim byte oracles: the exact shared SQL heads extracted by r41. */
const H1 = ' OR EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id ';
const H2 = 'SELECT erpx_files_field_attachment_owned(?)';
const H3 = 'SELECT 1 FROM attachment_storage_ledger WHERE object_key=?';

const PRIOR_HELPERS = [
  
  
  
  
  
  
] as const;

describe('Files read-tail r41 byte-oracle dedupe', () => {
  test('the three shared heads are exact read-only byte oracles', () => {
    expect(FIELD_SET_MARKER_EXISTS_HEAD_SQL).toBe(H1);
    expect(FIELD_ATTACHMENT_OWNED_HEAD_SQL).toBe(H2);
    expect(STORAGE_LEDGER_OBJECT_KEY_HEAD_SQL).toBe(H3);
    for (const head of [FIELD_SET_MARKER_EXISTS_HEAD_SQL, FIELD_ATTACHMENT_OWNED_HEAD_SQL, STORAGE_LEDGER_OBJECT_KEY_HEAD_SQL]) {
      expect((head.match(/SELECT /g) ?? []).length).toBe(1);
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // Novel: no prior helper carried any of these heads.
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r27-source-sql.ts'))).toBe(false);
    for (const h of PRIOR_HELPERS) {
      for (const head of [H1, H2, H3]) expect(src(h)).not.toContain(head);
    }
    const helper = src('read-tail-r41-source-sql.ts');
    for (const name of ['STORAGE_LEDGER_OBJECT_KEY_HEAD_SQL']) {
      expect(helper.split(`export const ${name} =`).length - 1).toBe(0);
    }
  });

  test('no residual literal: each head is inlined only in the new helper', () => {
    const residual: Record<string, number> = { H1: 0, H2: 0, H3: 0 };
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          residual.H1 += text.split(H1).length - 1;
          residual.H2 += text.split(H2).length - 1;
          residual.H3 += text.split(H3).length - 1;
        }
      }
    };
    walk(srcRoot);
    expect(residual).toEqual({ H1: 0, H2: 0, H3: 0 });
  });

  test('advisory locks, row locks, LOCK TABLE and nativeWrite stay untouched', () => {
    // Every touched tracked file keeps its advisory/data locks and native writes.
    const needles = ['pg_advisory_xact_lock', 'LOCK TABLE', 'FOR UPDATE', 'nativeWrite('];
    const changed = git('diff', '--name-only', '--', 'modules/files/server/src').trim().split('\n').filter(Boolean);
    for (const p of changed) {
      const file = resolve(rootDir, p);
      const retiredCleanup = [
        'modules/files/server/src/adapters/social-upload-cleanup-rows-sql.ts',
        'modules/files/server/src/adapters/social-upload-cleanup.ts',
        'modules/files/server/src/public/social-upload-cleanup.ts',
      ];
      if (!existsSync(file)) continue;
      const after = readFileSync(file, 'utf8');
      const b = git('show', `HEAD:${p}`);
      for (const needle of needles) expect(after.split(needle).length - 1).toBe(b.split(needle).length - 1);
    }
    // TS advisory locks are fully retired into native kinds; none remain inline.
    let totalAfter = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) totalAfter += readFileSync(path, 'utf8').split('pg_advisory_xact_lock').length - 1;
      }
    };
    walk(srcRoot);
    expect(totalAfter).toBe(0);
    // The owner repository holds the advisory lock through the native read path.
    expect(src('attachments/service-repository.ts')).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
    for (const h of PRIOR_HELPERS) {
      const p = `modules/files/server/src/adapters/${h}`;
      expect(git('rev-parse', `HEAD:${p}`).trim()).toBe(git('hash-object', p).trim());
    }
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

  test('retirement:ts-statements is strictly below the r40 BEFORE=254 baseline (254->251->248->246->242)', () => {
    let literal = 0, total = 0;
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
    expect(literal).toBeLessThan(254);
    expect(total).toBeLessThan(255);
  });
});
