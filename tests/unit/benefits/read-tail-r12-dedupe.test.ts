import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const registry = () => readFileSync(resolve(adapterDir, 'native_owner_read_sql.rs'), 'utf8');

// Pre-dedupe literal, copied from HEAD, used only as the byte-identity oracle.
function terminal(table: string, id: string, kind: string) {
 return `EXISTS(SELECT 1 FROM ${table} event JOIN command_receipts command ON command.record_id=${id}.id
 AND command.operation='benefits.${kind}.'||CASE WHEN event.action IN ('create','elect') THEN 'create' ELSE event.action END
 AND command.actor_id=event.actor_id AND command.authority_json::jsonb->>'companyId'=${id}.company_id
 AND command.result_json::jsonb->>'id'=${id}.id AND command.result_json::jsonb->>'status'=event.status
 AND command.result_json::jsonb->>'version'=event.version::text
 WHERE event.${kind === 'window' ? 'window' : kind}_id=${id}.id AND event.status=${id}.status AND event.version<=${id}.version)`;
}

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

describe('Benefits read-tail r12 MATERIALIZED scope CTE family', () => {
  // benefitPackageSettlementSources retired (lane 208): the terminal EXISTS
  // predicate is owned by the native 'benefits_rd_package_obligation_facts' arms.
  test.each([
    ['plans', 'p', 'plan', 'benefit_plan_events', 'benefit_plans'],
    ['windows', 'w', 'window', 'benefit_window_events', 'benefit_enrollment_windows'],
    ['elections', 'e', 'election', 'benefit_election_events', 'benefit_elections'],
  ] as const)('%s terminal predicate stays byte-identical in the native registry', (_key, alias, kind, events, table) => {
    const settlement = `SELECT ${alias}.*,${terminal(events, alias, kind)} terminal_proven FROM ${table} ${alias}`;
    readOnly(settlement);
    const text = src('package-obligations.ts');
    expect(text).not.toContain('benefitPackageSettlementSources');
    expect(text).not.toContain('settlementSource');
    expect(text).not.toContain('terminal_proven');
    const plans = registry();
    expect(plans).toContain(`EXISTS(SELECT 1 FROM ${events} event JOIN command_receipts command ON command.record_id=${alias}.id`);
    expect(plans).toContain(`WHERE event.${kind === 'window' ? 'window' : kind}_id=${alias}.id AND event.status=${alias}.status AND event.version<=${alias}.version) terminal_proven FROM ${table} ${alias}`);
  });

  test('the retired settlement query leaves no CTE generator or inlined MATERIALIZED scope', () => {
    const text = src('package-obligations.ts');
    expect(text).not.toContain('materializedScopeCte');
    expect(text).not.toMatch(/MATERIALIZED\(/);
    expect(text).toContain('benefits_rd_package_obligation_facts');
    expect(text).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
    expect(text.match(/LOCK\s+TABLE/g) ?? []).toHaveLength(0);
    expect(text).toContain('benefits_lk_package_obligations_share');
  });
});

describe('Benefits read-tail r12 sensitive-fact pair', () => {
  test('dependent and election reads stay byte-identical to the pre-dedupe literals', () => {
    const dependents = `SELECT d.company_id,d.version,d.status,e.branch_id,e.department_id,
        CASE WHEN iam_same_person(p.user_id,?,d.company_id) THEN 1 ELSE 0 END is_owner
      FROM benefit_dependents d
      JOIN hr_people p ON p.id=d.person_id AND p.company_id=d.company_id LEFT JOIN LATERAL (SELECT x.branch_id,x.department_id FROM hr_engagements x WHERE x.person_id=p.id AND x.company_id=p.company_id ORDER BY CASE WHEN x.status='active' THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) e ON true
      WHERE d.id=? AND d.company_id=?`;
    const elections = `SELECT x.company_id,x.version,x.status,e.branch_id,e.department_id,
        CASE WHEN iam_same_person(p.user_id,?,x.company_id) THEN 1 ELSE 0 END is_owner
      FROM benefit_elections x
      JOIN hr_people p ON p.id=x.person_id AND p.company_id=x.company_id JOIN hr_engagements e ON e.id=x.engagement_id AND e.company_id=x.company_id
      WHERE x.id=? AND x.company_id=?`;
    const plans = registry();
    expect(plans).toContain(dependents);
    expect(plans).toContain(elections);
    expect(plans).toContain('benefits_rd_attachment_benefit_dependents');
    expect(plans).toContain('benefits_rd_attachment_benefit_elections');
    readOnly(dependents);
    readOnly(elections);
  });

  test('the adapter delegates both reads to the native registry with no inline SQL', () => {
    const text = src('attachments-sensitive-facts.ts');
    expect(text).not.toContain('sensitiveFactSelect');
    expect(text).not.toMatch(/SELECT (d|x)\.company_id,(d|x)\.version/);
    expect(text).not.toContain('benefitDependentParticipants');
    expect(text).not.toContain('benefitElectionParticipants');
    expect(text.match(/nativeBenefitReadFirst<SensitiveFact>/g) ?? []).toHaveLength(2);
    expect(text.match(/\[facts\.userId,facts\.targetId,facts\.companyId\]/g) ?? []).toHaveLength(2);
    expect(text).toContain('benefits_rd_attachment_benefit_dependents');
    expect(text).toContain('benefits_rd_attachment_benefit_elections');
    expect(text).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
});

describe('Benefits read-tail r12 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r12 BEFORE=60 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(60);
  });
});
