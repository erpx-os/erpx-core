import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import {
  planIdentityControlRead,
  setIdentityControlReadForTest,
} from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const placeholders = (s: string) => (s.match(/\?/g) ?? []).length;

// Verbatim pre-cut statements. These SHA-256 values are byte-identity oracles
// only, never live query sources.
const ORACLES = [
  {
    name: 'workflow approver assignment',
    kind: 'pc_assignment_workflow_approver',
    symbol: "'pc_assignment_workflow_approver'",
    sql: `EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND id=? AND iam_role_allows(role,company_id,'workflow.'||?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))`,
    bytes: 484,
    binds: 7,
    sha: '7b7b0364da7cd7b43005f1ce9274a928c26e8412245c50bfc8ce22e6a6c3675f',
    values: ['company-1', 'assignment-1', 'workflow.people_manager', 1_700_000_000_000, 1_700_000_001_000, null, 'department-1'],
    file: 'adapters/workflow-approvals-facts.ts',
  },
  {
    name: 'lifecycle clearance assignment',
    kind: 'pc_assignment_lifecycle_clearance',
    symbol: "'pc_assignment_lifecycle_clearance'",
    sql: `EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (?::text IS NULL OR iam_role_allows(role,company_id,?)) AND (? NOT IN ('payroll','finance','directory') OR scope_kind='holding'))`,
    bytes: 287,
    binds: 5,
    sha: 'a3ef513eb1fa247a06be04efeb0cab2f7a744c04b97d746468e73aafa8dd566a',
    values: ['company-1', 'user-1', null, null, 'equipment'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
  {
    name: 'payroll mapping review',
    kind: 'pc_payroll_mapping_review',
    symbol: "'pc_payroll_mapping_review'",
    sql: `EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "pay_group_id", "chart_id", "accounts_json", "status", "version", "created_by", "approved_by", "created_at", "updated_at" FROM hr_payroll_account_mappings) hr_payroll_account_mappings WHERE id=? AND company_id=? AND status='draft' AND version=? AND NOT iam_same_person(created_by,?,company_id))`,
    bytes: 343,
    binds: 4,
    sha: '7d313454da115da1e1d794e39f1561778ad90d54931679a07314b6a8f4d16925',
    values: ['mapping-1', 'company-1', 3, 'user-1'],
    file: 'adapters/payroll-owner-facts.ts',
  },
  {
    name: 'payroll run review',
    kind: 'pc_payroll_run_review',
    symbol: "'pc_payroll_run_review'",
    sql: `EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "pay_group_id", "country_pack_id", "period_start", "period_end", "pay_date", "currency", "mode", "status", "revision", "totals_json", "input_digest", "error_message", "version", "created_by", "approved_by", "posted_by", "created_at", "updated_at", "scope_engagement_id", "submitted_by", "submitted_digest", "submitted_at", "adjustment_of_run_id" FROM hr_payroll_runs) hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status='in_review' AND submitted_by IS NOT NULL AND NOT iam_same_person(submitted_by,?,company_id) AND submitted_digest=input_digest AND input_digest IS NOT NULL)`,
    bytes: 641,
    binds: 4,
    sha: '80a7f4d51d6d582ea2e22074d0c91f7e57701d498db70d6e5d66782e8f1577f3',
    values: ['run-1', 'company-1', 3, 'user-1'],
    file: 'adapters/payroll-owner-facts.ts',
  },
  {
    name: 'payroll batch review',
    kind: 'pc_payroll_batch_review',
    symbol: "'pc_payroll_batch_review'",
    sql: `EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "source_type", "source_id", "currency", "status", "format_code", "file_key", "file_checksum", "total_minor", "version", "created_by", "approved_by", "exported_at", "created_at", "updated_at", "bank_account_id", "retry_requested_by" FROM hr_payment_batches) hr_payment_batches WHERE id=? AND company_id=? AND version=? AND status='draft' AND NOT iam_same_person(COALESCE(retry_requested_by,created_by),?,company_id))`,
    bytes: 464,
    binds: 4,
    sha: '7df74b1d378254c5695b230ebdbbea0e3c2a588fc124304d919e25006f8b29a4',
    values: ['batch-1', 'company-1', 3, 'user-1'],
    file: 'adapters/payroll-owner-facts.ts',
  },
  {
    name: 'technology group probe',
    kind: 'pc_um_group_technology',
    symbol: "'pc_um_group_technology'",
    sql: `SELECT 1 FROM um_groups WHERE company_id=$1 AND id=$2 AND NOT (definition->>'archived')::boolean AND um_person_in_unit($1,$3,definition->>'scopeNodeId')`,
    bytes: 152,
    binds: 0,
    sha: '0488a1b0bdf6f608191463b89ffcd78c9fcc7a7ca8e59ecb4b84c3703e149a6b',
    values: ['company-1', 'group-1', 'person-1'],
    file: 'adapters/technology.ts',
  },
  {
    name: 'lifecycle group probe',
    kind: 'pc_um_group_lifecycle',
    symbol: "'pc_um_group_lifecycle'",
    sql: `SELECT 1 FROM um_groups WHERE company_id=$1 AND id=$2 AND NOT (definition->>'archived')::boolean`,
    bytes: 96,
    binds: 0,
    sha: 'caf1101d48a7b15908e6fc706acf815585c3477d81b9c74933a906476ebedbdf',
    values: ['company-1', 'group-1'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
  {
    name: 'protected person owner',
    kind: 'pc_protected_person_owner',
    symbol: "'pc_protected_person_owner'",
    sql: `SELECT 1 FROM assignments a LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id WHERE a.company_id=? AND people_person_user(?,?,a.user_id) AND a.revoked_at IS NULL AND (a.role='holding_owner' OR m.login_policy='emergency')`,
    bytes: 247,
    binds: 3,
    sha: '50de49d86ab300dc9769862ceff5001cc2e0ce0fd5626ecbd31ba391c1e0e686',
    values: ['company-1', 'company-1', 'person-1'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
  {
    name: 'protected person guard',
    kind: 'pc_protected_person_guard',
    symbol: "'pc_protected_person_guard'",
    sql: `NOT people_person_user(?,?,?) AND NOT EXISTS(SELECT 1 FROM assignments a LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id WHERE a.company_id=? AND people_person_user(?,?,a.user_id) AND a.revoked_at IS NULL AND (a.role='holding_owner' OR m.login_policy='emergency'))`,
    bytes: 293,
    binds: 6,
    sha: 'ff34c1412456bb4aa76755ed3964bf7494ff6e044127c1e304fca9466394bd9b',
    values: ['company-1', 'person-1', 'user-1', 'company-1', 'company-1', 'person-1'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
] as const;

// Cross-owner Collaboration guard retained because its caller composes the same
// assertion string with a dynamic team suffix.
const MESSAGING =
  'EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=${alias}.company_id AND a.user_id=? AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)';

describe('Identity access read-tail r45 byte oracles', () => {
  test('the nine retired assignment, group and person statements carry their recorded SHA-256', () => {
    for (const o of ORACLES) {
      expect(Buffer.byteLength(o.sql), o.name).toBe(o.bytes);
      expect(placeholders(o.sql), o.name).toBe(o.binds);
      expect(sha256(o.sql), o.name).toBe(o.sha);
      expect(o.sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    expect(Buffer.byteLength(MESSAGING)).toBe(267);
    expect(placeholders(MESSAGING)).toBe(1);
    expect(sha256(MESSAGING)).toBe('db3eddeef1284e48d1f1e4e21dafd54150ed150c9272db35123a4562fbe7fe93');
  });

  test('the Rust registry pins the same bytes, hashes and closed bind schemas', () => {
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain('retirement_plans_pin_assignment_group_and_person_reads');
    expect(port).toContain('Bind::TextOrNull');
    for (const o of ORACLES) {
      expect(port, o.name).toContain(`pub const ${o.kind.toUpperCase()}: &str`);
      expect(port, o.name).toContain(o.sql.replace(/"/g, '\\"'));
      expect(port, o.name).toContain(o.sha);
    }
  });

  test('the TypeScript client mirrors every kind, hash and bind schema', () => {
    const client = read('adapters/native-control-read-plan.ts');
    for (const o of ORACLES) {
      expect(client, o.name).toContain(o.kind);
      expect(client, o.name).toContain(o.sha);
      expect(client, o.name).toContain(`[${o.symbol}]:`);
    }
    expect(client).toContain(`type Bind = 'text' | 'int' | 'positive-int' | 'text-or-null' | 'int-or-null' | 'json';`);
    expect(client).toContain('export function planIdentityGuard(');
  });
});

describe('Identity access read-tail r45 plan wiring', () => {
  afterEach(() => setIdentityControlReadForTest(undefined));

  test('the shared r30 builders and their file are gone; callers plan fixed kinds', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-family-r30.ts'))).toBe(false);
    for (const o of ORACLES) {
      const source = read(o.file);
      expect(source, `${o.file} still inlines ${o.name}`).not.toContain(o.sql);
    }
    const approvals = read('adapters/workflow-approvals-facts.ts');
    expect((approvals.match(/planIdentityGuard\(/g) ?? []).length).toBe(4);
    expect(approvals).toContain("'pc_assignment_workflow_approver'");
    const lifecycle = read('adapters/people-lifecycle-facts.ts');
    expect((lifecycle.match(/planIdentityGuard\(/g) ?? []).length).toBe(3);
    expect((lifecycle.match(/planIdentityControlRead\(/g) ?? []).length).toBe(11);
    for (const kind of [
      'pc_assignment_lifecycle_clearance',
      'pc_protected_person_guard',
      'pc_protected_person_owner',
      'pc_um_group_lifecycle',
      'pc_lifecycle_gpo_accounts',
      'pc_lifecycle_preview_assignments',
      'pc_lifecycle_work_reviews',
      'pc_lifecycle_role_revision',
      'pc_lifecycle_connection_probe',
      'pc_lifecycle_group_probe',
      'pc_lifecycle_review_case_probe',
      'pc_lifecycle_revoke_case_assignments_pg',
      'pc_same_person_query',
    ])
      expect(lifecycle).toContain(kind);
    const payroll = read('adapters/payroll-owner-facts.ts');
    expect((payroll.match(/planIdentityGuard\(/g) ?? []).length).toBe(3);
    for (const kind of ["'pc_payroll_batch_review'", "'pc_payroll_mapping_review'", "'pc_payroll_run_review'"])
      expect(payroll).toContain(kind);
    const technology = read('adapters/technology.ts');
    expect((technology.match(/planIdentityControlRead\(/g) ?? []).length).toBe(14);
    expect(technology).toContain('pc_um_group_technology');
    expect(technology).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
  });

  test('the Collaboration caller keeps its byte-pinned retained tail', () => {
    const source = read('adapters/collaboration-messaging-authorization.ts');
    expect(source).toContain("'pc_guard_messaging_active_account_head'");
    expect(source).toContain('${alias}.company_id AND a.user_id=? AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)');
    expect(read('adapters/control_read_plan.rs')).toContain('EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=');
    expect(source).toContain('messagingActiveAccountSql');
    expect(source).not.toContain('planIdentityControlRead(');
  });

  test('each kind plans only through a verified reply, including numbers and nulls', async () => {
    for (const o of ORACLES) {
      setIdentityControlReadForTest(async (_kind, values) => ({ sql: o.sql, values: [...values] }));
      const planned = await planIdentityControlRead(o.kind, o.values);
      expect(planned.sql, o.name).toBe(o.sql);
      expect(planned.values, o.name).toEqual(o.values);
    }
    setIdentityControlReadForTest(async () => ({ sql: 'SELECT 1', values: ['company-1'] }));
    await expect(planIdentityControlRead('pc_protected_person_owner', ['company-1', 'company-1', 'person-1'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_RESPONSE_INVALID',
    });
    await expect(planIdentityControlRead('pc_protected_person_owner', ['company-1', 'company-1'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_INVALID',
    });
    await expect(planIdentityControlRead('pc_assignment_workflow_approver', [
      'company-1', 'assignment-1', null, 1_700_000_000_000, 1_700_000_000_000, null, null,
    ])).rejects.toMatchObject({ code: 'IDENTITY_CONTROL_READ_INVALID' });
    await expect(planIdentityControlRead('pc_payroll_run_review', [
      'run-1', 'company-1', 1.5, 'user-1',
    ])).rejects.toMatchObject({ code: 'IDENTITY_CONTROL_READ_INVALID' });
  });

  test('the native owner registry stays read-only and earlier plan kinds are untouched', () => {
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
    const port = read('adapters/control_read_plan.rs');
    for (const kind of [
      'PC_DIAGNOSIS_ASSIGNMENTS',
      'PC_WORKFLOW_ACTIVE_CONTEXT',
      'PC_QUEUED_ASSIGNMENT_VERSION',
      'PC_PREF_SESSION_SHARE',
      'PC_WORKER_STARTUP_MEMBERS',
    ])
      expect(port, kind).toContain(kind);
  });
});

describe('Identity access read-tail r45 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(360);
    expect(total).toBe(0);
  });
});
