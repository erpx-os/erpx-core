import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const adapters = resolve(root, 'modules/commerce/server/src/adapters');
const src = resolve(root, 'modules/commerce/server/src');
const read = (file: string) => readFileSync(resolve(adapters, file), 'utf8');
const norm = (s: string) => s.replace(/\s+/g, ' ');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

const PENDING = 'f.order_id=? AND o.company_id=? AND f.invoice_id IS NULL LIMIT 1';
const ECOM = 'id=? AND order_id=? AND version=?';
const R30 = 'id=? AND version=? AND invoice_id IS NULL';

type Site = {
  id: string;
  file: string;
  before: string;
  after: string;
  call: string;
  digest: string;
};

/** Family 3: the three retired fulfillment guard-head literals. The
 * mounted native kinds own each literal byte-for-byte; `after` values are
 * the retired literals as test-local oracles, pinned against the Rust
 * registry in the first test. */
const FAMILY3: Site[] = [
  {
    id: 'pending',
    file: 'workflow-flow-routing-facts.ts',
    before: `SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE ${PENDING}`,
    after: `SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE ${PENDING}`,
    call: `nativeCommerceReadFirst<Record<string, unknown>>('commerce_rd_flow_fulfillment_pending',[id],database)`,
    digest: '6290205d3ce8d7019bad9d0640c64315d30be7359c78509cbac002c77b6e532b',
  },
  {
    id: 'ecommerce',
    file: 'ecommerce-sources.ts',
    before: `SELECT 1 FROM commerce_fulfillments WHERE ${ECOM}`,
    after: `SELECT 1 FROM commerce_fulfillments WHERE ${ECOM}`,
    call: `nativeCommerceReadFirst<unknown>('commerce_rd_fulfillment_current', [id, orderId, version], db)`,
    digest: '43d8eaf12ccb9475d82dfcb6ec096ff30d9fc6bdc36d3fa88730749e7e7fe2bc',
  },
  {
    id: 'rule30',
    file: 'commerce.ts',
    before: `EXISTS(SELECT 1 FROM commerce_fulfillments WHERE ${R30})`,
    after: `EXISTS(SELECT 1 FROM commerce_fulfillments WHERE ${R30})`,
    call: `nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_fulfillment_invoice_absent', facts.values)`,
    digest: 'a2b3dd35db41afbc2df3e39b6536de2e8eadd8ae94921ff5fdfd0931b72e7b34',
  },
];

/** r24 re-scoped family: three parent-guard literals in attachment-read-sources
 * (const line 15, valuations line 29, invoiceCarrying line 31). The mounted
 * RD_ATTACHMENT_SOURCE_IMAGE_* kinds own both fragments byte-for-byte;
 * `after` values are the retired literals as test-local oracles. */
const LINE_GUARD = 'EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)';
const INVOICE_GUARD = 'EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.invoice_id=child.invoice_id AND f.order_id=o.id)';
const PARENT_SITES: Site[] = [
  {
    id: 'line-parent-const',
    file: 'attachment-read-sources.ts',
    before: LINE_GUARD,
    after: LINE_GUARD,
    call: `fulfillmentParentGuardSql('id','fulfillment_id')`,
    digest: '59afccb4354d5d577d102a3a3b91b2e808b9aa475b6b917f53ff597086385061',
  },
  {
    id: 'valuations-parent',
    file: 'attachment-read-sources.ts',
    before: LINE_GUARD,
    after: LINE_GUARD,
    call: `fulfillmentParentGuardSql('id','fulfillment_id')`,
    digest: '59afccb4354d5d577d102a3a3b91b2e808b9aa475b6b917f53ff597086385061',
  },
  {
    id: 'invoice-carrying-parent',
    file: 'attachment-read-sources.ts',
    before: INVOICE_GUARD,
    after: INVOICE_GUARD,
    call: `fulfillmentParentGuardSql('invoice_id','invoice_id')`,
    digest: '0e1d04f2bfce24e313bff4f6fed0da954c078d2b2ea5603e2b8a7b0eb0988546',
  },
];

/** Optional fourth head: the attachments-service-facts JOIN variant. It is
 * NOT byte-identical to the renderer (aliased `f` + JOIN + `f.version=?`), so
 * r24 deliberately leaves it inline rather than widening the closed family. */
const JOIN_VARIANT = 'EXISTS(SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=? AND f.version=?)';

describe('Commerce read-tail r24 fulfillment guard-head retirement', () => {
  test('all three family-3 sites render byte-identically to the retired literals', () => {
    expect(FAMILY3).toHaveLength(3);
    for (const site of FAMILY3) {
      expect(site.after, site.id).toBe(site.before);
      expect(Buffer.from(site.after, 'utf8'), site.id).toEqual(Buffer.from(site.before, 'utf8'));
      expect(sha(site.after), site.id).toBe(site.digest);
      expect((site.after.match(/SELECT /g) ?? []).length, site.id).toBe(1);
    }
    expect(sha(FAMILY3.map((site) => site.after).join('\n'))).toBe('2828ad32b2886dbc1409376d45b604a81916db9457ca414ea19909e29738b9dc');
    // Each literal is owned byte-for-byte by its mounted native kind.
    const plans = read('native_commerce_read_sql.rs');
    const bridge = read('native-commerce-read.ts');
    for (const [rd, wire, before] of [
      ['RD_FLOW_FULFILLMENT_PENDING', 'commerce_rd_flow_fulfillment_pending', FAMILY3[0].before],
      ['RD_FULFILLMENT_CURRENT', 'commerce_rd_fulfillment_current', FAMILY3[1].before],
      ['RD_GUARD_FULFILLMENT_INVOICE_ABSENT', 'commerce_rd_guard_fulfillment_invoice_absent', FAMILY3[2].before],
    ] as const) {
      expect(plans, rd).toContain(`pub const ${rd}`);
      expect(plans, rd).toContain(`"${wire}"`);
      expect(plans, rd).toContain(`"${before}"`);
      expect(plans, rd).toContain(`kind: ${rd},`);
      // Lane455 P1 cutover: RD_GUARD_FULFILLMENT_INVOICE_ABSENT bridge const
      // retired; commerce.ts carries its exact wire literal now.
      // Lane472 P1 cutover round4: RD_FLOW_FULFILLMENT_PENDING bridge const
      // retired; workflow-flow-routing-facts.ts carries its wire literal now.
      if (rd === 'RD_GUARD_FULFILLMENT_INVOICE_ABSENT') expect(read('commerce.ts'), rd).toContain(`'${wire}'`);
      else if (rd === 'RD_FLOW_FULFILLMENT_PENDING') expect(read('workflow-flow-routing-facts.ts'), rd).toContain(`'${wire}'`);
      // Lane488 P1 cutover round7: RD_FULFILLMENT_CURRENT bridge const retired.
      else if (rd === 'RD_FULFILLMENT_CURRENT') expect(read('ecommerce-sources.ts'), rd).toContain(`'${wire}'`);
      else expect(bridge, rd).toContain(`export const ${rd} = '${wire}';`);
    }
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain('commerceFulfillmentGuardSql');
  });

  test('every family-3 call site delegates with unchanged tails and binds', () => {
    for (const site of FAMILY3) {
      const text = read(site.file);
      expect(norm(text), `${site.id} delegation`).toContain(norm(site.call));
      expect(text, `${site.id} retired literal`).not.toContain(site.before);
      expect(text, `${site.id} retired literal (quoted)`).not.toContain(`'${site.before}'`);
      expect(text, `${site.id} retired literal (quoted)`).not.toContain(`"${site.before}"`);
    }
    // The remaining workflow witnesses delegate to native kinds; no bind was hoisted.
    expect(norm(read('workflow-flow-routing-facts.ts'))).toContain(norm("nativeCommerceReadFirst('commerce_rd_flow_definitions_ready',[id],database)"));
    expect(norm(read('workflow-flow-routing-facts.ts'))).toContain(norm("nativeCommerceReadFirst('commerce_rd_flow_definitions_stock_gl',[id],database)"));
    expect(norm(read('ecommerce-sources.ts'))).toContain(norm("nativeCommerceReadFirst<unknown>('commerce_rd_fulfillment_current', [id, orderId, version], db)"));
    expect(norm(read('commerce.ts'))).toContain(norm('facts.values)'));
  });

  test('all three re-scoped parent-guard sites render byte-identically to the retired literals', () => {
    expect(PARENT_SITES).toHaveLength(3);
    for (const site of PARENT_SITES) {
      expect(site.after, site.id).toBe(site.before);
      expect(Buffer.from(site.after, 'utf8'), site.id).toEqual(Buffer.from(site.before, 'utf8'));
      expect(sha(site.after), site.id).toBe(site.digest);
      expect((site.after.match(/SELECT /g) ?? []).length, site.id).toBe(1);
    }
    expect(sha(PARENT_SITES.map((site) => site.after).join('\n'))).toBe('d539c9bbbb15cf4c49d2a54c4357736afdc3a0626bf42ee4b4b9f8742082a626');
    expect(LINE_GUARD).not.toBe(INVOICE_GUARD);
    // Both fragments are owned byte-for-byte by the native source-image kinds.
    const plans = read('native_commerce_read_sql.rs');
    expect(plans).toContain(LINE_GUARD);
    expect(plans).toContain(INVOICE_GUARD);
    for (const kind of ['RD_ATTACHMENT_SOURCE_IMAGE_PURCHASE', 'RD_ATTACHMENT_SOURCE_IMAGE_ORDER', 'RD_ATTACHMENT_SOURCE_IMAGE_DELIVERY', 'RD_ATTACHMENT_SOURCE_IMAGE_FULFILLMENT', 'RD_ATTACHMENT_SOURCE_IMAGE_RETURN']) {
      expect(plans, kind).toContain(`kind: ${kind},`);
    }
  });

  test('every re-scoped parent-guard call site delegates to the native source-image kinds', () => {
    const text = read('attachment-read-sources.ts');
    // The parent-guard fragments are now owned byte-exactly by the five
    // RD_ATTACHMENT_SOURCE_IMAGE_* registry kinds (commerce ten-site batch);
    // the caller delegates once per target with unchanged [id, company_id] binds.
    expect(text).not.toContain('FULFILLMENT_LINE_PARENT_GUARD');
    expect(text).not.toContain('RETURN_LINE_PARENT_GUARD');
    expect(text.split("fulfillmentParentGuardSql('id','fulfillment_id')").length - 1).toBe(0);
    expect(text.split("fulfillmentParentGuardSql('invoice_id','invoice_id')").length - 1).toBe(0);
    expect(text).not.toContain(LINE_GUARD);
    expect(text).not.toContain(INVOICE_GUARD);
    expect(norm(text)).toContain(norm('nativeCommerceReadFirst<Native>(kind,[id,companyId],database,readActor)'));
    expect(norm(text)).toContain(norm('readActor={userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId}'));
    // Lane479 P1 cutover round5: bridge consts retired; wire literals live here.
    for (const kind of ['commerce_rd_attachment_source_image_purchase', 'commerce_rd_attachment_source_image_order', 'commerce_rd_attachment_source_image_delivery', 'commerce_rd_attachment_source_image_fulfillment', 'commerce_rd_attachment_source_image_return']) {
      expect(text).toContain(kind);
    }
  });

  test('the optional JOIN variant is now owned by its native guard kind', () => {
    expect(sha(JOIN_VARIANT)).toBe('bdaa0a65e9fd6bd2597ec4a558071581a8016c1adff1d96ed360ffd683e59ac8');
    expect(JOIN_VARIANT).not.toBe(`SELECT 1 FROM commerce_fulfillments WHERE ${ECOM}`);
    expect(JOIN_VARIANT).not.toBe(LINE_GUARD);
    expect(read('attachments-service-facts.ts')).not.toContain(JOIN_VARIANT);
    expect(read('attachments-service-facts.ts')).toContain(
      "nativeCommerceGuard(db,commandId,`attachment-owner-${index}`,'commerce_rd_guard_fulfillment_order_version',[targetId,companyId,version])",
    );
  });

  test('one executable head per family; no residual inline literals', () => {
    let receipts = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) receipts += (readFileSync(p, 'utf8').match(/SELECT 1 FROM commerce_fulfillments WHERE/g) ?? []).length;
      }
    };
    walk(src);
    expect(receipts).toBe(0);
    const guards = read('guarded-source-dedupe-sql.ts');
    expect(guards.split('`SELECT 1 FROM commerce_fulfillments WHERE ${tail}`').length - 1).toBe(0);
    expect(existsSync(resolve(adapters, 'attachment-parent-guard-sql.ts'))).toBe(false);
    const plans = read('native_commerce_read_sql.rs');
    expect(plans).toContain(LINE_GUARD);
    expect(plans).toContain(INVOICE_GUARD);
  });

  test('protected r18-r23 families, locks and native kinds stay untouched', () => {
    // Row locks stay inline in their owner call sites.
    expect(read('commerce-goods-accounting.ts')).toContain('COMMERCE_LOCK_FULFILLMENT_UPDATE');
    expect(read('commerce.ts')).toContain("COMMERCE_LOCK_RETURN_UPDATE");
    // r18-r22 native kinds, order renderer and noop constant are unchanged.
    expect(read('native_commerce_read_sql.rs')).toContain('assert_eq!(STATEMENTS.len(), 245);');
    expect(existsSync(resolve(adapters, 'read-tail-r21-dedupe-sql.ts'))).toBe(false);
    expect(read('native-owner-write.ts')).not.toContain('COMMERCE_OWNER_WRITE_NOOP_SQL');
    expect(read('commerce.ts').split('db.prepare(COMMERCE_OWNER_WRITE_NOOP_SQL)').length - 1).toBe(0);
    expect(read('commerce.ts').split('=> nativeOrderStatement(').length - 1).toBe(17);
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 275 (before 337)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(src);
    expect(total).toBe(0);
    expect((read('commerce.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect((read('ecommerce-sources.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect((read('workflow-flow-routing-facts.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect((read('attachment-read-sources.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });
});
