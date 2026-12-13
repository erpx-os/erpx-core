import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import {
  planIdentityControlRead,
  setIdentityControlReadForTest,
} from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-cut statements in the native positional dialect. The retired
// TypeScript literals carried the same bytes with qmark placeholders and the
// same bind order; the company_id bind position is unchanged in both.
// SHA-256 values are byte-identity oracles only, never live query sources.
const ORACLES = [
  {
    name: 'pos assignment lock read',
    kind: 'pc_pos_assignment_lock',
    symbol: "'pc_pos_assignment_lock'",
    sql: 'SELECT id FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND role=$4 AND revoked_at IS NULL AND valid_from<=$5 AND valid_until>$6 AND (scope_kind=\'holding\' OR (scope_kind=\'branch\' AND scope_node_id=$7)) FOR SHARE',
    bytes: 227,
    sha: 'eb6a07880e0f49c5671b0d17b5c1213bcfdfa004cefa70dd9e8cdac8f0cf4b3f',
    values: ['assignment-1', 'user-1', 'company-1', 'manager', 1_700_000_000_000, 1_700_000_001_000, null],
    file: 'adapters/pos-core-facts.ts',
  },
  {
    name: 'pms hospitality roles read',
    kind: 'pc_pms_hospitality_roles',
    symbol: "'pc_pms_hospitality_roles'",
    sql: 'SELECT DISTINCT role,user_id FROM assignments WHERE company_id=$1 AND revoked_at IS NULL AND valid_from<=$2 AND valid_until>$3 AND (scope_kind=\'holding\' OR (scope_kind=\'branch\' AND scope_node_id=$4))',
    bytes: 199,
    sha: '1f977359d6f36d2e068fcea4a110f093e53af4bce1e16ca8c35797b05ae2261b',
    values: ['company-1', 1_700_000_000_000, 1_700_000_001_000, 'branch-1'],
    file: 'adapters/pms-hospitality-setup-facts.ts',
  },
] as const;

describe('Identity access read-tail r47 byte oracles', () => {
  test('the two retired assignment reads carry their recorded SHA-256', () => {
    for (const o of ORACLES) {
      expect(Buffer.byteLength(o.sql), o.name).toBe(o.bytes);
      expect((o.sql.match(/\$\d+/g) ?? []).length, o.name).toBe(o.values.length);
      expect(sha256(o.sql), o.name).toBe(o.sha);
      expect(o.sql, o.name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|LOCK\s+TABLE|pg_advisory/i);
    }
    // The POS lock travels with its statement on the caller unit.
    expect(ORACLES[0].sql.endsWith(' FOR SHARE')).toBe(true);
  });

  test('the Rust registry pins the same bytes, hashes and closed bind schemas', () => {
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain('retirement_plans_pin_pos_and_pms_reads');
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
    expect(client).toContain('export async function planIdentityControlRead(');
  });
});

describe('Identity access read-tail r47 plan wiring', () => {
  afterEach(() => setIdentityControlReadForTest(undefined));

  test('both fact files plan fixed kinds and inline no statement text', () => {
    for (const o of ORACLES) {
      const source = read(o.file);
      expect(source, `${o.file} still inlines ${o.name}`).not.toContain(o.sql);
      expect(source, o.name).not.toMatch(/SELECT /);
      expect(source, o.name).toContain(o.symbol);
      expect((source.match(/planIdentityControlRead\(/g) ?? []).length, o.name).toBe(1);
    }
    expect(read('adapters/pos-core-facts.ts')).toContain('executeNativeFirst');
    expect(read('adapters/pms-hospitality-setup-facts.ts')).toContain('executeNativeAll');
    expect(read('public/pos-core-facts.ts')).toContain('posCoreIdentityAccessFacts');
    expect(read('public/pms-hospitality-setup-facts.ts')).toContain('pmsHospitalitySetupIdentityAccessFacts');
  });

  test('each kind plans only through a verified reply, including nulls and lock reads', async () => {
    for (const o of ORACLES) {
      setIdentityControlReadForTest(async (_kind, values) => ({ sql: o.sql, values: [...values] }));
      const planned = await planIdentityControlRead(o.kind, o.values);
      expect(planned.sql, o.name).toBe(o.sql);
      expect(planned.values, o.name).toEqual(o.values);
    }
    setIdentityControlReadForTest(async () => ({ sql: 'SELECT 1', values: ['company-1'] }));
    await expect(planIdentityControlRead('pc_pms_hospitality_roles', ['company-1', 1, 2, 'branch-1'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_RESPONSE_INVALID',
    });
    await expect(planIdentityControlRead('pc_pos_assignment_lock', ['assignment-1', 'user-1'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_INVALID',
    });
    await expect(planIdentityControlRead('pc_pos_assignment_lock', [
      'assignment-1', 'user-1', 'company-1', 'manager', 1_700_000_000_000, 1_700_000_001_000, 7,
    ])).rejects.toMatchObject({ code: 'IDENTITY_CONTROL_READ_INVALID' });
    await expect(planIdentityControlRead('pc_pms_hospitality_roles', [
      'company-1', 1.5, 1_700_000_001_000, 'branch-1',
    ])).rejects.toMatchObject({ code: 'IDENTITY_CONTROL_READ_INVALID' });
  });

  test('the native owner registry stays read-only and earlier plan kinds are untouched', () => {
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
    const port = read('adapters/control_read_plan.rs');
    for (const kind of [
      'PC_ASSIGNMENT_WORKFLOW_APPROVER',
      'PC_PROTECTED_PERSON_GUARD',
      'PC_MIGRATION_BATCH_LOCK',
      'PC_FRESH_REVIEWED_CONNECTION',
    ])
      expect(port, kind).toContain(kind);
  });
});

describe('Identity access read-tail r47 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 47', () => {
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
    expect(total).toBe(47);
  });
});
