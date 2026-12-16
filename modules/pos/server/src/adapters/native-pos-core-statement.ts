import 'server-only';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { SqlValueRow } from '@erpx/platform-runtime-server/public/runtime/sql';
import { nativePosAll, nativePosEffect, nativePosGuard, nativePosLock, nativePosOne, nativePosStatement } from './native-owner-write';

/**
 * Owner-issued POS core workspace reads (shifts family) for caller-owned
 * transactions. The SQL lives in the native POS owner registry
 * (`erpx-server-pos::adapters::core_reads`); this bridge sends a typed kind and
 * positional values only. The caller executes the statement on its own unit,
 * so no TypeScript SQL, mirror or fallback reader exists for this family.
 */

type Scope = { company: string; branch: string | null; branch2: string | null };

/** Owner-issued shift list with the cash-expected projection. */
export async function nativePosShiftsStatement(db: SqlDatabase, scope: Scope): Promise<SqlValueRow[]> {
  return nativePosAll(db, scope.company, 'pos_core_shifts', [scope.company, scope.branch, scope.branch2]);
}

/** Owner-issued restaurant table list. */
export async function nativePosTablesStatement(db: SqlDatabase, scope: Scope): Promise<SqlValueRow[]> {
  return nativePosAll(db, scope.company, 'pos_core_tables', [scope.company, scope.branch, scope.branch2]);
}

/** Owner-issued cash-movement list joined to its shift register. */
export async function nativePosCashMovementsStatement(db: SqlDatabase, scope: Scope): Promise<SqlValueRow[]> {
  return nativePosAll(db, scope.company, 'pos_core_cash_movements', [scope.company, scope.branch, scope.branch2]);
}

/** Exact row shape of the retired startup register projection. */
type PosStartupRegisterRow = Readonly<{
  id: string;
  branch_id: string;
  warehouse_id: string;
  name: string;
  mode: string;
  active: boolean;
  version: number;
}>;

/**
 * Owner-issued POS startup register list. The SQL lives in the native POS owner
 * registry (`erpx-server-pos::adapters::core_reads`, kind
 * `pos_core_startup_registers`) and is byte-identical to the retired literal in
 * `startup.ts`. Caller-transaction, lock-free and Company/branch scoped; no
 * local SQL, mirror or fallback remains.
 */
export async function nativePosStartupRegistersStatement(
  db: SqlDatabase,
  scope: Scope,
): Promise<PosStartupRegisterRow[]> {
  return nativePosAll(db, scope.company, 'pos_core_startup_registers', [
    scope.company, scope.branch, scope.branch2,
  ]) as Promise<PosStartupRegisterRow[]>;
}

type PosSalesEvidenceScope = {
  id: string;
  company: string;
  branch: string | null;
  branch2: string | null;
  currency: string;
  from: string;
  to: string;
};

/**
 * Owner-issued executive-evidence sale row. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readpossales3_520`); this bridge sends only the typed kind and scoped
 * values. It replaces the two byte-identical `readPosSales3`/`readPosSales4`
 * TypeScript literals in `pos.ts`, so no local SQL, mirror or fallback remains.
 */
export async function nativePosSalesEvidenceStatement(db: SqlDatabase, facts: PosSalesEvidenceScope): Promise<SqlValueRow | null> {
  return nativePosOne(db, facts.company, 'core_readpossales3_520', [
    facts.id, facts.company, facts.branch, facts.branch2, facts.currency, facts.from, facts.to,
  ]);
}

/**
 * Owner-issued plain by-id sale row. The SQL lives in the native POS owner
 * registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readpossalesbyid_521`); this bridge sends only the typed kind and the
 * sale id. It replaces the three byte-identical by-id `pos_sales` row literals
 * in `pos-core.ts`, `pos-daily.ts` and `pos-stripe.ts`, so no
 * local SQL, mirror or fallback remains. The read is scoped by sale id alone;
 * no actor/Company threading is required.
 */
export async function nativePosSaleByIdStatement(db: SqlDatabase, saleId: unknown): Promise<SqlValueRow | null> {
  return nativePosOne(db, '', 'core_readpossalesbyid_521', [saleId]);
}

/**
 * Owner-issued by-id sale row with the caller's row lock. The SQL lives in
 * the native POS owner registry (`erpx-server-pos::adapters::owner_writes`,
 * kind `core_readpossaleslock_542`) and is byte-identical to the shared
 * by-id sale lock head retired from the `readPosSales1`/`readPosSales2`
 * call sites in `pos-core.ts` (lane822). The registry statement carries
 * the row lock, which this bridge binds and executes on the caller's own
 * serializable unit, so the lock semantics are unchanged. No TypeScript
 * SQL, mirror or fallback reader remains for this family.
 */
export async function nativePosSaleByIdLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  saleId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readpossaleslock_542', [saleId]);
}

/**
 * Owner-issued by-id fulfillment row with the caller's row lock (lane876).
 * Byte-identical to the retired `posFulfillmentByIdLockSql` renderer head in
 * `pos-core.ts` (`readPosFulfillments1`); executes on the caller's unit.
 */
export async function nativePosFulfillmentByIdLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  itemId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readposfulfillmentslock_543', [itemId]);
}

/**
 * Owner-issued by-id register row with the caller's row lock (lane876).
 * Byte-identical to the retired `posRegisterByIdLockSql` renderer head in
 * `pos-core.ts` (`readPosRegisters3`); executes on the caller's unit.
 */
export async function nativePosRegisterByIdLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  registerId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readposregisterslock_544', [registerId]);
}

/**
 * Owner-issued by-id room-charge reversal request row with the caller's row
 * lock (lane876). Byte-identical to the retired `reversalRequest` literal in
 * `pos-core.ts`; executes on the caller's unit.
 */
export async function nativePosReversalRequestLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  requestId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_reversalrequestlock_545', [requestId]);
}

/**
 * Owner-issued settings company-id row with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosSettings2` literal in `pos-core.ts`.
 */
export async function nativePosSettingsCompanyLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'core_readpossettings2lock_546', [company]);
}

/**
 * Owner-issued register list by Company/mode with the caller's row lock
 * (lane876). Byte-identical to the retired `readPosRegisters1` literal in
 * `pos-core.ts`; binds stay in the retired Company, mode order.
 */
export async function nativePosRegistersByCompanyModeLockStatement(
  db: SqlDatabase,
  company: string,
  mode: string,
): Promise<SqlValueRow[]> {
  return nativePosAll(db, company, 'core_readposregisters1lock_547', [company, mode]);
}

/**
 * Owner-issued settings row by Company with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosSettings3` literal in `pos-core.ts`.
 */
export async function nativePosSettingsByCompanyLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'core_readpossettings3lock_548', [company]);
}

/**
 * Owner-issued catalog row by product/Company with the caller's row lock
 * (lane876). Byte-identical to the retired `readPosCatalog1` literal.
 */
export async function nativePosCatalogByProductCompanyLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  productId: string,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'core_readposcatalog1lock_549', [productId, company]);
}

/**
 * Owner-issued catalog row by product with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosCatalog2` literal in `pos-core.ts`.
 */
export async function nativePosCatalogByProductLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  productId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readposcatalog2lock_550', [productId]);
}

/**
 * Owner-issued checkout job state row with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosJobs1` literal in `pos-core.ts`.
 */
export async function nativePosCheckoutJobLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  recordId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readposjobs1lock_551', [recordId]);
}

/**
 * Owner-issued ready connection row with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosConnections2` literal in `pos-core.ts`.
 */
export async function nativePosReadyConnectionLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'core_readposconnections2lock_552', [company]);
}

/**
 * Owner-issued unmapped settlement row with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosSettlements1` literal in `pos-core.ts`.
 */
export async function nativePosUnmappedSettlementLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  settlementId: string,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'core_readpossettlements1lock_553', [settlementId, company]);
}

/**
 * Owner-issued paid payout settlement row with the caller's row lock
 * (lane876). Byte-identical to the retired `readPosSettlements3` literal.
 */
export async function nativePosPaidPayoutSettlementLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  settlementId: string,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'core_readpossettlements3lock_554', [settlementId, company]);
}

/**
 * Owner-issued exception job row with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosJobs2` literal in `pos-core.ts`.
 */
export async function nativePosExceptionJobLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  jobId: string,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'core_readposjobs2lock_555', [jobId, company]);
}

/**
 * Owner-issued refund-payment join row with the caller's `FOR UPDATE OF rp,r`
 * lock (lane876). Byte-identical to the retired `readPosRefundPayments3`
 * literal in `pos-core.ts`; binds stay in the retired order.
 */
export async function nativePosRefundPaymentJoinLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  recordId: unknown,
  company: string,
  company2: string,
): Promise<T | null> {
  return nativePosOne<T>(db, String(company ?? ''), 'core_readposrefundpayments3lock_556', [recordId, company, company2]);
}

/**
 * Owner-issued by-id refund-payment row with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosRefundPayments5` literal.
 */
export async function nativePosRefundPaymentByIdLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  refundPaymentId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readposrefundpayments5lock_557', [refundPaymentId]);
}

/**
 * Owner-issued by-id refund row with the caller's row lock (lane876).
 * Byte-identical to the retired `readPosRefunds2` literal in `pos-core.ts`.
 */
export async function nativePosRefundByIdLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  refundId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readposrefunds2lock_558', [refundId]);
}

/**
 * Owner-issued settings-currency read. The SQL lives in the native POS owner
 * registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readpossettingscurrency_522`); this bridge sends only the typed kind and
 * the Company value. It replaces the two byte-identical settings-currency
 * row literals in `pos-daily.ts`, so no local SQL, mirror or fallback reader
 * remains.
 */
export async function nativePosSettingsCurrencyStatement(db: SqlDatabase, company: string): Promise<SqlValueRow | null> {
  return nativePosOne(db, company, 'core_readpossettingscurrency_522', [company]);
}

/**
 * Owner-issued hospitality-setup settings read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readpossettingsenabledcurrency_537`) and is byte-identical to the
 * settings literal in `pms-hospitality-setup-facts.ts`. Caller-transaction read
 * scoped by Company; no local SQL, mirror or fallback remains.
 */
export async function nativePosSettingsEnabledCurrencyStatement(db: SqlDatabase, company: string): Promise<SqlValueRow | null> {
  return nativePosOne(db, company, 'core_readpossettingsenabledcurrency_537', [company]);
}

/**
 * Owner-issued hospitality-setup restaurant register list. The SQL lives in the
 * native POS owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readposrestaurantregisters_538`) and is byte-identical to the registers
 * literal in `pms-hospitality-setup-facts.ts`. Caller-transaction read scoped by
 * Company and Branch; no local SQL, mirror or fallback remains.
 */
export async function nativePosRestaurantRegistersStatement(
  db: SqlDatabase,
  company: string,
  branch: string,
): Promise<SqlValueRow[]> {
  return nativePosAll(db, company, 'core_readposrestaurantregisters_538', [company, branch]);
}

/**
 * Owner-issued by-id register row. The SQL lives in the native POS owner
 * registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readposregisterbyid_539`) and is byte-identical to the two retired
 * literals in `pos.ts` (`readPosRegisters3`) and `pos-core.ts`
 * (`readPosRegisters6`). This bridge sends only the typed kind and register id;
 * the caller executes the registry statement on its own transaction, so no
 * local SQL, mirror or fallback remains. The lock-bearing by-id register reads
 * and refund reads stay in TypeScript and are unchanged.
 */
export async function nativePosRegisterByIdStatement<T = SqlValueRow>(
  db: SqlDatabase,
  registerId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readposregisterbyid_539', [registerId]);
}

/**
 * Owner-issued posting-journal id read. The SQL lives in the native POS owner
 * registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readpospostingsjournal_523`); this bridge sends only the typed kind and
 * the posting source key. It replaces the two byte-identical journal-id row
 * literals in `pos-core.ts` and `pos-stripe.ts`, so no local SQL, mirror or
 * fallback remains. The read is scoped by source key alone; no actor/Company
 * threading is required.
 */
export async function nativePosPostingJournalStatement(db: SqlDatabase, sourceKey: unknown): Promise<SqlValueRow | null> {
  return nativePosOne(db, '', 'core_readpospostingsjournal_523', [sourceKey]);
}

/**
 * Owner-issued register-catalog membership read. The SQL lives in the native
 * POS owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readposregistercatalog_524`); this bridge sends only the typed kind and
 * the product, branch and Company values. It replaces the two byte-identical
 * `readPosRegisterCatalog1` SQL literals in `pos-core.ts` and `pos-images.ts`,
 * so no local SQL, mirror or fallback remains. Caller-transaction read scoped
 * by product, branch and Company.
 */
export async function nativePosRegisterCatalogStatement(
  db: SqlDatabase,
  productId: string,
  branchId: string,
  company: string,
): Promise<SqlValueRow | null> {
  return nativePosOne(db, company, 'core_readposregistercatalog_524', [productId, branchId, company]);
}

/**
 * Owner-issued POS settings accounts read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readpossettingsaccounts_525`); this bridge sends only the typed kind and
 * the Company value. It replaces the three byte-identical accounts-json row
 * literals in `pms-booking-change-facts.ts`, `pms-booking-facts.ts` and
 * `pms-counter-payment-facts.ts`, so no local SQL, mirror or fallback reader
 * remains. Caller-transaction read scoped by Company.
 */
export async function nativePosSettingsAccountsStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'core_readpossettingsaccounts_525', [company]);
}

/**
 * Owner-issued Stripe control-route read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `stripe_readposstriperoutes_355`); this bridge sends only the typed kind and
 * positional values. It replaces the three byte-identical
 * `pos_stripe_routes` account/livemode row literals in `pos-stripe.ts`, so no
 * local SQL, mirror or fallback reader remains.
 * Caller-transaction read scoped by account id and livemode.
 */
export async function nativePosStripeRoutesStatement<T = SqlValueRow>(
  db: SqlDatabase,
  accountId: string,
  livemode: boolean,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'stripe_readposstriperoutes_355', [accountId, livemode]);
}

/**
 * Owner-issued Stripe connection row read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `stripe_readposconnections_526`); this bridge sends only the typed kind and
 * the Company value. It replaces the three byte-identical `pos_connections`
 * by-company row literals (`readPosConnections1`/`3`/`4`) in `pos-stripe.ts`, so
 * no local SQL, mirror or fallback reader remains. Caller-transaction read
 * scoped by Company.
 */
export async function nativePosConnectionsStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, String(companyId ?? ''), 'stripe_readposconnections_526', [companyId]);
}

/**
 * Owner-issued Stripe by-id payment row with the caller's row lock. The SQL lives
 * in the native POS owner registry (`erpx-server-pos::adapters::owner_writes`,
 * kind `stripe_readpospaymentsbyid_527`) and is byte-identical to the four
 * deleted by-id payment row literals in `pos-stripe.ts`
 * (`readPosPayments1`-`4`). The registry statement carries
 * `FOR UPDATE`, which this bridge binds and executes on the caller's own
 * serializable unit, so the Stripe transaction lock semantics are unchanged.
 * No TypeScript SQL, mirror or fallback reader remains for this family.
 */
export async function nativePosPaymentByIdStatement<T = SqlValueRow>(
  db: SqlDatabase,
  paymentId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'stripe_readpospaymentsbyid_527', [paymentId]);
}

/**
 * Owner-issued PMS booking connection-readiness row. The SQL lives in the
 * native POS owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `stripe_readposbookingconnection_528`) and is byte-identical to the two
 * deleted `SELECT * FROM pos_connections WHERE company_id=? AND state='ready'
 * AND charges_enabled=true AND payouts_enabled=true` literals in
 * `pms-booking-change-facts.ts` and `pms-booking-facts.ts`. This bridge sends
 * only the kind and Company value; the caller executes the registry statement
 * on its own unit, so no TypeScript SQL, mirror or fallback reader remains.
 */
export async function nativePosBookingConnectionStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, String(companyId ?? ''), 'stripe_readposbookingconnection_528', [companyId]);
}

/**
 * Owner-issued Stripe entrypoint connection-readiness jobs read. The SQL lives
 * in the native POS owner registry (`erpx-server-pos::adapters::owner_writes`,
 * kind `stripe_readposjobsentrypoint_529`) and is byte-identical to the deleted
 * literal in `stripe-entrypoint-facts.ts`. This bridge sends only the kind and
 * Company value; the caller executes the registry statement on its own unit,
 * so no TypeScript SQL, mirror or fallback reader remains. The companion
 * connection read reuses the byte-identical `nativePosConnectionsStatement`
 * (`stripe_readposconnections_526`). The full `SqlResult` is returned so the
 * presentation consumer keeps its existing `.results` contract unchanged.
 */
export async function nativePosStripeEntrypointJobsStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: unknown,
): Promise<SqlResult<T>> {
  return (await nativePosStatement(db, String(companyId ?? ''), 'stripe_readposjobsentrypoint_529', [companyId])).all<T>();
}

/**
 * Owner-issued POS presentation movement-sale projection. The read lives in
 * the native POS owner registry (`erpx-server-pos::adapters::owner_writes`,
 * kind `pos_readposmovementsale_530`) and is byte-identical to the retired
 * literal in `movement-presentation-query.ts`. This bridge sends only the kind
 * and the movement/Company/Branch values; the caller executes the registry
 * statement on its own unit, so no local SQL, mirror or fallback reader remains.
 */
export async function nativePosMovementSaleStatement<T = SqlValueRow>(
  db: SqlDatabase,
  movementId: string,
  companyId: string,
  branchId: string | null,
): Promise<T | null> {
  return nativePosOne<T>(db, companyId, 'pos_readposmovementsale_530', [movementId, companyId, branchId, branchId]);
}

/**
 * Owner-issued POS product-image catalog guard read. The SQL lives in the
 * native POS owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `images_readposcatalog_531`) and is byte-identical to the retired guard
 * literal in `pos-images.ts`, which validated the current catalog version
 * before saving a product image. This bridge sends only the kind and the
 * product/Company values; the caller executes the registry statement on its
 * own unit, so no local SQL, mirror or fallback reader remains.
 */
export async function nativePosCatalogStatement<T = SqlValueRow>(
  db: SqlDatabase,
  productId: string,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'images_readposcatalog_531', [productId, company]);
}

/**
 * Owner-issued POS product-image attachment-source guard read. The SQL lives
 * in the native POS owner registry (`erpx-server-pos::adapters::owner_writes`,
 * kind `images_readposproductimages_532`) and is byte-identical to the retired
 * guard literal in `pos-images.ts`, which read the attachment source id of an
 * existing product image before a versioned save. This bridge sends only the
 * kind and the image/Company/product values; the caller executes the registry
 * statement on its own unit, so no local SQL, mirror or fallback reader
 * remains.
 */
export async function nativePosProductImagesStatement<T = SqlValueRow>(
  db: SqlDatabase,
  imageId: string,
  company: string,
  productId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'images_readposproductimages_532', [imageId, company, productId]);
}

/**
 * Owner-issued PMS PromptPay/daily-payout connection probe. The SQL lives in
 * the native POS owner registry (`erpx-server-pos::adapters::owner_writes`,
 * kind `pms_readposconnectionspromptpay_533`) and is byte-identical to the
 * retired `readPosConnections` literal in `pms-command-facts.ts`. This bridge
 * sends only the kind and Company value; the caller executes the registry
 * statement on its own unit, so no local SQL, mirror or fallback remains.
 */
export async function nativePosPromptPayConnectionStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, companyId, 'pms_readposconnectionspromptpay_533', [companyId]);
}

/**
 * Owner-issued PMS card/PromptPay charge-readiness probe. The SQL lives in the
 * native POS owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `pms_readposconnectionscharge_534`) and is byte-identical to the retired
 * `readPosConnections2` literal in `pms-command-facts.ts`. This bridge sends
 * only the kind, Company and livemode-fact values; the caller executes the
 * registry statement on its own unit, so no local SQL, mirror or fallback
 * remains.
 */
export async function nativePosChargeConnectionStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: string,
  fact1: string,
): Promise<T | null> {
  return nativePosOne<T>(db, companyId, 'pms_readposconnectionscharge_534', [companyId, fact1]);
}

/**
 * Owner-issued PMS connection account/livemode probe. The SQL lives in the
 * native POS owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `pms_readposconnectionsaccount_535`) and is byte-identical to the retired
 * `readPosConnections3` literal in `pms-command-facts.ts`. This bridge sends
 * only the kind and Company value; the caller executes the registry statement
 * on its own unit, so no local SQL, mirror or fallback remains.
 */
export async function nativePosConnectionAccountStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, companyId, 'pms_readposconnectionsaccount_535', [companyId]);
}

/**
 * Owner-issued counter-payment connection readiness read. The SQL lives in
 * the native POS owner registry (`erpx-server-pos::adapters::owner_writes`,
 * kind `counter_readposconnectionreadiness_536`) and is byte-identical to the
 * retired `readPosConnections` literal in `pms-counter-payment-facts.ts`. This
 * bridge sends only the kind and Company value; the caller executes the
 * registry statement on its own unit, so no local SQL, mirror or fallback
 * remains.
 */
export async function nativePosCounterPaymentConnectionStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, companyId, 'counter_readposconnectionreadiness_536', [companyId]);
}

/**
 * Owner-issued by-id-and-company payment row read. The SQL lives in the native
 * POS owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `stripe_readpospaymentbyidcompany_540`) and is byte-identical to the two
 * retired `readPosPayments8`/`readPosPayments9` literals in `pos-stripe.ts`
 * (checkout flows). This bridge sends only the typed kind and the id/company
 * values; the caller executes the registry statement on its own unit, so no
 * local SQL, mirror or fallback reader remains. The `FOR UPDATE` by-id payment
 * reads and refund reads stay in TypeScript and are unchanged.
 */
export async function nativePosPaymentByIdCompanyStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: unknown,
  paymentId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, String(companyId), 'stripe_readpospaymentbyidcompany_540', [paymentId, companyId]);
}

/**
 * Owner-issued plain by-id payment row read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::owner_writes`, kind
 * `core_readpospaymentbyid_541`) and is byte-identical to the three retired
 * by-id `pos_payments` row literals in `pos-stripe.ts`
 * (`readPosPayments6`/`readPosPayments11`) and `pos-core.ts`
 * (`readPosPayments16`). This bridge sends only the typed kind and the payment
 * id; the caller executes the registry statement on its own unit, so no local
 * SQL, mirror or fallback reader remains. The `FOR UPDATE` by-id payment reads
 * and refund reads stay in TypeScript and are unchanged.
 */
export async function nativePosPaymentByIdPlainStatement<T = SqlValueRow>(
  db: SqlDatabase,
  paymentId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'core_readpospaymentbyid_541', [paymentId]);
}

/**
 * Owner-issued keyed register read by Company/branch/name. The SQL lives in the
 * native POS owner registry (`erpx-server-pos::adapters::core_reads`, kind
 * `pos_core_register_by_name`); this bridge sends only the typed kind and the
 * positional scope values. Caller-transaction, lock-free; no local SQL, mirror
 * or fallback remains. Row-locked register reads stay inline in the callers.
 */
export async function nativePosRegisterByNameStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: { company: string; branchId: string; registerName: string },
): Promise<T | null> {
  return nativePosOne<T>(db, facts.company, 'pos_core_register_by_name', [
    facts.company, facts.branchId, facts.registerName,
  ]);
}

/**
 * Owner-issued open-shift-by-register read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::core_reads`, kind
 * `pos_core_open_shift_by_register`); this bridge sends only the typed kind and
 * the register id. Caller-transaction, lock-free; no local SQL or fallback.
 */
export async function nativePosOpenShiftByRegisterStatement<T = SqlValueRow>(
  db: SqlDatabase,
  registerId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'pos_core_open_shift_by_register', [registerId]);
}


/**
 * Owner-issued register-id list scoped by Company/branch/kind. The SQL lives in
 * the native POS owner registry (`erpx-server-pos::adapters::core_reads`, kind
 * `pos_core_registers_by_kind`); this bridge sends only the typed kind and the
 * positional scope values. Caller-transaction, lock-free; no local SQL or
 * fallback remains.
 */
export async function nativePosRegistersByKindStatement(
  db: SqlDatabase,
  facts: { company: string; branchId: string | null; branchId2: string | null; kind: string },
): Promise<SqlValueRow[]> {
  return nativePosAll(db, facts.company, 'pos_core_registers_by_kind', [
    facts.company, facts.branchId, facts.branchId2, facts.kind,
  ]);
}

/**
 * Owner-issued restaurant register id/property-by-id read. The SQL lives in the
 * native POS owner registry (`erpx-server-pos::adapters::core_reads`, kind
 * `pos_core_restaurant_register_property`); this bridge sends only the typed
 * kind and the register id. Caller-transaction, lock-free; no local SQL or
 * fallback remains. Row-locked register reads stay inline in the callers.
 */
export async function nativePosRestaurantRegisterPropertyStatement<T = SqlValueRow>(
  db: SqlDatabase,
  registerId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'pos_core_restaurant_register_property', [registerId]);
}

/**
 * Owner-issued open-shift-by-id read. The SQL lives in the native POS owner
 * registry (`erpx-server-pos::adapters::core_reads`, kind
 * `pos_core_open_shift_by_id`); this bridge sends only the typed kind and the
 * shift id. Caller-transaction, lock-free; no local SQL or fallback remains.
 */
export async function nativePosOpenShiftByIdStatement<T = SqlValueRow>(
  db: SqlDatabase,
  shiftId: unknown,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'pos_core_open_shift_by_id', [shiftId]);
}

/**
 * Owner-issued settings row read. The SQL lives in the native POS owner registry
 * (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_settings`); this bridge sends only the typed kind and Company
 * value. Caller-transaction, lock-free; no local SQL, mirror or fallback. The
 * row-locked settings reads stay inline in the callers.
 */
export async function nativePosKeyedSettingsStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'pos_core_keyed_settings', [company]);
}

/**
 * Owner-issued settings currency/accounts row read. The SQL lives in the native
 * POS owner registry (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_settings_currency_accounts`); byte-identical to the retired
 * `pos-stripe.ts` literal. Caller-transaction, lock-free.
 */
export async function nativePosKeyedSettingsCurrencyAccountsStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'pos_core_keyed_settings_currency_accounts', [company]);
}

/**
 * Owner-issued settings prepared-state row read. The SQL lives in the native
 * POS owner registry (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_settings_prepared_state`); byte-identical to the retired
 * `startup.ts` literal. Caller-transaction, lock-free; the companion register
 * list read stays inline in startup.
 */
export async function nativePosKeyedSettingsPreparedStateStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'pos_core_keyed_settings_prepared_state', [company]);
}

/**
 * Owner-issued receipt-by-id row read. The SQL lives in the native POS owner
 * registry (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_receipt_by_id`); byte-identical to the retired `pos-core.ts`
 * literal. Caller-transaction, lock-free.
 */
export async function nativePosKeyedReceiptByIdStatement<T = SqlValueRow>(
  db: SqlDatabase,
  key: string,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'pos_core_keyed_receipt_by_id', [key]);
}

/**
 * Owner-issued sale-document snapshot read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_sale_document`); byte-identical to the retired `pos.ts`
 * literal. Caller-transaction, lock-free.
 */
export async function nativePosKeyedSaleDocumentStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: { id: string | number | boolean | null; company: string },
): Promise<T | null> {
  return nativePosOne<T>(db, facts.company, 'pos_core_keyed_sale_document', [facts.id, facts.company]);
}

/**
 * Owner-issued prepared-day-close id read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_prepared_day_close`); byte-identical to the retired
 * `pos-core.ts` literal. Caller-transaction, lock-free.
 */
export async function nativePosKeyedPreparedDayCloseStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: { company_id: string | number | boolean | null; branch_id: string | number | boolean | null; business_date: string | number | boolean | null },
): Promise<T | null> {
  return nativePosOne<T>(db, String(facts.company_id ?? ''), 'pos_core_keyed_prepared_day_close', [
    facts.company_id, facts.branch_id, facts.business_date,
  ]);
}

/**
 * Owner-issued pending-reversal-request id read. The SQL lives in the native
 * POS owner registry (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_pending_reversal_request`); byte-identical to the retired
 * `pos-core.ts` literal. Caller-transaction, lock-free.
 */
export async function nativePosKeyedPendingReversalStatement<T = SqlValueRow>(
  db: SqlDatabase,
  saleId: string | number | boolean | null,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'pos_core_keyed_pending_reversal_request', [saleId]);
}

/**
 * Owner-issued room-charge-reversal-by-sale read. The SQL lives in the native
 * POS owner registry (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_reversal_by_sale`); byte-identical to the retired `pos-core.ts`
 * literal. Caller-transaction, lock-free. Row-locked reversal reads and PMS
 * projection fragments stay inline in the callers.
 */
export async function nativePosKeyedReversalBySaleStatement<T = SqlValueRow>(
  db: SqlDatabase,
  saleId: string | number | boolean | null,
): Promise<T | null> {
  return nativePosOne<T>(db, '', 'pos_core_keyed_reversal_by_sale', [saleId]);
}

/**
 * Owner-issued catalog/register attachment image witness for the Commerce
 * product-image fallback. The SQL lives in the native POS owner registry
 * (`erpx-server-pos::adapters::core_keyed_reads`, kind
 * `pos_core_keyed_commerce_attachment_image`) and is byte-identical to the
 * retired literal rendered from the shared catalog aggregate head. Caller-transaction,
 * lock-free and Company/product scoped; no local SQL, mirror or fallback.
 */
export async function nativePosCommerceAttachmentImageStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
  productId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'pos_core_keyed_commerce_attachment_image', [
    productId, company, company, productId,
  ]);
}

/**
 * Owner-issued attachment target row read. The SQL lives in the native POS
 * owner registry (`erpx-server-pos::adapters::read_tail_r34_reads`, one kind per
 * closed POS target) and is byte-identical to the retired descriptor-rendered
 * literal in `attachments-finance-facts.ts`. Caller-transaction read scoped by
 * target id and Company; no local SQL, mirror or fallback remains.
 */
export async function nativePosAttachmentOwnerStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
  kind: string,
  targetId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, kind, [targetId, company]);
}

/**
 * Owner-issued attachment target version guard. The `EXISTS(...)` condition
 * lives in the native POS owner registry and is wrapped by the unchanged
 * Workflow assertion writer on the caller's command key. No TypeScript SQL,
 * mirror or fallback remains.
 */
export function nativePosAttachmentGuard(
  db: SqlDatabase,
  company: string,
  kind: string,
  key: string,
  step: string,
  targetId: string,
  version: number,
): SqlStatement {
  return nativePosGuard(db, company, kind, key, step, [targetId, company, version]);
}

/**
 * Owner-issued attachment target version step. The fixed `UPDATE` lives in the
 * native POS owner registry and executes on the caller's unit when the effect
 * runner applies the descriptor. No TypeScript SQL, mirror or fallback remains.
 */
export function nativePosAttachmentVersionStep(
  kind: string,
  now: number,
  targetId: string,
  expectedVersion: number,
): SqlStatement {
  return nativePosEffect(kind, [now, targetId, expectedVersion]);
}

/** Owner-issued POS package obligation source lease. */
export async function nativePosPackageObligationLock(
  db: SqlDatabase,
  company: string,
): Promise<SqlStatement> {
  return nativePosLock(db, company, 'pos_lock_package_obligation_sources');
}

/**
 * Owner-issued product-image source image. The SQL lives in the native POS
 * owner registry (`pos_read_product_image`) and is byte-identical to the
 * retired `product-image-read.ts` literal. Caller-transaction read scoped by
 * image id and Company; no local SQL, mirror or fallback remains.
 */
export async function nativePosProductImageReadStatement(
  db: SqlDatabase,
  company: string,
  imageId: string,
): Promise<string | null> {
  return (await nativePosStatement(db, company, 'pos_read_product_image', [imageId, company]))
    .first<string>('image');
}

/** Owner-issued product-image source lease. */
export async function nativePosProductImageLock(
  db: SqlDatabase,
  company: string,
): Promise<SqlStatement> {
  return nativePosLock(db, company, 'pos_lock_product_image_read');
}

/**
 * Owner-issued startup source-state image. The SQL lives in the native POS
 * owner registry (`pos_read_startup_source_state`) and is byte-identical to the
 * retired `startup-sources.ts` literal after the shared POS catalog head is
 * rendered. Caller-transaction read scoped by 13 Company values.
 */
export async function nativePosStartupSourceStateStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'pos_read_startup_source_state', Array.from({ length: 13 }, () => company));
}

/**
 * Owner-issued POS record-source row lease. The SQL lives in the native POS
 * owner registry (`pos_lock_record_source_sale`) and keeps the original
 * `FOR SHARE` lock on the caller's unit. No TypeScript SQL remains.
 */
export async function nativePosRecordSourceSaleLock(
  db: SqlDatabase,
  company: string,
  saleId: string,
): Promise<SqlStatement> {
  return nativePosLock(db, company, 'pos_lock_record_source_sale', [saleId, company]);
}

type PosRecordSourceSaleFacts = {
  id: string;
  company: string;
  branch: string | null;
  branch2: string | null;
  department: string | null;
  department2: string | null;
  assignmentId: string;
  userId: string;
  role: string;
};

/**
 * Owner-issued POS record-source sale read. The SQL lives in the native POS
 * owner registry (`read_tail_r34_reads`, kind `pos_read_record_source_sale`)
 * and is byte-identical to the retired literal in `records-source-facts.ts`.
 * Caller-transaction read; binds stay in the retired order.
 */
export async function nativePosRecordSourceSaleReadStatement<T = SqlValueRow>(
  db: SqlDatabase,
  company: string,
  facts: PosRecordSourceSaleFacts,
): Promise<T | null> {
  return nativePosOne<T>(db, company, 'pos_read_record_source_sale', [
    facts.id, facts.company, facts.branch, facts.branch2, facts.department, facts.department2,
    facts.assignmentId, facts.userId, facts.role,
  ]);
}

/**
 * Owner-issued POS record-source sale guard. The condition lives in the native
 * POS owner registry (`read_tail_r34_reads`, kind
 * `pos_record_source_sale_guard`) and is wrapped by the unchanged Workflow
 * assertion writer on the caller's command key. Binds stay in the retired order.
 */
export function nativePosRecordSourceSaleGuard(
  db: SqlDatabase,
  company: string,
  key: string,
  step: string,
  facts: PosRecordSourceSaleFacts & { version: number },
): SqlStatement {
  return nativePosGuard(db, company, 'pos_record_source_sale_guard', key, step, [
    facts.id, facts.company, facts.version, facts.branch, facts.branch2, facts.department,
    facts.department2, facts.assignmentId, facts.userId, facts.role,
  ]);
}

type PosMetricHistoryScopeFacts = {
  assignmentId: string;
  userId: string;
  role: string;
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
};

/**
 * Owner-issued POS metric-history scope probe. The SQL lives in the native
 * POS owner registry (`read_tail_r34_reads`, kind
 * `pos_read_metric_history_scope`) and is byte-identical to the retired
 * `metric-purchases.ts` literal (fixed reports-permission assignment probe
 * over the closed company/branch/department scope head).
 * Caller-transaction read; binds stay in the retired order. The caller keeps
 * its disabled-mode short-circuit, so the probe never runs in that mode.
 */
export async function nativePosMetricHistoryScopeStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: PosMetricHistoryScopeFacts,
): Promise<T | null> {
  return nativePosOne<T>(db, facts.companyId, 'pos_read_metric_history_scope', [
    facts.assignmentId, facts.userId, facts.role, facts.companyId, facts.branchId, facts.departmentId,
  ]);
}

type PosStartupEntryFacts = {
  companyId: string;
  branchId: string | null;
  assignmentId: string;
  userId: string;
  role: string;
  assignmentVersion: number;
  permissionArgs: (string | number | null)[];
};

/**
 * Owner-issued POS startup-entry scope probe. The SQL lives in the native
 * POS owner registry (`read_tail_r34_reads`, deployment-parameterized
 * branch/non-branch auto kinds) and is byte-identical to the renderings
 * retired from `startup-entry.ts` for every shape. The caller sends only
 * the retired binds plus typed deployment facts (production flag and the
 * engineering attestation facts or null); the Rust planner selects the
 * dev/prod-unbuilt/prod-built/prod-eng segment and reconstructs the
 * attestation predicate there, so no scheduled/engineering SQL fragment
 * is built in TypeScript. Planner facts are consumed by the planner,
 * never executed as binds. Caller-transaction read; binds stay in
 * retired order.
 */
type PosStartupEntryEngFacts = {
  run: string;
  sourceFingerprint: string;
  softwareVersion: string;
  fileManifestSha256: string;
  nativeRoster?: {
    version: number;
    run: string;
    sourceFingerprint: string;
    fileManifestSha256: string;
    postmasterStartedMs: number;
    entries: { binding: string; token: string; oid: number }[];
  } | null;
};

type PosStartupEntryDeployment = {
  production: boolean;
  engineering: PosStartupEntryEngFacts | null;
};

type PosStartupEntryAutoFacts = PosStartupEntryFacts & { deployment: PosStartupEntryDeployment };

export async function nativePosStartupEntryAutoStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: PosStartupEntryAutoFacts,
): Promise<T | null> {
  const kind = facts.branchId ? 'pos_read_startup_entry_auto_branch' : 'pos_read_startup_entry_auto_nonbranch';
  return nativePosOne<T>(db, facts.companyId, kind, [
    facts.companyId, facts.branchId, facts.assignmentId, facts.userId, facts.role,
    facts.assignmentVersion, ...facts.permissionArgs,
    facts.deployment.production, facts.deployment.engineering,
  ]);
}

/**
 * Owner-issued POS product-image source lock read. The SQL lives in the
 * native POS owner registry (`read_tail_r34_reads`, kind
 * `pos_lock_product_image_source`) and is byte-identical to the retired
 * `pos-image-source.ts` literal, keeping the `FOR SHARE OF` lease on the
 * caller's unit. Binds stay in the retired order.
 */
export async function nativePosProductImageSourceStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: { imageId: string; companyId: string; fact2: string | null; fact3: string | null },
): Promise<T | null> {
  return nativePosOne<T>(db, facts.companyId, 'pos_lock_product_image_source', [
    facts.imageId, facts.companyId, facts.fact2, facts.fact3,
  ]);
}

/**
 * Owner-issued PMS rollout POS facts probe. The SQL lives in the native POS
 * owner registry (`read_tail_r34_reads`, kind `pos_read_pms_rollout_facts`)
 * and is byte-identical to the retired `pms-rollout-facts.ts` literal.
 * Caller-transaction read scoped by Company.
 */
export async function nativePosPmsRolloutFactsStatement<T = SqlValueRow>(
  db: SqlDatabase,
  companyId: string,
): Promise<T | null> {
  return nativePosOne<T>(db, companyId, 'pos_read_pms_rollout_facts', [companyId]);
}

/**
 * Owner-issued POS executive metric plan. The SQL lives in the native POS
 * owner registry (`read_tail_r34_reads`, one kind per collapsed breakdown
 * label) and is byte-identical to the retired `executive-metric-projections.ts`
 * literals. The planned SQL text and values are returned unchanged for the
 * metric source drilldown, as the retired builder composed them.
 */
export async function nativePosExecutiveMetricPlan(
  company: string,
  kind: string,
  values: unknown[],
): Promise<{ sql: string; values: unknown[] }> {
  return nativePosPlan(company, kind, values);
}

import { nativePosPlan } from './native-owner-write';

type PosAttachmentPolicyProductFacts = {
  targetId: string;
  companyId: string;
  departmentId: string | null;
  assignmentId: string;
  userId: string;
  role: string;
  now: number;
  permission: "pos.read" | "pos.configure";
  branchId: string | null;
};

/**
 * Owner-issued POS attachment policy product probe. The SQL lives in the
 * native POS owner registry (`read_tail_r34_reads`, kind
 * `pos_read_attachment_policy_product`) and is byte-identical to the retired
 * `attachments-policy-facts.ts` literal. Caller-transaction read; binds stay
 * in the retired order (the permission travels as a bound value, as before).
 */
export async function nativePosAttachmentPolicyProductStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: PosAttachmentPolicyProductFacts,
): Promise<T | null> {
  return nativePosOne<T>(db, facts.companyId, 'pos_read_attachment_policy_product', [
    facts.targetId, facts.companyId, facts.departmentId, facts.assignmentId, facts.userId,
    facts.role, facts.now, facts.now, facts.permission, facts.branchId, facts.branchId, facts.branchId,
  ]);
}

/**
 * Owner-issued POS attachment backfill image scan. The SQL lives in the
 * native POS owner registry (`read_tail_r34_reads`, kind
 * `pos_read_attachment_backfill_images`) and is byte-identical to the retired
 * `attachment-migration-facts.ts` literal. Company-free scan: the empty
 * company selects the same owner plan under the `system` transport scope (as
 * in nativePosPlan). The full result shape is returned unchanged.
 */
export async function nativePosAttachmentBackfillImagesStatement(db: SqlDatabase) {
  return (await nativePosStatement(db, '', 'pos_read_attachment_backfill_images', [])).all<Record<string, unknown>>();
}
