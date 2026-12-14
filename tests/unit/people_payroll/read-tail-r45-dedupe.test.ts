import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  ppRd45CompRevisionProjection,
  ppRd45EngagementProjection,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r45-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;

const render = {
  ppRd45EngagementProjection: (a: string[]) => ppRd45EngagementProjection(a[0]),
  ppRd45CompRevisionProjection: (a: string[]) => ppRd45CompRevisionProjection(a[0]),
};
type Sym = keyof typeof render;
type Row = { file: string; sym: Sym; args: string[]; literal: string; call: string };

// Each literal is copied verbatim from the pre-r45 inline head. Byte-identity
// oracles only; they are never live query sources. Bind arrays stay unchanged.
// The people, run-by-id and receipt-marker families moved to native read-plan
// kinds (see `migrated` below and people-purchases.ts); their TS builders were
// deleted with zero remaining callers. Only the two live TS builders remain.
const compCols = '"id","engagement_id","effective_from","effective_to","pay_frequency","base_amount_minor","hourly_rate_minor","expected_hours","currency","components_json","status","version","approved_by","created_by","created_at","updated_at","daily_rate_minor","standard_daily_hours"';
const runCols = 'id,company_id,pay_group_id,country_pack_id,scope_engagement_id,period_start,period_end,pay_date,currency,mode,status,version,revision,input_digest,submitted_by,submitted_digest,adjustment_of_run_id';
const oracles: Row[] = [
  {
    file: 'benefits-owner-facts.ts',
    sym: 'ppRd45EngagementProjection',
    args: ['id,person_id,company_id,branch_id,department_id,status,version,start_date'],
    literal: 'SELECT id,person_id,company_id,branch_id,department_id,status,version,start_date FROM hr_engagements',
    call: `ppRd45EngagementProjection("id,person_id,company_id,branch_id,department_id,status,version,start_date")`,
  },
  {
    file: 'platform-owner-projection-sources.ts',
    sym: 'ppRd45CompRevisionProjection',
    args: [compCols],
    literal: `SELECT ${compCols} FROM hr_compensation_revisions`,
    call: `ppRd45CompRevisionProjection("${compCols.replace(/"/g, '\\"')}")`,
  },
];

// Callers that moved onto native read-plan kinds; the delegate column is '' when the
// caller names the kind directly, otherwise the module that reaches it on its behalf.
const migrated: Array<[string, string, string, string, string, string]> = [
  ['payroll-readiness.ts', `ppRd45RunByIdProjection("${runCols}")`, '"SELECT id,company_id,pay_group_id,country_pack_id', 'people_payroll_rd_payroll_readiness_run', '', '[runId, companyId]'],
  ['people-payroll.ts', 'ppRd45RunByIdProjection("id,status,currency")', 'SELECT id,status,currency FROM hr_payroll_runs WHERE id=? AND company_id=?', 'people_payroll_rd_payment_batch_source', '', '[sourceId, companyId]'],
];

describe('People Payroll read-tail r45 dedupe (two live TS builders; rest native)', () => {
  test('the two shared builders own byte-identical, read-only literals', () => {
    expect(ppRd45EngagementProjection('"a"')).toBe('SELECT "a" FROM hr_engagements');
    expect(ppRd45CompRevisionProjection('a')).toBe('SELECT a FROM hr_compensation_revisions');
    for (const o of oracles) {
      expect(render[o.sym](o.args), o.file + ' ' + o.sym).toBe(o.literal);
      readOnly(o.literal);
    }
    expect(oracles.length).toBe(2);
  });

  test('each live caller uses its builder, keeps no inline head and keeps its binds', () => {
    const shared = src('pp-read-tail-r45-sources.ts');
    expect((shared.match(/export const ppRd45/g) ?? []).length).toBe(2);
    expect(shared).not.toContain('ppRd45RunByIdProjection');
    expect(shared).not.toContain('ppRd45PeopleProjection');
    expect(shared).not.toContain('ppRd45ReceiptMarkerProjection');
    const expectedCounts: Record<string, [Sym, number][]> = {
      'benefits-owner-facts.ts': [['ppRd45EngagementProjection', 1]],
      'package-obligations.ts': [['ppRd45EngagementProjection', 0], ['ppRd45CompRevisionProjection', 0]],
      'people-purchases.ts': [['ppRd45EngagementProjection', 0], ['ppRd45CompRevisionProjection', 0]],
      'platform-owner-projection-sources.ts': [['ppRd45CompRevisionProjection', 1]],
    };
    for (const o of oracles) expect(src(o.file), o.file + ' builder call').toContain(o.call);
    for (const name of ['benefits-owner-facts.ts', 'platform-owner-projection-sources.ts']) {
      expect(src(name), name + ' imports r45 builders').toContain("from './pp-read-tail-r45-sources'");
    }
    expect(src('people-purchases.ts'), 'people-purchases.ts dead r45 import removed').not.toContain("from './pp-read-tail-r45-sources'");
    expect(src('benefits-owner-facts.ts')).not.toContain('engagements:"SELECT');
    expect(src('package-obligations.ts')).not.toContain('engagements:"SELECT');
    expect(src('package-obligations.ts')).not.toContain('compensation:"SELECT');
    expect(src('people-purchases.ts')).not.toContain('?"SELECT id,company_id,id person_id,NULL::text engagement_id FROM hr_people"');
    expect(src('people-purchases.ts')).not.toContain('?"SELECT id,company_id,person_id,id engagement_id FROM hr_engagements"');
    expect(src('payroll-readiness.ts')).not.toContain('"SELECT id,company_id,pay_group_id,country_pack_id');
    expect(src('people-payroll.ts')).not.toContain('"SELECT id,status,currency FROM hr_payroll_runs WHERE id=? AND company_id=?"');
    expect(src('platform-owner-projection-sources.ts')).not.toContain('hr_compensation_revisions: "SELECT');
    expect(src('project-worker-startup-source-sql.ts')).not.toContain('projectWorkerMarkedRows=`SELECT');
    expect(src('project-worker-startup-source-sql.ts')).not.toContain('projectWorkerPlacementMarkedRows=`SELECT');
    expect(src('people-purchases.ts')).not.toContain('.bind(target.id).first<Source>()');
    expect(src('people-purchases.ts')).toContain('people_payroll_rd_people_source_person');
    for (const [name, pairs] of Object.entries(expectedCounts)) {
      for (const [sym, count] of pairs) expect(uses(name, sym), name + ' ' + sym).toBe(count);
    }
  });

  test('the migrated run-by-id callers name native read-plan kinds instead of the builder', () => {
    // native_read_sql.rs owns each retired literal; callers name the kind and keep their
    // original bind order.
    const reads = src('native_read_sql.rs');
    const exported = src('native-people-payroll-read.ts');
    for (const [file, call, absent, kind, delegate, shape] of migrated) {
      const text = src(file);
      const value = kind.startsWith('people_payroll_rd_') ? kind : exported.match(new RegExp(`export const ${kind} = '([^']+)'`))?.[1];
      expect(value, kind).toBeTruthy();
      if (kind.startsWith('people_payroll_rd_')) {
        expect(exported, file).not.toContain(`export const ${kind.toUpperCase()} = '`);
      }
      expect(text, file + ' builder call removed').not.toContain(call);
      expect(text, file + ' inline copy removed').not.toContain(absent);
      expect(reads).toContain(`"${value}"`);
      const reached = delegate ? src(delegate) : text;
      expect(reached, file + ' native read kind').toContain(kind);
      expect(text, file + ' binds unchanged').toContain(shape);
    }
    expect(src('payroll-readiness.ts')).toContain("one<Run>('people_payroll_rd_payroll_readiness_run', [runId, companyId])");
    expect(src('people-payroll.ts')).toContain("'people_payroll_rd_payment_batch_source', [sourceId, companyId]");
  });

  test('locks, native kinds, cross-owner projections and r1-r44 builders stay untouched', () => {
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('payroll-other-remittance.ts')).toContain('PP_LOCK_PAYROLL_RUN_COMPANY_ROW');
    expect(src('payroll-remittance.ts')).toContain('PP_LOCK_PAYROLL_RUN_COMPANY_ROW');
    expect(src('payroll-purchases.ts')).not.toContain('FOR SHARE');
    expect(src('payroll-purchases.ts')).toContain('PP_LOCK_PAYROLL_BATCH_SHARE');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    expect(src('pp-read-tail-r44-sources.ts')).toContain('export const ppRd44NamedSourceProjection');
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r43-sources.ts', import.meta.url))).toBe(false);
    expect(src('pp-read-tail-r42-sources.ts')).toContain('export const ppRd42FourColOwnerProjection');
    expect(src('pp-read-tail-r32-sources.ts')).toContain('export const ppRd32TwoColProjection');
    expect(src('pp-read-tail-r20-sources.ts')).toContain('PP_RD20_HR_ENGAGEMENTS_FROM_SQL');
    for (const name of ['benefits-owner-facts.ts', 'package-obligations.ts', 'people-purchases.ts', 'payroll-readiness.ts', 'people-payroll.ts', 'platform-owner-projection-sources.ts', 'project-worker-startup-source-sql.ts', 'pp-read-tail-r44-sources.ts']) {
      expect(src(name), name + ' has no r45 symbol from another module').not.toMatch(name === 'pp-read-tail-r44-sources.ts' ? /ppRd45/ : /ppRd4[0-4][A-Za-z]+Projection\("SELECT/);
    }
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1272', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1272);
    expect(total).toBe(14);
  });
});
