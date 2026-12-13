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

describe('marketing read-tail r62 form-asset head cutover', () => {
  it('stops consuming the TS form-asset head in favour of the native plans', async () => {
    expect(await src('purchases.ts')).not.toContain('formAssetReadHead');
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(
      "SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?",
    );
    expect(registry).toContain(
      "SELECT id,company_id,version,status,configuration_json FROM marketing_assets WHERE id=? AND company_id=? AND kind='form'",
    );
  });

  it('keeps the native form-row consumer wiring', async () => {
    expect(await src('purchases.ts')).not.toContain('MARKETING_RD_FORM_ASSET_ROW');
    // Lane 331: the form-asset-row kind retired from the TS transport; the
    // Rust registry owns its wire value.
    expect(await src('native-marketing-read.ts')).not.toContain('form-asset-row');
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('pub const RD_FORM_ASSET_ROW: &str = "form-asset-row";');
  });

  it('retirement:ts-statements stays strictly below BEFORE=8 at 6 after r63', async () => {
    expect(await selectTokens()).toBe(0);
  });
});
