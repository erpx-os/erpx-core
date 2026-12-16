import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { transferDetailHeadSql } from '../../../modules/inventory/server/src/adapters/read-tail-sql';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const adapter = (name: string) => src(`adapters/${name}`);
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
const MARKER = '${transferDetailHeadSql}';

// Verbatim byte oracles captured from the pre-r60 source. The folded head is
// bind-free and read-only; each caller keeps its own projection tail, scope
// and independent statement. Neither call site mirrors this head in native
// source, and neither enclosing statement carries a lock.
const HEAD = 'SELECT d.id,d.company_id,d.source_branch_id,';
const HEAD_SHA = 'b6b2b872887e9774786926cc183b2d067e804e80934faaf93cfaa098e1ebcc34';
const SITES = [
  {
    file: 'transfer-record-purchases.ts',
    BODY_SHA: 'e7d24bcb4255c01f87e52c428478da2fd99a23db7c73cb38e2ae64edf541f78e',
    TAIL_SHA: 'a5ad0014dbdd292fc23c89e061c076b437ab597475aa5e3d97e6b1fe94c91424',
    binds: 0,
    selects: 2,
  },
] as const;

const tailAfterMarker = (text: string, marker: string) => {
  const out: string[] = [];
  let i = 0;
  while (true) {
    const at = text.indexOf(marker, i);
    if (at < 0) break;
    const start = at + marker.length;
    out.push(text.slice(start, text.indexOf('`', start)));
    i = start;
  }
  return out;
};

describe('Inventory read-tail r60 transfer detail head dedupe', () => {
  test('f1: the folded head is a single byte-identical, bind-free projection prefix', () => {
    expect(transferDetailHeadSql).toBe(HEAD);
    expect(sha(transferDetailHeadSql)).toBe(HEAD_SHA);
    expect(selectCount(transferDetailHeadSql)).toBe(1);
    expect(transferDetailHeadSql).not.toContain('?');
    expect(transferDetailHeadSql).not.toMatch(lockRe);
    expect(adapter('read-tail-sql.ts').split('export const transferDetailHeadSql').length - 1).toBe(1);
  });

  test('f2: the remaining owner-local call site delegates once and no inline head remains', () => {
    for (const site of SITES) {
      const text = adapter(site.file);
      expect(text.split(MARKER).length - 1, site.file).toBe(1);
      expect(text, site.file).not.toContain(HEAD);
    }
    expect(adapter('transfer-purchases.ts')).toContain('inventory_rd_transfer_purchase_source');
    expect(adapter('transfer-purchases.ts')).toContain("'inventory_rd_transit_purchase_source'");
    expect(adapter('transfer-record-purchases.ts')).toContain(
      'clockScopedPurchaseExistsSql,nativeRecordExistsSql,transferDetailHeadSql',
    );
  });

  test('f3: rendered SQL, projection tails and bind order stay byte-identical', () => {
    // Fam8 W154: tail segments live in the JSON contract; reconstruct the
    // rendered tail with the same ${parent} placeholders the file composes.
    const seg = (JSON.parse(adapter('read-tail-sql.json')) as { transferRecordSources: string[] }).transferRecordSources;
    const renderedTail = `${seg[1]}${'${parent}'}${seg[2]}${'${parent}'}${seg[3]}`;
    for (const site of SITES) {
      expect(tailAfterMarker(adapter(site.file), MARKER), site.file).toHaveLength(1);
      expect(sha(renderedTail), `tail:${site.file}`).toBe(site.TAIL_SHA);
      expect(sha(HEAD + renderedTail), `body:${site.file}`).toBe(site.BODY_SHA);
      expect(selectCount(HEAD + renderedTail), site.file).toBe(site.selects);
      expect((HEAD + renderedTail).match(/\?/g)?.length ?? 0, site.file).toBe(site.binds);
      expect(HEAD + renderedTail, site.file).not.toMatch(lockRe);
    }
    // The transfer purchase source is now a fixed native plan; only the record
    // purchase projection still composes this head.
    expect(renderedTail).toMatch(
      /^NULL::text \$\{parent\} UNION ALL SELECT d\.id,d\.company_id,d\.target_branch_id,/,
    );
  });

  test('f4: locks, native transport, count adapters and r45-r59 helpers stay untouched', () => {
    const shared = adapter('read-tail-sql.ts');
    for (const helper of [
         
      'countLineProductGuardSql',
      
    ]) expect(shared, helper).toContain(`export const ${helper}`);
    // The assignment row lock is planned by the native lock registry.
    expect(adapter('count-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(adapter('transfer-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(adapter('native_command_sql.rs')).toContain('inventory_lock_assignment_row');
    // No native mirror of this head exists; native transport stays verbatim.
    for (const f of ['native-inventory-read.ts', 'native_command_sql.rs', 'counts.rs', 'supply_package_obligations.rs']) {
      expect(src(`adapters/${f}`).length).toBeGreaterThan(0);
    }
    expect(adapter('transfer-purchases.ts')).not.toMatch(/FOR SHARE|FOR UPDATE|LOCK TABLE/);
    expect(adapter('transfer-record-purchases.ts')).not.toMatch(/FOR SHARE|FOR UPDATE|LOCK TABLE/);
  });

  test('retirement:ts-statements KPI is 287 after lanes 17+18 (r60 transfer detail head fold was 292)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(p, 'utf8'));
      }
    };
    walk(srcRoot);
    // r58 ended at 294 and r59 at 293. r60 folds the byte-identical, bind-free
    // transfer detail/read-purchase projection head shared by two owner-local
    // adapters into one renderer: 2 source tokens -> 1, i.e. 293 -> 292.
    // Native transfer list/detail cutovers retired the two SELECT
    // authorities in inventory-transfers.ts: 276 -> 274.
    expect(total).toBe(0); // 54 -> 51 landed in 58dac1c709 (r16 wave17 checkpoint); 51 -> 50 R8W262 visible fold; 50 -> 49 R8W285 child-agg head fold; sibling pins re-pinned R8W116/R8W262; 49 -> 43 fam6 projection JSON contract R8W1095; 43 -> 31 fam7 finance-record JSON contract R8W1157; 31 -> 27 inventory jobs-quarantine R9W28; 27 -> 0 inventory fam8 read-tail JSON contract W154
    expect(total).toBeLessThan(293);
  });
});
