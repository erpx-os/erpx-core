import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
const employee = readFileSync(
  resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'),
  'utf8',
);
const legalEvidence = readFileSync(
  resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'),
  'utf8',
);
const shared = `${employee}\n${legalEvidence}`;

describe('Records request attachment source image native cutover', () => {
  test('routes the whole request image through the allow-listed native plan', () => {
    expect(employee).toContain(
      "nativeRecordsReadFirst<string>('records_rd_legal_request_source_image',[id,companyId],companyId,database,'image')",
    );
    expect(legalEvidence).toContain(
      "nativeRecordsReadFirst<string>('records_rd_legal_request_source_image',[source.ownerId,actor.companyId],actor.companyId,database,'image')",
    );
    expect(shared).not.toContain('RECORDS_RD_LEGAL_REQUEST_SOURCE_IMAGE');
    expect(existsSync(resolve(srcRoot, 'adapters/legal-attachment-read-sources.ts'))).toBe(false);
  });

  test('keeps source leases and removes the TypeScript child aggregate SQL', () => {
    expect(shared).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(shared).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(shared).not.toContain('LOCK TABLE');
    expect(shared).not.toContain('childRowAgg');
    expect(shared).not.toContain('SELECT ');
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
    expect(shared).toContain('nativeRecordsReadFirst<string>');
  });

  test('r11-r23 families and all Records source locks stay independent', () => {
    // Shim deletion: the operation file and its re-export shims are gone;
    // the Rust read kinds own the r11/r12/r14/r15 heads.
    for (const gone of ['adapters/native-records-operation.ts', 'public/native-records-operation.ts', 'adapters/records.ts', 'application/records.ts']) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const readSql = readFileSync(resolve(srcRoot, 'adapters/native_records_read_sql.rs'), 'utf8');
    for (const kind of ['records_rd_workspace_record_company', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_department']) expect(readSql, kind).toContain(kind);
    const ai = readFileSync(resolve(srcRoot, 'adapters/ai-usage-projection.ts'), 'utf8');
    expect(ai).toContain('export const requestAiUsageProjectionSql ='); // r16
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts'))).toBe(false); // r17
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-count-sql.ts'))).toBe(false); // r18
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-exists-sql.ts'))).toBe(false); // r19
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-select-all.ts'))).toBe(false); // r20
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-employee-request-columns.ts'))).toBe(false); // r21
  });
});

describe('Records read-tail r24 retirement check', () => {
  test('retirement:ts-statements drops the child aggregate and image SQL (6 -> 4)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // The legal request source-image and its child aggregate moved to the
    // native Records command-plan registry: 6 -> 4.
    expect(total).toBe(0);
    expect(total).toBeLessThan(11);
  });
});
