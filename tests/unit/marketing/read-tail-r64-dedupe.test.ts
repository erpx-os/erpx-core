import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';

const src = (name: string) =>
  readFile(new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url), 'utf8');

async function selectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts'))
        total += ((await readFile(path, 'utf8')).match(/SELECT /g) ?? []).length;
    }
  };
  await walk(resolve('modules/marketing/server/src'));
  return total;
}

// OC738: the read-tail/plain-source TS helpers were deleted; the native
// marketing read registry owns the list/point statements.
describe('marketing read-tail r64 read-tail head cutover (retired)', () => {
  it('retires the TS read-tail helpers and pins the statements in the native registry', async () => {
    await expect(src('read-tail-sql.ts')).rejects.toThrow();
    await expect(src('marketing-plain-source-sql.ts')).rejects.toThrow();
    for (const name of ['marketing-local-point-read-sql.ts', 'marketing-company-list-sql.ts'])
      await expect(src(name)).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('SELECT * FROM marketing_assets WHERE company_id=? ORDER BY updated_at DESC');
    expect(registry).toContain('SELECT * FROM marketing_assets WHERE id=? AND company_id=?');
  });

  it('retirement:ts-statements stays strictly below BEFORE=6 at 4 after r65', async () => {
    expect(await selectTokens()).toBe(0);
  });
});
