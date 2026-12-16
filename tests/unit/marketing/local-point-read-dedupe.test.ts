import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);

describe('marketing owner-local point read dedupe', () => {
  it('emits byte-identical SQL for the asset, candidate/lock and history variants', async () => {
    // Lane 210: the TS local point-read head is retired; consumers plan
    // native owner reads instead.
    await expect(readFile(adapter('marketing-local-point-read-sql.ts'), 'utf8')).rejects.toThrow();
    const repo = await readFile(adapter('marketing.ts'), 'utf8');
    expect(repo).toContain("'marketing-asset-point'");
    expect(repo).toContain("'marketing-candidate-point'");
  });

  it('keeps one query literal per helper and no inline point-read literals in consumers', async () => {
    await expect(readFile(adapter('marketing-local-point-read-sql.ts'), 'utf8')).rejects.toThrow();
    const repo = await readFile(adapter('marketing.ts'), 'utf8');
    const operational = await readFile(adapter('attachments-operational-facts.ts'), 'utf8');
    const policy = await readFile(adapter('attachments-policy-facts.ts'), 'utf8');

    // r45 moved the local helper's query token into the shared read-tail head;
    // the attachment fact reads now plan fixed owner statements instead.
    const head = await readFile(adapter('read-tail-sql.ts'), 'utf8');
    expect(head.match(/SELECT/g) ?? []).toHaveLength(0);

    expect(repo).not.toContain('FROM marketing_assets WHERE id=? AND company_id=?"');
    expect(repo).not.toContain('`SELECT * FROM marketing_lead_candidates WHERE id=?');
    expect(repo).not.toContain('"SELECT * FROM marketing_engagement_events WHERE candidate_id=?');
    expect(repo).not.toContain("marketingLocalPointReadSql('asset')");
    expect(repo).toContain("nativeMarketingReadFirst<Row>('marketing-asset-point'");
    expect(repo).toContain("'marketing-candidate-point'");
    expect(repo).not.toContain("marketingLocalPointReadSql('candidate'");
    expect(repo).toContain('LANE40_CANDIDATE_HISTORY');

    expect(operational).toContain('"marketing-attachment-fact-asset"');
    expect(operational).not.toContain('NULL::text branch_id,NULL::text department_id,version,kind FROM marketing_assets');
    expect(policy).toContain('"marketing-attachment-fact-campaign"');
    expect(policy).not.toContain('SELECT company_id,version FROM marketing_campaigns');
  });

  it('preserves the bind order of every point read', async () => {
    const repo = await readFile(adapter('marketing.ts'), 'utf8');
    const operational = await readFile(adapter('attachments-operational-facts.ts'), 'utf8');
    const policy = await readFile(adapter('attachments-policy-facts.ts'), 'utf8');
    expect(repo).toContain("nativeMarketingReadFirst<Row>('marketing-asset-point',{assetId:id,companyId:a.companyId},write)");
    expect(repo).toContain('executeNativeFirst<Row>(write,{sql:`${plan.sql}${contract.candidatePointLockTail}`,values:plan.values})');
    expect(repo).toContain('readMarketingLane40(LANE40_CANDIDATE_HISTORY, a, {recordId: id})');
    expect(operational).toContain('nativeMarketingReadFirst<TargetRow & { kind: string }>("marketing-attachment-fact-asset",{recordId:facts.targetId,companyId:facts.companyId},db)');
    expect(policy).toContain('nativeMarketingReadFirst<{ company_id: string; version: number; }>("marketing-attachment-fact-campaign",{recordId:facts.targetId,companyId:facts.companyId},db)');
  });
});
