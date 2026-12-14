import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { PMS_POSTINGS_PROJECTION_SQL } from '../../../modules/pms/server/src/adapters/pms-read-tail-r29-sql';
import { pmsOwnerProjectionHeadSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r53-sql';
import contract from '../../../modules/pms/server/src/adapters/read-tail-fragments.json';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const count = (text: string, needle: string) => text.split(needle).length - 1;

// The byte-identical bare pms_postings projection head retired at HEAD (KPI 246).
// The r19 `FROM (...) pms_postings` fragment and the r29 bare projection opened
// with these exact bytes; the renderer must reproduce them verbatim.
const HEAD = 'SELECT "id","property_id","source_key","record_id","journal_id","business_date" FROM pms_postings';
const HEAD_SHA = '1423db312b6135c3f1e8baee11d357947f428b9fc6e23eb904592af7f3145674';
const WRAPPED = `FROM (${HEAD}) pms_postings`;
const WRAPPED_SHA = 'd747414d4b8fec6b2f77c8ff2c515d001dc86d4e9684aa2cf278ad585fb72e36';
const PP = `FROM (${HEAD}) pp`;
const PP_SHA = '641047325a25435896d6339be296c97541f2caf34a5551a1c8cab38f6c9d5fc7';
// File-text form: inner column quotes are backslash-escaped in TS source.
const SOURCE_HEAD = String.raw`SELECT \"id\",\"property_id\",\"source_key\",\"record_id\",\"journal_id\",\"business_date\" FROM pms_postings`;

const RENDERER = 'adapters/pms-read-tail-r53-sql.ts';
const R29 = 'adapters/pms-read-tail-r29-sql.ts';
const HELPER = "pmsOwnerProjectionHeadSql('postings')";

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r53 owner projection head dedupe', () => {
  it('pins the exact HEAD bytes of the shared postings head', () => {
    expect(sha256(HEAD), 'head sha').toBe(HEAD_SHA);
    expect(HEAD.length, 'head length').toBe(97);
    expect(count(HEAD, 'SELECT '), 'head selects').toBe(1);
    expect(count(HEAD, '?'), 'head binds').toBe(0);
    expect(sha256(WRAPPED), 'wrapped sha').toBe(WRAPPED_SHA);
    expect(WRAPPED.length, 'wrapped length').toBe(117);
    expect(sha256(PP), 'pp sha').toBe(PP_SHA);
    expect(PP.length, 'pp length').toBe(107);
  });

  it('declares one closed owner-local renderer with no caller SQL or write seam', async () => {
    const shared = await src(RENDERER);
    expect(count(shared, 'pmsOwnerProjectionHeadSql')).toBe(1);
    expect(shared).toContain("type Head = 'postings'");
    expect(shared).toContain('const HEAD: Record<Head, string>');
    expect(shared).toContain('contract.pmsPostingsProjection');
    expect(shared).toContain('read-tail-fragments.json');
    expect(contract.pmsPostingsProjection).toBe(HEAD);
    expect(count(shared, 'SELECT '), 'renderer adds no SELECT token').toBe(0);
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('recomposes the bare head byte-identically with zero binds', () => {
    const rendered = pmsOwnerProjectionHeadSql('postings');
    expect(rendered).toBe(HEAD);
    expect(sha256(rendered)).toBe(HEAD_SHA);
    expect(count(rendered, 'SELECT ')).toBe(1);
    expect(count(rendered, '?')).toBe(0);
  });

  it('routes the surviving site through the helper and retires the inline heads', async () => {
    const r29 = await src(R29);
    expect(count(r29, HELPER)).toBe(1);
    expect(r29).toContain(`export const PMS_POSTINGS_PROJECTION_SQL = ${HELPER};`);
    expect(count(r29, SOURCE_HEAD), 'r29 inline head retired').toBe(0);
    // The r19 fragment file and its finance-owned consumer retired with it.
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('pms-read-tail-r19-sql.ts');
    expect(names).not.toContain('finance-owned-snapshot-sources.ts');
    // Distinct fragments and bind order stay byte-identical at the surviving site.
    expect(r29).not.toContain('PMS_PROPERTIES_TEN_COL_JOIN_SQL');
    expect(r29).not.toContain('status: \'payment_pending\' | \'confirmed\',');
  });

  it('renders byte-identical owner and consumer SQL', () => {
    expect(PMS_POSTINGS_PROJECTION_SQL).toBe(HEAD);
    expect(sha256(PMS_POSTINGS_PROJECTION_SQL)).toBe(HEAD_SHA);
    // The retired r19 wrapper is reproduced byte-identically by composing the
    // surviving projection; the pp wrapper keeps its exact bytes.
    expect(`FROM (${PMS_POSTINGS_PROJECTION_SQL}) pms_postings`).toBe(WRAPPED);
    expect(sha256(`FROM (${PMS_POSTINGS_PROJECTION_SQL}) pms_postings`)).toBe(WRAPPED_SHA);
    expect(`FROM (${PMS_POSTINGS_PROJECTION_SQL}) pp`).toBe(PP);
    expect(sha256(`FROM (${PMS_POSTINGS_PROJECTION_SQL}) pp`)).toBe(PP_SHA);
  });

  it('leaves the properties family, native registry and prior helpers untouched; lock kinds migrated to the native registry', async () => {
    const r20 = await src('adapters/pms-read-tail-r20-sql.ts');
    const r29 = await src(R29);
    expect(r20).toContain('export const PMS_PROPERTIES_PROJECTION_SQL = contract.pmsPropertiesProjection');
    expect(r29).not.toContain('PMS_PROPERTIES_TEN_COL_JOIN_SQL');
    const rust = await src('adapters/native_read_sql.rs');
    expect((rust.match(/^pub const PMS_RD_/gm) ?? []).length).toBe(154);
    expect(rust).toContain('const SQL_STAY_COMMAND: &str = "WITH scope AS (');
    expect(rust).toContain('pub const PMS_RD_STAY_COMMAND: &str = "pms_rd_stay_command";');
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
    for (const n of [20, 22, 27, 29, 31, 39, 44, 45, 49, 50, 53]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length, `r${n}`).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 246 to 245', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += count(text, 'SELECT ');
      bare += count(text, 'SELECT');
    }
    expect(spaced).toBe(9);
    expect(bare).toBe(10);
    expect(spaced).toBeLessThan(246);
    expect(bare).toBeLessThan(248);
  });
});
