import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;

// Lane876 (superseding the r37/r38 renderer folds): the sixteen closed
// `FOR UPDATE` row-lock reads formerly inline in `pos-core.ts` are retired to
// the Rust owner registry (`owner_writes.rs` kinds `core_*lock_543`..`558`).
// The literals below are byte-identity oracles only, never live query
// sources. The advisory lock and the two cross-owner PMS projection fragments
// stay inline in TypeScript (STOP census).
const ORACLE = {
  fulfillment: 'SELECT * FROM pos_fulfillments WHERE id=? FOR UPDATE',
  register: 'SELECT * FROM pos_registers WHERE id=? FOR UPDATE',
  sales: 'SELECT * FROM pos_sales WHERE id=? FOR UPDATE',
  reversal: 'SELECT * FROM pos_room_charge_reversal_requests WHERE id=? FOR UPDATE',
  settingsCompany: 'SELECT company_id FROM pos_settings WHERE company_id=? FOR UPDATE',
  registersByMode: 'SELECT * FROM pos_registers WHERE company_id=? AND mode=? ORDER BY name,id FOR UPDATE',
  settings: 'SELECT * FROM pos_settings WHERE company_id=? FOR UPDATE',
  catalogCompany: 'SELECT * FROM pos_catalog WHERE product_id=? AND company_id=? FOR UPDATE',
  catalog: 'SELECT * FROM pos_catalog WHERE product_id=? FOR UPDATE',
  checkoutJob: "SELECT state FROM pos_jobs WHERE record_id=? AND kind='checkout' FOR UPDATE",
  readyConnection: "SELECT * FROM pos_connections WHERE company_id=? AND state='ready' FOR UPDATE",
  unmappedSettlement: "SELECT * FROM pos_settlements WHERE id=? AND company_id=? AND state='unmapped' FOR UPDATE",
  payoutSettlement: "SELECT * FROM pos_settlements WHERE id=? AND company_id=? AND kind='payout' AND state='paid' FOR UPDATE",
  exceptionJob: "SELECT * FROM pos_jobs WHERE id=? AND company_id=? AND state='exception' AND last_error IS DISTINCT FROM 'POS_LEGACY_REFRESH_MOVED_TO_NATIVE' FOR UPDATE",
  refundJoin: 'SELECT r.id,r.version,r.state refund_state,rp.state payout_state,rp.provider_id,p.method,p.payer_email FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id JOIN pos_payments p ON p.id=rp.payment_id WHERE rp.id=? AND r.company_id=? AND p.company_id=? FOR UPDATE OF rp,r',
  refundPayment: 'SELECT * FROM pos_refund_payments WHERE id=? FOR UPDATE',
  refund: 'SELECT * FROM pos_refunds WHERE id=? FOR UPDATE',
} as const;

const KINDS = [
  'core_readposfulfillmentslock_543',
  'core_readposregisterslock_544',
  'core_reversalrequestlock_545',
  'core_readpossettings2lock_546',
  'core_readposregisters1lock_547',
  'core_readpossettings3lock_548',
  'core_readposcatalog1lock_549',
  'core_readposcatalog2lock_550',
  'core_readposjobs1lock_551',
  'core_readposconnections2lock_552',
  'core_readpossettlements1lock_553',
  'core_readpossettlements3lock_554',
  'core_readposjobs2lock_555',
  'core_readposrefundpayments3lock_556',
  'core_readposrefundpayments5lock_557',
  'core_readposrefunds2lock_558',
] as const;

const SITES = [
  { method: 'readPosFulfillments1', bridge: 'nativePosFulfillmentByIdLockStatement(db, facts.itemId)' },
  { method: 'readPosRegisters3', bridge: "nativePosOne(db, facts.company, 'core_readposregisterslock_544', [facts.id])" },
  { method: 'reversalRequest', bridge: 'nativePosReversalRequestLockStatement(db, id)' },
  { method: 'readPosSettings2', bridge: 'nativePosSettingsCompanyLockStatement<PosRow>(db, facts.company)' },
  { method: 'readPosRegisters1', bridge: 'nativePosRegistersByCompanyModeLockStatement(db, facts.company, facts.mode)' },
  { method: 'readPosSettings3', bridge: 'nativePosSettingsByCompanyLockStatement(db, facts.company)' },
  { method: 'readPosCatalog1', bridge: 'nativePosCatalogByProductCompanyLockStatement(db, facts.productId, facts.company)' },
  { method: 'readPosCatalog2', bridge: 'nativePosCatalogByProductLockStatement(db, facts.productId)' },
  { method: 'readPosJobs1', bridge: 'nativePosCheckoutJobLockStatement(db, facts.id)' },
  { method: 'readPosConnections2', bridge: 'nativePosReadyConnectionLockStatement(db, facts.company)' },
  { method: 'readPosSettlements1', bridge: 'nativePosUnmappedSettlementLockStatement(db, facts.id, facts.company)' },
  { method: 'readPosSettlements3', bridge: 'nativePosPaidPayoutSettlementLockStatement(db, facts.id, facts.company)' },
  { method: 'readPosJobs2', bridge: 'nativePosExceptionJobLockStatement(db, facts.id, facts.company)' },
  { method: 'readPosRefundPayments3', bridge: 'nativePosRefundPaymentJoinLockStatement(db, facts.record_id, facts.company, facts.company2)' },
  { method: 'readPosRefundPayments5', bridge: 'nativePosRefundPaymentByIdLockStatement(db, facts.refundPaymentId)' },
  { method: 'readPosRefunds2', bridge: 'nativePosRefundByIdLockStatement(db, facts.refund_id)' },
] as const;

describe('POS lane876 core row-lock retirement (ex r37 renderer folds)', () => {
  test('every byte oracle is absent from pos-core.ts and sole-owned by owner_writes.rs', () => {
    const core = read('pos-core.ts');
    const owner = read('owner_writes.rs');
    const bridge = read('native-pos-core-statement.ts');
    for (const sql of Object.values(ORACLE)) {
      expect(core).not.toContain(sql);
      expect(owner).toContain(sql);
    }
    expect((core.match(/FOR UPDATE/g) ?? []).length).toBe(0);
    expect(core).not.toContain('posFulfillmentByIdLockSql');
    expect(core).not.toContain('posRegisterByIdLockSql');
    for (const kind of KINDS) {
      expect(owner).toContain(`"${kind}"`);
      expect(bridge).toContain(`'${kind}'`);
    }
    expect(owner).toContain('assert_eq!(KINDS.len(), 278)');
  });

  test('per-site byte oracles: all sixteen call sites delegate with the original binds', () => {
    const core = read('pos-core.ts');
    for (const site of SITES) {
      const i = core.indexOf(`${site.method}:`);
      expect(i, site.method).toBeGreaterThanOrEqual(0);
      expect(core.slice(i, i + 320), site.method).toContain(site.bridge);
    }
    expect(occurrences(core, 'nativePosSaleByIdLockStatement(db, facts.saleId)')).toBe(1);
    expect(occurrences(core, 'nativePosSaleByIdLockStatement(db, facts.sale_id)')).toBe(1);
  });

  test('advisory lock retired to native kind, PMS fragments and registries stay pinned (STOP census)', () => {
    const core = read('pos-core.ts');
    expect(core).toContain("nativePosRun(db, facts.companyId, 'core_writecontext1_559', [facts.companyId])");
    expect(core).not.toContain('${pmsProjectionSources.pms_properties}');
    expect(core).toContain('nativePosPmsPropertyStatement(db, facts)');
    expect(core).not.toContain('${pmsProjectionSources.pms_sources}');
    expect(core).toContain('nativePosPmsSourcePropertyStatement(db, facts)');
    expect(read('pos.ts')).not.toContain('${pmsProjectionSources.pms_sources}');
    expect(read('pos.ts')).toContain('nativePosPmsSourceReversalStatement(db, facts)');
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
  });

  test('retirement: ts SELECT statements 99 -> 83 (KINDS 248 -> 264)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(2);
    expect(total).toBeLessThan(182);
  });
});
