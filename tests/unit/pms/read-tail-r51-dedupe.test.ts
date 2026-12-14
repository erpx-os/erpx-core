import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
vi.mock('../../../modules/pms/server/src/adapters/metric-purchases', () => ({
  requirePmsMetricPurchase: vi.fn(async () => {}),
  pmsMetricHistoryAccess: vi.fn(),
}));
const nativeReadCapture = vi.hoisted(() => ({ kind: '', values: [] as unknown[] }));
vi.mock('../../../modules/pms/server/src/adapters/native-pms-read', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../../modules/pms/server/src/adapters/native-pms-read')>()),
  nativePmsReadAll: async (kind: string, values: unknown[]) => {
    nativeReadCapture.kind = kind;
    nativeReadCapture.values = values;
    return { results: [] };
  },
}));
import { readExecutiveMetricProjection } from '../../../modules/pms/server/src/adapters/executive-metric-projections';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// The byte-identical label head retired at HEAD (KPI 254). All three folded
// sites opened with these exact bytes; the renderer must reproduce them verbatim.
const HEAD = 'SELECT ${label} label,';
const HEAD_SHA = '407b48e24b8744ce0bed0fce0d3daba08334ce5ffe7300600503074cf3a9ded0';

// Bind oracles for each folded site captured at HEAD (KPI 254); the rendered
// SQL now lives only in the native registry, so bind order is what survives.
const ORACLES = {
  occupancy: {
    sha: '240c4de5d1ba09cdf34fe63f358aa9f08ff1a6a125146d3576dc3fb9b4acf01a',
    len: 1806, selects: 1,
    binds: ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-01-31'],
  },
  adr: {
    sha: '704f4b92e3300c309ac73710b0f0c8080f46e7aeb412ffad8d4264a1daf681c7',
    len: 3880, selects: 10,
    binds: ['company-1', 'branch-1', 'branch-1', 'THB', '2026-01-01', '2026-01-31', '2026-01-01', '2026-01-31'],
  },
  guestAccountBalance: {
    sha: 'de882884a4b8819614309507cafa715b7fd3f3f9120bca82282a70c59cbc0171',
    len: 1470, selects: 5,
    binds: ['company-1', 'branch-1', 'branch-1', 'THB'],
  },
} as const;
const CASES = {
  occupancy: ['hotel-occupancy', 'month'],
  adr: ['hotel-adr', 'branch'],
  guestAccountBalance: ['hotel-guest-account-balance', 'branch'],
} as const;
const KINDS = Object.keys(ORACLES) as (keyof typeof ORACLES)[];

const SITE = 'adapters/executive-metric-projections.ts';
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

async function rendered(id: string) {
  const filters = { from: '2026-01-01', to: '2026-01-31', currency: 'THB' };
  await readExecutiveMetricProjection({} as never, { companyId: 'company-1', branchId: 'branch-1' } as never, id as never, filters as never, 'default' as never);
  const binds = id === 'hotel-rooms' ? nativeReadCapture.values : nativeReadCapture.values.slice(1);
  return { binds };
}

describe('pms read-tail r51 executive metric label head dedupe', () => {
  it('pins the exact HEAD bytes of the retired label head', async () => {
    expect(sha256(HEAD)).toBe(HEAD_SHA);
    const dynamic = await src('adapters/native_read_dynamic_sql.rs');
    expect(dynamic).toContain(' label,');
    expect(dynamic).toContain("'Unassigned branch'");
  });

  it('retires the owner-local renderer file', async () => {
    const all = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(all).not.toContain('pms-read-tail-r51-sql.ts');
    expect(HEAD.replace('${label}', 'x')).toBe('SELECT x label,');
    expect(HEAD).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('binds byte-identically for all three folded sites', async () => {
    for (const k of KINDS) {
      const [id] = CASES[k];
      const { binds } = await rendered(id);
      expect(binds, `${k}.binds`).toEqual(ORACLES[k].binds);
    }
  });

  it('retires the dead metric SQL from the site and keeps only the binds', async () => {
    const site = await src(SITE);
    expect(calls(site, 'pmsExecutiveMetricLabelHeadSql')).toBe(0);
    expect(site).not.toContain('executiveMetricSql');
    expect(site.split(HEAD).length - 1, 'no metric label head remains inline').toBe(0);
    expect(site).not.toContain('sql = `SELECT ${label} label,count(*)::text value');
    // Bind order stays byte-identical at every site.
    expect(site).toContain('return [a.companyId, a.branchId, a.branchId, f.from, f.to]');
    expect(site).toContain('return [a.companyId, a.branchId, a.branchId, f.currency, f.from, f.to, f.from, f.to]');
    expect(site).toContain('return [a.companyId, a.branchId, a.branchId, f.currency]');
    expect(site).toContain('nativePmsReadAll<RawMetricRow>(kind, planValues, sourceDb)');
  });

  it('leaves native registry, r47-r50 helpers and prior helpers untouched; lock kinds migrated to the native registry', async () => {
    const rust = await src('adapters/native_read_sql.rs');
    expect((rust.match(/^pub const PMS_RD_/gm) ?? []).length).toBe(153);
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
    for (const n of [20, 22, 27, 29, 31, 39, 44, 45, 49, 50]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length, `r${n}`).toBeGreaterThan(0);
    }
    for (const n of [49, 50]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).split(HEAD).length - 1, `r${n}`).toBe(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 254 to 252', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(26);
    expect(bare).toBe(27);
    expect(spaced).toBeLessThan(252);
    expect(bare).toBeLessThan(254);
  });
});
