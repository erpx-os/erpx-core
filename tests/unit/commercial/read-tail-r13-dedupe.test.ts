import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');

describe('Commercial read-tail r13 month-scoped read retirement', () => {
  test('the month-scoped renderer and its snapshot builder are deleted', () => {
    expect(() => src('commercial-read-tail-r13-sources.ts')).toThrow();
    expect(() => src('commercial-read-tail-r6-sources.ts')).toThrow();
    const projection = src('projection.ts');
    expect(projection).not.toContain('monthScopedRead');
    expect(projection).not.toContain('snapshotByMonthSql');
    expect(projection).toContain('projection.history-months');
  });

  test('the projection read now comes from the native owner registry', () => {
    const projection = src('projection.ts');
    expect(projection).toContain("nativeCommercialOwnerRead('projection.history-months')");
    expect(projection).not.toContain('SELECT month FROM billing_usage_snapshots');
  });
});
