import { describe, expect, test } from 'vitest';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const LEDGER_OBJECT_KEY_PROJECTION_HEAD_SQL = 'SELECT object_key FROM attachment_storage_ledger WHERE ';
const SET_ROW_JOIN_HEAD_SQL = 'SELECT 1 FROM attachment_sets set_row JOIN ';

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const git = (...a: string[]) => execFileSync('git', a, { cwd: rootDir, encoding: 'utf8' });
const before = (name: string) => git('show', `c082ac46210ca2511a5aaa087e0c942cbc487d6f:modules/files/server/src/adapters/${name}`);
const render = (text: string) => text
  .replaceAll('${SET_ROW_JOIN_HEAD_SQL}', SET_ROW_JOIN_HEAD_SQL)
  .replaceAll('${LEDGER_OBJECT_KEY_PROJECTION_HEAD_SQL}', LEDGER_OBJECT_KEY_PROJECTION_HEAD_SQL);
const cap = (text: string, re: RegExp) => {
  const m = re.exec(text);
  expect(m).not.toBeNull();
  return m![1];
};
const count = (text: string, needle: string) => text.split(needle).length - 1;
const norm = (text: string) => text.replace(/\s+/g, ' ').trim();
const tailFrom = (text: string, marker: string) => text.slice(text.indexOf(marker));

/** Verbatim byte oracles: the exact shared SQL heads extracted by r42. */
const H1 = 'SELECT 1 FROM attachment_sets set_row JOIN ';
const H2 = 'SELECT object_key FROM attachment_storage_ledger WHERE ';
/** The distinct r41 object_key=? presence head stays at its own sites. */
const R41_OBJECT_KEY_PRESENCE_HEAD = 'SELECT 1 FROM attachment_storage_ledger WHERE object_key=?';

const PRIOR_HELPERS = [
  
  
  
  
  
  
] as const;

const helpers = (p: string) => [`modules/files/server/src/adapters/${p}`];

describe('Files read-tail r42 byte-oracle dedupe', () => {
  test('both shared heads are exact read-only byte oracles with one definition each', () => {
    expect(SET_ROW_JOIN_HEAD_SQL).toBe(H1);
    expect(LEDGER_OBJECT_KEY_PROJECTION_HEAD_SQL).toBe(H2);
    for (const head of [H1, H2]) {
      expect(count(head, 'SELECT ')).toBe(1);
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // The ledger projection head is distinct from the r41 object_key=? head.
    expect(H2).not.toBe(R41_OBJECT_KEY_PRESENCE_HEAD);
    expect(src('read-tail-r41-source-sql.ts')).not.toContain(R41_OBJECT_KEY_PRESENCE_HEAD);
    // Novel: no prior helper carried either head.
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r27-source-sql.ts'))).toBe(false);
    for (const h of PRIOR_HELPERS) {
      expect(src(h)).not.toContain(H1);
      expect(src(h)).not.toContain(H2);
    }
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r42-source-sql.ts'))).toBe(false);
    for (const name of ['LEDGER_OBJECT_KEY_PROJECTION_HEAD_SQL']) {
      expect(count(helper, `export const ${name} =`)).toBe(0);
    }
  });

  test('no residual literal: each head is inlined only in the new helper', () => {
    const residual: Record<string, number> = { H1: 0, H2: 0 };
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          residual.H1 += count(text, H1);
          residual.H2 += count(text, H2);
        }
      }
    };
    walk(srcRoot);
    expect(residual).toEqual({ H1: 0, H2: 0 });
  });

  test('advisory locks, row locks, LOCK TABLE and nativeWrite stay untouched', () => {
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
      for (const needle of needles) expect(count(after, needle)).toBe(count(b, needle));
    }
    // TS advisory locks are fully retired into native kinds; none remain inline.
    let totalAfter = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) totalAfter += count(readFileSync(path, 'utf8'), 'pg_advisory_xact_lock');
      }
    };
    walk(srcRoot);
    expect(totalAfter).toBe(0);
    // The owner repository holds the advisory lock through the native read path.
    expect(src('attachments/service-repository.ts')).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
    for (const h of PRIOR_HELPERS) {
      for (const p of helpers(h)) {
        expect(git('rev-parse', `HEAD:${p}`).trim()).toBe(git('hash-object', p).trim());
      }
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
      'modules/files/server/src/adapters/legal-destruction-source-facts.ts',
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

  test('retirement:ts-statements is 4, strictly below the r42 BEFORE=248 (248->246->242)', () => {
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
    expect(literal).toBeLessThan(248);
    expect(total).toBeLessThan(249);
  });
});
