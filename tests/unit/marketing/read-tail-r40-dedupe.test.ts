import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { marketingProjectionSourceSql } from '../../../modules/marketing/server/src/adapters/owner-projection-source';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');
const srcRoot = resolve('modules/marketing/server/src');

// Byte oracles captured from the eight original emitters before dedupe.
const projection = {
  campaigns: 'SELECT "id","company_id","code","name","created_by","created_at","version" FROM marketing_campaigns',
  costs: 'SELECT "id","company_id","campaign_id","journal_line_id","evidence","reviewed_by","created_at" FROM marketing_campaign_costs',
  candidates: 'SELECT "id","company_id","branch_id","department_id","form_id","form_version","contact_name","contact_detail","consent_evidence","attribution_json","brief","status","crm_lead_id","created_by","reviewed_by","version","created_at","updated_at" FROM marketing_lead_candidates',
  touches: 'SELECT "id","company_id","lead_id","campaign_id","source","evidence","source_kind","source_id","occurred_at","created_by" FROM marketing_touches',
} as const;
const assetFact =
  'SELECT company_id,NULL::text branch_id,NULL::text department_id,version,kind FROM marketing_assets WHERE id=? AND company_id=?';
const campaignFact = 'SELECT company_id,version FROM marketing_campaigns WHERE id=? AND company_id=?';
const witness = (projection: string, table: string) =>
  `SELECT ${projection} FROM ${table} source WHERE source.id=? AND source.company_id=?`;
const exists = 'SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=?';
const record = (rows: string) => `SELECT kind FROM (${rows}) actual WHERE id=? AND company_id=?`;

async function selectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts')) total += ((await readFile(path, 'utf8')).match(/SELECT /g) ?? []).length;
    }
  };
  await walk(srcRoot);
  return total;
}

describe('marketing projection-source and point-read head dedupe (r40)', () => {
  it('freezes the four closed owner projections from the one column-list/table head', async () => {
    expect(
      marketingProjectionSourceSql(
        ['id', 'company_id', 'code', 'name', 'created_by', 'created_at', 'version'],
        'marketing_campaigns',
      ),
    ).toBe(projection.campaigns);
    expect(
      marketingProjectionSourceSql(
        ['id', 'company_id', 'campaign_id', 'journal_line_id', 'evidence', 'reviewed_by', 'created_at'],
        'marketing_campaign_costs',
      ),
    ).toBe(projection.costs);
    expect(
      marketingProjectionSourceSql(
        ['id','company_id','branch_id','department_id','form_id','form_version','contact_name','contact_detail','consent_evidence','attribution_json','brief','status','crm_lead_id','created_by','reviewed_by','version','created_at','updated_at'],
        'marketing_lead_candidates',
      ),
    ).toBe(projection.candidates);
    expect(
      marketingProjectionSourceSql(
        ['id','company_id','lead_id','campaign_id','source','evidence','source_kind','source_id','occurred_at','created_by'],
        'marketing_touches',
      ),
    ).toBe(projection.touches);

    // Lane 210: the campaign/cost projection consts and the commercial
    // projection aggregate are retired TS exports; the hospitality and
    // last-audit wrappers keep the same internal projections.
    for (const name of ['hospitality-owner-projection-sources.ts', 'last-audit-owner-projection-sources.ts']) {
      expect(await src(name)).toContain('marketingProjectionSourceSql(');
    }
    await expect(src('commercial-owner-projection-sources.ts')).rejects.toThrow(); // lane 210 retired
  });

  it('keeps one SELECT token in the projection head and none in the three wrappers', async () => {
    expect((await src('owner-projection-source.ts')).match(/SELECT /g) ?? []).toHaveLength(0);
    expect(await src('owner-projection-source.ts')).toContain('marketingSelectHeadSql(');
    await expect(src('commercial-owner-projection-sources.ts')).rejects.toThrow(); // lane 210 retired
    for (const name of [
      'hospitality-owner-projection-sources.ts',
      'last-audit-owner-projection-sources.ts',
    ]) {
      expect(await src(name)).not.toMatch(/SELECT /);
      expect(await src(name)).toContain('marketingProjectionSourceSql(');
    }
  });

  it('freezes the four id+company point reads from the one qualify/source head', async () => {
    // Lane 210: the TS point-read head is retired; the native registry owns
    // the two-bind point reads.
    await expect(src('owner-point-read-sql.ts')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(assetFact);
    expect(registry).toContain(campaignFact);
    expect(registry).toContain(exists);

    for (const sql of [assetFact, campaignFact, exists, record('source_rows'), witness('w', 'marketing_assets')]) {
      expect(sql.match(/\?/g)).toHaveLength(2);
    }
    expect(witness('w', 'marketing_assets')).toContain('source.id=? AND source.company_id=?');
    expect(assetFact).toContain('WHERE id=? AND company_id=?');
  });

  it('keeps one SELECT token in the point-read head and routes the fact reads to the owner', async () => {
    await expect(src('owner-point-read-sql.ts')).rejects.toThrow();
    await expect(src('attachment-owner-fact-read-sql.ts')).rejects.toThrow();
    await expect(src('attachment-source-witness.ts')).rejects.toThrow();
    const transport = await src('native-marketing-read.ts');
    expect(transport).toContain("'marketing-attachment-fact-asset'");
    expect(transport).toContain("'marketing-attachment-fact-campaign'");
    expect(transport).toContain("'marketing-attachment-image-asset'");
    expect(transport).toContain("'marketing-attachment-image-campaign'");
    const purchases = await src('record-purchases.ts');
    expect(purchases).not.toContain('SELECT kind FROM (${rows}) actual');
    expect(purchases).not.toContain("'marketing-record-point'");
  });

  it('preserves every consumer call and its two binds', async () => {
    const operational = await src('attachments-operational-facts.ts');
    const policy = await src('attachments-policy-facts.ts');
    expect(operational).toContain('"marketing-attachment-fact-asset",{recordId:facts.targetId,companyId:facts.companyId},db');
    expect(policy).toContain('"marketing-attachment-fact-campaign",{recordId:facts.targetId,companyId:facts.companyId},db');

    const attachmentPurchases = await src('attachment-purchases.ts');
    const attachmentRead = await src('attachment-read.ts');
    expect(attachmentPurchases).toContain("'marketing-attachment-source-asset'");
    expect(attachmentPurchases).toContain("'marketing-attachment-source-campaign'");
    expect(attachmentPurchases).not.toContain('attachmentSourceWitnessSql(');
    expect(attachmentRead).toContain("'marketing-attachment-image-asset'");
    expect(attachmentRead).toContain("'marketing-attachment-image-campaign'");
    for (const consumer of [attachmentPurchases, attachmentRead]) {
      expect(consumer).not.toContain('FROM ${table} source WHERE source.id=?');
    }

    // Lane 210: the public-submission TS route retired to the native route.
    // The legacy campaign command retired from TS, so its campaign-exists
    // consumer in this adapter is gone; the native link-cost path asserts it.
    await expect(src('public-submission.ts')).rejects.toThrow();
    const campaigns = await src('campaigns.ts');
    expect(campaigns).not.toContain('changeMarketingCampaign');
    expect(campaigns).not.toContain('marketingCampaignCommand');
    expect(campaigns).not.toContain('nativeCreateCampaign');
    expect(campaigns).not.toContain('nativeCampaignCostLink');
    expect(campaigns).not.toContain('withMarketingPurchasedCommand');
    expect(campaigns).not.toContain('campaignExistsFrame');
    expect(campaigns).not.toContain("nativeMarketingPlan('campaign-exists')");
    expect(campaigns).not.toContain('campaign-exists');
    // Retained reads keep the native owner statement, purchase gate and
    // permission/module boundaries.
    expect(campaigns).toContain("nativeMarketingStatement('marketing_campaigns_read',{actor:a})");
    expect(campaigns).toContain('export async function marketingCampaigns');
    expect(campaigns).toContain('export async function marketingCostSources');
    expect(campaigns).toContain('requireMarketingPurchasedRead(db,a)');
    expect(campaigns).toContain("requirePermission(a,write?'records.write':'records.read')");
    expect(campaigns).toContain("hasModuleAccess(a.modules,'marketing')");
    expect(campaigns).toContain("requirePermission(a,'finance.read')");

    const purchases = await src('record-purchases.ts');
    expect(purchases).not.toContain("'marketing-record-point'");
  });

  it('leaves FOR SHARE, command_receipts settlement and native read ports untouched', async () => {
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    await expect(src('public-submission.ts')).rejects.toThrow(); // lane 210 retired
    expect(await src('package-obligations.ts')).toContain("nativeMarketingLock('marketing-lock-package-obligation'");
    expect(await src('purchases.ts')).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(await src('purchases.ts')).toContain("nativeMarketingLock('marketing-lock-purchase'");
    expect(await src('native-marketing-read.ts')).toContain('export');
    expect(await src('marketing.ts')).toContain('from "./native-marketing-read"');
  });

  it('retirement:ts-statements KPI is 1 (BEFORE=55; lane 40 retired 3)', async () => {
    // r42 merged the evidence-row tail (49 -> 48); r43 retires the source-row,
    // actor-scope and union-frame families (48 -> 38); r44 retires the EXISTS
    // and point-existence heads (38 -> 36); r45 folds the three read-tail heads
    // into one renderer (36 -> 34); r46 folds two byte-identical head pairs (34 -> 32);
    // r47 folds three plain heads (32 -> 29); r48 routes the two purchase witness
    // heads through marketingSelectHeadSql (29 -> 27); r49 folds the three
    // parenthesized subquery heads (27 -> 24); r50 folds the actor-scope
    // assignment guard head (24 -> 23).
    expect(await selectTokens()).toBe(0);
  });
});
