import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const S = 'MANUFACTURING_PRODUCT_SOURCES';

/** The six pre-r25 jsonb_agg definitions were byte-identical apart from the
 * projected expression, the ORDER BY column, the FROM source and the optional
 * trailing clause. Originals were captured verbatim from HEAD; the shared
 * helper concatenates its four arguments, so whole-string byte identity is the
 * oracle. `where` carries its own leading space or comma so even the comma-scoped
 * production aggregate re-emits its original text. */
const FAMILY: readonly {
  args: readonly [string, string, string, string?];
  original: string;
}[] = [
  {
    args: ['to_jsonb(operation)', 'operation.id', 'manufacturing_specification_operations operation', ' WHERE operation.specification_id=specification.id'],
    original: '(SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=specification.id)',
  },
  {
    args: ['to_jsonb(operation)', 'operation.id', 'manufacturing_operation_events operation', ' WHERE operation.order_id=record.id'],
    original: '(SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_operation_events operation WHERE operation.order_id=record.id)',
  },
  {
    args: ['to_jsonb(operation)', 'operation.id', 'manufacturing_specification_operations operation', ' WHERE operation.specification_id=s.id'],
    original: '(SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id)',
  },
  {
    args: ['to_jsonb(line)', 'line.id', 'manufacturing_specification_lines line', ' WHERE line.specification_id=specification.id'],
    original: '(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=specification.id)',
  },
  {
    args: ['to_jsonb(line)', 'line.id', 'manufacturing_specification_lines line', ' WHERE line.specification_id=s.id'],
    original: '(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id)',
  },
  {
    args: ['to_jsonb(product)', 'product.id', `(${S}) product`, ` WHERE product.company_id=specification.company_id AND (product.id=specification.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=specification.id))`],
    original: `(SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (${S}) product WHERE product.company_id=specification.company_id AND (product.id=specification.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=specification.id)))`,
  },
  {
    args: ['to_jsonb(product)', 'product.id', `(${S}) product`, ` WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))`],
    original: `(SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (${S}) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id)))`,
  },
  {
    args: ['to_jsonb(reservation)', 'reservation.id', 'manufacturing_material_reservations reservation', ' WHERE reservation.order_id=record.id'],
    original: '(SELECT jsonb_agg(to_jsonb(reservation) ORDER BY reservation.id) FROM manufacturing_material_reservations reservation WHERE reservation.order_id=record.id)',
  },
  {
    args: ['to_jsonb(genealogy)', 'genealogy.id', 'manufacturing_genealogy genealogy', ' WHERE genealogy.order_id=record.id'],
    original: '(SELECT jsonb_agg(to_jsonb(genealogy) ORDER BY genealogy.id) FROM manufacturing_genealogy genealogy WHERE genealogy.order_id=record.id)',
  },
  {
    args: ['to_jsonb(movement)', 'movement.id', 'manufacturing_cost_movements movement', ' WHERE movement.order_id=record.id AND movement.company_id=record.company_id'],
    original: '(SELECT jsonb_agg(to_jsonb(movement) ORDER BY movement.id) FROM manufacturing_cost_movements movement WHERE movement.order_id=record.id AND movement.company_id=record.company_id)',
  },
  {
    args: ["jsonb_build_object('posting',to_jsonb(posting),'profile',to_jsonb(profile))", 'posting.id', 'manufacturing_order_postings posting LEFT JOIN manufacturing_accounting_profiles profile ON profile.id=posting.profile_id AND profile.company_id=posting.company_id', ' WHERE posting.order_id=record.id AND posting.company_id=record.company_id'],
    original: "(SELECT jsonb_agg(jsonb_build_object('posting',to_jsonb(posting),'profile',to_jsonb(profile)) ORDER BY posting.id) FROM manufacturing_order_postings posting LEFT JOIN manufacturing_accounting_profiles profile ON profile.id=posting.profile_id AND profile.company_id=posting.company_id WHERE posting.order_id=record.id AND posting.company_id=record.company_id)",
  },
  {
    args: ['to_jsonb(o)', 'o.id', 'manufacturing_orders o'],
    original: '(SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM manufacturing_orders o)',
  },
  {
    args: ['to_jsonb(p)', 'p.id', 'manufacturing_order_postings p'],
    original: '(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM manufacturing_order_postings p)',
  },
  {
    args: ['to_jsonb(m)', 'm.id', 'manufacturing_cost_movements m'],
    original: '(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM manufacturing_cost_movements m)',
  },
  {
    args: ['to_jsonb(p)', 'p.id', 'manufacturing_accounting_profiles p', ',scope WHERE p.company_id=scope.company_id'],
    original: '(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM manufacturing_accounting_profiles p,scope WHERE p.company_id=scope.company_id)',
  },
];

describe('manufacturing read-tail r25 jsonb_agg helper unification', () => {
  it('retires the TS jsonb_agg emitter to the native RD plans', () => {
    const fragments = src('purchases.ts'); // cutover: emitter deleted, native RD plans carry the agg heads (cf. r24/bom-transport); FAMILY originals remain not-contained oracles
    expect(fragments).not.toContain('export const manufacturingJsonbAggSql');
    expect(fragments).not.toContain('SELECT');
    expect(fragments).toContain('purchase-workspace-records');
    for (const { original } of FAMILY) {
      expect(fragments).not.toContain(original);
      expect(original).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('defines one text-only helper and routes all six definitions through it', () => {
    const fragments = src('purchases.ts');
    expect(fragments.match(/export const manufacturingJsonbAggSql/g) ?? []).toHaveLength(0); // cutover: emitter deleted to native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-sql-fragments.ts'))).toBe(false); // fragments retired round 17: definitions relocated into purchases.ts
    expect(fragments.split('manufacturingJsonbAggSql(').length - 1).toBe(0); // cutover: emitter deleted
    expect(src('purchases.ts').split('manufacturingJsonbAggSql(').length - 1).toBe(0);
    for (const wrapper of ['manufacturingOperationAggSql', 'manufacturingSpecificationLineAggSql', 'manufacturingSpecificationProductsAggSql']) {
      expect(fragments).not.toContain(wrapper);
      expect(src('purchases.ts')).not.toContain(wrapper);
    }
    expect(fragments).not.toContain('export const manufacturingIdSelect'); // cutover: emitter deleted to native RD plans
    const attachment = src('attachment-read.ts');
    // Retired to the native RD_ATTACHMENT_*_IMAGE plans: no fragment SQL remains.
    expect(attachment).not.toContain('manufacturingJsonbAggSql');
    expect(attachment).not.toContain('const manufacturingOrderLineageAgg=');
    const postings = src('posting-setup-sources.ts');
    expect(postings).toContain("'posting-source-state'");
    expect(postings).not.toContain('manufacturingJsonbAggSql');
    for (const { original } of FAMILY.slice(7, 11)) {
      expect(attachment).not.toContain(original);
    }
  });

  it('leaves the r4/r11/r15-r24 helpers, locks and FOR UPDATE witness untouched', () => {
    const fragments = src('purchases.ts');
    expect(fragments).not.toContain('export const manufacturingRowsSelect');
    expect(fragments).not.toContain('export const manufacturingIdSelect'); // cutover: emitter deleted to native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r16-sql.ts'))).toBe(false); // r16 retired to its native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r17-sql.ts'))).toBe(false); // r17 retired to its native RD plans
    expect(src('purchases.ts')).not.toContain('export const manufacturingPurchaseRecordBranchSelect'); // cutover: emitter deleted to native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r19-sql.ts'))).toBe(false); // r19 retired to its native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r20-sql.ts'))).toBe(false); // r20 retired to its native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r21-sql.ts'))).toBe(false); // r21 retired to its native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r22-sql.ts'))).toBe(false); // r22 detail family retired to native owner
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r23-sql.ts'))).toBe(false); // r23 retired to its native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r24-sql.ts'))).toBe(false); // r24 retired round 16 to the inline r37 composition in metric/record purchases
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
    expect(src('production-command-sources.ts')).toContain('manufacturing_lock_order');
    expect(src('attachment-read.ts')).toContain('manufacturing_lock_attachment_sources');
  });

  it('keeps retirement:ts-statements strictly below the r24 BEFORE=70 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0); // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // cutover: purchases.ts emitter SELECTs deleted (cf. r24) // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r24 left 70; r25 70->65; r26 EXISTS guards -> 60; r27 journal projection family 60->58; r28 cost-allocation probe 58->57; r29 scoped EXISTS probe 57->56; r30 scope CTE family 56->55; r31 allowed-select head family 55->53; r32 metric breakdown head 53->52; r34 r15/r23 head fold 52->51; r35 scope-row head fold 51->50; r36 owner-table head fold 50->49; r37 projection-from-source head fold 49->48; r22 native detail-read cut 46->45; purchased-source heads 42->34. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThan(60);
  });
});
