import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import ts from 'typescript';
import { crmMarketingCandidateSources } from '../../../modules/marketing/server/src/adapters/crm-purchase-sources';
import { marketingPurchaseRowsSql } from '../../../modules/marketing/server/src/adapters/marketing-purchase-rows-sql';
import { marketingSelectHeadSql } from '../../../modules/marketing/server/src/adapters/select-head-sql';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');

// Byte oracles frozen at HEAD 9e26b1a5f659765f1e822aad018b400d15b0cbfa (task
// start). The four witness-row projections and the source() read were rendered
// by the original template literals before r48 routed their heads through
// marketingSelectHeadSql.
const HEAD = '9e26b1a5f659765f1e822aad018b400d15b0cbfa';

const expectedRows = {
  asset:
    "SELECT asset.id,asset.company_id,NULL::text branch_id,NULL::text department_id,(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at') witness FROM marketing_assets asset",
  candidate: `SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (${crmMarketingCandidateSources}) candidate`,
  campaign:
    'SELECT campaign.id,campaign.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(campaign) witness FROM marketing_campaigns campaign',
  'campaign-cost':
    'SELECT cost.id,cost.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(cost) witness FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id',
} as const;

/** AST evidence: count SELECT tokens only inside string/template text nodes. */
function selectTokens(text: string): number {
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
async function ownerSelectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts')) total += selectTokens(await readFile(path, 'utf8'));
    }
  };
  await walk(resolve('modules/marketing/server/src'));
  return total;
}

/** Locate source() and read its native owner-read call argument. */
function sourceCall(text: string): string {
  const sf = ts.createSourceFile('purchases.ts', text, ts.ScriptTarget.Latest, true);
  let fn: ts.FunctionDeclaration | undefined;
  const findFn = (node: ts.Node): void => {
    if (ts.isFunctionDeclaration(node) && node.name?.getText(sf) === 'source') fn = node;
    else ts.forEachChild(node, findFn);
  };
  findFn(sf);
  if (!fn) throw new Error('source() not found');
  let out: string | undefined;
  const visit = (node: ts.Node): void => {
    if (ts.isCallExpression(node) && node.expression.getText(sf) === 'nativeMarketingReadFirst')
      out = node.arguments.map((argument) => argument.getText(sf)).join(',');
    ts.forEachChild(node, visit);
  };
  visit(fn);
  if (!out) throw new Error('nativeMarketingReadFirst() inside source() not found');
  return out;
}

describe('marketing read-tail r48 dedupe', () => {
  it(`renders all four purchase witness projections byte-identically from ${HEAD}`, () => {
    for (const [variant, sql] of Object.entries(expectedRows))
      expect(marketingPurchaseRowsSql(variant as keyof typeof expectedRows)).toBe(sql);
    expect(expectedRows.candidate).toContain(crmMarketingCandidateSources);
  });

  it('plans source() through the four closed owner kinds and keeps the six binds', async () => {
    const text = await src('purchases.ts');
    const call = sourceCall(text);
    expect(call).toContain('sourceKinds[target.kind]');
    expect(call).toContain('{recordId:target.id,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId}');
    expect(text).toContain("asset:'marketing-purchase-source-asset'");
    expect(text).toContain("candidate:'marketing-purchase-source-candidate'");
    expect(text).toContain("campaign:'marketing-purchase-source-campaign'");
    expect(text).toContain("\"campaign-cost\":'marketing-purchase-source-campaign-cost'");
    const rust = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain('(?::text IS NULL OR branch_id IS NULL OR branch_id=?)');
    expect(rust).toContain('(?::text IS NULL OR department_id IS NULL OR department_id=?)');
  });

  it('keeps one terminal token in the shared renderer and none in the folded projection head', async () => {
    const helper = await src('select-head-sql.ts');
    expect(helper).toContain('export const marketingSelectHeadSql');
    expect(helper).toContain("from './marketing-select-head.json' with {type:'json'}");
    expect(selectTokens(helper)).toBe(0);

    const rows = await src('marketing-purchase-rows-sql.ts');
    expect(rows).toContain('marketingSelectHeadSql(head, ` FROM ${spec.source}`)');
    expect(selectTokens(rows)).toBe(0);

    // r57 retired the last purchases.ts token (the command-receipts guard) to
    // the native owner read port; the caller owns no SQL literal now.
    const purchases = await src('purchases.ts');
    expect(purchases).not.toContain("marketingSelectHeadSql('id,company_id,branch_id,department_id,witness::text witness'");
    expect(purchases).toContain("'marketing-purchase-source-asset'");
    expect(selectTokens(purchases)).toBe(0);
  });

  it('leaves the protected r38/r40/r45/r46/r47 heads and tails untouched', async () => {
    expect((await src('owner-point-read-sql.ts')).match(/SELECT /g) ?? []).toHaveLength(0);
    expect((await src('owner-projection-source.ts')).match(/SELECT /g) ?? []).toHaveLength(0);
    expect(await src('owner-projection-source.ts')).toContain('marketingSelectHeadSql(');
    expect(await src('read-tail-sql.ts')).toContain("marketingSelectHeadSql('*', ` FROM ${table}${tail}`)");
    expect((await src('read-tail-sql.ts')).match(/SELECT/g) ?? []).toHaveLength(0);

    expect(await src('purchases.ts')).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(await src('record-purchases.ts')).toContain("'marketing-source-exists'");
    expect(await src('record-purchases.ts')).not.toContain('`SELECT 1 FROM (${nativeIds}) actual WHERE id=?`');
    expect(await src('package-obligations.ts')).toContain('marketingPointExistsSql(');
    expect(await src('native-marketing-read.ts')).toContain('export');
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    expect(await src('public-submission.ts')).toContain('submitNativeMarketingPublicSubmission');
    expect(await src('marketing-company-list-sql.ts')).toContain('ORDER BY updated_at DESC');
    expect(await src('marketing-local-point-read-sql.ts')).toContain('FOR UPDATE');
  });

  it('pins the owner SELECT KPI to 1 (lane 40 retired 3) (BEFORE=29)', async () => {
    expect(await ownerSelectTokens()).toBe(0);
    expect(await ownerSelectTokens()).toBeLessThan(29);
  });
});
