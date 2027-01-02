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
    expect(svc).toContain('nativeInventoryGuard(kind, commandId, `attachment-owner-${index}`, [targetId, companyId, version])');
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
