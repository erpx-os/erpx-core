import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// The retired owner-local campaign list built its own SELECT. The adapter now
// sends only the owner-authored statement kind and positional values; assert
// the exact native transport call and that the caller's SQL database is never
// asked to prepare the removed query.
const native = vi.hoisted(() => {
  const statement = {
    bind: vi.fn(),
    all: vi.fn(),
    first: vi.fn(),
    run: vi.fn(),
    raw: vi.fn(),
  };
  statement.bind.mockReturnValue(statement);
  statement.all.mockResolvedValue({
    results: [{ id: 'campaign-1', code: 'AUTUMN', name: 'Autumn', version: 1 }],
    success: true,
    meta: { changes: 1, duration: 0 },
  });
  return { statement, statementFn: vi.fn(() => statement), bind: statement.bind, all: statement.all };
});

vi.mock('@erpx/marketing-ui/adapters/server/native-marketing-command', () => ({
  nativeMarketingStatement: native.statementFn,
}));
vi.mock('@erpx/marketing-server/adapters/purchases', () => ({
  requireMarketingPurchasedRead: vi.fn(async () => undefined),
  marketingFinanceHistory: vi.fn(async () => []),
}));
vi.mock('@erpx/identity-access-server/public/iam-permissions', () => ({
  requirePermission: vi.fn(),
}));
vi.mock('@erpx/platform-catalogue/module-access', () => ({ hasModuleAccess: vi.fn(() => true) }));
vi.mock('../../../platform/runtime/server/src/public/runtime', () => ({
  holdingResources: vi.fn(async () => ({ write: {} })),
}));

const { marketingCampaigns } = await import('@erpx/marketing-server/adapters/campaigns');

const actor = {
  userId: 'user', holdingId: 'h001', holdingSlug: 'acme', companyId: 'company',
  branchId: null, departmentId: null, assignmentId: 'assignment', role: 'owner',
  modules: ['marketing'], iam: { permissions: ['records.read'] },
};

describe('Marketing owner-local campaign read tail', () => {
  it('reads the workspace campaign list through the native owner statement', async () => {
    native.statementFn.mockClear();
    native.bind.mockClear();
    native.all.mockClear();

    const rows = await marketingCampaigns(actor as never);

    expect(rows).toEqual([{ id: 'campaign-1', code: 'AUTUMN', name: 'Autumn', version: 1 }]);
    expect(native.statementFn).toHaveBeenCalledWith('marketing_campaigns_read', { actor });
    expect(native.bind).toHaveBeenCalledWith('company');
    expect(native.all).toHaveBeenCalledTimes(1);
  });

  it('keeps one fixed owner projection for the campaign and campaign-cost reads', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    const hospitality = await readFile(new URL('hospitality-owner-projection-sources.ts', base), 'utf8');
    const lastAudit = await readFile(new URL('last-audit-owner-projection-sources.ts', base), 'utf8');
    const head = await readFile(new URL('owner-projection-source.ts', base), 'utf8');
    await expect(readFile(new URL('commercial-owner-projection-sources.ts', base), 'utf8')).rejects.toThrow(); // lane 210 retired

    // r40 renders all four quoted projections from one closed column-list/table
    // head; the byte oracles are frozen in read-tail-r40-dedupe.test.ts.
    expect(head.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(head).toContain('marketingSelectHeadSql(');
    for (const source of [hospitality, lastAudit]) expect(source).not.toMatch(/SELECT /);
    expect(hospitality).toContain('marketingProjectionSourceSql(');
    expect(lastAudit).toContain('marketingProjectionSourceSql(');
  });

  it('keeps one fixed owner predicate for attachment owner version guards', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    const guard = await readFile(new URL('attachment-owner-version-guard.ts', base), 'utf8');
    const service = await readFile(new URL('attachments-service-facts.ts', base), 'utf8');
    const operational = await readFile(new URL('attachments-operational-facts.ts', base), 'utf8');

    const predicate = 'EXISTS(SELECT 1 FROM ${source} WHERE ${tail})';
    // The shared point-existence head owns the single guard token; the fixed
    // attachment version conditions now plan on the native owner guard port.
    expect(guard.match(/SELECT/g)).toBeNull();
    expect(guard).not.toContain('attachmentOwnerVersionGuardSql');
    expect(guard).toContain('export const marketingSourceRowGuardSql');
    expect(guard).toContain('fill(contract.sourceRowGuardFrame, {guard: marketingPointExistsSql(source, tail)})');
    expect(guard).not.toContain(predicate);
    expect(guard).toContain('marketingSourceRowGuardSql');

    for (const consumer of [service, operational]) {
      expect(consumer).toContain('nativeMarketingGuard');
      expect(consumer).not.toContain('EXISTS(SELECT 1 FROM ${');
    }
    expect(service).toContain('"marketing_guard_attachment_campaign_version"');
    expect(operational).toContain('"marketing_guard_attachment_asset_version"');
  });

  it('keeps the public-submission receipt witness on the native owner port with no TS consumer', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    const sources = await readFile(new URL('crm-purchase-sources.ts', base), 'utf8');
    const purchases = await readFile(new URL('purchases.ts', base), 'utf8');
    const form = await readFile(new URL('public-form.ts', base), 'utf8');
    const transport = await readFile(new URL('native-marketing-read.ts', base), 'utf8');
    const registry = await readFile(new URL('../public/native_read.rs', base), 'utf8');

    const witness = 'SELECT 1 FROM marketing_public_receipts receipt JOIN (${crmMarketingCandidateSources}) candidate ON candidate.id=receipt.candidate_id WHERE receipt.key=? AND candidate.company_id=? AND candidate.form_id=? AND candidate.form_version=?';
    // r44: the witness now renders from the shared point-existence head.
    expect(sources).not.toContain(witness);
    expect(sources).not.toMatch(/SELECT 1 FROM marketing_public_receipts receipt/);
    expect(sources).not.toContain('publicSubmissionReceiptWitness');

    for (const consumer of [purchases, form]) {
      expect(consumer).not.toContain('database.prepare(publicSubmissionReceiptWitness)');
      expect(consumer).not.toContain('database.prepare(`SELECT 1 FROM marketing_public_receipts receipt');
      expect(consumer).not.toContain('marketing-public-submission-receipt-witness');
    }
    // W161 deleted the public-form load branch that read the witness to
    // pick purpose 'history'; it now always checks 'new-work' and no
    // longer imports the read helper. The purchase path guards replay on
    // command-receipt-prior, never on this witness.
    expect(form).not.toContain('nativeMarketingReadFirst');
    expect(form).toContain("purpose:'new-work'");
    expect(form).not.toContain('purpose:retained');
    expect(purchases).not.toContain('MARKETING_RD_PUBLIC_SUBMISSION_RECEIPT_WITNESS');
    expect(purchases).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(purchases).not.toContain('withMarketingPublicSubmission');
    // The native-owned plan and its TS transport kind stay registered
    // even though no TS consumer calls them now.
    expect(transport).toContain("'marketing-public-submission-receipt-witness'");
    expect(registry).toContain('pub const RD_PUBLIC_SUBMISSION_RECEIPT_WITNESS');
    expect(registry).toContain('pub const PUBLIC_SUBMISSION_RECEIPT_WITNESS_READ');
    expect(registry).toContain('PLAN_PUBLIC_SUBMISSION_RECEIPT_WITNESS');
  });

  it('routes attachment source-witness and image reads through the native owner port', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    await expect(readFile(new URL('attachment-source-witness.ts', base), 'utf8')).rejects.toThrow();
    const purchases = await readFile(new URL('attachment-purchases.ts', base), 'utf8');
    const read = await readFile(new URL('attachment-read.ts', base), 'utf8');

    for (const consumer of [purchases, read]) {
      expect(consumer).not.toContain('FROM ${table} source WHERE source.id=?');
      expect(consumer).toContain('nativeMarketingReadFirst');
    }
    expect(purchases).toContain("'marketing-attachment-source-asset'");
    expect(purchases).toContain("'marketing-attachment-source-campaign'");
    expect(purchases).toContain('fill(contract.nativePlanJsonbWitnessFrame,{plan:source.sql})');
    expect(purchases).not.toContain('(${source.sql})::jsonb=?::jsonb');
    expect(read).toContain("'marketing-attachment-image-asset'");
    expect(read).toContain("'marketing-attachment-image-campaign'");
  });

  it('routes public-form content reads through the native guard and lane-40 owner', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    const form = await readFile(new URL('public-form.ts', base), 'utf8');

    // The presentation assertion now plans the exact content condition on the
    // owner guard port; the content reader is a closed native lane-40 read.
    expect(form).toContain("'marketing_guard_form_content_exists'");
    expect(form).toContain('readMarketingLane40ForCompany(LANE40_FORM_CONTENT_ROW,companyId,');
    expect(form).not.toContain('marketingFormContentSql');
    expect(form).not.toContain("SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content'");
  });

  it('routes campaign existence reads through the native owner read port', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    await expect(readFile(new URL('campaign-existence.ts', base), 'utf8')).rejects.toThrow();
    await expect(readFile(new URL('public-submission.ts', base), 'utf8')).rejects.toThrow(); // lane 210 retired
    await expect(readFile(new URL('../public/marketing-campaigns.ts', base), 'utf8')).rejects.toThrow();
    const campaigns = await readFile(new URL('campaigns.ts', base), 'utf8');
    const application = await readFile(new URL('../application/campaigns.ts', base), 'utf8');
    const domain = await readFile(new URL('../domain/campaigns.ts', base), 'utf8');
    const transport = await readFile(new URL('native-marketing-read.ts', base), 'utf8');
    const registry = await readFile(new URL('../public/native_read.rs', base), 'utf8');
    const linkCost = await readFile(new URL('link_cost.rs', base), 'utf8');

    const predicate = 'SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=?';
    // The legacy campaign command (changeMarketingCampaign create/link-cost
    // replay+commit) retired from TS, so its campaign-exists consumer in
    // this adapter is gone. The native link-cost path asserts existence on
    // its own connection; the owner read plan and transport kind stay registered.
    for (const consumer of [campaigns, application, domain]) {
      expect(consumer).not.toContain('marketingCampaignCommand');
    }
    expect(campaigns).not.toContain('changeMarketingCampaign');
    expect(campaigns).not.toContain('nativeCreateCampaign');
    expect(campaigns).not.toContain('nativeCampaignCostLink');
    expect(campaigns).not.toContain('withMarketingPurchasedCommand');
    expect(campaigns).not.toContain('campaignExistsFrame');
    expect(campaigns).not.toContain("nativeMarketingPlan('campaign-exists')");
    expect(campaigns).not.toContain('[i.campaignId,a.companyId]');
    expect(campaigns).not.toContain('campaign-existence');
    expect(campaigns).not.toContain('campaign-exists');
    expect(campaigns).not.toContain(predicate);
    expect(application).not.toContain('MarketingCampaignMutation');
    // Retained reads keep their native owner statement and exported surface.
    expect(campaigns).toContain("nativeMarketingStatement('marketing_campaigns_read',{actor:a})");
    expect(campaigns).toContain('export async function marketingCampaigns');
    expect(campaigns).toContain('export async function marketingCostSources');
    expect(domain).toContain('export type MarketingCostSource');
    expect(transport).toContain("'campaign-exists'");
    expect(registry).toContain('pub const RD_CAMPAIGN_EXISTS');
    expect(registry).toContain('pub const CAMPAIGN_EXISTS_READ');
    expect(linkCost).toContain('campaign-exists assertion, the Finance guard port');
  });

  it('routes executive evidence row reads through the native owner port', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    const evidence = await readFile(new URL('executive-evidence-sources.ts', base), 'utf8');
    const workspace = await readFile(new URL('marketing.ts', base), 'utf8');

    const candidatePredicate = 'SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name';
    const eventPredicate = 'SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name';
    // Both evidence-row consumers retired to the native owner port (r42/r47
    // folded tails, then the search/workspace cutover), so the shared TS row
    // builder lost its last consumer and was deleted; the native registry
    // owns the candidate/event projections.
    await expect(readFile(new URL('executive-evidence-rows.ts', base), 'utf8')).rejects.toThrow();

    for (const consumer of [evidence, workspace]) {
      expect(consumer).not.toContain(candidatePredicate);
      expect(consumer).not.toContain(eventPredicate);
    }
    expect(evidence).not.toContain('executive-evidence-rows');
    expect(evidence).not.toContain('marketingEvidenceCandidateRows');
    expect(evidence).not.toContain('marketingEvidenceEventRows');
    expect(evidence).toContain("'marketing-evidence-search-candidate-open-default'");
    expect(evidence).toContain("'marketing-evidence-search-event-enforced-query-cursor'");
    expect(workspace).not.toContain("marketingEvidenceCandidateRows('marketing_lead_candidates')");
    expect(workspace).not.toContain("marketingEvidenceEventRows('marketing_lead_candidates')");
    expect(workspace).toContain("'marketing-evidence-candidate'");
    expect(workspace).toContain("'marketing-evidence-event'");
  });

  it('routes workspace candidate row reads through the native lane-40 owner', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    const workspace = await readFile(new URL('marketing.ts', base), 'utf8');
    const client = await readFile(new URL('native-lane-40/client.ts', base), 'utf8');

    // Lane 40 deleted the TS candidate projection: the axum owner now owns
    // the query and the form-name calculation, and the bridge owns no SQL.
    await expect(readFile(new URL('candidate-form-rows.ts', base), 'utf8')).rejects.toThrow();
    expect(workspace).not.toContain('marketingCandidateFormRows');
    expect(workspace).toContain('LANE40_CANDIDATE_LIST');
    expect(workspace).toContain('LANE40_CANDIDATE_DETAIL');
    expect(client).toContain("MARKETING_LANE40_READ_UNAVAILABLE");
    expect(client).not.toMatch(/SELECT /);
  });

  it('keeps one fixed owner projection for campaign-cost analytics rows', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    // Lane 210: the cost-rows wrapper and NULL-scope head retired to the
    // native owner kinds; analytics composes no projection any more.
    await expect(readFile(new URL('analytics-cost-rows.ts', base), 'utf8')).rejects.toThrow();
    await expect(readFile(new URL('analytics-null-scope-rows.ts', base), 'utf8')).rejects.toThrow();
    const analytics = await readFile(new URL('analytics-sources.ts', base), 'utf8');
    expect(analytics).not.toContain('SELECT cost.*,NULL::text branch_id,NULL::text department_id FROM marketing_campaign_costs');
    expect(analytics).not.toContain('marketingAnalyticsCostRows');
  });

  it('keeps one fixed owner guard for attachment reviewer checks', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    // Lane 210: the TS reviewer-guard and actor-scope heads are retired;
    // the Rust guard registry owns the reviewer condition.
    await expect(readFile(new URL('attachment-reviewer-guard.ts', base), 'utf8')).rejects.toThrow();
    await expect(readFile(new URL('marketing-actor-scope-sql.ts', base), 'utf8')).rejects.toThrow();
    await expect(readFile(new URL('marketing-actor-scope-guard.ts', base), 'utf8')).rejects.toThrow();
    const registry = await readFile(new URL('native_guard.rs', base), 'utf8');
    expect(registry).toContain('marketing_file_review');

    const purchases = await readFile(new URL('attachment-purchases.ts', base), 'utf8');
    expect(purchases).not.toContain('attachmentReviewerGuardSql');
    expect(purchases).not.toContain('assignmentReadSql("marketing_file_review"');
    expect(purchases).toContain("'marketing-attachment-reviewer'");
    expect(purchases).toContain("'marketing_guard_attachment_reviewer'");
    expect(purchases).toContain("'marketing_guard_file_authority'");
  });

  it('keeps one fixed owner predicate for record-scope authority witnesses', async () => {
    const { readFile } = await import('node:fs/promises');
    const base = new URL('../../../modules/marketing/server/src/adapters/', import.meta.url);
    const helper = await readFile(new URL('record-scope-authority.ts', base), 'utf8');
    const recordPurchases = await readFile(new URL('record-purchases.ts', base), 'utf8');
    const analytics = await readFile(new URL('analytics-sources.ts', base), 'utf8');

    const predicate = "EXISTS(SELECT 1 FROM (SELECT ${source}.company_id,COALESCE(${source}.branch_id,?::text) branch_id,COALESCE(${source}.department_id,?::text) department_id) ${authority} WHERE ${assignmentReadSql(authority,'records.read')})";
    // The canonical helper owned both read tokens; its comment must not smuggle
    // another token into the retirement KPI.
    // r44: the outer EXISTS head renders from the shared source-row guard;
    // r49 routes the remaining scope tuple through the shared head renderer.
    expect(helper.match(/SELECT/g) ?? []).toHaveLength(0);
    expect(helper).toContain('export const marketingRecordScopeAuthoritySql');
    expect(helper).not.toContain(predicate);
    expect(helper).toContain('marketingSourceRowGuardSql(');

    // Analytics retired to CRM native kinds; record-purchases (held) composes.
    expect(recordPurchases).toContain('marketingRecordScopeAuthoritySql(');
    expect(recordPurchases).not.toContain('FROM (SELECT marketing_');
    expect(analytics).not.toContain('marketingRecordScopeAuthoritySql(');
    expect(analytics).not.toContain('FROM (SELECT marketing_');
    // Distinct source/authority aliases and bind order are preserved verbatim.
    expect(recordPurchases).toContain("marketingRecordScopeAuthoritySql('marketing_source','marketing_authority')");
  });
});
