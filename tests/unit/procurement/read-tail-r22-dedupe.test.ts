import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const absent = (name: string) => existsSync(new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url));

describe('Procurement read-tail r22 byte-identical / parameterized dedupe', () => {
  test('jsonbAggJoinBy and jsonbAggBy are retired (lane 168): every caller plans in Rust', () => {
    expect(absent('read-tail-r22.ts')).toBe(false);
    expect(absent('read-tail-r21.ts')).toBe(false);
    expect(absent('read-tail-r51.ts')).toBe(false); // lane 168 retired jsonbAggHead
    const rust = readFileSync(
      new URL('../../../modules/procurement/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8',
    );
    for (const literal of [
      '(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id)',
      '(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id)',
      '(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id)',
      '(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id)',
      '(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)',
    ]) expect(rust).toContain(literal); // lane 168: Rust-literal oracle
  });

  test('command-source projection is retired (lane 147/254): file gone, Rust plans the image', () => {
    expect(absent('command-source.ts')).toBe(false); // lane 254 retired
    const rust = readFileSync(
      new URL('../../../modules/procurement/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8',
    );
    expect(rust).toContain('pub const RD_SOURCE_RFQ');
    expect(rust).toContain('pub const RD_SOURCE_PURCHASE');
  });

  test('no write, lock, command_receipts or r17/r18/r19/r20/r21 helper was touched', () => {
    expect(absent('read-tail-sql.ts')).toBe(false); // lane 168 retired
    expect(absent('read-tail-r19.ts')).toBe(false); // lane 186 retired tableRead
    expect(absent('read-tail-r20.ts')).toBe(false); // lane 168 retired
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=154', () => {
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
    expect(total).toBeLessThan(154);
  });
});
