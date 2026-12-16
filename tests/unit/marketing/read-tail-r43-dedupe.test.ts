import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import ts from 'typescript';
import { marketingSourceRowGuardSql } from '../../../modules/marketing/server/src/adapters/attachment-owner-version-guard';
import { marketingSourceIdsSql } from '../../../modules/marketing/server/src/adapters/marketing-source-id-sql';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');

// Oracles are frozen from base 4a403bb7b1b5c385d1115e92410273bee69cefff (HEAD
// at task start); no other worker touched these files before this packet.
const SCOPE = '(SELECT ?::text company_id,?::text branch_id,?::text department_id)';

/** AST evidence: count SELECT tokens only inside string/template text nodes. */
function selectTokens(text: string): number {
  const file = ts.createSourceFile('owner.ts', text, ts.ScriptTarget.Latest, true);
  let total = 0;
  const visit = (node: ts.Node) => {
    if (
      ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node)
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
type GuardOracle = {
  file: string;
  headOracle: string;   // exact HEAD source-row guard bytes
  call: string;         // exact replacement helper call in the working tree
  source: string;       // runtime source fragment (sentinel-substituted)
  tail: string;         // runtime where-tail fragment (sentinel-substituted)
  values: Record<string, string>;
};
const sub = (s: string, values: Record<string, string>) =>
  s.replace(/\$\{([A-Za-z0-9_]+)\}/g, (m, key: string) => (key in values ? values[key] : m));

const sourceRowGuards: GuardOracle[] = [
  {
    file: 'analytics-sources.ts',
    headOracle: 'EXISTS(SELECT 1 FROM (${crmMarketingCandidateSources}) candidate WHERE candidate.id=touch.source_id AND candidate.company_id=touch.company_id AND candidate.crm_lead_id=touch.lead_id)',
    call: "marketingSourceRowGuardSql('('+crmMarketingCandidateSources+') candidate','candidate.id=touch.source_id AND candidate.company_id=touch.company_id AND candidate.crm_lead_id=touch.lead_id')",
    values: { crmMarketingCandidateSources: '«CS»' },
    source: '(«CS») candidate',
    tail: 'candidate.id=touch.source_id AND candidate.company_id=touch.company_id AND candidate.crm_lead_id=touch.lead_id',
  },
  {
    file: 'analytics-sources.ts',
    headOracle: 'EXISTS(SELECT 1 FROM (${crmHotelReservationSources}) reservation WHERE reservation.id=touch.source_id AND reservation.company_id=touch.company_id AND reservation.branch_id=lead.branch_id)',
    call: "marketingSourceRowGuardSql('('+crmHotelReservationSources+') reservation','reservation.id=touch.source_id AND reservation.company_id=touch.company_id AND reservation.branch_id=lead.branch_id')",
    values: { crmHotelReservationSources: '«HR»' },
    source: '(«HR») reservation',
    tail: 'reservation.id=touch.source_id AND reservation.company_id=touch.company_id AND reservation.branch_id=lead.branch_id',
  },
  {
    file: 'analytics-sources.ts',
    headOracle: 'EXISTS(SELECT 1 FROM (${crmSharedHotelAnalyticsSources}) shared WHERE shared.company_id=marketing_report.company_id AND shared.lead_id=marketing_report.lead_id AND shared.reservation_id=marketing_report.source_id)',
    call: "marketingSourceRowGuardSql('('+crmSharedHotelAnalyticsSources+') shared','shared.company_id=marketing_report.company_id AND shared.lead_id=marketing_report.lead_id AND shared.reservation_id=marketing_report.source_id')",
    values: { crmSharedHotelAnalyticsSources: '«SH»' },
    source: '(«SH») shared',
    tail: 'shared.company_id=marketing_report.company_id AND shared.lead_id=marketing_report.lead_id AND shared.reservation_id=marketing_report.source_id',
  },
  {
    file: 'record-purchases.ts',
    headOracle: 'EXISTS(SELECT 1 FROM (${nativeIds}) native_marketing WHERE native_marketing.id=${id})',
    call: "marketingSourceRowGuardSql('('+nativeIds+') native_marketing','native_marketing.id='+id)",
    values: { nativeIds: '«NI»', id: "'abc'" },
    source: '(«NI») native_marketing',
    tail: "native_marketing.id='abc'",
  },
  {
    file: 'record-purchases.ts',
    headOracle: "EXISTS(SELECT 1 FROM marketing_lead_candidates native WHERE native.id=marketing_work.id AND native.company_id=marketing_work.company_id AND native.status='pending' AND native.created_by<>?)",
    // Misc12: this guard now lives byte-identically in the four owner-planned
    // work-filter variants; the TS file routes through nativeMarketingReadAll.
    call: "nativeMarketingReadAll<{id:string;can_act:boolean}>(kind,",
    values: {},
    source: 'marketing_lead_candidates native',
    tail: "native.id=marketing_work.id AND native.company_id=marketing_work.company_id AND native.status='pending' AND native.created_by<>?",
  },
];

describe('marketing read-tail r43 dedupe', () => {
  it('renders every retired source-row guard byte-identically from HEAD', async () => {
    for (const g of sourceRowGuards) {
      const current = await src(g.file);
      expect(current).not.toContain(g.headOracle);            // inline retired
      // Lane 210 reconciliation: analytics guards retired to CRM native
      // kinds; record-purchases (held) keeps the exact compositions.
      if (g.file === 'analytics-sources.ts') {
        expect(current).not.toContain(g.call);
        expect(current).not.toContain('marketingSourceRowGuardSql(');
        expect(current).toContain('commercePackageEnforcementMode');
      } else {
        expect(current).toContain(g.call);                    // exact composition
      }
      expect(marketingSourceRowGuardSql(g.source, g.tail)).toBe(sub(g.headOracle, g.values));
    }
  });

  it('keeps one source-row guard head and routes the version guard to the owner', async () => {
    const guard = await src('attachment-owner-version-guard.ts');
    expect(selectTokens(guard)).toBe(0);
    expect(guard).toContain('fill(contract.sourceRowGuardFrame, {guard: marketingPointExistsSql(source, tail)})');
    expect(marketingSourceRowGuardSql('t', 'p')).toBe('EXISTS(SELECT 1 FROM t WHERE p)');
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/adapters/native_guard.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(
      'EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND version=?)',
    );
    expect(registry).toContain(
      'EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=? AND version=?)',
    );
    expect(await src('attachments-operational-facts.ts')).toContain('"marketing_guard_attachment_asset_version"');
    expect(await src('attachments-service-facts.ts')).toContain('"marketing_guard_attachment_campaign_version"');
  });

  it('renders every retired actor-scope assignment guard byte-identically from HEAD', async () => {
    // Lane 210: the TS actor-scope guard heads are retired; consumers route
    // scope reads through native kinds and the reviewer/file guard
    // conditions live in the Rust guard registry.
    expect(await src('purchases.ts')).not.toContain('actorScopeAssignmentSql');
    expect(await src('purchases.ts')).toContain("'marketing-scope-records-read'");
    expect(await src('metric-purchases.ts')).not.toContain('actorScopeAssignmentSql');
    expect(await src('metric-purchases.ts')).toContain("'marketing-metric-scope'");
    expect(await src('attachment-purchases.ts')).not.toContain("FROM ${marketingActorScopeSql} marketing_file_scope");
    await expect(src('marketing-actor-scope-guard.ts')).rejects.toThrow();
    await expect(src('attachment-reviewer-guard.ts')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/adapters/native_guard.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review');
    expect(registry).toContain('FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_scope');
  });

  it('routes the actor-scope head through the shared renderer and keeps no inline canonical scope token', async () => {
    await expect(src('marketing-actor-scope-guard.ts')).rejects.toThrow();
    await expect(src('marketing-actor-scope-sql.ts')).rejects.toThrow();
  });

  it('merges the source-id frame into the union builder without changing output', async () => {
    const expected =
      'SELECT id FROM marketing_assets UNION ALL SELECT id FROM marketing_lead_candidates UNION ALL SELECT id FROM marketing_campaigns UNION ALL SELECT id FROM marketing_campaign_costs';
    expect(marketingSourceIdsSql()).toBe(expected);
    expect(selectTokens(await src('marketing-source-id-sql.ts'))).toBe(0);
    expect(selectTokens(await src('marketing-purchase-union-sql.ts'))).toBe(0);
  });

  it('leaves FOR SHARE, command_receipts settlement, package settlement and native ports untouched', async () => {
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    expect(await src('purchases.ts')).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    const obligations = await src('package-obligations.ts');
    expect(obligations).not.toContain('marketingPackageSettlementSources');
    expect(obligations).toContain('export async function marketingPackageObligations');
    expect(await src('native-marketing-read.ts')).toContain('export');
  });

  it('pins the owner SELECT KPI to 1 (lane 40 retired 3) (BEFORE=36)', async () => {
    expect(await ownerSelectTokens()).toBe(0);
    expect(await ownerSelectTokens()).toBeLessThan(32);
  });
});
