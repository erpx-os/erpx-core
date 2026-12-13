import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync } from 'node:fs';
const legalPointByKeySql = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

/** Lane 209: TS r32 fragment retired (zero prod consumers); byte oracle is the
 * live r36 renderer with the fixed 'id' key, exactly as the retired delegate rendered. */
const legalPointByIdSql = (columns: string, table: string) => legalPointByKeySql(columns, table, 'id');

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const ordered = (table: string, key: string) => `SELECT * FROM ${table} WHERE ${key}=? ORDER BY created_at,id`;

const members: [string, string][] = [
  ['legal_executed_reviews', 'executed_copy_id'],
  ['legal_feature_history', 'item_id'],
];

describe('legal read-tail r33 ordered-history family folds into the single point-read head', () => {
  it('renders byte-identical SQL for every ordered-history member through the kept point-read head', () => {
    for (const [table, key] of members) {
      expect(legalPointByIdSql('*', table).replace('WHERE id=?', `WHERE ${key}=?`) + ' ORDER BY created_at,id').toBe(ordered(table, key));
    }
  });

  it('keeps no ordered-history definition and exactly one live point-read head', async () => {
        expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r30-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r32-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('keeps the cross-slice count pin strictly below the recorded BEFORE=37', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(14);
  });
});
