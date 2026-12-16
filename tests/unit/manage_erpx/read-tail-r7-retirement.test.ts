import { access, readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { audit } from '../../../scripts/testing/ts-sql-execution-audit';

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

const CAPACITY_SQL =
  'SELECT (SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=$1)+(SELECT count(*) FROM beta_team_invitations i JOIN organization_nodes b ON b.id=i.branch_id WHERE b.company_id=$1 AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at>$2)<member_limit ok FROM beta_policy WHERE company_id=$1';
const USAGE_SQL =
  'SELECT count(*) requests,sum(input_tokens) inputTokens,sum(output_tokens) outputTokens FROM (SELECT input_tokens,output_tokens FROM social_ai_usage WHERE company_id=? AND month=? UNION ALL SELECT input_tokens,output_tokens FROM (SELECT company_id,month,input_tokens,output_tokens FROM expense_ai_usage UNION ALL SELECT company_id,month,input_tokens,output_tokens FROM request_ai_usage UNION ALL SELECT company_id,month,input_tokens,output_tokens FROM finance_ai_usage) WHERE company_id=? AND month=?)';
const MEMBER_GUARD_SQL =
  '(SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=?)<(SELECT\tmember_limit FROM beta_policy WHERE company_id=?)';
const BRANCH_GUARD_SQL =
  "(SELECT count(*) FROM organization_nodes WHERE kind='branch' AND company_id=?)<(SELECT\tbranch_limit FROM beta_policy WHERE company_id=?)";
const VERSION_GUARD_SQL =
  'EXISTS(SELECT 1 FROM company_provisioning WHERE company_id=? AND company_id=? AND version=?)';

describe('manage_erpx read-tail r7 fixed SELECT/guard retirement', () => {
  it('leaves no workforce scope probe residual (7 -> 0)', () => {
    const findings = audit().filter(finding =>
      finding.path.startsWith('modules/manage-erpx/server/src/'),
    );
    expect(findings.map(finding => `${finding.path}:${finding.kind}`)).toEqual([]);
  });

  it('owns the retired capacity and AI-usage reads in the Rust registry only', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    for (const [name, sql, binds] of [
      ['ME_RD_BETA_TEAM_CAPACITY', CAPACITY_SQL, 2],
      ['ME_RD_BETA_AI_USAGE', USAGE_SQL, 4],
    ] as const) {
      expect(rust, name).toContain(name);
      expect(rust, name).toContain(sql);
      expect(rust, name).toContain(`bind_count: ${binds}`);
    }
    expect(CAPACITY_SQL).toHaveLength(345);
    expect(sha256(CAPACITY_SQL)).toBe(
      '81e86db8701e87c8f37836892f00a695f67b2cc59981a035ed8e1f76e1de1912',
    );
    expect(USAGE_SQL).toHaveLength(500);
    expect(sha256(USAGE_SQL)).toBe(
      'e24cb02fc44cc858c7c8e58e299e26c4a9bbb1dcb3be146681d67b76a89c26a2',
    );
    expect(USAGE_SQL.match(/\?/g)).toHaveLength(4);
  });

  it('owns the retired capacity and provisioning guards in the Rust registry only', async () => {
    const rust = await readFile(adapter('native_owner_guard_sql.rs'), 'utf8');
    for (const [name, sql, binds] of [
      ['ME_GD_BETA_MEMBER_CAPACITY', MEMBER_GUARD_SQL, 2],
      ['ME_GD_BETA_BRANCH_CAPACITY', BRANCH_GUARD_SQL, 2],
      ['ME_GD_COMPANY_PROVISIONING_VERSION', VERSION_GUARD_SQL, 3],
    ] as const) {
      expect(rust, name).toContain(name);
      expect(rust, name).toContain(sql.replaceAll('\t', '\\t'));
      expect(rust, name).toContain(`bind_count: ${binds}`);
    }
    expect(MEMBER_GUARD_SQL).toHaveLength(156);
    expect(sha256(MEMBER_GUARD_SQL)).toBe(
      '3b462258a60d724db44948389527dbbc1df36a9c026f503d2980c234fe33bc02',
    );
    expect(BRANCH_GUARD_SQL).toHaveLength(136);
    expect(sha256(BRANCH_GUARD_SQL)).toBe(
      '8075abb49dd38c3bf555415518e031ba891e2f080bc462eca9b06c26719e08f3',
    );
    expect(VERSION_GUARD_SQL).toHaveLength(92);
    expect(sha256(VERSION_GUARD_SQL)).toBe(
      '5a2bc30b7cc650cdfd7b64cf64819819442e2585d2dafe217418254a8a123344',
    );
  });

  it('cuts the beta team reads and guards to closed native kinds on the caller client', async () => {
    const team = await readFile(adapter('beta-team.ts'), 'utf8');
    expect(team).toContain(
      "nativeManageOwnerReadRow<{ok:boolean}>('manage_rd_beta_team_capacity',[companyId,now],c)",
    );
    expect(team).toContain("'manage_guard_beta_member_capacity'");
    expect(team).toContain("'manage_guard_beta_branch_capacity'");
    for (const removed of ['betaMemberCountSql', 'betaPolicyPointSql', 'betaManagementPeopleSources', 'betaManagementOrganizationSources'])
      expect(team, removed).not.toContain(removed);
    expect(team).not.toMatch(/SELECT count\(\*\) FROM beta_members/);
    expect(team).not.toMatch(/organization_nodes/);
  });

  it('cuts the beta AI-usage read and the provisioning version guard without emitted SQL', async () => {
    const api = await readFile(adapter('beta-api.ts'), 'utf8');
    expect(api).toContain(
      "nativeManageOwnerReadFirst<Record<string,unknown>>('manage_rd_beta_ai_usage',[companyId,month,companyId2,month2],db)",
    );
    for (const removed of ['usageHeadSql', 'aiUsageSource', 'betaManagementPeopleSources'])
      expect(api, removed).not.toContain(removed);
    const finance = await readFile(adapter('attachments-finance-facts.ts'), 'utf8');
    expect(finance).toContain(
      "nativeManageGuardAssertion(db,commandId,`attachment-owner-${index}`,'manage_guard_company_provisioning_version',[targetId,companyId,version])",
    );
    expect(finance).not.toContain('companyProvisioningPointSql');
    expect(finance).not.toContain('EXISTS(SELECT 1 FROM company_provisioning');
  });

  it('plans the inert no-op through the native owner registry transport', async () => {
    const transport = await readFile(adapter('native-owner-write.ts'), 'utf8');
    expect(transport).not.toContain('SELECT 1');
    expect(transport).not.toContain('NATIVE_OWNER_WRITE_NOOP_SQL');
    expect(transport).toContain('noop = await nativeManageOwnerNoopStatement(db)');
    expect(transport).not.toMatch(/\.prepare\(/);
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain('pub const ME_RD_NOOP: &str = "manage_rd_noop"');
    expect(rust).toContain('const SQL_NOOP: &str = "SELECT 1"');
  });

  it('deletes the replaced fixed SQL helpers and lowers the TS SELECT count 10 -> 0', async () => {
    for (const file of [
      'company-provisioning-point-sql.ts',
      'beta-member-count-sql.ts',
      'usage-head-sql.ts',
    ])
      await expect(access(adapter(file))).rejects.toThrow();
    const point = await readFile(adapter('beta-policy-point-sql.ts'), 'utf8');
    expect(point).not.toContain('SELECT ');
    expect(point).toContain('betaPolicyPointKind');
    const total = (await tsSources(srcDir)).join('\n').match(/SELECT /g)?.length ?? 0;
    expect(total).toBe(0);
    expect(total).toBeLessThan(10);
  });
});
