import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const pub = (name: string) => new URL(`../../../modules/procurement/server/src/public/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

describe('Procurement read-tail r35 retired (lane 254)', () => {
  test('quotedFromSource and its only caller are retired: zero prod consumers remained', () => {
    expect(existsSync(adapters('read-tail-r35.ts'))).toBe(false);
    expect(existsSync(adapters('collaboration-notification-snapshot-sources.ts'))).toBe(false);
    expect(existsSync(pub('collaboration-notification-snapshot-sources.ts'))).toBe(false);
    expect(existsSync(adapters('finance-owned-snapshot-sources.ts'))).toBe(false);
    expect(existsSync(pub('finance-owned-snapshot-sources.ts'))).toBe(false);
    expect(existsSync(adapters('command-source.ts'))).toBe(false);
  });

  test('native Rust owns the successor reads', () => {
    const rust = readFileSync(adapters('native_read_sql.rs'), 'utf8');
    expect(rust).toContain('FROM finance_parties) finance_parties');
    expect(rust).toContain('pub const RD_SOURCE_RFQ');
    expect(rust).toContain('pub const RD_SOURCE_PURCHASE');
    const collab = readFileSync(
      new URL('../../../modules/collaboration/server/src/adapters/rfq_notifications.rs', import.meta.url), 'utf8',
    );
    expect(collab).toContain('pub async fn lock_rfq_notifications');
    expect(collab).toContain('RfqNoticeSource');
  });

  test('no write, lock, command_receipts or r17-r34 helper was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
    for (const [n, e] of [
      ['r33', 'quotedProjection'],
    ] as const) expect(src(`read-tail-${n}.ts`)).toContain(`export const ${e} =`); // lane 147 retired r24/r26/r27/r28/r29/r32/r34
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=114', () => {
    const root = new URL('../../../modules/procurement/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(114);
  });
});
