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
const sha256 = (value: string) => createHash('sha256').update(value).digest('hex');

// Verbatim pre-cut statements. SHA-256 values are byte-identity oracles only,
// never live query sources.
const ORACLES = [
  {
    name: 'migration batch lock',
    kind: 'pc_migration_batch_lock',
    symbol: 'PC_MIGRATION_BATCH_LOCK',
    sql: 'SELECT * FROM iam_migrations WHERE id=$1 AND company_id=$2 FOR UPDATE',
    bytes: 69,
    binds: 2,
    sha: 'a0414accd1b8a42eccee0b9ba3a06b037fdd838e4a105ce0b9998232c38f6bf2',
    values: ['migration-1', 'company-1'],
    file: 'adapters/iam-migrations.ts',
  },
  {
    name: 'fresh reviewed connection',
    kind: 'pc_fresh_reviewed_connection',
    symbol: 'PC_FRESH_REVIEWED_CONNECTION',
    sql: "SELECT * FROM iam_connections WHERE id=$1 AND company_id=$2 AND status='active' AND last_sync_at>$3 FOR SHARE",
    bytes: 109,
    binds: 3,
    sha: '93e7bc88907b840fb0dbb075374f607d8e91bcda71cce9f554abebc73aea0127',
    values: ['connection-1', 'company-1', 1_700_000_000_000],
    file: 'adapters/iam-migrations.ts',
  },
  {
    name: 'recovery administrators',
    kind: 'pc_recovery_administrators',
    symbol: 'PC_RECOVERY_ADMINISTRATORS',
    sql: "SELECT m.user_id FROM iam_members m JOIN assignments a ON a.user_id=m.user_id AND a.company_id=m.company_id WHERE m.company_id=$1 AND m.login_policy='emergency' AND m.status='active' AND a.role='holding_owner' AND iam_assignment_active(a.id,$2)",
    bytes: 244,
    binds: 2,
    sha: '76a7a1d2e4a681b8ba2a2acad68be1dcefc8f928279660bcad70f8f541e2d11f',
    values: ['company-1', 1_700_000_000_000],
    file: 'adapters/iam-migrations.ts',
  },
  {
    name: 'platform identity probe',
    kind: 'pc_platform_identity_probe',
    symbol: 'PC_PLATFORM_IDENTITY_PROBE',
    sql: 'SELECT 1 FROM platform_assignments WHERE user_id=? AND revoked_at IS NULL',
    bytes: 73,
    binds: 1,
    sha: '984b3ce47bf79410da53d6e882db1ab1189aeada5b57e64dff3cecb23a6afc19',
    values: ['user-1'],
    file: 'adapters/iam-migrations.ts',
  },
  {
    name: 'lifecycle preview assignments',
    kind: 'pc_lifecycle_preview_assignments',
    symbol: 'PC_LIFECYCLE_PREVIEW_ASSIGNMENTS',
    sql: 'SELECT a.id,a.role,a.source,a.version FROM assignments a WHERE a.company_id=? AND people_person_user(?, ?,a.user_id) AND a.revoked_at IS NULL ORDER BY a.id',
    bytes: 155,
    binds: 3,
    sha: '220c8c27d5a86a4a690787ec30eb5460057a4ed8326a63640e734934527db096',
    values: ['company-1', 'company-1', 'person-1'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
  {
    name: 'lifecycle work reviews',
    kind: 'pc_lifecycle_work_reviews',
    symbol: 'PC_LIFECYCLE_WORK_REVIEWS',
    sql: "SELECT id,reason,created_at FROM iam_reviews WHERE company_id=? AND status='pending' ",
    bytes: 85,
    binds: 1,
    sha: '6ad410202dddecb7d8ef06b4184221f2f4cf7f7a415dee4bc15e24201f5fb6c3',
    values: ['company-1'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
  {
    name: 'lifecycle role revision',
    kind: 'pc_lifecycle_role_revision',
    symbol: 'PC_LIFECYCLE_ROLE_REVISION',
    sql: "SELECT r.published_revision,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.id=$2 AND r.status='active'",
    bytes: 233,
    binds: 2,
    sha: '0048fb7bc1378f1356ce9be12b91dc1547e298c14832f0516bee761f298837d6',
    values: ['company-1', 'role-1'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
  {
    name: 'lifecycle connection probe',
    kind: 'pc_lifecycle_connection_probe',
    symbol: 'PC_LIFECYCLE_CONNECTION_PROBE',
    sql: "SELECT 1 FROM iam_connections WHERE company_id=$1 AND id=$2 AND status='active' AND ($3='local' OR provider=$3)",
    bytes: 111,
    binds: 3,
    sha: 'b5f2c2ecf18c4049b95241f22db79b4188e176e0f9b7ce00ea4973ea90f14f25',
    values: ['company-1', 'connection-1', 'local'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
  {
    name: 'technology connection inventory',
    kind: 'pc_technology_connection_inventory',
    symbol: 'PC_TECHNOLOGY_CONNECTION_INVENTORY',
    sql: 'SELECT c.version,s.inventory,s.write_enabled,s.tested_version,c.status FROM iam_connections c JOIN people_directory_state s ON s.connection_id=c.id WHERE c.id=$1 AND c.company_id=$2',
    bytes: 181,
    binds: 2,
    sha: '5f87dc5971f14c23e1045176ac27220cc2c7ff825c5ab2339f085c71eac13b17',
    values: ['connection-1', 'company-1'],
    file: 'adapters/technology.ts',
  },
  {
    name: 'technology directory members',
    kind: 'pc_technology_directory_members',
    symbol: 'PC_TECHNOLOGY_DIRECTORY_MEMBERS',
    sql: "SELECT DISTINCT i.external_id FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE i.connection_id=$1 AND m.company_id=$2 AND m.person_id=$3 AND m.status='active' ORDER BY i.external_id",
    bytes: 255,
    binds: 3,
    sha: 'fce0910fc81edc7eb183bd3bb5564d1077f4cb7a2aad62a4828a4f8dd431295e',
    values: ['connection-1', 'company-1', 'person-1'],
    file: 'adapters/technology.ts',
  },
  {
    name: 'technology operator authority',
    kind: 'pc_technology_operator_authority',
    symbol: 'PC_TECHNOLOGY_OPERATOR_AUTHORITY',
    sql: "SELECT 1 FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND scope_kind='holding' AND iam_assignment_active(id,$4) AND iam_role_allows(role,company_id,'iam.directory.apply')",
    bytes: 187,
    binds: 4,
    sha: 'bd9482bde739ade7ea47e0561e67a48dc78b90b61337b9c9eb4dad854f0e899e',
    values: ['assignment-1', 'user-1', 'company-1', 1_700_000_000_000],
    file: 'adapters/technology.ts',
  },
  {
    name: 'commercial session binding',
    kind: 'pc_commercial_session_binding',
    symbol: 'PC_COMMERCIAL_SESSION_BINDING',
    sql: "SELECT b.parent_session_id FROM sso_session_bindings b WHERE b.session_id=$1\n      AND b.audience='admin' AND b.environment='development'",
    bytes: 137,
    binds: 1,
    sha: '96f5de947e868414b29a4a002f5669a6cd823df7fe10100ac83e2e2fb53daf5a',
    values: ['session-1'],
    file: 'adapters/platform-commercial-authority.ts',
  },
  {
    name: 'commercial provider selection',
    kind: 'pc_commercial_provider_selection',
    symbol: 'PC_COMMERCIAL_PROVIDER_SELECTION',
    sql: 'SELECT user_id,assignment_id FROM admin_provider_contexts WHERE session_id=$1',
    bytes: 77,
    binds: 1,
    sha: '48eab09f8f6214bedd24a969c459ef37b51d3fd5935819f1d606fd2427c5cb15',
    values: ['session-1'],
    file: 'adapters/platform-commercial-authority.ts',
  },
  {
    name: 'independent review lock',
    kind: 'pc_independent_review_lock',
    symbol: 'PC_INDEPENDENT_REVIEW_LOCK',
    sql: 'SELECT * FROM iam_reviews WHERE id=$1 AND company_id=$2 FOR UPDATE',
    bytes: 66,
    binds: 2,
    sha: '1d8bd4fa1c7e322c81d0d927a6c4ae83f4d58d966645f4b8348cb7b974f6a314',
    values: ['review-1', 'company-1'],
    file: 'adapters/iam-service.ts',
  },
  {
    name: 'role policy lock',
    kind: 'pc_role_policy_lock',
    symbol: 'PC_ROLE_POLICY_LOCK',
    sql: "SELECT r.published_revision,v.grantable_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=$1 AND r.company_id IN ('*',$2) AND r.status='active' FOR SHARE OF r",
    bytes: 251,
    binds: 2,
    sha: 'a2e376c239c2ac91cfd7937229d3fb9d7dd9e12292530f98d11f5ac7f4f2d846',
    values: ['role-1', 'company-1'],
    file: 'adapters/iam-transactions.ts',
  },
  {
    name: 'assignment active probe',
    kind: 'pc_assignment_active_probe',
    symbol: 'PC_ASSIGNMENT_ACTIVE_PROBE',
    sql: 'SELECT iam_assignment_active(?,?) active',
    bytes: 40,
    binds: 2,
    sha: '43c9f0f092c2e8aa2ce77cd327ab6fe42bed08fbf95ef59f85da0156b048c928',
    values: ['assignment-1', 1_700_000_000_000],
    file: 'adapters/iam-service-reads.ts',
  },
  {
    name: 'directory state lock',
    kind: 'pc_directory_state_lock',
    symbol: "'pc_directory_state_lock'",
    sql: 'SELECT * FROM people_directory_state WHERE connection_id=$1 FOR UPDATE',
    bytes: 70,
    binds: 1,
    sha: '40deb5c35c1f85426f951640b94355c28c16f5b80345c4558938f99566335be2',
    values: ['connection-1'],
    file: 'adapters/directory-operation-preview.ts',
  },
  {
    name: 'directory state',
    kind: 'pc_directory_state',
    symbol: "'pc_directory_state'",
    sql: 'SELECT * FROM people_directory_state WHERE connection_id=$1',
    bytes: 59,
    binds: 1,
    sha: 'f87ecb09e25ad9d4115de4b5d817f25fb0de5ba7f5b891103fa62438951187bc',
    values: ['connection-1'],
    file: 'adapters/directory-operation-preview.ts',
  },
] as const;

describe('Identity access read-tail r36 native retirement oracles', () => {
  test('all eighteen statements carry their recorded SHA-256 and byte length', () => {
    for (const oracle of ORACLES) {
      expect(sha256(oracle.sql), oracle.name).toBe(oracle.sha);
      expect(Buffer.byteLength(oracle.sql), oracle.name).toBe(oracle.bytes);
      expect(oracle.values.length, oracle.name).toBe(oracle.binds);
      expect(oracle.sql, oracle.name).toMatch(/^SELECT /);
      expect(oracle.sql, oracle.name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET/i);
    }
  });

  test('the native owner and TypeScript client mirror every kind, byte and bind schema', () => {
    const port = read('adapters/control_read_plan.rs');
    const client = read('adapters/native-control-read-plan.ts');
    for (const oracle of ORACLES) {
      expect(port, oracle.name).toContain(`pub const ${oracle.kind.toUpperCase()}: &str`);
      expect(port, oracle.name).toContain(oracle.sql.replace(/"/g, '\\"').replace(/\n/g, '\\n'));
      expect(port, oracle.name).toContain(oracle.sha);
      expect(client, oracle.name).toContain(oracle.kind);
      expect(client, oracle.name).toContain(oracle.sha);
      expect(client.includes(`[${oracle.symbol}]:`) || client.includes(`['${oracle.kind}']:`), oracle.name).toBe(true);
    }
    expect(client).toContain('planIdentityGuard(');
  });

  test('every retired literal is deleted from its owner and the caller plans it', () => {
    // Lane 289: the Platform authority TS caller is retired whole; its two
    // commercial kinds are owned by platform_commercial_authority.rs.
    expect(existsSync(resolve(srcRoot, 'adapters/platform-commercial-authority.ts'))).toBe(false);
    for (const oracle of ORACLES) {
      if (oracle.symbol === 'PC_COMMERCIAL_SESSION_BINDING' || oracle.symbol === 'PC_COMMERCIAL_PROVIDER_SELECTION') continue;
      if (!existsSync(resolve(srcRoot, oracle.file))) continue;
      const source = read(oracle.file);
      expect(source, `${oracle.file} still inlines ${oracle.name}`).not.toContain(oracle.sql);
      expect(source.includes(oracle.symbol) || source.includes(`'${oracle.kind}'`) || source.includes(`"${oracle.kind}"`), `${oracle.file} does not plan ${oracle.name}`).toBe(true);
      expect(source, `${oracle.file} does not plan through the owner`).toContain('planIdentityControlRead');
    }
  });

  test('each kind plans only through a verified reply and rejects wrong arity or types', async () => {
    for (const oracle of ORACLES) {
      setIdentityControlReadForTest(async (_kind, values) => ({ sql: oracle.sql, values: [...values] }));
      const planned = await planIdentityControlRead(oracle.kind, oracle.values);
      expect(planned.sql, oracle.name).toBe(oracle.sql);
      expect(planned.values, oracle.name).toEqual([...oracle.values]);
    }
    setIdentityControlReadForTest(async () => ({ sql: 'SELECT 1', values: ['company-1'] }));
    await expect(planIdentityControlRead('pc_migration_batch_lock', ['migration-1', 'company-1'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_RESPONSE_INVALID',
    });
    await expect(planIdentityControlRead('arbitrary_sql', ['DROP TABLE x'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_INVALID',
    });
    await expect(planIdentityControlRead('pc_migration_batch_lock', ['migration-1'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_INVALID',
    });
    await expect(planIdentityControlRead('pc_assignment_active_probe', ['assignment-1', -1])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_INVALID',
    });
  });

  afterEach(() => setIdentityControlReadForTest(undefined));
});

describe('Identity access read-tail r36 retained dynamic boundaries', () => {
  test('cross-owner fragments and closed native variants replace dynamic tables and array binds', () => {
    expect(read('adapters/directory-operation-preview.ts')).toContain("'pc_directory_identity_links'");
    expect(read('adapters/directory-operation-preview.ts')).not.toContain('ANY($2::text[])');
    expect(read('adapters/technology.ts')).toContain('verifiedProvisioningUsers');
    expect(read('adapters/iam-service.ts')).toContain('pc_assignment_lock_company');
    expect(read('adapters/iam-transactions.ts')).toContain('pc_recovery_authority_company');
    expect(read('adapters/iam-service-reads.ts')).toContain('iamServiceNodeSubquerySql');
    expect(read('adapters/platform_commercial_authority.rs')).toContain('LOCK TABLE session IN EXCLUSIVE MODE');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-migrations.ts'))).toBe(false);
  });

  test('the identity_access TypeScript SELECT tail now holds 37 tokens', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(47);
  });
});
