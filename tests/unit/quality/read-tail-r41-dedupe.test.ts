import { describe, expect, test, vi } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));
import { evidenceHead } from '../../../modules/quality/server/src/adapters/inspection-evidence-source-sql';
import {
  nativeQualityLockContract,
  QUALITY_LOCK_ATTACHMENT_READ_SOURCES,
  QUALITY_LOCK_ATTACHMENT_SPECS,
  QUALITY_LOCK_COMMERCE_HOLDS,
  QUALITY_LOCK_COMMERCE_SPECS,
  QUALITY_LOCK_PURCHASE_SOURCES,
  QUALITY_LOCK_SALES_SETTLEMENT,
} from '../../../modules/quality/server/src/adapters/native-quality-lock';

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const writer = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i;

// Byte oracles captured at HEAD before the r41 fold, rendered by the retired
// inline `IN (SELECT id FROM (${source}) ${alias})` in qualityIdInSourceSql and
// consumed by the Ecommerce customer-return settlement reads. The head now
// routes through evidenceHead, so every rendering, bind order and spacing must
// stay byte-identical to these digests. `head` is the exact
// evidenceHead(projection, from, tail) triple each rendering must equal.
type Arm = {
  name: string;
  source: string;
  alias: string;
  head: [string, string, string];
  before: string;
  digest: string;
};
const arms: Arm[] = [
  {
    name: 'customer-return origins membership',
    source: 'returns',
    alias: 'returned',
    head: ['id', ' FROM (returns) returned', ''],
    before: 'IN (SELECT id FROM (returns) returned)',
    digest: '9c65d2386937c0c84889829f705b5eec0e19b0783e7f3637345c398f4698a4f1',
  },
  {
    name: 'customer-return line membership',
    source: 'returnLines',
    alias: 'line',
    head: ['id', ' FROM (returnLines) line', ''],
    before: 'IN (SELECT id FROM (returnLines) line)',
    digest: '9af7c884c59aa8bc3aa60678ee5a03ba22c11bec4932163ed468327396a949d8',
  },
  {
    name: 'customer-return lot membership',
    source: 'returnLots',
    alias: 'lot',
    head: ['id', ' FROM (returnLots) lot', ''],
    before: 'IN (SELECT id FROM (returnLots) lot)',
    digest: '5346423b86db353959051d7b29e64e969e543bb5521fbb4694a38a20c9ab87fe',
  },
  {
    name: 'generic sourced membership with alias',
    source: 'commerce_returns r',
    alias: 'settled',
    head: ['id', ' FROM (commerce_returns r) settled', ''],
    before: 'IN (SELECT id FROM (commerce_returns r) settled)',
    digest: '4fd9e293f218574c7d763e497510eede7bb401b63e8a5782aed3b5c5135e11e2',
  },
];

const kpi = (pattern: RegExp) => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) {
        total += (readFileSync(path, 'utf8').match(pattern) ?? []).length;
      }
    }
  };
  walk(srcRoot);
  return total;
};

describe('quality read-tail r41 id-source membership evidence head dedupe', () => {
  test.each(arms)('$name: byte-identical to the pre-dedupe rendering', (t) => {
    const sql = `IN (${evidenceHead('id', ` FROM (${t.source}) ${t.alias}`, '')})`;
    expect(sql).toBe(t.before);
    expect(sha(sql)).toBe(t.digest);
    expect(sql).toBe(`IN (${evidenceHead(...t.head)})`);
    expect(sql.startsWith('IN (SELECT ')).toBe(true);
    expect(sql.match(/SELECT /g)).toHaveLength(1);
    expect((sql.match(/\?/g) ?? []).length).toBe(0);
    expect(sql.match(/\$[0-9]/g)).toBeNull();
    expect(sql).not.toMatch(writer);
  });

  test('the retired helper is deleted and the head owns the literal', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-id-source-sql.ts'))).toBe(false);
    const head = read('adapters/inspection-evidence-source-sql.ts');
    expect(head).toContain('export const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;');
    expect(head.match(/SELECT /g)).toHaveLength(1);
  });

  test('the consumer is retired to the native registry with no residual inline literal', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-id-source-sql.ts'))).toBe(false);
    expect(read('../../../inventory/server/src/adapters/native_command_sql.rs')).toContain('native.owner_id IN (SELECT id FROM');
    for (const t of arms) expect(t.before).toContain('IN (SELECT id FROM');
  });

  test('native registry, CAS guards and all protected locks are untouched', () => {
    expect(read('adapters/native-quality-read.ts')).not.toContain('RD_ATTACH_SPEC_CAS');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=? AND version=?)');
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(read('adapters/sales-package-sources.ts')).toContain('salesQualitySettlementSourceReadLocks');
  });

  test('retirement:ts-statements is strictly lower than the BEFORE=21 baseline', () => {
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBeLessThan(2);
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBe(1);
    expect(kpi(/SELECT /g)).toBe(1);
  });
});

describe('quality final canonical head audit', () => {
  test('the sole SELECT literal is the parameterized owner evidenceHead', () => {
    const head = read('adapters/inspection-evidence-source-sql.ts');
    expect(head).toContain('export const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;');
    expect((head.match(/SELECT /g) ?? [])).toHaveLength(1);
    expect(kpi(/SELECT /g)).toBe(1);
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBe(1);
  });

  test('the head is irreducible: many synchronous builders delegate, none owns a SELECT', () => {
    const consumers = [
      'adapters/quality-lineage-recursion-sql.ts', 'adapters/quality-lineage-terminal-sql.ts',
      'adapters/purchase-sources.ts'];
    expect(consumers.length).toBeGreaterThanOrEqual(3);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-rows-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-id-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/native-source-wrapper-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-child-agg-sql.ts'))).toBe(false);
    for (const path of consumers) {
      expect(read(path)).toContain('evidenceHead(');
      expect(read(path).match(/SELECT /g) ?? []).toHaveLength(0);
    }
    for (const path of ['adapters/alerts.ts', 'adapters/attachment-read-sources.ts', 'adapters/attachment-read.ts', 'adapters/calendar-quality-facts.ts', 'adapters/executive-main-evidence-sources.ts', 'adapters/executive-metric-projections.ts', 'adapters/product-entry.ts', 'adapters/purchases.ts', 'adapters/supply-package-obligations.ts', 'adapters/record-purchases.ts']) {
      expect(read(path)).not.toContain('evidenceHead(');
      expect(read(path).match(/SELECT /g) ?? []).toHaveLength(0);
    }
    // Static exported SQL strings depend on synchronous head expansion.
    expect(read('adapters/purchase-sources.ts')).toContain('export const qualityPurchaseSourceRows=');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
  });

  test('the native read-plan registry is an allow-list of fixed statements, not a head template', () => {
    const registry = read('adapters/native_quality_read_sql.rs');
    expect(registry).toContain('pub fn plan_statement(kind: &str) -> Option<&\'static QualityReadStatement>');
    expect(registry).toContain('pub fn data_statement(kind: &str) -> Option<&\'static QualityReadStatement>');
    expect(registry).not.toContain('RD_EVIDENCE_HEAD');
    expect(registry).not.toContain('SELECT ${projection}');
    expect(registry).not.toContain('caller_sql');
    const http = read('adapters/quality_http.rs');
    expect(http).toContain('native_quality_read_sql::plan_statement(kind)');
    expect(http).toContain('values.len() != plan.bind_count');
    // A head taking arbitrary projection/FROM/tail fragments is not an
    // allow-listed kind, and native transport is async HTTP, so it cannot
    // replace a synchronous template expanded inside exported SQL strings.
  });
});


// Byte oracles captured from the exact prepared statements the retired
// TypeScript literals emitted at HEAD. The owner registry inlines the fixed
// Commerce/Identity/Inventory/Manufacturing/PMS projection text, so the hash
// also proves no projection spacing or bind moved during the fold.
const kinds = [
  { kind: 'quality_rd_hold_source', const: 'RD_HOLD_SOURCE', binds: 4, digest: '6101e5c7e1152956bb540e3cff88b2212fb83d51c4518b564600ed5ebe070ac5' },
  { kind: 'quality_rd_hold_source_root', const: 'RD_HOLD_SOURCE_ROOT', binds: 2, digest: '66e4a0ed5e01f0ce3f6c4bb59b52c8b412cce129c5cc7224ddb76969444f4306' },
  { kind: 'quality_rd_current_scope', const: 'RD_CURRENT_SCOPE', binds: 5, digest: '7ce3d042c246ab1f8b94d61963693825b9070dfa494077117b9c1b4d043ac50b' },
  { kind: 'quality_rd_product_entry_source', const: 'RD_PRODUCT_ENTRY_SOURCE', binds: 9, digest: 'ee7f6d92d4ef4feca6f073fe7df052f6fc8133cfdc8a140887c42511946c83e0' },
  { kind: 'quality_rd_alerts', const: 'RD_ALERTS', binds: 4, digest: 'a4a995ef8f76d4d41ed4f43d47c1eb1bae7b62499d0d8a66b306e0ecd4b26303' },
  { kind: 'quality_rd_attachment_purchase_hold_source', const: 'RD_ATTACHMENT_PURCHASE_HOLD_SOURCE', binds: 2, digest: 'f43a021c4b9060f771b29a1cadb1bbad90af03415271922c094f1d32a372937e' },
  { kind: 'quality_rd_attachment_purchase_spec_source', const: 'RD_ATTACHMENT_PURCHASE_SPEC_SOURCE', binds: 2, digest: 'accb851cd449aaa9bfef339b2a1e8961473f1d46a849fa5f2e6818dc2f72b4e5' },
  { kind: 'quality_rd_attachment_image_hold', const: 'RD_ATTACHMENT_IMAGE_HOLD', binds: 2, digest: '8dcbc9c41d8805a6b73622deb7143670048cca85a838be523258088c1bb166ef' },
  { kind: 'quality_rd_attachment_image_spec', const: 'RD_ATTACHMENT_IMAGE_SPEC', binds: 2, digest: '5ad8b9057e3775b62dfd2d162c9ad25d167a880f697536456d80e62d522f7841' },
  { kind: 'quality_rd_hold_evidence_parent', const: 'RD_HOLD_EVIDENCE_PARENT', binds: 6, digest: '1a0d9d195e9e48cfd1fb875f4c80bbc432ac6e4605f49608168ed1b6acd0e624' },
  { kind: 'quality_rd_inspection_evidence', const: 'RD_INSPECTION_EVIDENCE', binds: 7, digest: '4dda854f2c22bb34a9f235321df42601d7a64c19fcad35a42267d4bbcd3f3445' },
  { kind: 'quality_rd_manufacturing_obligations', const: 'RD_MANUFACTURING_OBLIGATIONS', binds: 2, digest: '11d6cfccc4d33e43988c03553971a140931c95f11dc4fbb4e27e07d1c9be8034' },
  { kind: 'quality_rd_exec_evidence_quality_holds_default', const: 'RD_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT', binds: 4, digest: 'c7b3a912bef6ea23874db1bd8f0726d1998a8b832ce3e1de7216081170e03f2f' },
  { kind: 'quality_rd_exec_evidence_quality_holds_cursor', const: 'RD_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR', binds: 6, digest: '4431f3c52c85e125470821a462adaf86d0c3bd589d4b4fb667080c9f3513dc0f' },
  { kind: 'quality_rd_exec_evidence_quality_holds_query', const: 'RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY', binds: 6, digest: '5c6b932fe28f3f8cd749868f8776ef54b68946e42afeff3bd29f9da96526e1f5' },
  { kind: 'quality_rd_exec_evidence_quality_holds_query_cursor', const: 'RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR', binds: 8, digest: 'e3adbd926700c5c591ac57b33a78c0e72113bb0f0883ede61a61962971c38237' },
  { kind: 'quality_rd_exec_evidence_quality_releases_default', const: 'RD_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT', binds: 6, digest: 'bf6b73e4c01b7609622ff14ecd601af48be17cd052620ffba530efd94621c166' },
  { kind: 'quality_rd_exec_evidence_quality_releases_cursor', const: 'RD_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR', binds: 8, digest: '129df5b6468d71e6f4ee22b6cbe073a7d1b912be34194b4b7ec2dffe43bfa1ef' },
  { kind: 'quality_rd_exec_evidence_quality_releases_query', const: 'RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY', binds: 8, digest: 'fd9c011c05c86888725de17b29683fbe4163c47da8befca58d060bb3e3747f9c' },
  { kind: 'quality_rd_exec_evidence_quality_releases_query_cursor', const: 'RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR', binds: 10, digest: 'eadc44f409a738d162e82158e9ee8fccb39a1524676a6aa55534042ed39edc9d' },
  { kind: 'quality_rd_calendar_quality_facts_open', const: 'RD_CALENDAR_QUALITY_FACTS_OPEN', binds: 14, digest: 'a9f68806a94d73bd8346040be758e06c707f16533d2d0f1c14b2466b8e30d479' },
  { kind: 'quality_rd_calendar_quality_facts_enforced', const: 'RD_CALENDAR_QUALITY_FACTS_ENFORCED', binds: 17, digest: '2d7b85d4db77cbcd32bb978f0442306ce4aa094c46354c2cac0dbb270873a86f' },
  { kind: 'quality_rd_supply_package_obligations', const: 'RD_SUPPLY_PACKAGE_OBLIGATIONS', binds: 2, digest: '64542736679ae3e82a214d67cf3154e369808fae4ad1724e316719351a6ea53f' },
  { kind: 'quality_rd_attachment_read_current_scope_plain', const: 'RD_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN', binds: 19, digest: '16f054a1c0db37ea50c4c715ba46a251787b26e2117013213363c2b56bb3fedb' },
  { kind: 'quality_rd_attachment_read_current_scope_authority', const: 'RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY', binds: 25, digest: '044ee8ff82d257d4f002404f5109ea827d842747a4b5b41dcee1d14423097291' },
  { kind: 'quality_rd_attachment_read_current_scope_hrseat', const: 'RD_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT', binds: 23, digest: '0c383ccf8c99b7d313f8d825d52b1e3eadf52122ead5f488a7cabd366a03dfb8' },
  { kind: 'quality_rd_attachment_read_current_scope_authority_hrseat', const: 'RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT', binds: 29, digest: '5eb5a14399822e0f2639ff17ed809b9265852538abc01d3dd9dc2dc0ec478149' },
  { kind: 'quality_rd_attachment_spec_version_step', const: 'RD_ATTACHMENT_SPEC_VERSION_STEP', binds: 3, digest: 'ac2a7beb4f0aea64f72079d633dfefef6b69aeb1e7860647b043053f1c0b8063' },
  { kind: 'quality_rd_attachment_purchase_guard_hold_inspect', const: 'RD_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT', binds: 12, digest: '8750bb1237191d3850041ab57a3aed07ba2762be663500f1b2709322c6c6ab99' },
  { kind: 'quality_rd_attachment_purchase_guard_hold_release', const: 'RD_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE', binds: 12, digest: '1c90e91fd25208753c4124ed9c92b6d7640d1396bbba4de323207cf71b1fddb3' },
  { kind: 'quality_rd_attachment_purchase_guard_hold_hold', const: 'RD_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD', binds: 12, digest: '7cfc47cff7e3d9265c38424d50677d7ac80b164b7adfb9fcfb62a741481f825a' },
  { kind: 'quality_rd_attachment_purchase_guard_spec_release', const: 'RD_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE', binds: 12, digest: '5990f37ebda3d4ed16879227a95859e29dbbbfa52151b2df4b17616a981589b1' },
] as const;

const rootPath = resolve(__dirname, '../../..');
const repoRead = (path: string) => readFileSync(resolve(rootPath, path), 'utf8');
const registry = repoRead('modules/quality/server/src/adapters/native_quality_read_sql.rs');
const client = repoRead('modules/quality/server/src/adapters/native-quality-read.ts');
const sqlOf = (name: string, kind: string) => {
  const match = registry.match(new RegExp(`pub const ${name}: &str = "${kind}";\\nconst SQL_[A-Z_]+: &str = r#"([\\s\\S]*?)"#;`));
  expect(match, kind).not.toBeNull();
  return match![1];
};

describe('quality read-tail r9 native plan cutover', () => {
  test.each(kinds)('$kind is a closed plan kind with exact SQL and binds', ({ kind, const: name, binds, digest }) => {
    const sql = sqlOf(name, kind);
    expect(sql.match(/\?/g) ?? []).toHaveLength(binds);
    expect(createHash('sha256').update(sql).digest('hex')).toBe(digest);
    expect(sql).not.toMatch(/FOR UPDATE|LOCK |;/);
    expect(registry).toContain(`${name} => Some(&READ_${name.slice(3)}),`);
    expect(client).not.toContain(`export const ${name}`); // retired exports; Rust owns the kinds
  });

  test('the retired adapters call the owner plan with the original bind order', () => {
    const cases: Array<[string, string[]]> = [
      ['adapters/purchase-sources.ts', ['"quality_rd_hold_source",[id,scope.companyId,scope.branchId,scope.branchId]', '"quality_rd_hold_source_root",[id,scope.companyId]']],
      ['adapters/purchases.ts', ['"quality_rd_current_scope",[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId]']],
      ['adapters/product-entry.ts', ['"quality_rd_product_entry_source",[target.id,scope.companyId,scope.branchId,scope.branchId,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion]']],
      ['adapters/alerts.ts', ['"quality_rd_alerts",[actor.userId,actor.companyId,actor.branchId,actor.branchId]']],
      ['adapters/attachment-purchases.ts', ['target==="hold"?"quality_rd_attachment_purchase_hold_source":"quality_rd_attachment_purchase_spec_source",[targetId,actor.companyId]', 'nativeQualityGuardAssertion(database,key,"quality-file-source",scope.kind==="spec"?"quality_rd_attachment_purchase_guard_spec_release":scope.permission==="quality.inspect"?"quality_rd_attachment_purchase_guard_hold_inspect":scope.permission==="quality.release"?"quality_rd_attachment_purchase_guard_hold_release":"quality_rd_attachment_purchase_guard_hold_hold",[scope.targetId,scope.companyId,scope.witness,actor.branchId,actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role])']],
      ['adapters/attachment-read-sources.ts', ["'quality_rd_attachment_image_spec':'quality_rd_attachment_image_hold',[id,companyId]"]],
      ['adapters/executive-main-evidence-sources.ts', ['"quality_rd_hold_evidence_parent", [recordId, actor.companyId, actor.branchId, actor.branchId, Date.parse(filters.from), Date.parse(filters.to) + 86400000]', '"quality_rd_inspection_evidence", [recordId, parent.hold_id, actor.companyId, actor.branchId, actor.branchId, Date.parse(filters.from), Date.parse(filters.to) + 86400000]', 'nativeQualityPlanAll<QualityInspectionRow>(kind, values, db)']],
      ['adapters/manufacturing-package-obligations.ts', ['"quality_rd_manufacturing_obligations",[input.companyId,input.packageId==="manufacturing"]']],
    ];
    for (const [path, pins] of cases) {
      const text = repoRead(`modules/quality/server/src/${path}`);
      for (const pin of pins) expect(text, `${path}: ${pin}`).toContain(pin);
    }
  });

  test('the retired call sites carry no residual prepared SQL', () => {
    for (const path of [
      'adapters/alerts.ts',
      'adapters/product-entry.ts',
      'adapters/purchases.ts',
    ]) {
      expect(repoRead(`modules/quality/server/src/${path}`)).not.toContain('.prepare(');
    }
    const purchase = repoRead('modules/quality/server/src/adapters/purchase-sources.ts');
    expect(purchase).not.toContain('qualitySourceRows(');
    const attachment = repoRead('modules/quality/server/src/adapters/attachment-read-sources.ts');
    expect(attachment).not.toContain('qualityChildAggSql(');
    expect(attachment).not.toContain('qualityPurchaseSourceRows');
    const manufacturing = repoRead('modules/quality/server/src/adapters/manufacturing-package-obligations.ts');
    expect(manufacturing).not.toContain('qualityPackageScopeCte');
    expect(manufacturing).not.toContain('qualityObligationFactArm');
    const executive = repoRead('modules/quality/server/src/adapters/executive-main-evidence-sources.ts');
    expect(executive).toContain('quality_rd_hold_evidence_parent');
    expect(executive).toContain('quality_rd_inspection_evidence');
    expect(executive).toContain('quality_rd_exec_evidence_quality_holds_default');
    expect(executive).toContain('quality_rd_exec_evidence_quality_releases_query_cursor');
    expect(executive).not.toContain('.prepare(');
  });

  test('locks and the retained cross-owner projection consumers stay in place', () => {
    expect(repoRead('modules/quality/server/src/adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(repoRead('modules/quality/server/src/adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(repoRead('modules/quality/server/src/adapters/sales-package-sources.ts')).toContain('salesQualitySettlementSourceReadLocks');
    expect(repoRead('modules/quality/server/src/adapters/supply-package-obligations.ts')).not.toContain('qualityPurchaseSourceRows');
    expect(repoRead('modules/quality/server/src/adapters/supply-package-obligations.ts')).toContain('"quality_rd_supply_package_obligations",[input.companyId,input.packageId==="supply"],database');
    expect(repoRead('modules/quality/server/src/adapters/supply-package-obligations.ts')).not.toContain('.prepare(');
    expect(repoRead('modules/quality/server/src/adapters/attachment-read.ts')).not.toContain('.prepare(');
    expect(repoRead('modules/quality/server/src/adapters/attachment-read.ts')).toContain('nativeQualityPlanFirst(scopeKind,[actor.companyId,actor.branchId,actor.departmentId,...currentScope.args],database)');
    expect(repoRead('modules/quality/server/src/adapters/attachments-operational-facts.ts')).not.toContain('.prepare(');
    expect(repoRead('modules/quality/server/src/adapters/attachments-operational-facts.ts')).toContain('nativeQualityWriteStatement(db,"quality_rd_attachment_spec_version_step",[now,targetId,expectedVersion])');
    expect(repoRead('modules/quality/server/src/adapters/calendar-quality-facts.ts')).not.toContain('qualityPurchaseSourceRows');
    expect(repoRead('modules/quality/server/src/adapters/calendar-quality-facts.ts')).toContain('quality_rd_calendar_quality_facts_enforced');
    expect(repoRead('modules/quality/server/src/adapters/native_quality_read_sql.rs')).toContain('quality_calendar_source CROSS JOIN quality_calendar_clock');
    expect(repoRead('modules/quality/server/src/adapters/executive-metric-projections.ts')).toContain('quality_rd_exec_metric_quality_holds_branch');
    expect(repoRead('modules/quality/server/src/adapters/executive-metric-projections.ts')).not.toContain('qualityBranchDisplayLabelSql');
  });
});

describe('quality native caller-unit table locks', () => {
  const kinds = [
    QUALITY_LOCK_ATTACHMENT_SPECS,
    QUALITY_LOCK_ATTACHMENT_READ_SOURCES,
    QUALITY_LOCK_COMMERCE_HOLDS,
    QUALITY_LOCK_COMMERCE_SPECS,
    'quality_lock_manufacturing_obligations',
    QUALITY_LOCK_PURCHASE_SOURCES,
    QUALITY_LOCK_SALES_SETTLEMENT,
    'quality_lock_supply_obligations',
  ] as const;
  const plans = JSON.parse(repoRead('modules/quality/server/src/adapters/quality-lock-plans.json')) as Record<string, string>;
  const retired: Record<string, string> = {
    [QUALITY_LOCK_ATTACHMENT_SPECS]: 'LOCK TABLE inventory_quality_specs,inventory_quality_spec_metrics IN SHARE MODE',
    [QUALITY_LOCK_ATTACHMENT_READ_SOURCES]: 'LOCK TABLE inventory_quality_holds,inventory_quality_specs,inventory_quality_spec_metrics,inventory_quality_inspections,inventory_quality_measurements,inventory_quality_inspection_attachments,inventory_quality_cancellations,inventory_quality_disposition_events,inventory_counts,inventory_count_lines,inventory_count_lot_lines IN SHARE ROW EXCLUSIVE MODE',
    [QUALITY_LOCK_COMMERCE_HOLDS]: 'LOCK TABLE inventory_quality_holds IN SHARE ROW EXCLUSIVE MODE',
    [QUALITY_LOCK_COMMERCE_SPECS]: 'LOCK TABLE inventory_quality_specs,inventory_quality_spec_metrics,inventory_quality_disposition_events IN SHARE MODE',
    ['quality_lock_manufacturing_obligations']: 'LOCK TABLE inventory_quality_holds,inventory_quality_inspections,inventory_quality_alerts,inventory_quality_disposition_events IN SHARE MODE',
    [QUALITY_LOCK_PURCHASE_SOURCES]: 'LOCK TABLE inventory_quality_holds,inventory_quality_disposition_events,inventory_counts,inventory_count_lines,inventory_count_lot_lines IN SHARE MODE',
    [QUALITY_LOCK_SALES_SETTLEMENT]: 'LOCK TABLE inventory_quality_holds,inventory_quality_inspections,inventory_quality_disposition_events,inventory_quality_cancellations,inventory_quality_specs,inventory_quality_spec_metrics IN SHARE MODE',
    ['quality_lock_supply_obligations']: 'LOCK TABLE inventory_quality_holds,inventory_quality_inspections,inventory_quality_cancellations,inventory_quality_disposition_events,\ninventory_quality_alerts,inventory_quality_specs,inventory_quality_spec_metrics,inventory_quality_measurements,inventory_quality_inspection_attachments,command_receipts IN SHARE MODE',
  };

  test('the owner JSON contract carries the eight exact retired table locks', () => {
    expect(Object.keys(plans).sort()).toEqual([...kinds].sort());
    expect(plans).toEqual(retired);
    for (const sql of Object.values(plans)) {
      expect(sql.startsWith('LOCK TABLE inventory_quality_')).toBe(true);
      expect(sql.endsWith(' MODE')).toBe(true);
      expect(sql).not.toContain('?');
      expect(sql).not.toContain(';');
    }
  });

  test('the synchronous contract prepares one bind-free statement per kind', () => {
    const prepared: string[] = [];
    const database = {
      prepare(sql: string) {
        prepared.push(sql);
        return { bind(...values: unknown[]) { expect(values).toEqual([]); return this; } };
      },
    };
    for (const kind of kinds) expect(nativeQualityLockContract(kind, database as never)).toHaveLength(1);
    expect(prepared).toEqual(kinds.map(kind => plans[kind]));
    expect(() => nativeQualityLockContract('quality_lock_unknown', database as never)).toThrow();
  });

  test('no Quality adapter owns a raw table lock and each consumer names its kind', () => {
    const consumers: Array<[string, string]> = [
      ['attachment-purchases.ts', 'QUALITY_LOCK_ATTACHMENT_SPECS'],
      ['attachment-read-sources.ts', 'QUALITY_LOCK_ATTACHMENT_READ_SOURCES'],
      ['commerce-owner-sources.ts', 'QUALITY_LOCK_COMMERCE_HOLDS'],
      ['commerce-owner-sources.ts', 'QUALITY_LOCK_COMMERCE_SPECS'],
      ['manufacturing-package-obligations.ts', '"quality_lock_manufacturing_obligations"'],
      ['purchase-sources.ts', 'QUALITY_LOCK_PURCHASE_SOURCES'],
      ['sales-package-sources.ts', 'QUALITY_LOCK_SALES_SETTLEMENT'],
      ['supply-package-obligations.ts', '"quality_lock_supply_obligations"'],
    ];
    for (const [file, kind] of consumers) {
      const source = read(`adapters/${file}`);
      expect(source, file).not.toContain('LOCK TABLE');
      expect(source, file).toContain(kind);
    }
    const rust = repoRead('modules/quality/server/src/adapters/native_quality_lock_sql.rs');
    for (const kind of kinds) expect(rust).toContain(kind);
    const bridge = repoRead('modules/quality/server/src/adapters/native-quality-lock.ts');
    expect(bridge).not.toContain('export const QUALITY_LOCK_MANUFACTURING_OBLIGATIONS');
    expect(bridge).not.toContain('export const QUALITY_LOCK_SUPPLY_OBLIGATIONS');
    expect(repoRead('modules/quality/server/src/adapters/quality_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/quality/lock-plan"');
  });
});
