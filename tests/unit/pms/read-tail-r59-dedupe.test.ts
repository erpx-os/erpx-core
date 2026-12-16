import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { pmsPropertyJoinFromSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r59-sql';
import { pmsPaymentIdentityUnionSql } from '../../../modules/pms/server/src/adapters/finance-record-sources';
import { pmsPackageSettlementSources } from '../../../modules/pms/server/src/adapters/package-obligations';
import { pmsAddonPackageSettlementSources } from '../../../modules/pms/server/src/adapters/addon-package-obligations';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const count = (s: string, sub: string) => s.split(sub).length - 1;

// Byte oracles captured at HEAD 24798468c5 before this dedupe (family-3
// slice, fam12's named postings/sources join candidate): the postings and
// sources property-join FROM segments were copied verbatim in the package
// settlement sources and in the addon-package origins/postings templates.
const PKG_POSTINGS = "SELECT p.company_id,pp.property_id,pp.source_key,pp.journal_id FROM pms_postings pp JOIN pms_properties p ON p.id=pp.property_id UNION ALL SELECT company_id,property_id,id,opening_journal_id FROM pms_import_batches WHERE state='applied' AND opening_journal_id IS NOT NULL";
const PKG_POSTINGS_SHA = 'cc83e4fa52ca47924cc8d8a6e2d362dfa1da413fa93154b27ee9192aaac686db';
const PKG_ROOM = "SELECT p.company_id,s.property_id,s.source_key FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id WHERE s.source_key LIKE 'pos:%'";
const PKG_ROOM_SHA = 'b32b056710410d9514c53d529764215ee892e0fdbaf2469d8006cf1a15e53418';
const SEG_P = 'FROM pms_postings pp JOIN pms_properties p ON p.id=pp.property_id';
const SEG_S = 'FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id';

describe('pms read-tail r59 postings/sources property-join dedupe (family-3)', () => {
  it('pins the exact HEAD bytes of the package oracles and helper renders', () => {
    expect(sha256(PKG_POSTINGS), 'pkg postings sha').toBe(PKG_POSTINGS_SHA);
    expect(PKG_POSTINGS.length, 'pkg postings length').toBe(271);
    expect(sha256(PKG_ROOM), 'pkg roomCharges sha').toBe(PKG_ROOM_SHA);
    expect(PKG_ROOM.length, 'pkg roomCharges length').toBe(141);
    expect(pmsPropertyJoinFromSql('postings')).toBe(SEG_P);
    expect(pmsPropertyJoinFromSql('sources')).toBe(SEG_S);
  });

  it('declares one closed fail-closed renderer with no caller SQL or write seam', async () => {
    const shared = await src('adapters/pms-read-tail-r59-sql.ts');
    expect(count(shared, 'pmsPropertyJoinFromSql')).toBe(1);
    expect(shared).toContain("type JoinKind = 'postings' | 'sources'");
    expect(shared).toContain('PMS_RD_R59_JOIN_KIND_REQUIRED');
    expect((shared.match(/SELECT\b/g) ?? []).length, 'renderer adds no SELECT token').toBe(0);
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(shared).not.toMatch(/\(\s*\w+\s*:\s*string\s*\)\s*=>/);
    expect(() => pmsPropertyJoinFromSql('bogus' as never), 'unknown kind fails closed').toThrow('PMS_RD_R59_JOIN_KIND_REQUIRED');
  });

  it('recomposes package and addon renders byte-identically with zero binds', () => {
    expect(pmsPackageSettlementSources.postings, 'pkg postings render').toBe(PKG_POSTINGS);
    expect(pmsPackageSettlementSources.roomCharges, 'pkg roomCharges render').toBe(PKG_ROOM);
    const pos = pmsAddonPackageSettlementSources('pos-hotel-charge');
    expect(count(pos.postings, SEG_P), 'addon pos postings segment once').toBe(1);
    // SEG_S twice: addon origins arm + embedded pos sales subquery (pos-owned, untouched).
    expect(count(pos.postings, SEG_S), 'addon pos origins segment present').toBe(2);
    expect(count(pos.postings, `${SEG_S}\n      JOIN (`), 'origins trail joins sale once').toBe(1);
    expect(pos.postings).toContain(`${SEG_P} JOIN (`);
    expect(pos.postings).toContain(`${SEG_S}\n      JOIN (`);
    const linen = pmsAddonPackageSettlementSources('pms-minibar-linen');
    expect(count(linen.postings, SEG_P), 'addon linen postings segment once').toBe(1);
    expect(count(linen.postings, SEG_S), 'addon linen origins arm untouched').toBe(0);
    for (const rendered of [PKG_POSTINGS, PKG_ROOM, pos.postings, linen.postings]) {
      expect((rendered.match(/\?/g) ?? []).length, 'zero binds').toBe(0);
    }
  });

  it('serves package and addon renders from the native contract (fam14)', async () => {
    const pkg = await src('adapters/package-obligations.ts');
    expect(count(pkg, SEG_P), 'pkg inline postings segment retired').toBe(0);
    expect(count(pkg, SEG_S), 'pkg inline sources segment retired').toBe(0);
    expect(pkg).toContain('import contract from "./package-obligation-fragments.json" with { type: "json" };');
    expect(pkg.split('SELECT ').length - 1, 'core adapter carries no statement token').toBe(0);
    expect(count(pkg, 'pmsPropertyJoinFromSql'), 'core adapter drops the r59 helper').toBe(0);
    const addon = await src('adapters/addon-package-obligations.ts');
    expect(count(addon, SEG_P), 'addon inline postings segment retired').toBe(0);
    expect(count(addon, SEG_S), 'addon inline sources segment retired').toBe(0);
    expect(addon).toContain('import contract from "./package-obligation-fragments.json" with { type: "json" };');
    expect(addon.split('SELECT ').length - 1, 'addon adapter carries no statement token').toBe(0);
    expect(count(addon, 'pmsPropertyJoinFromSql'), 'addon adapter drops the r59 helper').toBe(0);
    const helper = await src('adapters/pms-read-tail-r59-sql.ts');
    expect(count(helper, SEG_P), 'postings segment lives once in helper').toBe(1);
    expect(count(helper, SEG_S), 'sources segment lives once in helper').toBe(1);
    // The contract carries the six core renders byte-identically; the frozen
    // payments render must equal the r44 identity variant until fam18.
    const parsed = JSON.parse(await src('adapters/package-obligation-fragments.json')) as Record<string, string>;
    expect(Object.keys(parsed), 'sixteen contract keys').toHaveLength(16);
    const coreKeys = { properties: 'pmsPackageProperties', postings: 'pmsPackagePostings', payments: 'pmsPackagePayments', stockMoves: 'pmsPackageStockMoves', roomCharges: 'pmsPackageRoomCharges', clearing: 'pmsPackageClearing' } as const;
    for (const k of Object.keys(coreKeys) as (keyof typeof coreKeys)[]) {
      expect(parsed[coreKeys[k]], `core ${k} contract`).toBe(pmsPackageSettlementSources[k]);
    }
    expect(parsed.pmsPackagePayments, 'contract payments equals helper render').toBe(pmsPaymentIdentityUnionSql(false));
    expect(pmsPackageSettlementSources.payments, 'exported payments equals helper render').toBe(pmsPaymentIdentityUnionSql(false));
  });
});
