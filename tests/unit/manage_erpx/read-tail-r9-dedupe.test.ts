import { describe, it, expect, vi } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';

vi.mock('server-only', () => ({}));

const adapter = (name: string) =>
  new URL(`../../../modules/manage-erpx/server/src/adapters/${name}`, import.meta.url);
const srcDir = new URL('../../../modules/manage-erpx/server/src/', import.meta.url);
const sha256 = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

async function tsSources(dir: URL): Promise<string[]> {
  const out: string[] = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const url = new URL(`${entry.name}${entry.isDirectory() ? '/' : ''}`, dir);
    if (entry.isDirectory()) out.push(...(await tsSources(url)));
    else if (entry.name.endsWith('.ts')) out.push(await readFile(url, 'utf8'));
  }
  return out;
}

/** TS closed kind-to-bind-count map, resolving its local aliases. */
async function tsBindCounts(): Promise<Map<string, number>> {
  const client = await readFile(adapter('native-owner-read.ts'), 'utf8');
  const aliases = new Map<string, string>();
  for (const m of client.matchAll(/const (ME_[A-Z_]+) =\s*'([^']+)'/g)) aliases.set(m[1], m[2]);
  // Multi-line alias declarations (kind on the following line).
  for (const m of client.matchAll(/const (ME_[A-Z_]+) =\s*\n\s*'([^']+)'/g)) aliases.set(m[1], m[2]);
  const counts = new Map<string, number>();
  for (const m of client.matchAll(/\['([a-z_]+)',\s*(\d+)\]/g)) counts.set(m[1], Number(m[2]));
  for (const m of client.matchAll(/\[(ME_[A-Z_]+),\s*(\d+)\]/g)) {
    const kind = aliases.get(m[1]);
    expect(kind, m[1]).toBeTruthy();
    counts.set(kind!, Number(m[2]));
  }
  return counts;
}

/**
 * The r7 residual bound to r9: the single remaining TS SQL execution site in
 * company-provisioning-attachment-read.ts was the IA workforce actor-scope
 * current-assignment probe. It is now served by four closed native kinds.
 */
const CURRENT = [
  ['manage_rd_attachment_current_plain', 'SQL_ATTACHMENT_CURRENT_PLAIN', 19, 1154, '16f054a1c0db37ea50c4c715ba46a251787b26e2117013213363c2b56bb3fedb'],
  ['manage_rd_attachment_current_hr', 'SQL_ATTACHMENT_CURRENT_HR', 23, 2233, '0c383ccf8c99b7d313f8d825d52b1e3eadf52122ead5f488a7cabd366a03dfb8'],
  ['manage_rd_attachment_current_authority', 'SQL_ATTACHMENT_CURRENT_AUTHORITY', 25, 1400, '044ee8ff82d257d4f002404f5109ea827d842747a4b5b41dcee1d14423097291'],
  ['manage_rd_attachment_current_authority_hr', 'SQL_ATTACHMENT_CURRENT_AUTHORITY_HR', 29, 2479, '5eb5a14399822e0f2639ff17ed809b9265852538abc01d3dd9dc2dc0ec478149'],
] as const;

describe('manage_erpx workforce actor-scope residual native cutover (r9)', () => {
  it('owns all four byte-identical current-assignment probes in the Rust registry only', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    for (const [kind, name, binds, length, sha] of CURRENT) {
      const sql = rust.match(new RegExp(`const ${name}: &str = r#"([\\s\\S]*?)"#;`))?.[1];
      expect(sql, name).toBeTruthy();
      expect(sql).toHaveLength(length);
      expect(sha256(sql!)).toBe(sha);
      expect(sql!.match(/\?/g)).toHaveLength(binds);
      expect(sql!.startsWith('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE ')).toBe(true);
      expect(rust).toContain(`"${kind}"`);
      expect(rust).toContain(`bind_count: ${binds}`);
      expect((await tsBindCounts()).get(kind)).toBe(binds);
    }
    // The Rust read registry stays closed at 18 kinds.
    expect(rust.match(/pub const ME_RD_/g)).toHaveLength(18);
  });

  it('keeps the authority/hr kind selection and bind prefix on the native client, discarding the TS where rendering', async () => {
    const reader = await readFile(adapter('company-provisioning-attachment-read.ts'), 'utf8');
    for (const [kind] of CURRENT) expect(reader).toContain(`'${kind}'`);
    expect(reader).toContain(
      "actor.authority?hrCurrent?'manage_rd_attachment_current_authority_hr':'manage_rd_attachment_current_authority':hrCurrent?'manage_rd_attachment_current_hr':'manage_rd_attachment_current_plain'",
    );
    expect(reader).toContain('nativeManageOwnerReadFirst(currentKind,');
    expect(reader).toContain('[actor.companyId,actor.branchId,actor.departmentId,...currentScope.args]');
    // The cross-owner scope helper is used only as a bind-args provider here:
    // its rendered `where` SQL is never consumed or executed in this owner.
    expect(reader).toContain("currentAssignmentReadScope(actor,'workforce_actor_scope')");
    expect(reader).not.toContain('currentScope.where');
    expect(reader).not.toContain('assignmentReadSql');
    expect(reader).not.toContain('workforce_actor_scope WHERE');
    expect(reader).not.toContain('iam_assignment_active(');
    expect(reader).not.toContain('assignments g WHERE');
    expect(reader).not.toMatch(/\.prepare\(/);
  });

  it('rejects unregistered kinds and multi-statement plans fail-closed on the client', async () => {
    const client = await readFile(adapter('native-owner-read.ts'), 'utf8');
    expect(client).toContain('bindCount === undefined');
    expect(client).toContain('statements.length !== 1');
    expect(client).not.toContain('SELECT ');
    expect(client).not.toMatch(/\.prepare\(/);
  });
});

/** Byte-identical Company provisioning attachment image/owner statements. */
const PROVISIONING = [
  [
    'manage_rd_company_provisioning_attachment_image',
    'SQL_COMPANY_PROVISIONING_ATTACHMENT_IMAGE',
    385,
    'ff4aa47881e5b90d5ac7ea0903a2bd2264b924dd408a5570078d6897b5d14b29',
  ],
  [
    'manage_rd_company_provisioning_attachment_owner',
    'SQL_COMPANY_PROVISIONING_ATTACHMENT_OWNER',
    133,
    'd2bc44b047d326062376af03242d8842d219ce6797514c4cfc204eacfe786961',
  ],
] as const;

describe('manage_erpx Company provisioning attachment reads (r9)', () => {
  it('owns both byte-identical two-bind statements in the Rust registry only', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    for (const [kind, name, length, sha] of PROVISIONING) {
      const sql = rust.match(new RegExp(`const ${name}: &str = "([^"]*)"`))?.[1];
      expect(sql, name).toBeTruthy();
      expect(sql).toHaveLength(length);
      expect(sha256(sql!)).toBe(sha);
      expect(sql!.match(/\?/g)).toHaveLength(2);
      expect(rust).toContain(`"${kind}"`);
      expect((await tsBindCounts()).get(kind)).toBe(2);
    }
  });

  it('cuts both image and owner callers to native kinds with no emitted SQL', async () => {
    const sources = await readFile(adapter('company-provisioning-attachment-read-sources.ts'), 'utf8');
    expect(sources).toContain('nativeCompanyProvisioningAttachmentImage(database,id,actor.companyId)');
    expect(sources).not.toContain('jsonb_build_object');
    expect(sources).not.toContain('FROM company_provisioning');
    const facts = await readFile(adapter('attachments-finance-facts.ts'), 'utf8');
    expect(facts).toContain(
      "nativeManageOwnerReadFirst<Row>('manage_rd_company_provisioning_attachment_owner',[facts.targetId,facts.companyId],db)",
    );
    expect(facts).not.toContain('SELECT ');
    expect(facts).not.toContain('FROM company_provisioning');
  });
});

describe('manage_erpx owner TypeScript is SQL-execution free (r9)', () => {
  it('leaves zero literal SELECT and zero statement preparation in the owner', async () => {
    // Owner-local scan stays fast; the full AST execution audit over all
    // owners is covered by read-tail-r7-retirement.test.ts / the CLI audit.
    const sources = (await tsSources(srcDir)).join('\n');
    expect(sources.match(/SELECT /g)?.length ?? 0).toBe(0);
    expect(sources).not.toMatch(/\.prepare\(/);
    expect(sources).not.toMatch(/\.query\(/);
  });
});
