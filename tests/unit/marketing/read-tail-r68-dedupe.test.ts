import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');

describe('marketing read-tail r68 fixed SELECT/guard/lock retirement', () => {
  it('plans every fixed lock on the closed native lock port', async () => {
    const locks: Record<string, string> = {
      'attachment-read.ts': "'marketing-lock-attachment-read'",
      'package-obligations.ts': "'marketing-lock-package-obligation'",
      'public-form-read.ts': "'marketing-lock-public-form-read'",
      'purchases.ts': "'marketing-lock-purchase'",
      'public-form.ts': "'marketing-lock-form-content'",
      'crm-purchase-sources.ts': "'marketing-lock-crm-purchase-source-read'",
    };
    for (const [name, kind] of Object.entries(locks)) {
      const source = await src(name);
      expect(source, name).toContain(`nativeMarketingLock(${kind}`);
      expect(source, name).not.toMatch(/LOCK TABLE|FOR SHARE/);
    }
    // The versioned form lock moved inside the native submission transaction.
    const submission = await src('public-submission.ts');
    expect(submission).toContain('submitNativeMarketingPublicSubmission');
    expect(submission).not.toContain('nativeMarketingLock(');
  });

  it('registers the retired read, guard and lock bytes on the Rust registry', async () => {
    const rust = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    for (const kind of [
      'marketing-branches',
      'marketing-purchase-source-asset',
      'marketing-purchase-source-candidate',
      'marketing-purchase-source-campaign',
      'marketing-purchase-source-campaign-cost',
      'marketing-record-point',
      'marketing-attachment-reviewer',
      'marketing-metric-scope',
      'marketing-scope-records-read',
      'marketing-scope-records-write',
      'marketing-scope-finance-read',
      'marketing-scope-handoff-commerce-read',
      'marketing-scope-handoff-commerce-sales',
      'marketing-lock-attachment-read',
      'marketing-lock-package-obligation',
      'marketing-lock-public-form-read',
      'marketing-lock-purchase',
      'marketing-lock-form-content',
      'marketing-lock-form-versioned',
      'marketing-lock-crm-purchase-source-read',
    ])
      expect(rust, kind).toContain(`"${kind}"`);
    for (const sql of [
      'LOCK TABLE marketing_assets,marketing_campaigns IN SHARE ROW EXCLUSIVE MODE',
      'LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaigns,marketing_campaign_costs,marketing_touches,marketing_public_receipts,marketing_public_limits,command_receipts IN SHARE MODE',
      'LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_public_receipts IN SHARE MODE',
      'LOCK TABLE marketing_campaign_costs,marketing_public_limits,marketing_public_receipts IN SHARE ROW EXCLUSIVE MODE',
      'SELECT id FROM marketing_assets WHERE id=? AND company_id=? FOR SHARE',
      "SELECT id FROM marketing_assets WHERE id=? AND company_id=? AND version=? AND status='active' FOR SHARE",
      'LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaigns,marketing_touches IN SHARE ROW EXCLUSIVE MODE',
    ])
      expect(rust).toContain(sql);

    const transport = await src('native-marketing-read.ts');
    for (const kind of [
      "'marketing-lock-attachment-read'",
      "'marketing-lock-package-obligation'",
      "'marketing-lock-public-form-read'",
      "'marketing-lock-purchase'",
      "'marketing-lock-form-content'",
      "'marketing-lock-crm-purchase-source-read'",
      "'marketing-branches'",
      "'marketing-purchase-source-asset'",
      "'marketing-purchase-source-candidate'",
      "'marketing-purchase-source-campaign'",
      "'marketing-purchase-source-campaign-cost'",
      "'marketing-record-point'",
      "'marketing-attachment-reviewer'",
      "'marketing-metric-scope'",
    ])
      expect(transport, kind).toContain(kind);
    expect(transport).not.toContain('MARKETING_LK_FORM_VERSIONED');
    expect(transport).toContain('export async function nativeMarketingLock(');
  });

  it('retires the last residual dynamic site to the native executive-metric registry (misc12 exec)', async () => {
    const executiveMetric = await src('executive-metric-projections.ts');
    expect(executiveMetric).not.toContain('sourceDb.prepare(sql)');
    expect(executiveMetric).toContain("'marketing-exec-metric-candidate-open-status'");
    expect(executiveMetric).toContain("'marketing-exec-metric-engagement-enforced-month'");
    expect(executiveMetric).toContain('nativeMarketingPlan(kind, scope)');
    expect(executiveMetric).toContain('fromMs: Date.parse(f.from)');

    // The executive evidence search reader left this family: both sites plan
    // the sixteen fixed native search variants (metric x purchased mode x
    // query x cursor) on the owner port instead of rendering row builders.
    const evidenceSearch = await src('executive-evidence-sources.ts');
    expect(evidenceSearch).not.toContain('marketingEvidenceCandidateRows');
    expect(evidenceSearch).not.toContain('marketingEvidenceEventRows');
    expect(evidenceSearch).toContain("'marketing-evidence-search-candidate-open-default'");
    expect(evidenceSearch).toContain("'marketing-evidence-search-event-enforced-query-cursor'");
    expect(evidenceSearch).toContain('nativeMarketingReadAll');

    // The three workspace sites in marketing.ts left this family: the pending
    // work list plans the disabled/purchased native variants by enforcement
    // mode, and both evidence reads plan their fixed native statements.
    const workspace = await src('marketing.ts');
    expect(workspace).toContain("'marketing-work-pending'");
    expect(workspace).toContain("'marketing-work-pending-purchased'");
    expect(workspace).toContain("'marketing-evidence-candidate'");
    expect(workspace).toContain("'marketing-evidence-event'");
    expect(workspace).not.toContain("marketingCompanyListSql('marketing_lead_candidates'");
    expect(workspace).not.toContain("marketingEvidenceCandidateRows('marketing_lead_candidates')");
    expect(workspace).not.toContain("marketingEvidenceEventRows('marketing_lead_candidates')");

    // The marketing_asset operational version step left this family: the caller
    // returns the deferred native statement descriptor for the exact
    // owner-registered CAS update instead of interpolating a table name.
    const operational = await src('attachments-operational-facts.ts');
    expect(operational).toContain('"marketing_attachment_asset_version_step"');
    expect(operational).toContain('nativeMarketingStatement(db, "marketing_attachment_asset_version_step", [now, targetId, expectedVersion])');
    expect(operational).not.toContain('UPDATE ${table} SET version=version+1');
    const statementRegistry = await readFile(
      new URL('../../../modules/marketing/server/src/adapters/native_guard.rs', import.meta.url),
      'utf8',
    );
    expect(statementRegistry).toContain('"marketing_attachment_asset_version_step"');
    expect(statementRegistry).toContain(
      'UPDATE marketing_assets SET version=version+1,updated_at=? WHERE id=? AND version=?',
    );
    expect(await src('native-marketing-read.ts')).toContain('export function nativeMarketingStatement(');

    // The marketing_campaign service version step left this family: the caller
    // returns the deferred native statement descriptor for the exact
    // owner-registered CAS update (no updated_at bind; `now` stays unbound).
    const service = await src('attachments-service-facts.ts');
    expect(service).toContain('"marketing_attachment_campaign_version_step"');
    expect(service).toContain('nativeMarketingStatement(db, "marketing_attachment_campaign_version_step", [targetId, expectedVersion])');
    expect(service).not.toContain('UPDATE ${descriptor.table} SET version=version+1');
    expect(statementRegistry).toContain('"marketing_attachment_campaign_version_step"');
    expect(statementRegistry).toContain(
      'UPDATE marketing_campaigns SET version=version+1 WHERE id=? AND version=?',
    );

    // The retired workforce-actor-scope point-existence site left this family:
    // the private attachment reader now plans the witness on the identity owner
    // port and the image snapshot plus table lock on the Marketing native ports.
    const attachment = await src('attachment-read.ts');
    expect(attachment).not.toContain('marketingPointExistsSql(');
    expect(attachment).not.toContain('marketingActorScopeSql');
    expect(attachment).toContain('(await identityAccessWorkforceActorScope(database,actor)).first()');
    expect(attachment).toContain('nativeMarketingReadFirst<{image:string}>(target===');
    expect(attachment).toContain("nativeMarketingLock('marketing-lock-attachment-read',{},database)");
  });
});
