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

describe('Records request-events source image native cutover', () => {
  test('plans the request image with the unchanged id and company binds', () => {
    expect(employee).toContain(
      "nativeRecordsReadFirst<string>('records_rd_legal_request_source_image',[id,companyId],companyId,database,'image')",
    );
    expect(legalEvidence).toContain(
      "nativeRecordsReadFirst<string>('records_rd_legal_request_source_image',[source.ownerId,actor.companyId],actor.companyId,database,'image')",
    );
    expect(shared).not.toContain('RECORDS_RD_LEGAL_REQUEST_SOURCE_IMAGE');
    expect(existsSync(resolve(srcRoot, 'adapters/legal-attachment-read-sources.ts'))).toBe(false);
  });

  test('removes the child aggregate and events SQL while retaining the source locks', () => {
    expect(shared).not.toContain('childRowAgg');
    expect(shared).not.toContain('SELECT jsonb_agg');
    expect(shared).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(shared).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(shared).not.toContain('LOCK TABLE');
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
  });

  test('r11-r28 families and all Records source locks stay independent', () => {
    const records = readFileSync(resolve(srcRoot, 'adapters/native-records-operation.ts'), 'utf8');
    expect(records).not.toContain('const recordVersionExistsSql ='); // r11
    expect(records).not.toContain('recordRowSelectSql'); // r12 retired: Rust RECORDS_RD_WORKSPACE_RECORD_* plans own list/get heads
    expect(records).not.toContain('const referenceEdgesSql ='); // r14 retired
    expect(records).not.toContain('const recordContextDetailSql ='); // r15 retired
    expect(records).not.toContain('export const recordContextDetailSql ='); // r27/r28 retired
    const ai = readFileSync(resolve(srcRoot, 'adapters/ai-usage-projection.ts'), 'utf8');
    expect(ai).toContain('export const requestAiUsageProjectionSql ='); // r16
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts'))).toBe(false); // r17
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-count-sql.ts'))).toBe(false); // r18
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-exists-sql.ts'))).toBe(false); // r19
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-select-all.ts'))).toBe(false); // r20
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-employee-request-columns.ts'))).toBe(false); // r21
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-projection-source-guard.ts'))).toBe(false); // r25, retired lane 183
  });
});

describe('Records read-tail r29 retirement check', () => {
  test('retirement:ts-statements keeps the native image cut (6 -> 4)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(10);
    expect(total).toBeLessThan(11);
  });
});
