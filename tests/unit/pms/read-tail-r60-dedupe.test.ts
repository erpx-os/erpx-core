import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { pmsRecordPropertyJoinFromSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r60-sql';
import { pmsRecordPropertyJoinSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r45-sql';
import { pmsAddonPackageSettlementSources } from '../../../modules/pms/server/src/adapters/addon-package-obligations';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const count = (s: string, sub: string) => s.split(sub).length - 1;

// Byte oracles captured at HEAD bed768e0b before this dedupe (family-5
// slice, fam3's named records-join candidate): the records property-join
// FROM segment was copied verbatim in the addon-package records CTE and
// in the r45 sourceIdentity join head.
const SEG = 'FROM pms_records r JOIN pms_properties p ON p.id=r.property_id';
const SEG_SHA = '6e202ee145038adbc17ffbf225257d38bee7b0843473960fb578a059afc555ef';
const SOURCE_IDENTITY = "SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id";
const SOURCE_IDENTITY_SHA = '502a18a3342fe9bdb64bf9085e11af032ad1162a3ab0b5a9bd39c46dba1309f5';
const CRM_GUEST = 'SELECT guest.id,property.company_id,property.branch_id,property.id property_id FROM pms_records guest JOIN pms_properties property ON property.id=guest.property_id';
const CRM_GUEST_SHA = 'a84830470603d60e1e5bcbfe63c40b9bd2db095661d7bb510f3efe57abf13048';
const KEYS = ['accounts', 'postings', 'requiredPostings', 'payments', 'stockMoves'] as const;
const ADDON_SHA: Record<string, Record<(typeof KEYS)[number], [number, string]>> = {
  'pos-hotel-charge': {
    accounts: [3425, '00e9b8413ac71016a3e54e8cb8d6a6040b2405191c2a73c36151916de5e43e41'],
    postings: [3794, '1a01de1732b3d67c7ed553b268dbfc663db1cb990f8c9c254869990eb940a0a5'],
    requiredPostings: [4598, '430ef11ce916b125598df8c9d69b58564a997a650a5fc026a916efe78460eeb3'],
    payments: [5486, 'da8e4c9f1bf89ef50fc28306052ab7a9e097ce003c9156c05a3458d76ea3f590'],
    stockMoves: [9007, '19524b96a741b553897d0792692f8c96069b33a5044afb8ed4992a2e20098f6f'],
  },
  'pms-minibar-linen': {
    accounts: [2711, 'ae42e0c60e170f5630d36b4b9a3c445ad8d1c30cbfc6e39fbec1852265549636'],
    postings: [3080, 'f8a7bb208c589c46313bf7abc4771736d14492b9e37576de3916ac3d11eeffec'],
    requiredPostings: [3884, '4052d8104001a8821c60fb47b81938ef1bc675db30b321a511679fb95a2f9f15'],
    payments: [4772, '1319e098759b5fde0c9d4212bd308efe2d6ab2453eaadba15a797a9a0891c10b'],
    stockMoves: [8293, '1497315f65f629065669291c65cc58e1cee80cb79861c0178d1ba47bfb56ea1e'],
  },
};

describe('pms read-tail r60 records property-join dedupe (family-5)', () => {
  it('pins the exact HEAD bytes of the segment and r45 join-head oracles', () => {
    expect(sha256(SEG), 'segment sha').toBe(SEG_SHA);
    expect(SEG.length, 'segment length').toBe(62);
    expect(sha256(SOURCE_IDENTITY), 'sourceIdentity sha').toBe(SOURCE_IDENTITY_SHA);
    expect(sha256(CRM_GUEST), 'crmGuestSource sha').toBe(CRM_GUEST_SHA);
    expect(pmsRecordPropertyJoinFromSql('records')).toBe(SEG);
  });

  it('declares one closed fail-closed renderer with no caller SQL or write seam', async () => {
    const shared = await src('adapters/pms-read-tail-r60-sql.ts');
    expect(count(shared, 'pmsRecordPropertyJoinFromSql')).toBe(1);
    expect(shared).toContain("type JoinKind = 'records'");
    expect(shared).toContain('PMS_RD_R60_JOIN_KIND_REQUIRED');
    expect((shared.match(/SELECT\b/g) ?? []).length, 'renderer adds no SELECT token').toBe(0);
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(shared).not.toMatch(/\(\s*\w+\s*:\s*string\s*\)\s*=>/);
    expect(() => pmsRecordPropertyJoinFromSql('bogus' as never), 'unknown kind fails closed').toThrow('PMS_RD_R60_JOIN_KIND_REQUIRED');
  });

  it('recomposes r45 and addon renders byte-identically with zero binds', () => {
    expect(pmsRecordPropertyJoinSql('sourceIdentity'), 'sourceIdentity render').toBe(SOURCE_IDENTITY);
    expect(pmsRecordPropertyJoinSql('crmGuestSource'), 'crmGuestSource unchanged').toBe(CRM_GUEST);
    for (const packageId of Object.keys(ADDON_SHA)) {
      const rendered = pmsAddonPackageSettlementSources(packageId);
      for (const k of KEYS) {
        const [len, sha] = ADDON_SHA[packageId][k];
        expect(rendered[k].length, `${packageId} ${k} length`).toBe(len);
        expect(sha256(rendered[k]), `${packageId} ${k} sha`).toBe(sha);
        expect(count(rendered[k], SEG), `${packageId} ${k} segment once`).toBe(1);
        expect((rendered[k].match(/\?/g) ?? []).length, `${packageId} ${k} zero binds`).toBe(0);
      }
      expect(rendered.accounts).toContain(`r.data_json::jsonb data ${SEG}),`);
    }
  });

  it('routes both surviving sites through the helper and retires inline copies', async () => {
    const r45 = await src('adapters/pms-read-tail-r45-sql.ts');
    expect(count(r45, SEG), 'r45 inline segment retired').toBe(0);
    expect(r45).toContain("import { pmsRecordPropertyJoinFromSql } from './pms-read-tail-r60-sql';");
    expect(count(r45, "pmsRecordPropertyJoinFromSql('records')")).toBe(1);
    const addon = await src('adapters/addon-package-obligations.ts');
    expect(count(addon, SEG), 'addon inline segment retired').toBe(0);
    // Fam14 froze the composed addon bytes into the native contract; the r60
    // helper keeps serving the r45 site above and loses this caller.
    expect(addon).toContain('import contract from "./package-obligation-fragments.json" with { type: "json" };');
    expect(addon.split('SELECT ').length - 1, 'addon adapter carries no statement token').toBe(0);
    expect(count(addon, 'pmsRecordPropertyJoinFromSql'), 'addon adapter drops the r60 helper').toBe(0);
    const helper = await src('adapters/pms-read-tail-r60-sql.ts');
    expect(count(helper, SEG), 'segment lives once in helper').toBe(1);
  });
});
