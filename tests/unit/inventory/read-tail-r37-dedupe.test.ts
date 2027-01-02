import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-dedupe guard literals from HEAD, used strictly as byte-identity
// oracles (never as live query sources).
const headGuard = (table: string) =>
  `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)`;
const guards = [
  ['inventory_counts', 'inventory_guard_attachment_owner_counts', 'GUARD_ATTACHMENT_OWNER_COUNTS'],
  ['inventory_transfers', 'inventory_guard_attachment_owner_transfers', 'GUARD_ATTACHMENT_OWNER_TRANSFERS'],
  ['inventory_lots', 'inventory_guard_attachment_owner_lots', 'GUARD_ATTACHMENT_OWNER_LOTS'],
  ['inventory_landed_costs', 'inventory_guard_attachment_owner_landed_costs', 'GUARD_ATTACHMENT_OWNER_LANDED_COSTS'],
] as const;

describe('Inventory read-tail r37 attachment-owner version guards', () => {
  test('the TS guard helper is retired and the native guards own the exact conditions', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('attachmentOwnerVersionGuardSql');
    expect(shared).not.toContain(headGuard('inventory_counts'));
    const rust = src('native_command_sql.rs');
    for (const [table, kind, constant] of guards) {
      expect(rust).toContain(headGuard(table));
      expect(rust).toContain(
        constant === 'GUARD_ATTACHMENT_OWNER_LANDED_COSTS'
          ? `pub const ${constant}: &str =\n    "${kind}";`
          : `pub const ${constant}: &str = "${kind}";`,
      );
    }
    expect(rust).toContain(`pub const GUARD_ATTACHMENT_OWNER_TRANSIT: &str = "inventory_guard_attachment_owner_transit";`);
    expect(rust).toContain("EXISTS(SELECT 1 FROM inventory_transit t WHERE t.id=? AND t.company_id=? AND t.version=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.version=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'inventory.read') AND iam_role_allows(g.role,g.company_id,'inventory.prepare') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id IN (t.source_branch_id,t.target_branch_id) OR g.scope_kind='department' AND g.scope_node_id=NULL::text)))");
    expect(rust).toContain(`pub const GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT: &str =\n    "inventory_guard_attachment_owner_transfers_transit_parent";`);
    expect(rust).toContain(`kind: GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT,\n        condition: "EXISTS(SELECT 1 FROM inventory_transfers t JOIN inventory_transit d ON d.transfer_id=t.id AND d.company_id=t.company_id WHERE t.id=? AND t.company_id=? AND t.version=? AND d.id=? AND d.version=? AND t.status='posted' AND t.delivery_mode='transit' AND d.status='awaiting_dispatch' AND d.approved_by=t.approved_by AND d.source_warehouse_id=t.source_warehouse_id AND d.target_warehouse_id=t.target_warehouse_id AND d.source_branch_id=t.source_branch_id AND d.target_branch_id=t.target_branch_id AND EXISTS(SELECT 1 FROM (SELECT d.company_id company_id,d.source_branch_id branch_id,NULL::text department_id UNION ALL SELECT d.company_id,d.target_branch_id,NULL::text) scope WHERE scope.company_id=d.company_id AND (?::text IS NULL OR scope.branch_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.version=? AND g.company_id=scope.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'inventory.read') AND iam_role_allows(g.role,g.company_id,'inventory.prepare') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=scope.department_id))))",\n        bind_count: 10,`);
    const planner = src('native-inventory-read.ts');
    expect(planner).toContain('[...values, linkedTransitId, linkedTransitVersion, actor?.branchId ?? null, actor?.branchId ?? null, actor?.assignmentId, actor?.userId, actor?.authority?.assignmentVersion]');
  });

  test('call sites return the owner-planned native guard with unchanged binds', () => {
    const op = src('attachments-operational-facts.ts');
    expect(op).not.toContain('`EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)`');
    // Dead operational path deleted: the owner set is empty, so guard/step
    // are the null fallthrough and carry no guard helper or owner-kind map.
    expect(op).not.toContain('nativeInventoryGuard');
    expect(op).not.toContain('attachmentOwnerKinds');
    expect(op).not.toContain('remainingOperationalAttachment');
    expect(op).toContain('versionGuard:(_commandId:string,_targetType:string,_targetId:string,_companyId:string,_version:number,_index:number)=>null');
    expect(op).toContain('versionStep:(_targetType:string,_targetId:string,_expectedVersion:number,_now:number)=>null');
    expect(op).not.toContain('`UPDATE ${table} SET version=version+1,updated_at=? WHERE id=? AND version=?`');

    const svc = src('attachments-service-facts.ts');
    expect(svc).not.toContain('`EXISTS(SELECT 1 FROM ${item.table} WHERE id=? AND company_id=? AND version=?');
    expect(svc).toContain('[targetId, companyId, version, actor.assignmentId, actor.userId, actor.role, actor.authority?.assignmentVersion]');
    expect(svc).toContain('attachmentOwnerKinds');
    expect(svc).toContain('nativeInventoryWriteStatement(db, kind,');
    expect(svc).not.toContain('`UPDATE ${descriptor.table} SET version=version+1');
  });

  test('r11-r36 helpers, locks, count sources/adapters and native registry stay untouched', () => {
    const shared = src('read-tail-sql.ts');
    for (const helper of [
       'singleCountLineMarkerSql', 'initialPhysicalCountJournalSql',
      'childJsonAggSql', 'childJoinJsonAggSql', 'terminalReceiptMatchSql', 
      'sourceScopeRowsSql', 
       
        'clockScopedPurchaseExistsSql',  
       
    ]) expect(shared).toContain(`export const ${helper}`);
    for (const f of [
      'initial-physical-stock-count-source-sql.ts',
      'manufacturing-initial-physical-stock-count-source-sql.ts',
      'pos-initial-physical-stock-count-source-sql.ts',
      'service-initial-physical-stock-count-source-sql.ts',
    ]) expect(src(f).length).toBeGreaterThan(0);
    expect(src('count-record-purchases.ts')).toContain("clockCteSql('count_source_clock')");
    expect(src('attachment-read-sources.ts')).toContain('inventory_lock_attachment_read_sources');
    expect(src('maintenance-settlement-sources.ts')).toContain(
      'INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES',
    );
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements stays strictly below the r36 BEFORE=343 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThanOrEqual(342);
    expect(total).toBeLessThan(343);
  });
});
