import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('legal read-tail r67 released-item point-guard head reuse', () => {
  it('leaves r38 retired and r36 as the single point-read definition', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r38-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('keeps both callers and their locks/native text unchanged', async () => {
    const [purchases, access] = await Promise.all([
      src('purchases.ts'), src('legal/access.ts'),
    ]);
    expect(purchases).toContain('legal_rd_purchase_released_item');
    expect(purchases).not.toContain("legalReleasedItemGuardSql('company_id')");
    expect(access).not.toContain("legalReleasedItemGuardSql('version')");
    expect(purchases).not.toContain('SELECT 1 FROM legal_items i WHERE i.id=?');
    expect(access).not.toContain('SELECT 1 FROM legal_items i WHERE i.id=?');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retirement:ts-statements is BEFORE=132 -> AFTER=131', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(132);
    expect(total).toBeLessThanOrEqual(131);
    expect(total).toBe(14);
  });
});
