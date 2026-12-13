import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';

const src = (name: string) =>
  readFile(new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url), 'utf8');
const rust = () =>
  readFile(new URL(`../../../modules/marketing/server/src/public/native_read.rs`, import.meta.url), 'utf8');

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

describe('marketing read-tail r65 point-read head cutover', () => {
  it('retires the TS point-read head in favour of the native record point read', async () => {
    await expect(src('owner-point-read-sql.ts')).rejects.toThrow();
    expect(await rust()).toContain('SELECT kind FROM (SELECT asset.id');
    expect(await rust()).toContain('WHERE id=? AND company_id=?');
  });

  it('removes the native record-point consumer wiring', async () => {
    for (const name of ['record-purchases.ts'])
      expect(await src(name)).not.toContain("'marketing-record-point'");
  });

  it('retirement:ts-statements stays strictly below BEFORE=5 at 3 after r66', async () => {
    expect(await selectTokens()).toBe(0);
  });
});
