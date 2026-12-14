import { readFile } from 'node:fs/promises';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
const grants = vi.hoisted(() => new Set<string>());
vi.mock('@erpx/identity-access-ui/lib/permissions', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@erpx/identity-access-ui/lib/permissions')>()),
  hasPermission: (_actor: unknown, permission: string) => grants.has(permission),
}));

const nativeReadCapture = vi.hoisted(() => ({ kind: '', values: [] as unknown[] }));
vi.mock('../../../modules/pms/server/src/adapters/native-pms-read', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../../modules/pms/server/src/adapters/native-pms-read')>()),
  nativePmsReadAll: async (kind: string, values: unknown[]) => {
    nativeReadCapture.kind = kind;
    nativeReadCapture.values = values;
    return { results: [] };
  },
}));
// FU-C3 pms cutover: live social predicate now plans through the async
// native client; answer it with the frozen sync builder so this suite
// keeps asserting byte-identical composition (r25 precedent).
vi.mock('@erpx/commercial-server/adapters/native-owner-read', async (importOriginal) => {
  const original = await importOriginal<typeof import('@erpx/commercial-server/adapters/native-owner-read')>();
  const builder = await import('@erpx/commercial-server/adapters/purchased-capability-sql');
  return {
    ...original,
    nativeCommercialCapabilityPredicate: async (company: string, capability: string, purpose: Parameters<typeof builder.purchasedCapabilityPredicate>[2], now: string) =>
      builder.purchasedCapabilityPredicate(company, capability, purpose, now),
  };
});
vi.mock('../../../modules/pms/server/src/adapters/metric-purchases', () => ({
  requirePmsMetricPurchase: vi.fn(async () => {}),
  pmsMetricHistoryAccess: vi.fn(),
}));

import { scheduledFeaturePredicate } from '../../../modules/pms/server/src/adapters/feature-availability';
import { fillScheduledFeatureFragment, PMS_SCHEDULED_FEATURE_CONTRACT } from '../../../modules/pms/server/src/adapters/native-pms-read';
import { pmsTaskPage } from '../../../modules/pms/server/src/adapters/pms/home';
import { readExecutiveMetricProjection } from '../../../modules/pms/server/src/adapters/executive-metric-projections';
import { pmsSocialSourcePurchasePredicate } from '../../../modules/pms/server/src/adapters/social-source-purchases';
import { pmsSourcesSql } from '../../../modules/pms/server/src/adapters/pms/source-query';
import { packageClockSql } from '@erpx/commercial-server/public/purchased-capability-sql';

const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_dynamic_sql.rs', import.meta.url), 'utf8');
const registry = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
const rustContract = (name: string) => {
  const match = registry.match(new RegExp(`pub const ${name}: &str = "([^"]*)";`));
  if (!match) throw new Error(`MISSING_RUST_SCHEDULED_CONTRACT:${name}`);
  return match[1]!;
};
const constants = new Map<string, string>();
for (const match of rust.matchAll(/pub const ([A-Z0-9_]+): &str = r#"([\s\S]*?)"#;/g)) constants.set(match[1]!, match[2]!);
const constant = (name: string) => {
  const value = constants.get(name);
  if (value === undefined) throw new Error(`MISSING_NATIVE_SQL:${name}`);
  return value;
};
const activeViaScheduled = () => {
  const saved = process.env.NODE_ENV;
  process.env.NODE_ENV = 'production';
  try {
    const renderedSql = scheduledFeaturePredicate('c.id', 'legal');
    const prefix = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=c.id AND f.module_id='legal' AND ";
    if (!renderedSql.startsWith(prefix) || !renderedSql.endsWith(')')) throw new Error(`UNEXPECTED_SCHEDULED_SHAPE:${renderedSql}`);
    return renderedSql.slice(prefix.length, -1);
  } finally {
    if (saved === undefined) delete process.env.NODE_ENV;
    else process.env.NODE_ENV = saved;
  }
};

describe('native PMS dynamic read retirement', () => {
  it('removes the TypeScript prepares and routes the closed families through native kinds', async () => {
    const read = (name: string) => readFile(new URL(`../../../modules/pms/server/src/adapters/${name}`, import.meta.url), 'utf8');
    const feature = await read('feature-availability.ts');
    expect(feature).not.toContain('write.prepare(');
    expect(feature).toContain("'pms_rd_rollout_enabled_modules'");
    expect(feature).toContain("'pms_rd_rollout_active'");
    expect(feature).toContain("'pms_guard_feature_rollout'");
    expect(feature).toContain("artifact.softwareVersion === 'unbuilt'");
    const rollout = await read('hospitality-rollout.ts');
    expect(rollout).not.toContain('write.prepare(');
    expect(rollout).toContain('PMS_RD_ROLLOUT_ENABLED_MODULES');
    expect(rollout).toContain('PMS_RD_ROLLOUT_ACTIVE');
    const home = await read('pms/home.ts');
    expect(home).not.toContain('db.prepare(query.sql)');
    expect(home).not.toContain('write.prepare(`SELECT label');
    expect(home).toContain("'pms_rd_home_tasks'");
    expect(home).toContain("'pms_rd_home_task_counts'");
    expect(home).not.toContain('WITH operational AS MATERIALIZED');
    expect(home).not.toContain('readListPage<TaskRow>');
    const social = await read('social-source-purchases.ts');
    expect(social).not.toContain('database.prepare(`WITH social_purchase_actor');
    expect(social).toContain("'pms_rd_social_source_release_history'");
    const metric = await read('executive-metric-projections.ts');
    expect(metric).not.toContain('sourceDb.prepare(sql)');
    expect(metric).not.toContain('executiveMetricSql');
    expect(metric).toContain("'pms_rd_exec_metric_hotel_occupancy'");
  });

  it('matches every closed home permission and mine combination byte-for-byte', async () => {
    const actor = { userId: 'user', companyId: 'company', branchId: 'branch', assignmentId: 'assignment' } as never;
    const permissions = ['finance.approve', 'pms.cashier', 'pms.approve', 'pms.audit', 'pms.frontdesk', 'pms.housekeeping', 'pms.inspect', 'pms.maintenance'];
    for (let mask = 0; mask < 256; mask++) {
      grants.clear();
      for (let bit = 0; bit < 8; bit++) if (mask & (1 << bit)) grants.add(permissions[bit]!);
      for (const mine of [false, true]) {
        await pmsTaskPage({} as never, actor, { mine });
        expect(nativeReadCapture.kind, `${mask}:${mine}`).toBe('pms_rd_home_tasks');
        expect(nativeReadCapture.values, `${mask}:${mine}`).toEqual([
          ...permissions.map((_permission, bit) => Boolean(mask & (1 << bit))),
          mine,
          'user', 'company', 'branch', 'branch', null, null, 'user', 'assignment', null, null,
        ]);
      }
    }
  });

  it('matches the rollout and social release owner SQL byte-for-byte', async () => {
    const active = activeViaScheduled();
    expect(active).toBe(constant('ROLLOUT_ACTIVE_UNBUILT'));
    expect(`SELECT module_id FROM company_feature_rollouts f WHERE company_id=? AND ${active}`)
      .toBe(`SELECT module_id FROM company_feature_rollouts f WHERE company_id=? AND ${constant('ROLLOUT_ACTIVE_UNBUILT')}`);
    expect(`${'SELECT module_id FROM company_feature_rollouts f WHERE company_id=?'} AND module_id IN (?,?) AND ${active}`)
      .toBe(`SELECT module_id FROM company_feature_rollouts f WHERE company_id=? AND module_id IN (?,?) AND ${constant('ROLLOUT_ACTIVE_UNBUILT')}`);
    expect(`${'SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND'} ${active}`)
      .toBe(`SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND ${constant('ROLLOUT_ACTIVE_UNBUILT')}`);
    for (const [suffix, purpose] of [['NEW', 'new-work'], ['SETTLE', 'settle-existing'], ['HISTORY', 'history']] as const) {
      const sql = `WITH social_purchase_actor AS(SELECT ?::text role,${packageClockSql} now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (${pmsSourcesSql}) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN${'(SELECT jsonb_array_elements_text(?::jsonb))'} AND NOT (${await pmsSocialSourcePurchasePredicate(purpose)}))`;
      expect(sql).toBe(constant(`SOCIAL_RELEASE_${suffix}`));
    }
  });

  it('binds every closed executive metric breakdown to its native kind', async () => {
    const actor = { companyId: 'company', branchId: 'branch' } as never;
    const filters = { from: '2026-01-01', to: '2026-01-31', currency: 'THB' } as never;
    const metrics: [string, string][] = [
      ['hotel-rooms', 'EXEC_METRIC_HOTEL_ROOMS'],
      ['hotel-occupancy', 'EXEC_METRIC_OCCUPANCY'],
      ['hotel-adr', 'EXEC_METRIC_ADR'],
      ['hotel-revpar', 'EXEC_METRIC_REVPAR'],
      ['hotel-guest-account-balance', 'EXEC_METRIC_GUEST_ACCOUNT_BALANCE'],
      ['hotel-night-audit-blockers', 'EXEC_METRIC_NIGHT_AUDIT_BLOCKERS'],
    ];
    const expectedBinds: Record<string, unknown[]> = {
      'hotel-rooms': ['company', 'branch', 'branch'],
      'hotel-occupancy': ['company', 'branch', 'branch', '2026-01-01', '2026-01-31'],
      'hotel-adr': ['company', 'branch', 'branch', 'THB', '2026-01-01', '2026-01-31', '2026-01-01', '2026-01-31'],
      'hotel-revpar': ['company', 'branch', 'branch', 'THB', '2026-01-01', '2026-01-31', '2026-01-01', '2026-01-31'],
      'hotel-guest-account-balance': ['company', 'branch', 'branch', 'THB'],
      'hotel-night-audit-blockers': ['company', 'branch', 'branch', '2026-01-01', '2026-01-31'],
    };
    for (const [id, prefix] of metrics) {
      const breakdowns = id === 'hotel-rooms' ? ['default'] : ['default', 'month', 'status', 'branch', 'property'];
      for (const breakdown of breakdowns) {
        const name = id === 'hotel-rooms' ? prefix : constants.has(`${prefix}_${breakdown.toUpperCase()}`) ? `${prefix}_${breakdown.toUpperCase()}` : `${prefix}_DEFAULT`;
        expect(constant(name).length, `${id}:${breakdown}`).toBeGreaterThan(0);
        await readExecutiveMetricProjection({} as never, actor, id as never, filters, breakdown as never);
        if (id !== 'hotel-rooms') expect(nativeReadCapture.values[0], `${id}:${breakdown}`).toBe(breakdown);
        const binds = id === 'hotel-rooms' ? nativeReadCapture.values : nativeReadCapture.values.slice(1);
        expect(binds, `${id}:${breakdown}`).toEqual(expectedBinds[id]);
      }
    }
  });
});

describe('native PMS scheduled feature fragment contract', () => {
  const env = process.env as Record<string, string | undefined>;
  const originalNodeEnv = env.NODE_ENV;
  afterEach(() => {
    if (originalNodeEnv === undefined) delete env.NODE_ENV;
    else env.NODE_ENV = originalNodeEnv;
  });

  it('shares byte-identical heads with the Rust registry', () => {
    expect(PMS_SCHEDULED_FEATURE_CONTRACT.exists).toBe(rustContract('PMS_SCHEDULED_FEATURE_EXISTS'));
    expect(PMS_SCHEDULED_FEATURE_CONTRACT.engineeringWrap).toBe(rustContract('PMS_SCHEDULED_FEATURE_ENG_WRAP'));
    expect(PMS_SCHEDULED_FEATURE_CONTRACT.activeRollout).toBe(rustContract('PMS_SCHEDULED_ACTIVE_ROLLOUT'));
  });

  it('fills slots single-pass and fails closed on a missing slot', () => {
    expect(fillScheduledFeatureFragment('{company}|{module}', { company: '{module}', module: 'legal' })).toBe('{module}|legal');
    expect(() => fillScheduledFeatureFragment('{company}', {})).toThrowError(
      expect.objectContaining({ status: 503, code: 'PMS_NATIVE_READ_UNAVAILABLE' }),
    );
  });

  it('keeps the non-production TRUE shape and the unbuilt production shapes byte-identical', () => {
    env.NODE_ENV = 'test';
    expect(scheduledFeaturePredicate('c.id', 'legal')).toBe('TRUE');
    expect(scheduledFeaturePredicate('x; DROP TABLE y', 'legal')).toBe('TRUE');

    env.NODE_ENV = 'production';
    const active = activeViaScheduled();
    expect(active).toBe(
      fillScheduledFeatureFragment(PMS_SCHEDULED_FEATURE_CONTRACT.activeRollout, { alias: 'f', legal: 'FALSE', prod: 'FALSE' }),
    );
    expect(scheduledFeaturePredicate('c.id', 'legal')).toBe(
      `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=c.id AND f.module_id='legal' AND ${active})`,
    );
    expect(scheduledFeaturePredicate('?', 'operations')).toBe(
      `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=? AND f.module_id='operations' AND ${active})`,
    );
    expect(scheduledFeaturePredicate('worker_company.id', 'collaboration')).toBe(
      `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=worker_company.id AND f.module_id='collaboration' AND ${active})`,
    );
    // Registered non-release and unregistered modules are FALSE without an
    // engineering context in this environment.
    expect(scheduledFeaturePredicate('c.id', 'agent')).toBe('FALSE');
    expect(scheduledFeaturePredicate('c.id', 'nope')).toBe('FALSE');
  });

  it('rejects caller SQL, quoted module ids and dotted aliases in production', async () => {
    env.NODE_ENV = 'production';
    for (const expression of ['c.id OR TRUE', 'c.id; DROP TABLE x', '(SELECT 1)', "c.'id'", 'c.id--', '']) {
      expect(() => scheduledFeaturePredicate(expression, 'legal'), expression).toThrowError(
        expect.objectContaining({ status: 503, code: 'PMS_NATIVE_READ_UNAVAILABLE' }),
      );
    }
    for (const moduleId of ["legal' OR '1'='1", 'Legal', 'legal-x', '']) {
      expect(() => scheduledFeaturePredicate('c.id', moduleId), moduleId).toThrowError(
        expect.objectContaining({ status: 503, code: 'PMS_NATIVE_READ_UNAVAILABLE' }),
      );
    }
    const feature = await readFile(new URL('../../../modules/pms/server/src/adapters/feature-availability.ts', import.meta.url), 'utf8');
    expect(feature).toContain('function activeRolloutPredicate(alias: string)');
    expect(feature).toContain('const SCHEDULED_ALIAS = /^[a-z_][a-z0-9_]*$/;');
  });

  it('retires the retained TypeScript scheduled templates from feature-availability', async () => {
    const read = (name: string) => readFile(new URL(`../../../modules/pms/server/src/adapters/${name}`, import.meta.url), 'utf8');
    const feature = await read('feature-availability.ts');
    expect(feature).not.toContain('EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE');
    expect(feature).not.toContain('FROM (SELECT ${companyExpression}');
    expect(feature).not.toContain('${companyExpression}');
    expect(feature).not.toContain("${moduleId}'");
    expect(feature).toContain('PMS_SCHEDULED_FEATURE_CONTRACT.exists');
    expect(feature).toContain('PMS_SCHEDULED_FEATURE_CONTRACT.engineeringWrap');
    expect(feature).toContain('PMS_SCHEDULED_FEATURE_CONTRACT.activeRollout');
    const bridge = await read('native-pms-read.ts');
    expect(bridge.split('f.company_id={company}').length - 1).toBe(0);
    expect(bridge).toContain('read-tail-fragments.json');
    expect(bridge).toContain('contract.pmsScheduledFeatureExists');
    expect(bridge).toContain('fillScheduledFeatureFragment');
  });
});
