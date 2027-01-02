import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectHead = 'SELECT {projection}{tail}';
const selectProjection = (projection: string, tail = '') =>
  selectHead.replace('{projection}', () => projection).replace('{tail}', () => tail);

// Exact pre-dedupe literals copied verbatim from the r33/r37/r41/r42 baselines
// (BEFORE=26). Only owner-local columns, closed tails and bound lists vary.
const SCOPE = 'SELECT ?::text company_id';
const WORKFORCE = 'SELECT ?::text company_id,?::text branch_id,?::text department_id';
const WORKFORCE_COLUMNS = ',?::text branch_id,?::text department_id';
const PROJECTION_BINDINGS = 'SELECT * FROM customer_access_bindings WHERE email=?';
const PROJECTION_SUPPORT = (table: string) => `SELECT * FROM customer_portal_support_${table}`;
const financeParties = 'SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties';
const IDENTITY_ORIGINAL = `SELECT e.id,e.change_id,e.action,e.customer_version,e.created_at,e.version,c.status change_status,c.version change_version,p.name customer_name,p.code customer_code
  FROM customer_identity_change_events e
  JOIN customer_identity_changes c ON c.id=e.change_id
  JOIN (${financeParties}) p ON p.id=c.customer_id AND p.company_id=c.company_id AND p.kind='customer'
  WHERE c.company_id=? AND e.created_at>=? AND e.created_at<?`;
const DUPLICATE_ORIGINAL = `SELECT r.id,l.name left_name,l.code left_code,q.name right_name,q.code right_code,r.status,r.created_at,r.updated_at,r.version
    FROM customer_duplicate_reviews r
    JOIN (${financeParties}) l ON l.id=r.left_customer_id AND l.company_id=r.company_id AND l.kind='customer'
    JOIN (${financeParties}) q ON q.id=r.right_customer_id AND q.company_id=r.company_id AND q.kind='customer'`;
const IDENTITY_COLS = 'e.id,e.change_id,e.action,e.customer_version,e.created_at,e.version,c.status change_status,c.version change_version,p.name customer_name,p.code customer_code';
const IDENTITY_TAIL = `
  FROM customer_identity_change_events e
  JOIN customer_identity_changes c ON c.id=e.change_id
  JOIN (${financeParties}) p ON p.id=c.customer_id AND p.company_id=c.company_id AND p.kind='customer'
  WHERE c.company_id=? AND e.created_at>=? AND e.created_at<?`;
const DUPLICATE_COLS = 'r.id,l.name left_name,l.code left_code,q.name right_name,q.code right_code,r.status,r.created_at,r.updated_at,r.version';
const DUPLICATE_TAIL = `
    FROM customer_duplicate_reviews r
    JOIN (${financeParties}) l ON l.id=r.left_customer_id AND l.company_id=r.company_id AND l.kind='customer'
    JOIN (${financeParties}) q ON q.id=r.right_customer_id AND q.company_id=r.company_id AND q.kind='customer'`;
const SOURCE_COLS = 'request.*,binding.version binding_version,binding.created_by binding_prepared_by,binding.email,binding.status,binding.expires_at,original.branch_id,original.department_id,original.state,original.version order_version,jsonb_build_array(to_jsonb(request),to_jsonb(binding),to_jsonb(identity),to_jsonb(original))::text image';
const SOURCE_TAIL = `JOIN customer_access_bindings binding ON binding.id=request.binding_id AND binding.company_id=request.company_id AND binding.order_id=request.order_id AND binding.customer_id=request.customer_id JOIN customer_access_identities identity ON identity.binding_id=binding.id AND identity.user_id=request.user_id AND identity.email=binding.email JOIN commerce_orders original ON original.id=request.order_id AND original.company_id=request.company_id AND original.party_id=request.customer_id AND original.kind IN ('quote','sales') WHERE request.id=? AND request.action='request_support'`;
const THREADS_COLS = 'request.id,request.created_at,request.note,response.id response_id,response.response_version,response.message,response.created_at published_at,ack.created_at acknowledged_at,closure.created_at closed_at';
const THREADS_TAIL = 'LEFT JOIN LATERAL(SELECT * FROM customer_portal_support_responses response WHERE response.request_id=request.id ORDER BY response.response_version DESC LIMIT 1) response ON true LEFT JOIN customer_portal_support_acknowledgements ack ON ack.request_id=request.id AND ack.response_id=response.id LEFT JOIN customer_portal_support_closures closure ON closure.request_id=request.id WHERE request.binding_id=? AND request.action=\'request_support\' AND (?::text IS NULL OR request.user_id=?) ORDER BY request.created_at,request.id';
const SOURCE_ORIGINAL = `SELECT ${SOURCE_COLS} FROM customer_portal_actions request ${SOURCE_TAIL}`;
const THREADS_ORIGINAL = `SELECT ${THREADS_COLS} FROM customer_portal_actions request ${THREADS_TAIL}`;

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Customer Authority read-tail r43 universal-head delegation family', () => {
  test('renders byte-identically to every pre-dedupe literal', () => {
    expect(selectProjection('id')).toBe('SELECT id');
    expect(selectProjection('?::text company_id')).toBe(SCOPE);
    expect(selectProjection(`?::text company_id${WORKFORCE_COLUMNS}`)).toBe(WORKFORCE);
    expect(SCOPE).toBe(WORKFORCE.slice(0, SCOPE.length));
    expect(selectProjection('* FROM customer_access_bindings WHERE email=?')).toBe(PROJECTION_BINDINGS);
    for (const table of ['responses', 'acknowledgements', 'closures']) {
      expect(selectProjection(`* FROM customer_portal_support_${table}`)).toBe(PROJECTION_SUPPORT(table));
    }
    const identity = selectProjection(`${IDENTITY_COLS}${IDENTITY_TAIL}`);
    const duplicate = selectProjection(`${DUPLICATE_COLS}${DUPLICATE_TAIL}`);
    expect(identity).toBe(IDENTITY_ORIGINAL);
    expect(duplicate).toBe(DUPLICATE_ORIGINAL);
    expect(selectProjection(`${SOURCE_COLS} FROM customer_portal_actions request ${SOURCE_TAIL}`)).toBe(SOURCE_ORIGINAL);
    expect(selectProjection(`${THREADS_COLS} FROM customer_portal_actions request ${THREADS_TAIL}`)).toBe(THREADS_ORIGINAL);
    const owner43 = src('owner_read_sql.rs');
    expect(owner43).toContain('::text company_id');
    expect(owner43).toContain('customer_portal_actions request');
    expect(owner43).toContain('SQL_RD_EXEC_IDENTITY_READ');
    for (const sql of [
      SCOPE, WORKFORCE, PROJECTION_BINDINGS,
      ...['responses', 'acknowledgements', 'closures'].map(PROJECTION_SUPPORT),
      identity, duplicate, SOURCE_ORIGINAL, THREADS_ORIGINAL,
    ]) readOnly(sql);
  });

  test('one universal head, four delegating named helpers', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-head-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read_head.rs'))).toBe(false);

    for (const retired of [
      'customer-authority-read-tail-r33-sources.ts',
      'customer-authority-read-tail-r37-sources.ts',
      'customer-authority-read-tail-r41-sources.ts',
      'customer-authority-read-tail-r42-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
  });

  test('pinned callers keep prepared statements, binds, locks, native kinds and eligibility', () => {
    const obligations = src('package-obligations.ts');
    expect(obligations.match(/companyScopeSelect\(/g) ?? []).toHaveLength(0);
    expect(obligations).toContain("'customer_authority_rd_package_obligation_facts'");
    expect(obligations).not.toContain('CA_RD_PACKAGE_OBLIGATION_FACTS');
    expect(obligations).toContain("nativeCustomerAuthorityLock(database,CA_LOCK_COMMAND_LEDGER).run()");

    const gate = src('portal-release-gate.ts');
    expect(gate).toContain("'customer_authority_rd_portal_release_allowed'");
    expect(gate).not.toContain('CA_RD_PORTAL_RELEASE_ALLOWED');
    expect(gate).not.toContain('companyScopeSelect');
    expect(gate).not.toContain('releaseGateRead(');

    const read = src('attachment-read.ts');
    expect(read).toContain('identityAccessWorkforceActorScope');
    expect(read).not.toContain('companyScopeSelect');
    expect(read).not.toContain('existenceProbe(');

    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-projection-unit.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain('SQL_RD_PORTAL_PROJECTION_CORE');
    const support = src('portal-support-sources.ts');
    expect(support).not.toContain('portalSupportResponsesSource');
    expect(support).not.toContain('portalSupportSettlementSources');
    expect(support).not.toContain('allColumnsProjection');
    expect(support).toContain('CA_LOCK_PORTAL_SUPPORT_SOURCES');
    expect(support).toContain('export function portalSupportSourceReadLocks');

    const exec = src('executive-main-evidence-sources.ts');
    expect(exec).not.toContain('evidenceSource(');
    expect(exec).not.toContain('.bind(');
    expect(exec).toContain("'customer_authority_rd_exec_duplicate_search'");
    expect(exec).toContain("'customer_authority_rd_exec_identity_search'");

    // The portal support thread command plane is native-owned; its former
    // TypeScript adapter is retired.
    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-support.ts'))).toBe(false);

    expect(src('portal-access.ts')).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_LOCK');
    expect(src('portal-access.ts')).toContain('nativePortalReadFirst');
    expect(src('portal-source-locks.ts')).toContain('CA_LOCK_PORTAL_SOURCES');
    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-purchase-binding-source.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain(`AND o.kind IN ('sales','quote') `);
    expect(existsSync(resolve(srcRoot, 'adapters', 'assignment-eligibility-source.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'manager-eligibility.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain("iam_role_allows(a.role,a.company_id,'commerce.approve')");
    expect(src('native-owner-read.ts')).toContain('export');
  });

  test('r21-r42 heads stay pinned; locks, native kinds and eligibility untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    for (const name of [
      'portal-access.ts', 'portal-source-locks.ts', 'package-obligations.ts',
    ]) {
      expect(src(name), name).not.toMatch(/selectProjection\(|supportRequestRead\(|evidenceSource\(/);
    }
    for (const retired of [
      'assignment-eligibility-source.ts',
      'manager-eligibility.ts',
      'customer-authority-read-sql.ts',
      'package-obligation-sql.ts',
      'customer-authority-read-tail-r31-sources.ts',
      'customer-authority-read-tail-r32-sources.ts',
      'customer-authority-read-tail-r45-sources.ts',
      'customer-authority-read-tail-r23-sources.ts',
      'customer-authority-read-tail-r24-sources.ts',
      'customer-authority-read-tail-r26-sources.ts',
      'customer-authority-read-tail-r27-sources.ts',
      'customer-authority-read-tail-r28-sources.ts',
      'customer-authority-read-tail-r29-sources.ts',
      'customer-authority-read-tail-r30-sources.ts',
      'customer-authority-read-tail-r33-sources.ts',
      'customer-authority-read-tail-r34-sources.ts',
      'customer-authority-read-tail-r35-sources.ts',
      'customer-authority-read-tail-r36-sources.ts',
      'customer-authority-read-tail-r37-sources.ts',
      'customer-authority-read-tail-r41-sources.ts',
      'customer-authority-read-tail-r42-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
  });

  test('retirement:ts-statements is strictly below the recorded BEFORE=26', () => {
    const files: string[] = [];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(srcRoot);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT/g) ?? []).length, 0);
    expect(total).toBeLessThan(26);
    expect(total).toBe(0);
  });
});
