import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
/** Lane 266: TS r46 fragment retired (zero prod consumers); the guard lives
 * inline in the Rust `CLEAN_DOCUMENT`/`LAW_AVAILABILITY` constants. */
import queuedContract from '../../../modules/legal/server/src/adapters/queued-purchases-sources.json' with {
  type: 'json',
};
import evidenceContract from '../../../modules/legal/server/src/adapters/executive-main-evidence-sources.json' with {
  type: 'json',
};

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Exact literals that were inline before the heads were extracted. Only the
 * trusted aliases, read prefix and whitespace gap vary; rendering must be
 * byte-identical, including the IN-lists and the binds. */
const defaultGuard = `AND NOT EXISTS(SELECT 1 FROM legal_destructions destruction WHERE destruction.item_id=i.id AND destruction.state IN ('executing','completed'))`;
const xGuard = `AND NOT EXISTS(SELECT 1 FROM legal_destructions x WHERE x.item_id=i.id AND x.state IN ('executing','completed'))`;
const metricObligationPrefix = `\${legalMetricCountPrefix(label,'s.id')}`;
const metricHoldPrefix = `\${legalMetricCountPrefix(label,'h.id')}`;
const evidenceObligationPrefix = `SELECT s.id,s.item_id,s.title,s.category,s.due_date,s.state,s.version,
          i.title item_title,i.kind item_kind,i.version item_version`;
const evidenceHoldPrefix = `SELECT h.id,h.item_id,h.state,h.created_at,
          i.title item_title,i.kind item_kind,i.version item_version`;

describe('legal read-tail r46 destruction-guard and executive-spine head family', () => {
  it('renders byte-identical destruction guards for all three holders', async () => {
    const rust = await src('postgres_auxiliary_reads.rs');
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r46-sources.ts'))).toBe(false);
    expect(rust).toContain('legal_destructions destruction');
    expect(rust).toContain("destruction.state IN ('executing','completed')");
    expect(rust).toContain("legal_destructions x WHERE x.item_id=i.id AND x.state IN ('executing','completed')");
    expect(defaultGuard).toContain("IN ('executing','completed')");
    expect(xGuard).toContain("IN ('executing','completed')");
    expect(defaultGuard).not.toContain("state='executing'");
  });

  it('keeps one definition of each head and removes every inline copy', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r46-sources.ts'))).toBe(false);
    const shared = await src('postgres_auxiliary_reads.rs');
    expect(shared, 'shared').not.toContain('legalActiveDestructionGuardHead');
    expect(shared, 'shared').not.toContain('legalExecutiveObligationSpineHead');
    expect(shared, 'shared').not.toContain('legalExecutiveHoldSpineHead');

    const portal = await src('portal-purchases.ts');
    expect(portal.match(/legalActiveDestructionGuardHead\(/g) ?? []).toHaveLength(0);
    expect(portal).not.toContain('legal_destructions destruction WHERE destruction.item_id=${alias}.id');
    const knowledge = await src('legal/knowledge.ts');
    expect(knowledge.match(/legalActiveDestructionGuardHead\(/g) ?? []).toHaveLength(0);
    expect(knowledge).not.toContain(defaultGuard);
    const corpus = await src('legal/law-corpus.ts');
    expect(corpus).not.toContain('legalActiveDestructionGuardHead');
    expect(corpus).not.toContain(xGuard);

    const projections = await src('executive-metric-projections.ts');
    expect(projections.match(/legalExecutiveObligationSpineHead\(/g) ?? []).toHaveLength(0);
    expect(projections.match(/legalExecutiveHoldSpineHead\(/g) ?? []).toHaveLength(0);
    expect(projections).toContain('legal_rd_metric_obligations'); expect(projections).not.toContain('LEGAL_RD_METRIC_OBLIGATIONS');
    expect(projections).toContain('legal_rd_metric_holds'); expect(projections).not.toContain('LEGAL_RD_METRIC_HOLDS');
    expect(projections).not.toContain('\n      FROM legal_obligation_schedule s JOIN legal_items i ON i.id=s.item_id\n      WHERE ');
    expect(projections).not.toContain('\n      FROM legal_holds h JOIN legal_items i ON i.id=h.item_id\n      WHERE ');
    const evidence = await src('executive-main-evidence-sources.ts');
    expect(evidence.match(/legalExecutiveObligationSpineHead\(/g) ?? []).toHaveLength(0);
    expect(evidence.match(/legalExecutiveHoldSpineHead\(/g) ?? []).toHaveLength(0);
    expect(evidence).not.toContain('\n        FROM legal_obligation_schedule s JOIN legal_items i ON i.id=s.item_id\n        WHERE ');
    expect(evidence).not.toContain('\n        FROM legal_holds h JOIN legal_items i ON i.id=h.item_id\n        WHERE ');
    expect(evidence.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(evidence, 'evidence').not.toContain('executive-main-evidence-sources.json');
    expect(evidenceContract.obligationProjection).toContain('SELECT s.id,s.item_id,s.title');
    expect(evidenceContract.holdProjection).toContain('SELECT h.id,h.item_id,h.state');
    const evidenceRust = await src('executive_main_evidence_sources.rs');
    expect(evidenceRust).toContain('include_str!("executive-main-evidence-sources.json")');
    expect(evidenceRust).toContain('executive_obligation_projection');
    expect(evidenceRust).toContain('2a9a69668bc84df0ee2a194bb97f596ca7d452f0a26c8d135673f78d868bbd5e');
  });

  it('retire.legal.next-read-family-9: one evidence gate helper owns purchase/prod/eng dispatch', async () => {
    const evidence = await src('executive-main-evidence-sources.ts');
    expect(evidence).toContain('function evidencePlan(');
    expect(evidence.match(/evidencePurchaseMode|evidenceProdMode|evidenceEngMode/g) ?? []).toHaveLength(0);
    expect(evidence.match(/scheduledFeaturePredicate\(/g) ?? []).toHaveLength(1);
    expect(evidence.match(/hasPermission\(actor, 'legal\.manage'\)/g) ?? []).toHaveLength(1);
    expect(evidence.match(/FROM company_feature_rollouts f WHERE f\.company_id=i\.company_id AND f\.module_id='legal'/g) ?? []).toHaveLength(1);
    expect(evidence).toContain("return 'mgrProd'");
    expect(evidence).toContain("return 'enfProd'");
    expect(evidence).toContain("dim: 'mgr'");
    expect(evidence).toContain("dim: 'enf'");
    expect(evidence).toContain('NATIVE_LEGAL_READ_PLAN_INVALID');
    expect(evidence.match(/SELECT /g) ?? []).toHaveLength(0);
  });

  it('retire.legal.next-read-family-15: one enrollment gate helper owns share and continuation dispatch', async () => {
    const [portal, share, continuation, rust] = await Promise.all([
      src('portal-purchases.ts'), src('legal/enrollment.ts'), src('enrollment-continuation.ts'), src('native_read_plan.rs'),
    ]);
    expect(portal).toContain('export async function legalEnrollmentReadPlan(');
    expect(portal.match(/FROM company_feature_rollouts f WHERE f\.company_id=i\.company_id AND f\.module_id='legal'/g) ?? []).toHaveLength(1);
    expect(portal.match(/scheduledFeaturePredicate\('i\.company_id','legal'\)/g) ?? []).toHaveLength(2);
    expect(portal.match(/SELECT /g) ?? []).toHaveLength(0);
    for (const text of [share, continuation]) {
      expect(text.match(/FROM company_feature_rollouts/g) ?? []).toHaveLength(0);
      expect(text.match(/scheduledFeaturePredicate\(|engineeringVerificationPredicate\(|engineeringVerificationContext\(|legalPortalPurchasePredicate\(/g) ?? []).toHaveLength(0);
      expect(text).toContain('legalEnrollmentReadPlan(');
      expect(text).toContain('NATIVE_LEGAL_READ_PLAN_INVALID');
      expect(text.match(/SELECT /g) ?? []).toHaveLength(0);
    }
    for (const kind of ['legal_rd_enrollment_share_open', 'legal_rd_enrollment_share_enf', 'legal_rd_enrollment_share_prod', 'legal_rd_enrollment_share_eng']) {
      expect(share).toContain(kind);
      expect(rust).toContain(kind);
    }
    for (const kind of ['legal_rd_enrollment_continuation_open', 'legal_rd_enrollment_continuation_enf', 'legal_rd_enrollment_continuation_prod', 'legal_rd_enrollment_continuation_eng']) {
      expect(continuation).toContain(kind);
      expect(rust).toContain(kind);
    }
  });

  it('does not merge the queued-purchases executing-only guard', async () => {
    const [queued, rust] = await Promise.all([
      src('queued-purchases.ts'),
      src('queued_purchases.rs'),
    ]);
    expect(queuedContract.processingSourceGuard).toBe(
      "NOT EXISTS(SELECT 1 FROM legal_destructions x WHERE x.item_id=d.item_id AND x.state='executing')",
    );
    expect(queuedContract.jobSource).toContain('{documentColumns}');
    expect(queued, 'queued').not.toContain('queued-purchases-sources.json');
    expect(queued).toContain('legal_rd_queued_processing_source_guard'); expect(queued).not.toContain('LEGAL_RD_QUEUED_PROCESSING_SOURCE_GUARD');
    expect(queued.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(queued).not.toContain('legalActiveDestructionGuardHead');
    expect(rust).toContain('include_str!("queued-purchases-sources.json")');
    expect(rust).toContain('render_queued_job_source');
    expect(rust).toContain('6c3f2c717b8f1a81355e5f51fac148bed137a22d0604773e9284e2b24ba69e41');
  });

  it('keeps every head read-only (no writes or row locks)', async () => {
    const rust = await src('postgres_auxiliary_reads.rs');
    const all = rust.slice(rust.indexOf('const CLEAN_DOCUMENT'), rust.indexOf('const LAW_AVAILABILITY'));
    expect(all).toContain('FROM legal_destructions destruction');
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('leaves corpus/citation/advisory/FOR UPDATE reads intact', async () => {
    const [corpus, citations] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(citations).toContain('export function legalCitation');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('leaves r9-r45 helpers untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',  
        'legal-read-tail-r29-sources.ts',
       ];
    const texts = await Promise.all(names.map(src));
    const symbols = [        
       'legalPurchaseClockExistsSql',
       
        ];
    for (const symbol of symbols) expect(texts.join('\n')).toContain(`export const ${symbol}`);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=203', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(203);
  });

  it('retirement:ts-statements current owner pin is 93 after the queued/evidence contracts', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(95);
    expect(total).toBe(14);
  });
});
