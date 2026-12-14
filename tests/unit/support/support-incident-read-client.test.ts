import { describe, expect, it, vi } from 'vitest';
import { readFile } from 'node:fs/promises';
import { readFileSync, readdirSync, existsSync } from 'node:fs';

vi.mock('server-only', () => ({}));
vi.mock('@erpx/support-server/adapters/support-incident-read', () => ({
  getSupportIncident: vi.fn(),
  supportIncidentReadPredicate: vi.fn(),
}));

import { finalRootOwnerProjectionSources as identityAccessProjections } from '@erpx/identity-access-server/public/final-root-owner-projection-sources';
import { finalRootOwnerProjectionSources as payrollProjections } from '@erpx/people-payroll-server/public/final-root-owner-projection-sources';

/** Inlined oracle: the retired `supportRecipientEligibility` rendering. */
const retiredRecipientEligibility = () => `EXISTS(SELECT 1 FROM (${identityAccessProjections.assignments}) a JOIN (${payrollProjections.hr_people}) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (${payrollProjections.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))`;

/** Exact retired ticket-identity guard renderer. */
const ticketGuardExistsSql = (predicate: string) =>
  `EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=? AND ${predicate})`;

describe('bounded Support incident read client retired to the native port', () => {
  it('keeps only the getSupportIncident re-export on the public surface', () => {
    const surface = readFileSync(new URL('../../../modules/support/server/src/public/support-incident-read.ts', import.meta.url), 'utf8');
    expect(surface).toContain('getSupportIncident');
    expect(surface).not.toContain('createSupportIncidentReadClient');
    expect(surface).not.toContain('projectSupportIncidentRead');
    expect(surface).not.toContain('SupportIncidentReadPort');
    expect(surface).not.toContain('SUPPORT_INCIDENT_READ_STATUSES');
  });
});

describe('Support incident read-tail r16 canonical projection', () => {
  const src = (name: string) =>
    readFile(new URL(`../../../modules/support/server/src/${name}`, import.meta.url), 'utf8');

  it('retires the incident eligibility projection wrapper', async () => {
    const source = await src('adapters/support-incident-read.ts');
    expect(source).not.toContain('incidentEligibilitySelect');
    expect(source).not.toContain('eligibilitySelect');
    expect(source).toContain('supportIncidentReadPredicate');
    expect(source).toContain("nativeSupportReadFirst<Row>('support_rd_incident_by_id'");
    expect(source).not.toMatch(/EXISTS\(SELECT 1 FROM \(\$\{identity_accessProjectionSources\.assignments\}\) m WHERE/);
    expect(source).not.toMatch(/\(SELECT COUNT\(DISTINCT m\.user_id\) FROM/);
  });

  it('retires the TS eligibility fragment owner; predicates carry bind order only', async () => {
    const { existsSync } = await import('node:fs');
    const root = new URL('../../../modules/support/server/src/adapters/', import.meta.url);
    expect(existsSync(new URL('eligibility-projection-sources.ts', root))).toBe(false);
    expect(existsSync(new URL('read-tail-r45-sql.ts', root))).toBe(false);
    for (const name of ['adapters/support-ticket-read.ts', 'adapters/support-incident-read.ts']) {
      const text = await src(name);
      expect(text, name).not.toContain('supportAssignmentAccessSql');
      expect(text, name).not.toContain('SELECT ');
    }
  });

  it('composes the shared eligibility fragments in every remaining TS Support read tail', async () => {
    const names = [
      'adapters/support-ticket-read-sources.ts',
      'adapters/support-sla.ts',
    ];
    for (const name of names) {
      const text = await src(name);
      expect(text, name).not.toMatch(/EXISTS\(SELECT 1 FROM \(\$\{identity_accessProjectionSources\.assignments\}\) m WHERE/);
      expect(text, name).not.toMatch(/\(SELECT COUNT\(DISTINCT m\.user_id\) FROM/);
    }
    expect(await src('adapters/support-ticket-read-sources.ts')).not.toContain('supportReviewerCountSql');
    const sla = await src('adapters/support-sla.ts');
    expect(sla).toContain('ERPX_NATIVE_SUPPORT_READ_CONFIG');
    expect(sla).not.toContain('SUPPORT_RD_SLA_POLICY_WORK');
    expect(sla).toContain('/support/sla/policies');
    expect(sla).not.toContain('supportEligibleFlagSql(');
    expect(sla).not.toContain('supportReviewerCountSql(');
    const alerts = await src('adapters/support-sla-alerts.ts');
    expect(alerts).toContain("'support_rd_sla_alerts'");
  });

  it('retirement:ts-statements stays strictly below the r17 BEFORE=91 baseline', () => {
    const root = new URL('../../../modules/support/server/src/', import.meta.url);
    let total = 0;
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const child = new URL(`${entry.name}${entry.isDirectory() ? '/' : ''}`, dir);
        if (entry.isDirectory()) walk(child);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(child, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(91);
  });

  it('composes the projection in both incident readers with no local copy', async () => {
    const byId = await src('adapters/support-incident-read.ts');
    const work = await src('adapters/support-incidents.ts');
    expect(byId).toContain("nativeSupportReadFirst<Row>('support_rd_incident_by_id', [a.userId, id, ...args(a), ...supportIncidentReadPredicate(a).bindings], write)");
    expect(work).toContain('nativeSupportReadAll<Row>("support_rd_incident_work", [a.userId, ...args(a), ...permission.bindings], write)');
    expect(work).not.toContain('owner_eligible');
    expect(work).not.toContain('reviewer_eligible');
  });

  it('no longer re-exports the retired helper from the owner public surface', async () => {
    const surface = await src('public/support-incident-read.ts');
    expect(surface).not.toContain('incidentEligibilitySelect');
  });
});

describe('Support ticket read-tail r17 canonical eligibility projection', () => {
  const src = (name: string) =>
    readFile(new URL(`../../../modules/support/server/src/${name}`, import.meta.url), 'utf8');

  it('retires the ticket eligibility projection wrapper', async () => {
    const source = await src('adapters/support-ticket-read.ts');
    expect(source).not.toContain('ticketEligibilitySelect');
    expect(source).not.toContain('eligibilitySelect');
    expect(source).toContain('supportTicketReadPredicate');
    expect(source).not.toMatch(/CASE WHEN \$\{ownerEligible\} THEN 1 ELSE 0 END owner_eligible/g);
  });

  it('keeps the by-id reader native and routes the work list through its native kind', async () => {
    const byId = await src('adapters/support-ticket-read.ts');
    const work = await src('adapters/support.ts');
    expect(byId).toContain("nativeSupportReadFirst<Row>('support_rd_ticket_by_id', [id, ...args(a), ...supportTicketReadPredicate(a).bindings], write)");
    expect(work).toContain('nativeSupportReadAll<Row>("support_rd_ticket_work", [...args(a), ...supportTicketReadPredicate(a).bindings], write)');
    expect(work).not.toContain('${ticketEligibilitySelect(eligible, reviewers)}');
    expect(work).not.toContain('owner_eligible');
    expect(work).not.toContain('reviewer_count');
  });

  it('no longer re-exports the retired helper from the owner public surface', async () => {
    const surface = await src('public/support-ticket-read.ts');
    expect(surface).not.toContain('ticketEligibilitySelect');
  });
});

describe('Support evidence read-tail r18 canonical eligibility witness', () => {
  const src = (name: string) =>
    readFile(new URL(`../../../modules/support/server/src/${name}`, import.meta.url), 'utf8');

  it('keeps one canonical evidence eligibility witness projection', async () => {
    const source = await src('adapters/support-evidence.ts');
    expect(source).toContain('support_rd_evidence_eligibility');
    expect(source).toContain("nativeSupportReadFirst('support_rd_evidence_eligibility'");
    expect(source).not.toContain('ticketByIdSql');
    expect(source).not.toContain('ticketGuardExistsSql');
    expect(existsSync(new URL('../../../modules/support/server/src/adapters/ticket-guard-sources.ts', import.meta.url))).toBe(false);
  });

  it('the native evidence guard conditions equal the retired literals byte-for-byte', async () => {
    const registry = await src('adapters/native_support_read_sql.rs');
    const condition = (name: string): string => {
      const match = registry.match(new RegExp(`const GUARD_${name}: NativeSupportGuard = NativeSupportGuard \\{\\s*kind: [^,]+,\\s*condition: (\"(?:[^\"\\\\]|\\\\.)*\"),`));
      if (!match) throw new Error(`missing GUARD_${name}`);
      return JSON.parse(match[1]!) as string;
    };
    const eligible = retiredRecipientEligibility();
    const predicate = `t.company_id=? AND t.version=? AND t.status IN ('open','in_progress','waiting_customer') AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?)`;
    expect(condition('EVIDENCE_MANAGER')).toBe(ticketGuardExistsSql(`${predicate} AND ${eligible.replaceAll('t.owner_id', '?::text')}`));
    expect(condition('EVIDENCE_OWNER')).toBe(ticketGuardExistsSql(`${predicate} AND ${eligible} AND t.owner_id=?`));
  });

  it('composes the witness in the retained evidence guard with no local copy', async () => {
    const source = await src('adapters/support-evidence.ts');
    expect(source.match(/nativeSupportReadFirst\('support_rd_evidence_eligibility'/g)).toHaveLength(1);
    expect(source.match(/eligible\(runtime, a, id\)/g)).toHaveLength(1);
    expect(source).not.toContain('supportEvidence(');
    expect(source.match(/eligible\(/g)?.length ?? 0).toBeGreaterThanOrEqual(1);
    expect(source).toContain('nativeSupportGuard');
    expect(source).not.toContain("prepare(`SELECT 1 AS ok FROM support_tickets");
  });
});

describe('Support ticket-portal image read-tail r17 parameterized-family dedupe', () => {
  const src = (name: string) =>
    readFile(new URL(`../../../modules/support/server/src/${name}`, import.meta.url), 'utf8');

  it('retires the bound-row image renderer into complete native kinds', async () => {
    const registry = await src('adapters/native_support_read_sql.rs');
    expect(registry).toContain('support_rd_ticket_portal_image_full');
    expect(registry).toContain('support_rd_ticket_portal_image_core');
    expect(registry).toContain('(SELECT jsonb_array_elements_text(?::jsonb))');
    expect(existsSync(new URL('../../../modules/support/server/src/adapters/ticket-portal-image-sql.ts', import.meta.url))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the r17 BEFORE=86 baseline', () => {
    const root = new URL('../../../modules/support/server/src/', import.meta.url);
    let total = 0;
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const child = new URL(`${entry.name}${entry.isDirectory() ? '/' : ''}`, dir);
        if (entry.isDirectory()) walk(child);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(child, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(86);
  });
});

describe('native Support incident read port', () => {
  const src = (name: string) =>
    readFileSync(new URL(`../../../modules/support/server/src/${name}`, import.meta.url), 'utf8');

  it('owns one SELECT-only, scope-filtered projection with no writer or transaction', () => {
    const adapter = src('adapters/incident.rs');
    expect(adapter).toContain('pub async fn read_incident(');
    expect(adapter).toContain('"SELECT id,version,status,title FROM support_incidents');
    expect(adapter).toMatch(/WHERE id=\$1 AND company_id=\$2/);
    expect(adapter).toContain('($3::text IS NULL OR branch_id=$3)');
    expect(adapter).toContain('($4::text IS NULL OR department_id=$4)');
    expect(adapter).toContain('.fetch_optional(pool)');
    expect(adapter).not.toMatch(/\.(begin|commit|rollback)\(/);
    expect(adapter).not.toMatch(/\b(INSERT INTO|UPDATE |DELETE FROM)\b/);
  });

  it('fails closed on id, authority and scope before the projection is returned', () => {
    const adapter = src('adapters/incident.rs');
    expect(adapter).toContain('pub fn scoped_incident_id(');
    for (const code of [
      'SUPPORT_INCIDENT_ID_INVALID',
      'SUPPORT_INCIDENT_READ_UNAVAILABLE',
      'SUPPORT_INCIDENT_READ_REQUIRED',
      'SUPPORT_INCIDENT_NOT_FOUND',
    ]) {
      expect(adapter).toContain(code);
    }
    const app = src('application/incident.rs');
    expect(app).toContain('pub trait IncidentReadPorts');
    expect(app).toContain('pub async fn get_incident_read');
    expect(app).toContain('row.validate()?');
  });

  it('exposes exactly the five-field bounded row across the owner boundary', () => {
    const app = src('application/incident.rs');
    expect(app).toContain('pub struct IncidentRead {');
    for (const field of [
      'id: String',
      'version: i64',
      'status: String',
      'title: String',
      'href: String',
    ]) {
      expect(app).toContain(field);
    }
    expect(app).toMatch(/#\[serde\(deny_unknown_fields\)\]/);
    const surface = src('public/incident.rs');
    expect(surface).toContain('get_incident_read');
    expect(surface).toContain('IncidentReader');
    expect(surface).toContain('IncidentReadScope');
  });

  it('keeps the TypeScript consumer free of statement text and prepare calls', () => {
    const surface = src('public/support-incident-read.ts');
    expect(surface).toContain('getSupportIncident');
    expect(surface).not.toContain('createSupportIncidentReadClient');
    expect(surface).not.toContain('projectSupportIncidentRead');
    expect(surface).not.toContain('SELECT ');
    expect(surface).not.toContain('prepare(');
    expect(surface).not.toContain('nativeSupportReadFirst');
  });
});
