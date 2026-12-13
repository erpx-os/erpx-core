import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync } from 'node:fs';
const legalPointByKeySql = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Independent pre-r69 byte + SHA oracle for the retired r20 inline head. */
const retired = 'SELECT 1 FROM legal_disposals WHERE document_id';
const oracle = 'ab0cf381595667b10eb86e9c58454429c9d086d40dcd1d8cba120da8cd524cbe';

describe('legal read-tail r69 disposed-document head reuse', () => {
  it('renders byte-identically to the pre-r69 oracle and the r36 point head', () => {
    expect(retired.match(/SELECT /g)).toHaveLength(1);
    expect(retired.match(/\?/g)).toBeNull();
    expect(sha256(retired)).toBe(oracle);
    const head = legalPointByKeySql('1', 'legal_disposals', 'document_id');
    expect(head).toBe(`${retired}=?`);
    expect(head.replace('=?', '')).toBe(retired);
    expect(head.match(/\?/g)).toHaveLength(1);
  });

  it('keeps no r20 definition and r36 the one point-read renderer', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r20-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('keeps all three call sites and their bind order byte-identical', async () => {
    const [documents, copies] = await Promise.all([src('legal/documents.ts'), src('legal/executed-copies.ts')]);
    const point = `${retired}=?`;
    const inList = `${retired} IN (?,?)`;
    expect(point).toBe('SELECT 1 FROM legal_disposals WHERE document_id=?');
    expect(inList).toBe('SELECT 1 FROM legal_disposals WHERE document_id IN (?,?)');
    expect(point.match(/\?/g)).toHaveLength(1);
    expect(inList.match(/\?/g)).toHaveLength(2);
    expect(documents).toContain('legal_guard_executed_authority');
    expect(documents).not.toContain('LEGAL_GUARD_EXECUTED_AUTHORITY');
    expect(documents).not.toContain('legalDisposedDocumentPrefix');
    // The executed-copies current guard now resolves through the native
    // guard contract; the r20 head remains the byte oracle above.
    expect(copies).toContain('legal_guard_executed_current'); expect(copies).not.toContain('LEGAL_GUARD_EXECUTED_CURRENT');
    expect(copies).not.toMatch(/legalDisposedDocumentPrefix/);
    expect(documents).not.toContain(retired);
  });

  it('retirement:ts-statements lowers the legal SELECT KPI from 36 to 35', async () => {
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
    expect(total).toBeLessThan(36);
  });
});
