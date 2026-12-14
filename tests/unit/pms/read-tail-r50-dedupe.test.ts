import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { pmsAddonPackageSettlementSources } from '../../../modules/pms/server/src/adapters/addon-package-obligations';
import { pmsSettledProjectionHeadSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r50-sql';
import contract from '../../../modules/pms/server/src/adapters/read-tail-fragments.json';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// The byte-identical `payments` CTE head retired at HEAD (KPI 255). Both the
// `expected` materialized CTE and the outer settled-receipts projection opened
// with these exact bytes; the renderer must reproduce them verbatim.
const HEAD = 'SELECT e.package_id,e.company_id,e.property_id,';
const HEAD_SHA = {
  expected: '5db767503182f32bec5ea6f4cd01b9243d4f9f252caf66b1bd6518d6e8359cca',
  receipts: '5db767503182f32bec5ea6f4cd01b9243d4f9f252caf66b1bd6518d6e8359cca',
} as const;
const KINDS = Object.keys(HEAD_SHA) as (keyof typeof HEAD_SHA)[];
const GENERATED = {
  expected: pmsSettledProjectionHeadSql('expected'),
  receipts: pmsSettledProjectionHeadSql('receipts'),
} as const;

// Rendered source SHA/length/SELECT-count per owner site at HEAD (KPI 255).
// The dedupe must not change a single rendered byte, bind or tail.
const RENDERED = {
  'pos-hotel-charge': {
    accounts: ['00e9b8413ac71016a3e54e8cb8d6a6040b2405191c2a73c36151916de5e43e41', 3425, 17],
    postings: ['b8dadaefff7e18d4e0bdc168489a51f329f10dae85a2c85ffdfbd873427ff8d6', 3780, 19],
    requiredPostings: ['430ef11ce916b125598df8c9d69b58564a997a650a5fc026a916efe78460eeb3', 4598, 21],
    payments: ['da8e4c9f1bf89ef50fc28306052ab7a9e097ce003c9156c05a3458d76ea3f590', 5486, 19],
    stockMoves: ['f59aa289ae401b69ce57ca32b152c8a9ee95e0897945fadda48371af5bab8675', 3657, 17],
  },
  'pms-minibar-linen': {
    accounts: ['ae42e0c60e170f5630d36b4b9a3c445ad8d1c30cbfc6e39fbec1852265549636', 2711, 11],
    postings: ['3912b698c64bc16e75cc4c04b9fe4bdd041f7b82cbc9171d60922b02235cf36d', 3066, 13],
    requiredPostings: ['4052d8104001a8821c60fb47b81938ef1bc675db30b321a511679fb95a2f9f15', 3884, 15],
    payments: ['1319e098759b5fde0c9d4212bd308efe2d6ab2453eaadba15a797a9a0891c10b', 4772, 13],
    stockMoves: ['29e99d3bafcd278457b361ff5366a0c69842b45e58206c7d3e77b0b78f9f53a2', 2943, 11],
  },
} as const;
const PACKAGES = Object.keys(RENDERED) as (keyof typeof RENDERED)[];

const SHARED = 'adapters/pms-read-tail-r50-sql.ts';
const SITE = 'adapters/addon-package-obligations.ts';
async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}
const calls = (text: string, name: string) => text.split(`${name}(`).length - 1;
const names = (text: string, name: string) => text.split(name).length - 1;

describe('pms read-tail r50 settled projection head dedupe', () => {
  it('pins the exact HEAD bytes of the shared payments CTE head', () => {
    expect(sha256(HEAD)).toBe(HEAD_SHA.expected);
    expect(HEAD_SHA.receipts).toBe(HEAD_SHA.expected);
    for (const k of KINDS) expect(sha256(GENERATED[k]), k).toBe(HEAD_SHA[k]);
  });

  it('declares one closed union in the owner-local module with no caller SQL', async () => {
    const shared = await src(SHARED);
    expect(names(shared, 'pmsSettledProjectionHeadSql')).toBe(1);
    expect(shared).toContain("type Head = 'expected' | 'receipts'");
    expect(shared).toContain('const KINDS:');
    expect(shared).not.toMatch(/\(\s*\w+\s*:\s*string\s*\)\s*=>/);
    expect(shared).toContain('read-tail-fragments.json');
    expect(contract.pmsSettledProjectionHead).toBe(HEAD);
    expect(shared.split('SELECT ').length - 1, 'renderer adds no SELECT token').toBe(0);
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('recomposes both heads byte-identically with zero head binds', () => {
    for (const k of KINDS) {
      expect(GENERATED[k], k).toBe(HEAD);
      expect((GENERATED[k].match(/\?/g) ?? []).length, k).toBe(0);
      expect(GENERATED[k].split('SELECT ').length - 1, k).toBe(1);
    }
  });

  it('renders byte-identical settlement sources for both package owners', () => {
    for (const pid of PACKAGES) {
      const all = pmsAddonPackageSettlementSources(pid);
      for (const k of ['accounts', 'postings', 'requiredPostings', 'payments', 'stockMoves'] as const) {
        const [headSha, headLen, headSelects] = RENDERED[pid][k];
        const sql = all[k];
        expect(sha256(sql), `${pid}.${k}`).toBe(headSha);
        expect(sql.length, `${pid}.${k}`).toBe(headLen);
        expect(sql.split('SELECT ').length - 1, `${pid}.${k}`).toBe(headSelects);
      }
    }
  });

  it('serves the fully rendered addon sources from the native contract (fam14)', async () => {
    const site = await src(SITE);
    // The r50 helper keeps serving its own renders above; fam14 froze the
    // composed bytes into the Rust-owned contract, so the adapter carries no
    // helper call and no statement token. Helper retirement is fam16 scope.
    expect(calls(site, 'pmsSettledProjectionHeadSql')).toBe(0);
    for (const k of KINDS) expect(site).not.toContain(`pmsSettledProjectionHeadSql('${k}')`);
    expect(site.split(HEAD).length - 1, 'no raw inline head remains').toBe(0);
    expect(site).toContain('import contract from "./package-obligation-fragments.json" with { type: "json" };');
    expect(site.split('SELECT ').length - 1, 'adapter carries no statement token').toBe(0);
    // The outer bind order is unchanged, carried by the native read kinds.
    expect(site).toContain("nativePmsReadAll(input.packageId==='pos-hotel-charge'?'pms_rd_addon_package_facts_pos':'pms_rd_addon_package_facts_linen',[input.companyId,input.packageId],database)");
    const parsed = JSON.parse(await src('adapters/package-obligation-fragments.json')) as Record<string, string>;
    expect(Object.keys(parsed).filter((key) => key.startsWith('pmsAddon')), 'ten addon contract keys').toHaveLength(10);
    for (const pid of PACKAGES) {
      const prefix = pid === 'pos-hotel-charge' ? 'pmsAddonPos' : 'pmsAddonLinen';
      const all = pmsAddonPackageSettlementSources(pid);
      for (const k of ['accounts', 'postings', 'requiredPostings', 'payments', 'stockMoves'] as const) {
        const suffix = k === 'requiredPostings' ? 'RequiredPostings' : k === 'stockMoves' ? 'StockMoves' : k[0].toUpperCase() + k.slice(1);
        expect(parsed[`${prefix}${suffix}`], `${pid} ${k} contract`).toBe(all[k]);
      }
    }
  });

  it('leaves native registry, r47/r48 pins and prior helpers untouched; lock kinds migrated to the native registry', async () => {
    const rust = await src('adapters/native_read_sql.rs');
    expect((rust.match(/^pub const PMS_RD_/gm) ?? []).length).toBe(154);
    expect(rust).toContain('pub const PMS_RD_SECTION_RELATED_RECORDS: &str = "pms_rd_section_related_records";');
    const bridge = await src('adapters/native-pms-read.ts');
    expect((bridge.match(/^export const PMS_RD_/gm) ?? []).length).toBe(3);
    // Lock ownership moved to the native registry: TS call sites bind lock kinds
    // while the retired literals stay byte-identical in native_read_sql.rs.
    const pms = await src('adapters/pms.ts');
    expect(pms).toContain("nativePmsLockFirst<PropertyRow>('pms_lock_property_command'");
    expect(pms).not.toContain('FOR UPDATE OF p');
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain('FOR UPDATE');
    const fa = await src('adapters/feature-availability.ts');
    expect(fa).toContain("nativePmsLockStatement('pms_lock_feature_rollout'");
    expect(fa).not.toContain('FOR SHARE');
    const attach = await src('adapters/attachment-read-sources.ts');
    expect(attach).toContain("nativePmsLockStatement('pms_lock_attachment_read_sources'");
    expect(attach).not.toContain('LOCK TABLE');
    expect(rust).toContain('FOR UPDATE OF p');
    expect(rust).toContain('FOR SHARE');
    expect(rust).toContain('LOCK TABLE');
    for (const n of [20, 22, 27, 29, 31, 39, 44, 45, 49]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 255 to 254', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(9);
    expect(bare).toBe(10);
    expect(spaced).toBeLessThan(255);
    expect(bare).toBeLessThan(257);
  });
});
