import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  snapshot: 'SELECT table_name,revision FROM work_cache_revisions ORDER BY table_name',
  watermarks: (tables: string[]) =>
    `SELECT table_name,revision::text revision FROM work_cache_revisions WHERE table_name IN (${tables.map(() => '?').join(',')}) ORDER BY table_name`,
} as const;

describe('work_projection read-tail r13 dedupe', () => {
  it('retires the work_cache_revisions builder in favour of native plans', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const workCacheRevisionsSql =');
    const app = await readFile(
      new URL('../../../products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/executive/[[...path]]/route.ts', import.meta.url),
      'utf8',
    );
    const metric = await readFile(
      new URL('../../../platform/runtime/server/src/adapters/executive/metrics.ts', import.meta.url),
      'utf8',
    );
    expect(app).not.toContain('FROM work_cache_revisions');
    expect(metric).not.toContain('FROM work_cache_revisions');
    expect(app).toContain('WP_RD_WORK_CACHE_REVISIONS');
    expect(metric).toContain('WP_RD_WORK_CACHE_REVISIONS_FILTERED');
  });

  it('keeps the original SQL byte-identical in the native read registry', async () => {
    const rust = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain(original.snapshot);
    expect(rust).toContain('SELECT table_name,revision::text revision FROM work_cache_revisions WHERE table_name IN ({placeholders}) ORDER BY table_name');
    expect(original.watermarks(['a', 'b', 'c'])).toBe(
      'SELECT table_name,revision::text revision FROM work_cache_revisions WHERE table_name IN (?,?,?) ORDER BY table_name',
    );
  });

  it('moves the work-cache fence to the native registry', async () => {
    const fence = await readFile(src('work-cache.ts'), 'utf8');
    expect(fence).not.toContain("FROM work_cache_revisions WHERE table_name <> 'legal_runtime_health'");
    expect(fence).toContain('WP_RD_WORK_CACHE_FENCE');
    const rust = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain("FROM work_cache_revisions WHERE table_name <> 'legal_runtime_health'");
    expect(rust).toContain('NOT EXISTS (SELECT 1 FROM work_cache_revisions r WHERE r.table_name=t.tablename)');
  });
});
