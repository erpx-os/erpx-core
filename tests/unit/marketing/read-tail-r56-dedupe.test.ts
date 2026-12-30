import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import ts from 'typescript';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');

/** AST evidence: count SELECT tokens only inside string/template text nodes. */
function headTokens(text: string): number {
  const file = ts.createSourceFile('owner.ts', text, ts.ScriptTarget.Latest, true);
  let total = 0;
  const visit = (node: ts.Node) => {
    if (
      ts.isStringLiteral(node) ||
      ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateHead(node) ||
      ts.isTemplateMiddle(node) ||
      ts.isTemplateTail(node)
    )
      total += (node.text.match(/SELECT /g) ?? []).length;
    ts.forEachChild(node, visit);
  };
  visit(file);
  return total;
}
async function ownerTokens(): Promise<{ spaced: number; bare: number }> {
  let spaced = 0,
    bare = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts')) {
        const text = await readFile(path, 'utf8');
        spaced += headTokens(text);
        bare += (text.match(/SELECT/g) ?? []).length;
      }
    }
  };
  await walk(resolve('modules/marketing/server/src'));
  return { spaced, bare };
}

describe('marketing read-tail r56 native campaign-existence cutover', () => {
  it('retires the campaign-existence wrapper and legacy campaign command; retained reads stay on the owner port', async () => {
    await expect(src('campaign-existence.ts')).rejects.toThrow();
    await expect(src('public-submission.ts')).rejects.toThrow(); // lane 210 retired to the native route
    await expect(
      readFile(new URL('../../../modules/marketing/server/src/public/marketing-campaigns.ts', import.meta.url), 'utf8'),
    ).rejects.toThrow();
    const submission = await readFile(
      new URL('../../../modules/marketing/ui/src/adapters/server/native-marketing-public.ts', import.meta.url),
      'utf8',
    );
    const campaigns = await src('campaigns.ts');
    const transport = await src('native-marketing-read.ts');
    const registry = await readFile(new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url), 'utf8');
    const linkCost = await src('link_cost.rs');
    expect(submission).toContain('export async function submitNativeMarketingPublicSubmission');
    expect(submission).toContain('process.env.ERPX_NATIVE_MARKETING_PUBLIC_CONFIG !== undefined');
    expect(submission).not.toContain('MARKETING_RD_CAMPAIGN_EXISTS');
    expect(campaigns).not.toContain('changeMarketingCampaign');
    expect(campaigns).not.toContain('marketingCampaignCommand');
    expect(campaigns).not.toContain('nativeCreateCampaign');
    expect(campaigns).not.toContain('nativeCampaignCostLink');
    expect(campaigns).not.toContain('withMarketingPurchasedCommand');
    expect(campaigns).not.toContain('campaignExistsFrame');
    expect(campaigns).not.toContain("nativeMarketingPlan('campaign-exists')");
    expect(campaigns).not.toContain('MARKETING_RD_CAMPAIGN_EXISTS');
    expect(campaigns).not.toContain('campaign-existence');
    expect(campaigns).not.toContain('marketingCampaignExistsSql');
    // Retained reads keep the native owner statement, purchase gate and
    // permission/module boundaries; the owner read plan stays registered.
    expect(campaigns).toContain("nativeMarketingStatement('marketing_campaigns_read',{actor:a})");
    expect(campaigns).toContain('export async function marketingCampaigns');
    expect(campaigns).toContain('export async function marketingCostSources');
    expect(campaigns).toContain('requireMarketingPurchasedRead(db,a)');
    expect(campaigns).toContain("requirePermission(a,write?'records.write':'records.read')");
    expect(campaigns).toContain("hasModuleAccess(a.modules,'marketing')");
    expect(campaigns).toContain("requirePermission(a,'finance.read')");
    expect(transport).toContain("'campaign-exists'");
    expect(registry).toContain('pub const RD_CAMPAIGN_EXISTS');
    expect(registry).toContain('pub const CAMPAIGN_EXISTS_READ');
    expect(linkCost).toContain('campaign-exists assertion, the Finance guard port');
  });

  it('supplies only the enforced-mode binds for the CRM-owned analytics touch source', async () => {
    const source = await src('analytics-sources.ts');
    const crm = await readFile(new URL('../../../modules/crm/server/src/adapters/analytics.ts', import.meta.url), 'utf8');
    expect(source.match(/SELECT /g)).toBeNull();
    expect(source).not.toContain('marketingSelectHeadSql(');
    expect(source).not.toContain('marketingAnalyticsTouchSql');
    expect(source).toContain('export async function marketingAnalyticsSource');
    expect(source).toContain("kind:'campaign'|'candidate'|'touch'|'cost'");
    expect(source).toContain("commercePackageEnforcementMode()!=='enforced'");
    expect(source).toContain("{args:[] as unknown[]}");
    expect(source).toContain("...(kind==='touch'?[actor.assignmentId,actor.userId,actor.role]:[])");
    expect(crm).toContain("marketingAnalyticsSource(write,a,'touch')");
    expect(crm).toContain("'crm_rd_analytics_touches'");
    expect(crm).toContain("'crm_rd_analytics_touches_enforced'");
  });

  it('leaves the shared owner point head and the retained settlement/lock reads intact', async () => {
    await expect(src('owner-point-read-sql.ts')).rejects.toThrow();
    expect(await src('purchases.ts')).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    expect(await src('native-marketing-read.ts')).toContain("'campaign-exists'");
  });

  it('retirement:ts-statements stays strictly below BEFORE=14 at 12 after r57', async () => {
    expect(await ownerTokens()).toEqual({ spaced: 0, bare: 0 });
  });
});
