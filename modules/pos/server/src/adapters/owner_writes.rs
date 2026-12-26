//! Authoritative SQL registry for every remaining POS owner write literal and the
//! retired POS owner read literals.
//!
//! This is the single owner model for the 79 TypeScript write statements retired in
//! the wf1a4 owner-wide slice plus the retired POS approval-queue read statements.
//! Each typed `kind` maps to one parameterized SQL string here; transport only
//! supplies positional values, never statement text. No TS copy and no fallback
//! writer/reader exists for a retired kind. The caller executes the returned
//! statement on the same serializable transaction that carries receipt/audit/outbox.

use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// An owner-owned write statement for the caller to execute on its unit.
#[derive(Clone, Debug)]
pub struct PosOwnerStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPmsPropertyCompanyFact {
    pub company_id: String,
    pub property_id: String,
}

const PMS_PROPERTIES_PROJECTION: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties";

pub const CORE_SAVEREVERSALREQUEST_41: &str = "core_savereversalrequest_41";
pub const CORE_REVIEWREVERSALREQUEST_42: &str = "core_reviewreversalrequest_42";
pub const CORE_PREPAREACCOUNTING_43: &str = "core_prepareaccounting_43";
pub const CORE_LINKREGISTER_44: &str = "core_linkregister_44";
pub const CORE_WRITEPOSPOSTINGS1_63: &str = "core_writepospostings1_63";
pub const CORE_WRITEPOSAUDIT1_73: &str = "core_writeposaudit1_73";
pub const CORE_WRITEPOSJOBS1_81: &str = "core_writeposjobs1_81";
pub const CORE_WRITEPOSRESERVATIONS1_89: &str = "core_writeposreservations1_89";
pub const CORE_WRITEPOSFULFILLMENTS1_92: &str = "core_writeposfulfillments1_92";
pub const CORE_WRITEPOSRESERVATIONS2_97: &str = "core_writeposreservations2_97";
pub const CORE_WRITEPOSSTOCKMOVES1_112: &str = "core_writeposstockmoves1_112";
pub const CORE_WRITEPOSFULFILLMENTS2_116: &str = "core_writeposfulfillments2_116";
pub const CORE_WRITEPOSPAYMENTS1_125: &str = "core_writepospayments1_125";
pub const CORE_WRITEPOSSALES2_129: &str = "core_writepossales2_129";
pub const CORE_WRITEPOSFULFILLMENTS3_144: &str = "core_writeposfulfillments3_144";
pub const CORE_WRITEPOSSALES3_157: &str = "core_writepossales3_157";
pub const CORE_WRITEPOSRECEIPTS1_172: &str = "core_writeposreceipts1_172";
pub const CORE_WRITEPOSSETTINGS1_198: &str = "core_writepossettings1_198";
pub const CORE_WRITEPOSREGISTERS1_206: &str = "core_writeposregisters1_206";
pub const CORE_WRITEPOSOAUTHSTATES1_213: &str = "core_writeposoauthstates1_213";
pub const CORE_WRITEPOSSETTINGS2_227: &str = "core_writepossettings2_227";
pub const CORE_WRITEPOSREGISTERS2_242: &str = "core_writeposregisters2_242";
pub const CORE_WRITEPOSREGISTERS3_251: &str = "core_writeposregisters3_251";
pub const CORE_WRITEPOSCATALOG1_271: &str = "core_writeposcatalog1_271";
pub const CORE_WRITEPOSCATALOG2_298: &str = "core_writeposcatalog2_298";
pub const CORE_WRITEPOSREGISTERCATALOG1_303: &str = "core_writeposregistercatalog1_303";
pub const CORE_WRITEPOSREGISTERCATALOG2_306: &str = "core_writeposregistercatalog2_306";
pub const CORE_WRITEPOSREGISTERCATALOG3_310: &str = "core_writeposregistercatalog3_310";
pub const CORE_WRITEPOSSTOCKMOVES2_352: &str = "core_writeposstockmoves2_352";
pub const CORE_WRITEPOSROOMCHARGEREVERSALS1_365: &str = "core_writeposroomchargereversals1_365";
pub const CORE_WRITEPOSSALES6_369: &str = "core_writepossales6_369";
pub const CORE_WRITEPOSSALES7_389: &str = "core_writepossales7_389";
pub const CORE_WRITEPOSRESERVATIONS4_392: &str = "core_writeposreservations4_392";
pub const CORE_WRITEPOSFULFILLMENTS10_409: &str = "core_writeposfulfillments10_409";
pub const CORE_WRITEPOSPAYMENTS5_421: &str = "core_writepospayments5_421";
pub const CORE_WRITEPOSJOBS2_424: &str = "core_writeposjobs2_424";
pub const CORE_WRITEPOSSETTLEMENTS1_441: &str = "core_writepossettlements1_441";
pub const CORE_WRITEPOSSETTLEMENTS2_452: &str = "core_writepossettlements2_452";
pub const CORE_READPOSREFUNDPAYMENTS2_460: &str = "core_readposrefundpayments2_460";
pub const CORE_READPOSPAYMENTS14_464: &str = "core_readpospayments14_464";
pub const CORE_WRITEPOSJOBS3_468: &str = "core_writeposjobs3_468";
pub const CORE_WRITEPOSREFUNDS1_476: &str = "core_writeposrefunds1_476";
pub const CORE_READPOSREFUNDPAYMENTS4_479: &str = "core_readposrefundpayments4_479";
pub const CORE_WRITEPOSJOBS4_483: &str = "core_writeposjobs4_483";
pub const CORE_WRITEPOSREFUNDPAYMENTS2_499: &str = "core_writeposrefundpayments2_499";
pub const CORE_WRITEPOSREFUNDS5_503: &str = "core_writeposrefunds5_503";
pub const CORE_WRITEPOSRESERVATIONS6_512: &str = "core_writeposreservations6_512";
pub const CORE_WRITEPOSFULFILLMENTS12_515: &str = "core_writeposfulfillments12_515";
pub const CORE_WRITEPOSSALES21_518: &str = "core_writepossales21_518";
/// Executive-evidence sale row retired from the duplicate `readPosSales3`/`readPosSales4`
/// literals in `pos.ts`. Both literals were byte-identical; the live `readPosSales3` now
/// resolves this owner statement and the dead `readPosSales4` copy was deleted. Read-only
/// caller-transaction `SELECT` with fixed Company/branch/currency/date scope.
pub const CORE_READPOSSALES3_520: &str = "core_readpossales3_520";
/// Plain by-id `pos_sales` row read retired from the three byte-identical
/// `readPosSales1`/`readPosSales2`/`readPosSales5` literals in `pos-daily.ts`,
/// `pos-stripe.ts` and `pos-core.ts`. Read-only caller-transaction `SELECT`
/// scoped by sale id only; no actor/Company threading is required.
pub const CORE_READPOSSALESBYID_521: &str = "core_readpossalesbyid_521";
/// Plain settings-currency read retired from the two byte-identical
/// `SELECT currency FROM pos_settings WHERE company_id=?` literals in
/// `pos-daily.ts`. Read-only caller-transaction `SELECT` scoped by Company.
pub const CORE_READPOSSETTINGSCURRENCY_522: &str = "core_readpossettingscurrency_522";
/// Posting-journal id read retired from the two byte-identical
/// `SELECT journal_id FROM pos_postings WHERE source_key=?` literals in
/// `pos-core.ts` and `pos-stripe.ts`. Read-only caller-transaction `SELECT`
/// scoped by the posting source key; no actor/Company threading is required.
pub const CORE_READPOSPOSTINGSJOURNAL_523: &str = "core_readpospostingsjournal_523";
/// Register-catalog membership read retired from the two byte-identical
/// `SELECT rc.product_id FROM pos_register_catalog rc JOIN pos_registers r ...`
/// literals in `pos-core.ts` and `pos-images.ts`. Read-only caller-transaction
/// `SELECT` scoped by product, branch and Company.
pub const CORE_READPOSREGISTERCATALOG_524: &str = "core_readposregistercatalog_524";
/// Plain accounts-json settings read retired from the three byte-identical
/// `SELECT accounts_json FROM pos_settings WHERE company_id=?` literals in
/// `pms-booking-change-facts.ts`, `pms-booking-facts.ts` and
/// `pms-counter-payment-facts.ts`. Read-only caller-transaction `SELECT`
/// scoped by Company.
pub const CORE_READPOSSETTINGSACCOUNTS_525: &str = "core_readpossettingsaccounts_525";
/// Plain by-company connection row read retired from the three byte-identical
/// `SELECT * FROM pos_connections WHERE company_id=?` literals in
/// `pos-stripe.ts` (`readPosConnections1`/`3`/`4`). Read-only caller-transaction
/// `SELECT` scoped by Company; no actor threading is required.
pub const STRIPE_READPOSCONNECTIONS_526: &str = "stripe_readposconnections_526";
/// Caller-unit by-id payment row with the original Stripe row lock. Byte-identical
/// to the four `readPosPayments1`-`4` `SELECT * FROM pos_payments WHERE id=?
/// FOR UPDATE` literals deleted from `pos-stripe.ts`. The `FOR UPDATE` clause is
/// executed on the caller's serializable unit, so the lock is held by the caller
/// exactly as before; no TypeScript copy or fallback reader exists for this kind.
pub const STRIPE_READPOSPAYMENTSBYID_527: &str = "stripe_readpospaymentsbyid_527";
/// PMS booking connection-readiness read retired from the two byte-identical
/// `SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND
/// charges_enabled=true AND payouts_enabled=true` literals in
/// `pms-booking-change-facts.ts` and `pms-booking-facts.ts`. Read-only
/// caller-transaction `SELECT` scoped by Company; no TypeScript mirror remains.
pub const STRIPE_READPOSBOOKINGCONNECTION_528: &str = "stripe_readposbookingconnection_528";
/// Stripe entrypoint connection-readiness jobs read retired from the byte-identical
/// `SELECT id,kind,state,last_error,payload_json FROM pos_jobs WHERE company_id=?
/// AND kind IN ('connect','connect_refresh') ORDER BY created_at DESC LIMIT 10`
/// literal in `stripe-entrypoint-facts.ts`. Read-only caller-transaction `SELECT`
/// scoped by Company; no TypeScript mirror remains. The companion connection
/// read reuses the byte-identical `stripe_readposconnections_526` kind.
pub const STRIPE_READPOSJOBSENTRYPOINT_529: &str = "stripe_readposjobsentrypoint_529";
/// POS presentation movement-sale projection retired from the literal in
/// `movement-presentation-query.ts`. Resolves the original sale for a stock
/// movement within the caller's Company and optional Branch fence, preserving
/// the first-sale ordering. Read-only caller-transaction read scoped by
/// movement id, Company and optional Branch; no TypeScript mirror remains.
pub const POS_READPOSMOVEMENTSALE_530: &str = "pos_readposmovementsale_530";
/// POS product-image catalog guard read retired from the literal in
/// `pos-images.ts`. Byte-identical `SELECT product_id,version FROM pos_catalog
/// WHERE product_id=? AND company_id=?` used to validate the current catalog
/// version before saving a product image. Read-only caller-transaction read
/// scoped by product and Company; no TypeScript mirror remains.
pub const IMAGES_READPOSCATALOG_531: &str = "images_readposcatalog_531";
/// POS product-image attachment-source guard read retired from the literal in
/// `pos-images.ts`. Byte-identical `SELECT attachment_source_id FROM
/// pos_product_images WHERE id=? AND company_id=? AND product_id=?` used to
/// detect an existing product image before a versioned save. Read-only
/// caller-transaction read scoped by image, Company and product; no TypeScript
/// mirror remains.
pub const IMAGES_READPOSPRODUCTIMAGES_532: &str = "images_readposproductimages_532";
/// PMS PromptPay/daily-payout connection probe retired from the byte-identical
/// `readPosConnections` literal in `pms-command-facts.ts`. Read-only
/// caller-transaction `SELECT` scoped by Company; no TypeScript mirror remains.
pub const PMS_READPOSCONNECTIONSPROMPTPAY_533: &str = "pms_readposconnectionspromptpay_533";
/// PMS card/PromptPay charge-readiness probe retired from the byte-identical
/// `readPosConnections2` literal in `pms-command-facts.ts`. Read-only
/// caller-transaction `SELECT` scoped by Company and the livemode fact; no
/// TypeScript mirror remains.
pub const PMS_READPOSCONNECTIONSCHARGE_534: &str = "pms_readposconnectionscharge_534";
/// PMS connection account/livemode probe retired from the byte-identical
/// `readPosConnections3` literal in `pms-command-facts.ts`. Read-only
/// caller-transaction `SELECT` scoped by Company; no TypeScript mirror remains.
pub const PMS_READPOSCONNECTIONSACCOUNT_535: &str = "pms_readposconnectionsaccount_535";
/// Counter-payment connection readiness read retired from the byte-identical
/// `readPosConnections` literal in `pms-counter-payment-facts.ts`. Read-only
/// caller-transaction `SELECT` scoped by Company; no TypeScript mirror remains.
pub const COUNTER_READPOSCONNECTIONREADINESS_536: &str = "counter_readposconnectionreadiness_536";
/// Hospitality-setup settings read retired from the `SELECT enabled,currency
/// FROM pos_settings WHERE company_id=?` literal in
/// `pms-hospitality-setup-facts.ts`. Read-only caller-transaction `SELECT`
/// scoped by Company; no TypeScript mirror remains.
pub const CORE_READPOSSETTINGSENABLEDCURRENCY_537: &str = "core_readpossettingsenabledcurrency_537";
/// Hospitality-setup restaurant register list retired from the
/// `SELECT id,name,warehouse_id,mode FROM pos_registers WHERE company_id=?
/// AND branch_id=? AND active=true AND mode='restaurant'` literal in
/// `pms-hospitality-setup-facts.ts`. Read-only caller-transaction `SELECT`
/// scoped by Company and Branch; no TypeScript mirror remains.
pub const CORE_READPOSRESTAURANTREGISTERS_538: &str = "core_readposrestaurantregisters_538";
/// By-id register row read retired from the two byte-identical
/// `SELECT * FROM pos_registers WHERE id=?` literals in `pos.ts`
/// (`readPosRegisters3`) and `pos-core.ts` (`readPosRegisters6`). Read-only
/// caller-transaction `SELECT` scoped by register id; no TypeScript mirror
/// remains. The lock-bearing by-id register reads and refund reads are
/// unchanged and stay in TypeScript.
pub const CORE_READPOSREGISTERBYID_539: &str = "core_readposregisterbyid_539";
/// Plain by-id-and-company payment row read retired from the two byte-identical
/// `SELECT * FROM pos_payments WHERE id=? AND company_id=?` literals in
/// `pos-stripe.ts` (`readPosPayments8`/`readPosPayments9`, checkout flows).
/// Read-only caller-transaction `SELECT`. The `FOR UPDATE` by-id payment reads
/// and refund reads are unchanged and stay in TypeScript.
pub const STRIPE_READPOSPAYMENTBYIDCOMPANY_540: &str = "stripe_readpospaymentbyidcompany_540";
/// Plain by-id payment row read retired from the three byte-identical
/// `SELECT * FROM pos_payments WHERE id=?` literals in `pos-stripe.ts`
/// (`readPosPayments6`/`readPosPayments11`) and `pos-core.ts`
/// (`readPosPayments16`). Read-only caller-transaction `SELECT` scoped by
/// payment id only. The `FOR UPDATE` by-id reads and refund reads are
/// unchanged and stay in TypeScript.
pub const CORE_READPOSPAYMENTBYID_541: &str = "core_readpospaymentbyid_541";
/// Caller-unit by-id sale row with the original row lock. Byte-identical to
/// the shared `SELECT * FROM pos_sales WHERE id=? FOR UPDATE` head retired
/// from the two `readPosSales1`/`readPosSales2` call sites in `pos-core.ts`
/// (lane822). The `FOR UPDATE` clause executes on the caller's serializable
/// unit, so the lock is held by the caller exactly as before; no TypeScript
/// copy or fallback reader remains for this kind.
pub const CORE_READPOSSALESLOCK_542: &str = "core_readpossaleslock_542";
/// Caller-unit by-id fulfillment row with the original row lock. Byte-identical
/// to the `posFulfillmentByIdLockSql` renderer head retired from
/// `readPosFulfillments1` in `pos-core.ts` (lane876). The `FOR UPDATE` clause
/// executes on the caller's serializable unit; no TypeScript copy remains.
pub const CORE_READPOSFULFILLMENTSLOCK_543: &str = "core_readposfulfillmentslock_543";
/// Caller-unit by-id register row with the original row lock. Byte-identical
/// to the `posRegisterByIdLockSql` renderer head retired from
/// `readPosRegisters3` in `pos-core.ts` (lane876).
pub const CORE_READPOSREGISTERSLOCK_544: &str = "core_readposregisterslock_544";
/// Caller-unit by-id room-charge reversal request row with the original row
/// lock. Byte-identical to the `reversalRequest` literal in `pos-core.ts`
/// (lane876).
pub const CORE_REVERSALREQUESTLOCK_545: &str = "core_reversalrequestlock_545";
/// Caller-unit settings company-id row with the original row lock.
/// Byte-identical to the `readPosSettings2` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSSETTINGS2LOCK_546: &str = "core_readpossettings2lock_546";
/// Caller-unit register list by Company/mode with the original row lock.
/// Byte-identical to the `readPosRegisters1` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSREGISTERS1LOCK_547: &str = "core_readposregisters1lock_547";
/// Caller-unit settings row by Company with the original row lock.
/// Byte-identical to the `readPosSettings3` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSSETTINGS3LOCK_548: &str = "core_readpossettings3lock_548";
/// Caller-unit catalog row by product/Company with the original row lock.
/// Byte-identical to the `readPosCatalog1` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSCATALOG1LOCK_549: &str = "core_readposcatalog1lock_549";
/// Caller-unit catalog row by product with the original row lock.
/// Byte-identical to the `readPosCatalog2` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSCATALOG2LOCK_550: &str = "core_readposcatalog2lock_550";
/// Caller-unit checkout job state row with the original row lock.
/// Byte-identical to the `readPosJobs1` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSJOBS1LOCK_551: &str = "core_readposjobs1lock_551";
/// Caller-unit ready connection row with the original row lock.
/// Byte-identical to the `readPosConnections2` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSCONNECTIONS2LOCK_552: &str = "core_readposconnections2lock_552";
/// Caller-unit unmapped settlement row with the original row lock.
/// Byte-identical to the `readPosSettlements1` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSSETTLEMENTS1LOCK_553: &str = "core_readpossettlements1lock_553";
/// Caller-unit paid payout settlement row with the original row lock.
/// Byte-identical to the `readPosSettlements3` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSSETTLEMENTS3LOCK_554: &str = "core_readpossettlements3lock_554";
/// Caller-unit exception job row with the original row lock. Byte-identical
/// to the `readPosJobs2` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSJOBS2LOCK_555: &str = "core_readposjobs2lock_555";
/// Caller-unit refund-payment join row with the original `FOR UPDATE OF rp,r`
/// lock. Byte-identical to the `readPosRefundPayments3` literal in
/// `pos-core.ts` (lane876).
pub const CORE_READPOSREFUNDPAYMENTS3LOCK_556: &str = "core_readposrefundpayments3lock_556";
/// Caller-unit by-id refund-payment row with the original row lock.
/// Byte-identical to the `readPosRefundPayments5` literal in `pos-core.ts`
/// (lane876).
pub const CORE_READPOSREFUNDPAYMENTS5LOCK_557: &str = "core_readposrefundpayments5lock_557";
/// Caller-unit by-id refund row with the original row lock. Byte-identical
/// to the `readPosRefunds2` literal in `pos-core.ts` (lane876).
pub const CORE_READPOSREFUNDS2LOCK_558: &str = "core_readposrefunds2lock_558";
/// Caller-unit transaction-scoped Company advisory lock. Byte-identical to
/// the `writeContext1` literal retired from `pos-core.ts` (lane939); the
/// lock is taken on the caller's serializable unit exactly as before.
pub const CORE_WRITECONTEXT1_559: &str = "core_writecontext1_559";
pub const CORE_APPROVEACCOUNTING_560: &str = "core_approveaccounting_560";
pub const CORE_WRITEPOSTABLE_561: &str = "core_writepostable_561";
pub const CORE_READPOSTABLEBYNAME_562: &str = "core_readpostablebyname_562";
pub const STRIPE_WRITEPOSSTRIPEEVENTS1_49: &str = "stripe_writeposstripeevents1_49";
pub const STRIPE_WRITEPOSSTRIPEEVENTS2_53: &str = "stripe_writeposstripeevents2_53";
pub const STRIPE_WRITEPOSCONNECTIONHISTORY1_58: &str = "stripe_writeposconnectionhistory1_58";
pub const STRIPE_WRITEPOSCONNECTIONS1_72: &str = "stripe_writeposconnections1_72";
pub const STRIPE_WRITEPOSOAUTHSTATES1_82: &str = "stripe_writeposoauthstates1_82";
pub const STRIPE_WRITEPOSPAYMENTS1_86: &str = "stripe_writepospayments1_86";
pub const STRIPE_WRITEPOSPAYMENTS2_96: &str = "stripe_writepospayments2_96";
pub const STRIPE_WRITEPOSPAYMENTS3_100: &str = "stripe_writepospayments3_100";
pub const STRIPE_WRITEPOSPAYMENTS4_110: &str = "stripe_writepospayments4_110";
pub const STRIPE_WRITEPOSREFUNDPAYMENTS1_113: &str = "stripe_writeposrefundpayments1_113";
pub const STRIPE_WRITEPOSCONNECTIONS2_124: &str = "stripe_writeposconnections2_124";
pub const STRIPE_WRITEPOSSTRIPEEVENTS3_134: &str = "stripe_writeposstripeevents3_134";
pub const STRIPE_WRITEPOSSTRIPEEVENTS4_138: &str = "stripe_writeposstripeevents4_138";
pub const STRIPE_WRITEPOSSTRIPEEVENTS5_151: &str = "stripe_writeposstripeevents5_151";
pub const STRIPE_WRITEPOSSETTLEMENTS1_180: &str = "stripe_writepossettlements1_180";
pub const STRIPE_WRITEPOSSETTLEMENTS2_192: &str = "stripe_writepossettlements2_192";
pub const STRIPE_WRITEPOSSETTLEMENTS3_205: &str = "stripe_writepossettlements3_205";
pub const STRIPE_WRITEPOSSETTLEMENTS4_237: &str = "stripe_writepossettlements4_237";
pub const STRIPE_WRITEPOSJOBS1_254: &str = "stripe_writeposjobs1_254";
pub const STRIPE_WRITEPOSPAYMENTS5_268: &str = "stripe_writepospayments5_268";
pub const STRIPE_WRITEPOSPAYMENTS6_277: &str = "stripe_writepospayments6_277";
pub const STRIPE_WRITEPOSREFUNDPAYMENTS2_299: &str = "stripe_writeposrefundpayments2_299";
pub const STRIPE_READPOSJOBS1_307: &str = "stripe_readposjobs1_307";
pub const STRIPE_WRITEPOSJOBS2_312: &str = "stripe_writeposjobs2_312";
pub const STRIPE_WRITEPOSJOBS3_318: &str = "stripe_writeposjobs3_318";
pub const STRIPE_WRITEPOSJOBS4_325: &str = "stripe_writeposjobs4_325";
pub const STRIPE_CONTROLRUN1_364: &str = "stripe_controlrun1_364";
/// Stripe control-route read retired from the three byte-identical
/// `SELECT * FROM pos_stripe_routes WHERE account_id=? AND livemode=?` literals
/// in `pos-stripe.ts`. Read-only caller-transaction `SELECT` scoped by account
/// id and livemode; no actor/Company threading is required.
pub const STRIPE_READPOSSTRIPEROUTES_355: &str = "stripe_readposstriperoutes_355";
pub const DAILY_WRITEPOSSALEDOCUMENTS1_43: &str = "daily_writepossaledocuments1_43";
pub const IMAGES_WRITEPOSPRODUCTIMAGES1_60: &str = "images_writeposproductimages1_60";
/// POS approval-queue (`posWork`) read literals retired from
/// `modules/pos/server/src/adapters/pos.ts`. Read-only: every `pos_read*`
/// statement is a caller-transaction `SELECT` with fixed Company/branch scope
/// and independence filters. The retained `posWork` permission checks stay in
/// the TypeScript application; transport never substitutes for the check.
pub const POS_READPOSREFUNDS3_230: &str = "pos_readposrefunds3_230";
pub const POS_READPOSSHIFTS1_236: &str = "pos_readposshifts1_236";
pub const POS_READPOSCASHMOVEMENTS2_242: &str = "pos_readposcashmovements2_242";
pub const POS_READPOSJOBS1_245: &str = "pos_readposjobs1_245";
pub const ATTACH_STAGEBACKFILLSPECIALIZEDATTACHMENTSEFFECT13_5: &str = "attach_stagebackfillspecializedattachmentseffect13_5";

/// Every kind this owner module accepts. Anything else fails closed.
pub const KINDS: &[&str] = &[
    CORE_SAVEREVERSALREQUEST_41,
    CORE_REVIEWREVERSALREQUEST_42,
    CORE_PREPAREACCOUNTING_43,
    CORE_LINKREGISTER_44,
    CORE_WRITEPOSPOSTINGS1_63,
    CORE_WRITEPOSAUDIT1_73,
    CORE_WRITEPOSJOBS1_81,
    CORE_WRITEPOSRESERVATIONS1_89,
    CORE_WRITEPOSFULFILLMENTS1_92,
    CORE_WRITEPOSRESERVATIONS2_97,
    CORE_WRITEPOSSTOCKMOVES1_112,
    CORE_WRITEPOSFULFILLMENTS2_116,
    CORE_WRITEPOSPAYMENTS1_125,
    CORE_WRITEPOSSALES2_129,
    CORE_WRITEPOSFULFILLMENTS3_144,
    CORE_WRITEPOSSALES3_157,
    CORE_WRITEPOSRECEIPTS1_172,
    CORE_WRITEPOSSETTINGS1_198,
    CORE_WRITEPOSREGISTERS1_206,
    CORE_WRITEPOSOAUTHSTATES1_213,
    CORE_WRITEPOSSETTINGS2_227,
    CORE_WRITEPOSREGISTERS2_242,
    CORE_WRITEPOSREGISTERS3_251,
    CORE_WRITEPOSCATALOG1_271,
    CORE_WRITEPOSCATALOG2_298,
    CORE_WRITEPOSREGISTERCATALOG1_303,
    CORE_WRITEPOSREGISTERCATALOG2_306,
    CORE_WRITEPOSREGISTERCATALOG3_310,
    CORE_WRITEPOSSTOCKMOVES2_352,
    CORE_WRITEPOSROOMCHARGEREVERSALS1_365,
    CORE_WRITEPOSSALES6_369,
    CORE_WRITEPOSSALES7_389,
    CORE_WRITEPOSRESERVATIONS4_392,
    CORE_WRITEPOSFULFILLMENTS10_409,
    CORE_WRITEPOSPAYMENTS5_421,
    CORE_WRITEPOSJOBS2_424,
    CORE_WRITEPOSSETTLEMENTS1_441,
    CORE_WRITEPOSSETTLEMENTS2_452,
    CORE_READPOSREFUNDPAYMENTS2_460,
    CORE_READPOSPAYMENTS14_464,
    CORE_WRITEPOSJOBS3_468,
    CORE_WRITEPOSREFUNDS1_476,
    CORE_READPOSREFUNDPAYMENTS4_479,
    CORE_WRITEPOSJOBS4_483,
    CORE_WRITEPOSREFUNDPAYMENTS2_499,
    CORE_WRITEPOSREFUNDS5_503,
    CORE_WRITEPOSRESERVATIONS6_512,
    CORE_WRITEPOSFULFILLMENTS12_515,
    CORE_WRITEPOSSALES21_518,
    CORE_READPOSSALES3_520,
    CORE_READPOSSALESBYID_521,
    CORE_READPOSSETTINGSCURRENCY_522,
    CORE_READPOSPOSTINGSJOURNAL_523,
    CORE_READPOSREGISTERCATALOG_524,
    CORE_READPOSSETTINGSACCOUNTS_525,
    STRIPE_READPOSCONNECTIONS_526,
    STRIPE_READPOSPAYMENTSBYID_527,
    STRIPE_READPOSBOOKINGCONNECTION_528,
    STRIPE_READPOSJOBSENTRYPOINT_529,
    POS_READPOSMOVEMENTSALE_530,
    IMAGES_READPOSCATALOG_531,
    IMAGES_READPOSPRODUCTIMAGES_532,
    PMS_READPOSCONNECTIONSPROMPTPAY_533,
    PMS_READPOSCONNECTIONSCHARGE_534,
    PMS_READPOSCONNECTIONSACCOUNT_535,
    COUNTER_READPOSCONNECTIONREADINESS_536,
    CORE_READPOSSETTINGSENABLEDCURRENCY_537,
    CORE_READPOSRESTAURANTREGISTERS_538,
    CORE_READPOSREGISTERBYID_539,
    STRIPE_READPOSPAYMENTBYIDCOMPANY_540,
    CORE_READPOSPAYMENTBYID_541,
    CORE_READPOSSALESLOCK_542,
    CORE_READPOSFULFILLMENTSLOCK_543,
    CORE_READPOSREGISTERSLOCK_544,
    CORE_REVERSALREQUESTLOCK_545,
    CORE_READPOSSETTINGS2LOCK_546,
    CORE_READPOSREGISTERS1LOCK_547,
    CORE_READPOSSETTINGS3LOCK_548,
    CORE_READPOSCATALOG1LOCK_549,
    CORE_READPOSCATALOG2LOCK_550,
    CORE_READPOSJOBS1LOCK_551,
    CORE_READPOSCONNECTIONS2LOCK_552,
    CORE_READPOSSETTLEMENTS1LOCK_553,
    CORE_READPOSSETTLEMENTS3LOCK_554,
    CORE_READPOSJOBS2LOCK_555,
    CORE_READPOSREFUNDPAYMENTS3LOCK_556,
    CORE_READPOSREFUNDPAYMENTS5LOCK_557,
    CORE_READPOSREFUNDS2LOCK_558,
    CORE_WRITECONTEXT1_559,
    CORE_APPROVEACCOUNTING_560,
    CORE_WRITEPOSTABLE_561,
    CORE_READPOSTABLEBYNAME_562,
    STRIPE_WRITEPOSSTRIPEEVENTS1_49,
    STRIPE_WRITEPOSSTRIPEEVENTS2_53,
    STRIPE_WRITEPOSCONNECTIONHISTORY1_58,
    STRIPE_WRITEPOSCONNECTIONS1_72,
    STRIPE_WRITEPOSOAUTHSTATES1_82,
    STRIPE_WRITEPOSPAYMENTS1_86,
    STRIPE_WRITEPOSPAYMENTS2_96,
    STRIPE_WRITEPOSPAYMENTS3_100,
    STRIPE_WRITEPOSPAYMENTS4_110,
    STRIPE_WRITEPOSREFUNDPAYMENTS1_113,
    STRIPE_WRITEPOSCONNECTIONS2_124,
    STRIPE_WRITEPOSSTRIPEEVENTS3_134,
    STRIPE_WRITEPOSSTRIPEEVENTS4_138,
    STRIPE_WRITEPOSSTRIPEEVENTS5_151,
    STRIPE_WRITEPOSSETTLEMENTS1_180,
    STRIPE_WRITEPOSSETTLEMENTS2_192,
    STRIPE_WRITEPOSSETTLEMENTS3_205,
    STRIPE_WRITEPOSSETTLEMENTS4_237,
    STRIPE_WRITEPOSJOBS1_254,
    STRIPE_WRITEPOSPAYMENTS5_268,
    STRIPE_WRITEPOSPAYMENTS6_277,
    STRIPE_WRITEPOSREFUNDPAYMENTS2_299,
    STRIPE_READPOSJOBS1_307,
    STRIPE_WRITEPOSJOBS2_312,
    STRIPE_WRITEPOSJOBS3_318,
    STRIPE_WRITEPOSJOBS4_325,
    STRIPE_CONTROLRUN1_364,
    STRIPE_READPOSSTRIPEROUTES_355,
    DAILY_WRITEPOSSALEDOCUMENTS1_43,
    IMAGES_WRITEPOSPRODUCTIMAGES1_60,
    POS_READPOSREFUNDS3_230,
    POS_READPOSSHIFTS1_236,
    POS_READPOSCASHMOVEMENTS2_242,
    POS_READPOSJOBS1_245,
    ATTACH_STAGEBACKFILLSPECIALIZEDATTACHMENTSEFFECT13_5,
    // POS day-control read kinds: closed, SELECT-only owner statements that the
    // TypeScript pms-day-control-facts bridge requests on the caller's unit.
    crate::adapters::day_control_reads::OPEN_SHIFTS,
    crate::adapters::day_control_reads::UNREVIEWED_VARIANCES,
    crate::adapters::day_control_reads::OPEN_BILLS,
    crate::adapters::day_control_reads::PENDING_PAYMENTS,
    crate::adapters::day_control_reads::UNRESOLVED_REFUNDS,
    crate::adapters::day_control_reads::FAILED_JOBS,
    crate::adapters::day_control_reads::MISSING_ROOM_CHARGES,
    crate::adapters::day_control_reads::TOTALS,
    crate::adapters::day_control_reads::STOCK_MOVES,
    crate::adapters::day_control_reads::PENDING_REVERSALS,
    // POS day-report business-date list kinds: closed, SELECT-only owner
    // statements that the TypeScript day-report bridge requests on the
    // caller's unit. Lock-bearing day-close reads stay inline in TypeScript.
    crate::adapters::day_report_reads::DAY_CLOSES,
    crate::adapters::day_report_reads::SALES,
    crate::adapters::day_report_reads::SHIFTS,
    crate::adapters::day_report_reads::PAYMENTS,
    crate::adapters::day_report_reads::REFUNDS,
    crate::adapters::day_report_reads::REFUND_PAYMENTS,
    crate::adapters::day_report_reads::STOCK_MOVES,
    crate::adapters::day_report_reads::FULFILLMENTS,
    crate::adapters::day_report_reads::CASH_MOVEMENTS,
    crate::adapters::day_report_reads::SETTLEMENTS,
    crate::adapters::day_report_reads::PAYMENT_MIX,
    // POS sale-child detail read kinds: closed, SELECT-only owner statements
    // keyed by sale id. Lock-bearing, PMS-fragment and refund-child reads stay
    // inline in the TypeScript callers.
    crate::adapters::sale_child_reads::LINES_WITH_FULFILLMENT,
    crate::adapters::sale_child_reads::PAYMENTS_ORDERED,
    crate::adapters::sale_child_reads::LINES_ALL,
    crate::adapters::sale_child_reads::PAYMENTS_SUCCEEDED_TOTAL,
    crate::adapters::sale_child_reads::PAYMENT_PENDING_ID,
    crate::adapters::sale_child_reads::PAYMENTS_REFUNDABLE,
    crate::adapters::sale_child_reads::PAYMENT_ID,
    crate::adapters::sale_child_reads::LINES_FULFILLMENT_DETAIL,
    crate::adapters::sale_child_reads::PAYMENT_FIRST_ID,
    crate::adapters::sale_child_reads::LINES_TOTAL,
    crate::adapters::sale_child_reads::PAYMENT_OPEN_ID,
    crate::adapters::sale_child_reads::DAY_PLANNER_LINES,
    crate::adapters::sale_child_reads::DAY_PLANNER_PAYMENTS,
    // POS child-tail read kinds (round 30): closed, SELECT-only, lock-free
    // owner statements ported from the inline pos-core.ts literals. Row locks,
    // PMS fragments and the day-report/Stripe registries stay inline.
    crate::adapters::child_tail_reads::LINES_SUM,
    crate::adapters::child_tail_reads::CREATED_BY,
    crate::adapters::child_tail_reads::COMPLETED_LINE,
    crate::adapters::child_tail_reads::REFUND_PAYMENT,
    // POS list-read kinds (round 31): closed, SELECT-only, lock-free owner
    // statements ported from the inline pos.ts literals. Row locks, PMS
    // fragments and the day-report/Stripe registries stay inline.
    crate::adapters::list_reads::SALES,
    crate::adapters::list_reads::REFUNDS,
    crate::adapters::list_reads::CONNECTIONS,
    crate::adapters::list_reads::SETTLEMENTS,
    crate::adapters::list_reads::EXCEPTION_JOBS,
    crate::adapters::list_reads::RECORD_SUPPLEMENT_SALES,
    // POS hotel day-assertion property kinds (round 32): closed, SELECT-only,
    // Company-scoped, lock-free owner statements ported from the inline
    // pos-core.ts literals. Row locks, PMS fragments and the day-report/Stripe
    // registries stay inline.
    crate::adapters::hotel_reads::REGISTER_PROPERTY,
    crate::adapters::hotel_reads::FULFILLMENT_PROPERTY,
    // POS Stripe settlement/provider read kinds: closed, SELECT-only owner
    // statements scoped by caller-supplied company/account/livemode + ids.
    // Row locks, advisory/LOCK, PMS reads and the day-report registry stay
    // inline in their TypeScript callers and dedicated modules.
    crate::adapters::stripe_reads::SETTLEMENT_BY_KEY,
    crate::adapters::stripe_reads::SETTLEMENT_BALANCE_STATE,
    crate::adapters::stripe_reads::SETTLEMENT_PAYOUT_JOURNAL,
    crate::adapters::stripe_reads::SETTLEMENT_BALANCE_ROW,
    crate::adapters::stripe_reads::PAYMENT_BY_ID,
    crate::adapters::stripe_reads::PAYMENT_ID,
    crate::adapters::stripe_reads::REFUND_BY_ID,
    crate::adapters::stripe_reads::REFUND_ID_BY_PROVIDER,
    crate::adapters::stripe_reads::STRIPE_EVENT_BY_ID,
    crate::adapters::stripe_reads::CONNECTIONS_READY,
    crate::adapters::stripe_reads::SALE_NUMBER_BY_ID,
    crate::adapters::stripe_reads::REFUND_PAYMENT_BY_REFUND,
    crate::adapters::stripe_reads::SETTLEMENT_BY_JOURNAL,
    crate::adapters::stripe_reads::JOBS_CONTEXT,
    // POS audit actor read kinds: closed, SELECT-only owner statements on the
    // owner's pos_audit table. Row locks, advisory/LOCK, PMS reads and the
    // day-report/Stripe registries stay inline in their callers and modules.
    crate::adapters::audit_reads::AUDIT_ACTOR_CHARGE_TO_ROOM,
    crate::adapters::audit_reads::AUDIT_ACTOR_KITCHEN_START,
    // POS purchase-boundary read kinds: closed, SELECT-only owner statements
    // that the TypeScript purchase bridge requests on the caller's unit.
    crate::adapters::boundary_reads::SALE_CREATE_MODE,
    crate::adapters::boundary_reads::SHIFT_OPEN_MODE,
    crate::adapters::boundary_reads::SALE_ADD_MODE,
    crate::adapters::boundary_reads::SALE_MODE,
    crate::adapters::boundary_reads::CASH_APPROVE_MODE,
    crate::adapters::boundary_reads::SHIFT_MODE,
    crate::adapters::boundary_reads::PAYMENT_MODE,
    crate::adapters::boundary_reads::REFUND_MODE,
    crate::adapters::boundary_reads::RECEIPT_REPLAY,
    // POS core workspace read kinds (shifts family): closed, SELECT-only owner
    // statements that the TypeScript shifts bridge requests on the caller's unit.
    crate::adapters::core_reads::SHIFTS,
    crate::adapters::core_reads::TABLES,
    crate::adapters::core_reads::CASH_MOVEMENTS,
    // POS keyed register/shift/table reads: closed, SELECT-only, lock-free
    // owner statements ported from the inline TypeScript literals.
    crate::adapters::core_reads::REGISTER_BY_NAME,
    crate::adapters::core_reads::OPEN_SHIFT_BY_REGISTER,
    crate::adapters::core_reads::TABLE_BY_NAME,
    crate::adapters::core_reads::REGISTERS_BY_KIND,
    crate::adapters::core_reads::RESTAURANT_REGISTER_PROPERTY,
    crate::adapters::core_reads::OPEN_SHIFT_BY_ID,
    crate::adapters::core_reads::STARTUP_REGISTERS,
    // POS keyed core settings/receipt/day-close/reversal reads: closed,
    // SELECT-only, lock-free owner statements ported from inline TS literals.
    crate::adapters::core_keyed_reads::SETTINGS,
    crate::adapters::core_keyed_reads::SETTINGS_CURRENCY_ACCOUNTS,
    crate::adapters::core_keyed_reads::SETTINGS_PREPARED_STATE,
    crate::adapters::core_keyed_reads::RECEIPT_BY_ID,
    crate::adapters::core_keyed_reads::SALE_DOCUMENT,
    crate::adapters::core_keyed_reads::PREPARED_DAY_CLOSE,
    crate::adapters::core_keyed_reads::PENDING_REVERSAL_REQUEST,
    crate::adapters::core_keyed_reads::REVERSAL_BY_SALE,
    crate::adapters::core_keyed_reads::COMMERCE_ATTACHMENT_IMAGE,
    // POS read-tail round 34: attachment owner guard/read/step, package
    // obligation source lease, product-image read/lease, startup source image
    // and record-source row lease. Locks keep their original transaction lease.
    crate::adapters::read_tail_r34_reads::ATTACH_OWNER_SALE,
    crate::adapters::read_tail_r34_reads::ATTACH_OWNER_REFUND,
    crate::adapters::read_tail_r34_reads::ATTACH_OWNER_SHIFT,
    crate::adapters::read_tail_r34_reads::ATTACH_GUARD_SALE,
    crate::adapters::read_tail_r34_reads::ATTACH_GUARD_REFUND,
    crate::adapters::read_tail_r34_reads::ATTACH_GUARD_SHIFT,
    crate::adapters::read_tail_r34_reads::ATTACH_STEP_SALE,
    crate::adapters::read_tail_r34_reads::ATTACH_STEP_REFUND,
    crate::adapters::read_tail_r34_reads::ATTACH_STEP_SHIFT,
    crate::adapters::read_tail_r34_reads::PACKAGE_OBLIGATION_LOCK,
    crate::adapters::read_tail_r34_reads::PRODUCT_IMAGE_READ,
    crate::adapters::read_tail_r34_reads::PRODUCT_IMAGE_LOCK,
    crate::adapters::read_tail_r34_reads::STARTUP_SOURCE_STATE,
    crate::adapters::read_tail_r34_reads::RECORD_SOURCE_SALE_LOCK,
    // POS synchronous lock plans: fixed caller-unit leases consumed by the
    // TypeScript JSON bridge that must keep its synchronous statement/batch
    // shape. The same owner JSON is bound by `native_pos_lock_sql`.
    crate::adapters::native_pos_lock_sql::ATTACHMENT_READ_SOURCES,
    crate::adapters::native_pos_lock_sql::COMMERCE_ATTACHMENT_SOURCES,
    crate::adapters::native_pos_lock_sql::FINANCE_RECORD_SOURCES,
    crate::adapters::native_pos_lock_sql::INITIAL_PHYSICAL_STOCK_ACCOUNTING,
    crate::adapters::native_pos_lock_sql::STARTUP_SOURCES,
    // POS addon/package obligation read kinds: closed, SELECT-only owner
    // statements that the TypeScript obligation bridge requests on the
    // caller's unit.
    crate::adapters::obligation_reads::ADDON_RESTAURANT,
    crate::adapters::obligation_reads::ADDON_HOTEL,
    crate::adapters::obligation_reads::PACKAGE,
    crate::adapters::obligation_reads::PMS_PACKAGE,
    // POS attachment source read kinds: closed, SELECT-only owner statements
    // that the TypeScript attachment source bridge requests on the caller's unit.
    crate::adapters::attachment_read_sources::POS_SALE,
    crate::adapters::attachment_read_sources::POS_REFUND,
    crate::adapters::attachment_read_sources::POS_SHIFT,
    // POS record-source sale read/guard (read-tail r34 registry, appended):
    // closed owner statements for the retired records-source-facts literals.
    crate::adapters::read_tail_r34_reads::RECORD_SOURCE_SALE_READ,
    crate::adapters::read_tail_r34_reads::RECORD_SOURCE_SALE_GUARD,
    // POS metric-history scope probe (read-tail r34 registry, appended):
    // closed owner statement for the retired metric-purchases literal.
    crate::adapters::read_tail_r34_reads::METRIC_HISTORY_SCOPE,
    // POS four-site read tail (read-tail r34 registry, appended): closed
    // owner statements for the retired startup-entry (non-production shape),
    // product-image source lock, PMS rollout facts and executive metric
    // projection literals. Binds stay in the retired order.
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_BRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_NONBRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_UNBUILT_BRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_UNBUILT_NONBRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_BUILT_BRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_BUILT_NONBRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_ENG_BRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_ENG_NONBRANCH,
    // Deployment-parameterized startup-entry kinds: typed deployment facts
    // ride as planner-only trailing values; the r34 planner selects the
    // dev/prod-unbuilt/prod-built/prod-eng shape (see auto_statement).
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_AUTO_BRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_AUTO_NONBRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_BRANCH,
    crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_NONBRANCH,
    crate::adapters::read_tail_r34_reads::PRODUCT_IMAGE_SOURCE_LOCK,
    crate::adapters::read_tail_r34_reads::PMS_ROLLOUT_FACTS,
    crate::adapters::read_tail_r34_reads::EXEC_POS_SALES_STATUS,
    crate::adapters::read_tail_r34_reads::EXEC_POS_SALES_BRANCH,
    crate::adapters::read_tail_r34_reads::EXEC_POS_SALES_MONTH,
    crate::adapters::read_tail_r34_reads::EXEC_NET_POS_SALES_BRANCH,
    crate::adapters::read_tail_r34_reads::EXEC_NET_POS_SALES_MONTH,
    crate::adapters::read_tail_r34_reads::EXEC_POS_PAYMENT_MIX_BRANCH,
    crate::adapters::read_tail_r34_reads::EXEC_POS_PAYMENT_MIX_MONTH,
    crate::adapters::read_tail_r34_reads::EXEC_POS_PAYMENT_MIX_DEFAULT,
    // POS attachment facts (read-tail r34 registry, appended): closed owner
    // statements for the retired attachments-policy product probe and the
    // company-free attachment backfill image scan.
    crate::adapters::read_tail_r34_reads::ATTACHMENT_POLICY_PRODUCT,
    crate::adapters::read_tail_r34_reads::ATTACHMENT_BACKFILL_IMAGES,
    // POS record-source id set (read-tail r34 registry, appended): readable
    // sale ids under the pos.read gate, plain and purchase-enforced shapes.
    crate::adapters::read_tail_r34_reads::RECORD_SOURCE_IDS,
    crate::adapters::read_tail_r34_reads::RECORD_SOURCE_IDS_ENFORCED,
    // POS workspace reads (lane 895): closed owner statements retired from
    // the inline literals in pos.ts, pos-core.ts, pos-daily.ts and
    // pos-stripe.ts. The day-close/OAuth kinds carry the caller row lock.
    crate::adapters::workspace_reads::REGISTER_CATALOG,
    crate::adapters::workspace_reads::KITCHEN_LINES,
    crate::adapters::workspace_reads::PMS_SOURCE_REVERSAL,
    crate::adapters::workspace_reads::PMS_SOURCE,
    crate::adapters::workspace_reads::PMS_SOURCE_PROPERTY,
    crate::adapters::workspace_reads::PMS_PROPERTY,
    crate::adapters::workspace_reads::DAY_CLOSE_LOCK,
    crate::adapters::workspace_reads::OAUTH_STATE_LOCK,
    crate::adapters::workspace_reads::ALLOCATED_GROUPS,
    crate::adapters::workspace_reads::ALLOCATED_SOURCES,
    crate::adapters::workspace_reads::SALES_PAGE,
];

pub fn supported(kind: &str) -> bool { KINDS.contains(&kind) }

/// Exact positional-value count for an allow-listed kind: dynamic
/// startup-entry kinds carry their planner binds (plus the eng predicate),
/// every other kind carries one value per `?` in its fixed owner SQL — the
/// same count `owner_write_statement` enforces. Arity-0 lock kinds (e.g.
/// `pos_lock_package_obligation_sources`) legitimately carry no values.
pub fn expected_arity(kind: &str) -> Option<usize> {
    if let Some(arity) = crate::adapters::read_tail_r34_reads::auto_arity(kind) {
        return Some(arity);
    }
    if let Some((binds, eng)) =
        crate::adapters::read_tail_r34_reads::dynamic_binds(kind)
    {
        return Some(binds + usize::from(eng));
    }
    sql(kind).map(|statement| statement.matches('?').count())
}

fn invalid() -> BusinessError { BusinessError::new(FailureKind::InvalidInput, "POS_OWNER_WRITE_INVALID", "Review the POS owner write request.") }

fn pms_facts_required() -> BusinessError { BusinessError::new(FailureKind::Unavailable, "POS_PMS_PROPERTY_FACTS_REQUIRED", "The PMS property facts need native PMS validation.") }

const MAX_PMS_PROPERTY_FACTS: usize = 500;

fn pms_property_values(company: &str, facts: &[PosPmsPropertyCompanyFact]) -> Result<Vec<Value>, BusinessError> {
    if company.is_empty() || company == "system" {
        return Err(invalid());
    }
    if facts.is_empty() {
        return Err(pms_facts_required());
    }
    if facts.len() > MAX_PMS_PROPERTY_FACTS {
        return Err(invalid());
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut values = Vec::new();
    for fact in facts {
        if fact.company_id != company
            || fact.property_id.is_empty()
            || fact.property_id.chars().count() > 200
            || seen.contains(&fact.property_id.as_str())
        {
            return Err(invalid());
        }
        seen.push(&fact.property_id);
        values.push(Value::String(fact.property_id.clone()));
    }
    Ok(values)
}

/// Authoritative SQL for one owner write kind, plus the retired read-only
/// approval-queue kinds. Read kinds are `SELECT`-only; the arity check below
/// applies to them exactly like writes.
fn sql(kind: &str) -> Option<&'static str> {
    Some(match kind {
        CORE_SAVEREVERSALREQUEST_41 => r#"INSERT INTO pos_room_charge_reversal_requests(id,sale_id,company_id,branch_id,property_id,sale_version,property_version,amount_minor,reason,restock_line_ids_json,state,requested_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,'requested',?,?,?)"#,
        CORE_REVIEWREVERSALREQUEST_42 => r#"UPDATE pos_room_charge_reversal_requests SET state=?,version=version+1,pos_approved_by=CASE WHEN ?='pos_approved' THEN ? ELSE pos_approved_by END,pms_approved_by=CASE WHEN ?='approved' THEN ? ELSE pms_approved_by END,rejected_by=CASE WHEN ?='rejected' THEN ? ELSE rejected_by END,review_reason=?,updated_at=? WHERE id=?"#,
        CORE_PREPAREACCOUNTING_43 => r#"UPDATE pos_settings SET accounts_json=?,accounting_prepared_by=?,accounting_approved_by=NULL WHERE company_id=?"#,
        CORE_LINKREGISTER_44 => r#"UPDATE pos_registers SET property_id=? WHERE id=?"#,
        CORE_WRITEPOSPOSTINGS1_63 => r#"INSERT INTO pos_postings VALUES(?,?,?)"#,
        CORE_WRITEPOSAUDIT1_73 => r#"INSERT INTO pos_audit VALUES(?,?,?,?,?,?,?,?)"#,
        CORE_WRITEPOSJOBS1_81 => r#"INSERT INTO pos_jobs(id,company_id,kind,record_id,payload_json,created_at) VALUES(?,?,?,?,?,?) ON CONFLICT(kind,record_id) DO NOTHING"#,
        CORE_WRITEPOSRESERVATIONS1_89 => r#"INSERT INTO pos_reservations VALUES(?,?,?,?)"#,
        CORE_WRITEPOSFULFILLMENTS1_92 => r#"UPDATE pos_fulfillments SET reserved=true WHERE id=?"#,
        CORE_WRITEPOSRESERVATIONS2_97 => r#"DELETE FROM pos_reservations WHERE fulfillment_id=? AND product_id=?"#,
        CORE_WRITEPOSSTOCKMOVES1_112 => r#"INSERT INTO pos_stock_moves VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"#,
        CORE_WRITEPOSFULFILLMENTS2_116 => r#"UPDATE pos_fulfillments SET reserved=false,cost_minor=? WHERE id=?"#,
        CORE_WRITEPOSPAYMENTS1_125 => r#"UPDATE pos_payments SET state='succeeded',finance_payment_id=?,updated_at=?,version=version+1 WHERE id=?"#,
        CORE_WRITEPOSSALES2_129 => r#"UPDATE pos_sales SET state='payment_pending',version=version+1,updated_at=? WHERE id=?"#,
        CORE_WRITEPOSFULFILLMENTS3_144 => r#"UPDATE pos_fulfillments SET state='delivered',version=version+1 WHERE id=?"#,
        CORE_WRITEPOSSALES3_157 => r#"UPDATE pos_sales SET state='completed',invoice_id=?,party_id=?,table_id=NULL,version=version+1,updated_at=? WHERE id=?"#,
        CORE_WRITEPOSRECEIPTS1_172 => r#"INSERT INTO pos_receipts VALUES(?,?,?,?,?)"#,
        CORE_WRITEPOSSETTINGS1_198 => r#"INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps) VALUES(?,true,?,'Asia/Bangkok',?,0)"#,
        CORE_WRITEPOSREGISTERS1_206 => r#"INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active) VALUES(?,?,?,?,?,?,true)"#,
        CORE_WRITEPOSOAUTHSTATES1_213 => r#"INSERT INTO pos_oauth_states(id,company_id,user_id,expires_at,livemode) VALUES(?,?,?,?,?)"#,
        CORE_WRITEPOSSETTINGS2_227 => r#"INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps) VALUES(?,?,?,?,?,?) ON CONFLICT(company_id) DO UPDATE SET enabled=excluded.enabled,accounts_json=excluded.accounts_json,cashier_discount_bps=excluded.cashier_discount_bps,version=pos_settings.version+1"#,
        CORE_WRITEPOSREGISTERS2_242 => r#"UPDATE pos_registers SET warehouse_id=?,branch_id=?,name=?,mode=?,active=?,version=version+1 WHERE id=?"#,
        CORE_WRITEPOSREGISTERS3_251 => r#"INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active) VALUES(?,?,?,?,?,?,?)"#,
        CORE_WRITEPOSCATALOG1_271 => r#"UPDATE pos_catalog SET image_id=?,version=version+1 WHERE product_id=?"#,
        CORE_WRITEPOSCATALOG2_298 => r#"INSERT INTO pos_catalog(product_id,company_id,barcode,category,kind,station,recipe_json,modifiers_json,tax_inclusive,enabled,image_id) VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(product_id) DO UPDATE SET barcode=excluded.barcode,category=excluded.category,kind=excluded.kind,station=excluded.station,recipe_json=excluded.recipe_json,modifiers_json=excluded.modifiers_json,tax_inclusive=excluded.tax_inclusive,enabled=excluded.enabled,image_id=excluded.image_id,version=pos_catalog.version+1"#,
        CORE_WRITEPOSREGISTERCATALOG1_303 => r#"DELETE FROM pos_register_catalog WHERE product_id=? AND register_id IN (SELECT id FROM pos_registers WHERE company_id=? AND branch_id=?)"#,
        CORE_WRITEPOSREGISTERCATALOG2_306 => r#"DELETE FROM pos_register_catalog WHERE product_id=?"#,
        CORE_WRITEPOSREGISTERCATALOG3_310 => r#"INSERT INTO pos_register_catalog(register_id,product_id) VALUES(?,?)"#,
        CORE_WRITEPOSSTOCKMOVES2_352 => r#"INSERT INTO pos_stock_moves VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"#,
        CORE_WRITEPOSROOMCHARGEREVERSALS1_365 => r#"INSERT INTO pos_room_charge_reversals(sale_id,company_id,property_id,original_entry_id,reversal_entry_id,reason,restocked_lines_json,restored_cost_minor,wasted_cost_minor,reversed_by,reversed_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)"#,
        CORE_WRITEPOSSALES6_369 => r#"UPDATE pos_sales SET version=version+1,updated_at=? WHERE id=?"#,
        CORE_WRITEPOSSALES7_389 => r#"UPDATE pos_sales SET state='completed',table_id=NULL,version=version+1,updated_at=? WHERE id=?"#,
        CORE_WRITEPOSRESERVATIONS4_392 => r#"DELETE FROM pos_reservations WHERE fulfillment_id=?"#,
        CORE_WRITEPOSFULFILLMENTS10_409 => r#"UPDATE pos_fulfillments SET state=?,reserved=false,version=version+1 WHERE id=?"#,
        CORE_WRITEPOSPAYMENTS5_421 => r#"UPDATE pos_payments SET payer_email=?,version=version+1,updated_at=? WHERE id=?"#,
        CORE_WRITEPOSJOBS2_424 => r#"UPDATE pos_jobs SET state='pending',attempts=0,next_attempt_at=0,last_error=NULL WHERE record_id=? AND kind IN ('checkout','check_payment') AND state='exception'"#,
        CORE_WRITEPOSSETTLEMENTS1_441 => r#"UPDATE pos_settlements SET state=?,journal_id=?,version=version+1 WHERE id=?"#,
        CORE_WRITEPOSSETTLEMENTS2_452 => r#"UPDATE pos_settlements SET bank_transaction_id=?,version=version+1 WHERE id=?"#,
        CORE_READPOSREFUNDPAYMENTS2_460 => r#"UPDATE pos_refund_payments SET provider_id=?,state='pending' WHERE id=? AND provider_id IS NULL RETURNING id"#,
        CORE_READPOSPAYMENTS14_464 => r#"UPDATE pos_payments SET provider_id=?,state='pending' WHERE id=? AND provider_id IS NULL RETURNING id"#,
        CORE_WRITEPOSJOBS3_468 => r#"UPDATE pos_jobs SET state='pending',attempts=0,next_attempt_at=0,payload_json=? WHERE id=?"#,
        CORE_WRITEPOSREFUNDS1_476 => r#"UPDATE pos_refunds SET version=version+1 WHERE id=?"#,
        CORE_READPOSREFUNDPAYMENTS4_479 => r#"UPDATE pos_refund_payments SET provider_id=NULL,provider_attempt=provider_attempt+1,state='requested' WHERE id=? AND state='failed' RETURNING id"#,
        CORE_WRITEPOSJOBS4_483 => r#"UPDATE pos_jobs SET state='pending',attempts=0,next_attempt_at=0,last_error=NULL,payload_json=? WHERE id=?"#,
        CORE_WRITEPOSREFUNDPAYMENTS2_499 => r#"UPDATE pos_refund_payments SET state='succeeded' WHERE id=?"#,
        CORE_WRITEPOSREFUNDS5_503 => r#"UPDATE pos_refunds SET state=CASE WHEN EXISTS(SELECT 1 FROM pos_refund_payments WHERE refund_id=? AND state<>'succeeded') THEN 'processing' ELSE 'completed' END,version=version+1 WHERE id=?"#,
        CORE_WRITEPOSRESERVATIONS6_512 => r#"DELETE FROM pos_reservations WHERE fulfillment_id IN (SELECT f.id FROM pos_fulfillments f JOIN pos_lines l ON l.fulfillment_id=f.id WHERE l.sale_id=? AND f.state='draft')"#,
        CORE_WRITEPOSFULFILLMENTS12_515 => r#"UPDATE pos_fulfillments SET reserved=false WHERE state='draft' AND id IN (SELECT fulfillment_id FROM pos_lines WHERE sale_id=?)"#,
        CORE_WRITEPOSSALES21_518 => r#"UPDATE pos_sales SET state='open',version=version+1 WHERE id=? AND state='payment_pending'"#,
        CORE_READPOSSALES3_520 => r#"SELECT s.id source_id,s.id sale_id,'sale' source_type,s.number receipt_number,s.business_date,
     NULL::text accounting_date,s.currency,s.state,s.total_minor::text amount_minor,s.total_minor::text contribution_minor,
     '0'::text refunded_minor,s.version revision,s.version sale_version,s.branch_id
   FROM pos_sales s WHERE s.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=?
     AND s.business_date BETWEEN ? AND ? AND s.state='completed' LIMIT 1"#,
        CORE_READPOSSALESBYID_521 => r#"SELECT * FROM pos_sales WHERE id=?"#,
        CORE_READPOSSETTINGSCURRENCY_522 => r#"SELECT currency FROM pos_settings WHERE company_id=?"#,
        CORE_READPOSPOSTINGSJOURNAL_523 => r#"SELECT journal_id FROM pos_postings WHERE source_key=?"#,
        CORE_READPOSREGISTERCATALOG_524 => r#"SELECT rc.product_id FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=? AND r.branch_id=? AND r.company_id=?"#,
        CORE_READPOSSETTINGSACCOUNTS_525 => r#"SELECT accounts_json FROM pos_settings WHERE company_id=?"#,
        STRIPE_READPOSCONNECTIONS_526 => r#"SELECT * FROM pos_connections WHERE company_id=?"#,
        STRIPE_READPOSPAYMENTSBYID_527 => r#"SELECT * FROM pos_payments WHERE id=? FOR UPDATE"#,
        STRIPE_READPOSBOOKINGCONNECTION_528 => r#"SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true"#,
        STRIPE_READPOSJOBSENTRYPOINT_529 => r#"SELECT id,kind,state,last_error,payload_json FROM pos_jobs WHERE company_id=? AND kind IN ('connect','connect_refresh') ORDER BY created_at DESC LIMIT 10"#,
        POS_READPOSMOVEMENTSALE_530 => r#"SELECT l.sale_id FROM pos_stock_moves m JOIN pos_lines l ON l.fulfillment_id=m.fulfillment_id JOIN pos_sales s ON s.id=l.sale_id WHERE m.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) ORDER BY s.created_at LIMIT 1"#,
        IMAGES_READPOSCATALOG_531 => r#"SELECT product_id,version FROM pos_catalog WHERE product_id=? AND company_id=?"#,
        IMAGES_READPOSPRODUCTIMAGES_532 => r#"SELECT attachment_source_id FROM pos_product_images WHERE id=? AND company_id=? AND product_id=?"#,
        PMS_READPOSCONNECTIONSPROMPTPAY_533 => r#"SELECT 1 FROM pos_connections WHERE company_id=? AND state='ready' AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'"#,
        PMS_READPOSCONNECTIONSCHARGE_534 => r#"SELECT 1 FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true) AND (livemode=false OR ?='true')"#,
        PMS_READPOSCONNECTIONSACCOUNT_535 => r#"SELECT account_id,livemode FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true)"#,
        COUNTER_READPOSCONNECTIONREADINESS_536 => r#"SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'"#,
        CORE_READPOSSETTINGSENABLEDCURRENCY_537 => r#"SELECT enabled,currency FROM pos_settings WHERE company_id=?"#,
        CORE_READPOSRESTAURANTREGISTERS_538 => r#"SELECT id,name,warehouse_id,mode FROM pos_registers WHERE company_id=? AND branch_id=? AND active=true AND mode='restaurant'"#,
        CORE_READPOSREGISTERBYID_539 => r#"SELECT * FROM pos_registers WHERE id=?"#,
        STRIPE_READPOSPAYMENTBYIDCOMPANY_540 => r#"SELECT * FROM pos_payments WHERE id=? AND company_id=?"#,
        CORE_READPOSPAYMENTBYID_541 => r#"SELECT * FROM pos_payments WHERE id=?"#,
        CORE_READPOSSALESLOCK_542 => r#"SELECT * FROM pos_sales WHERE id=? FOR UPDATE"#,
        CORE_READPOSFULFILLMENTSLOCK_543 => r#"SELECT * FROM pos_fulfillments WHERE id=? FOR UPDATE"#,
        CORE_READPOSREGISTERSLOCK_544 => r#"SELECT * FROM pos_registers WHERE id=? FOR UPDATE"#,
        CORE_REVERSALREQUESTLOCK_545 => r#"SELECT * FROM pos_room_charge_reversal_requests WHERE id=? FOR UPDATE"#,
        CORE_READPOSSETTINGS2LOCK_546 => r#"SELECT company_id FROM pos_settings WHERE company_id=? FOR UPDATE"#,
        CORE_READPOSREGISTERS1LOCK_547 => r#"SELECT * FROM pos_registers WHERE company_id=? AND mode=? ORDER BY name,id FOR UPDATE"#,
        CORE_READPOSSETTINGS3LOCK_548 => r#"SELECT * FROM pos_settings WHERE company_id=? FOR UPDATE"#,
        CORE_READPOSCATALOG1LOCK_549 => r#"SELECT * FROM pos_catalog WHERE product_id=? AND company_id=? FOR UPDATE"#,
        CORE_READPOSCATALOG2LOCK_550 => r#"SELECT * FROM pos_catalog WHERE product_id=? FOR UPDATE"#,
        CORE_READPOSJOBS1LOCK_551 => r#"SELECT state FROM pos_jobs WHERE record_id=? AND kind='checkout' FOR UPDATE"#,
        CORE_READPOSCONNECTIONS2LOCK_552 => r#"SELECT * FROM pos_connections WHERE company_id=? AND state='ready' FOR UPDATE"#,
        CORE_READPOSSETTLEMENTS1LOCK_553 => r#"SELECT * FROM pos_settlements WHERE id=? AND company_id=? AND state='unmapped' FOR UPDATE"#,
        CORE_READPOSSETTLEMENTS3LOCK_554 => r#"SELECT * FROM pos_settlements WHERE id=? AND company_id=? AND kind='payout' AND state='paid' FOR UPDATE"#,
        CORE_READPOSJOBS2LOCK_555 => r#"SELECT * FROM pos_jobs WHERE id=? AND company_id=? AND state='exception' AND last_error IS DISTINCT FROM 'POS_LEGACY_REFRESH_MOVED_TO_NATIVE' FOR UPDATE"#,
        CORE_READPOSREFUNDPAYMENTS3LOCK_556 => r#"SELECT r.id,r.version,r.state refund_state,rp.state payout_state,rp.provider_id,p.method,p.payer_email FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id JOIN pos_payments p ON p.id=rp.payment_id WHERE rp.id=? AND r.company_id=? AND p.company_id=? FOR UPDATE OF rp,r"#,
        CORE_READPOSREFUNDPAYMENTS5LOCK_557 => r#"SELECT * FROM pos_refund_payments WHERE id=? FOR UPDATE"#,
        CORE_READPOSREFUNDS2LOCK_558 => r#"SELECT * FROM pos_refunds WHERE id=? FOR UPDATE"#,
        CORE_WRITECONTEXT1_559 => r#"SELECT pg_advisory_xact_lock(hashtextextended('pos-daily:'||?,0))"#,
        CORE_APPROVEACCOUNTING_560 => r#"UPDATE pos_settings SET accounting_approved_by=?,version=version+1 WHERE company_id=?"#,
        CORE_WRITEPOSTABLE_561 => r#"INSERT INTO pos_tables(id,register_id,name,seats) VALUES(?,?,?,?)"#,
        CORE_READPOSTABLEBYNAME_562 => r#"SELECT id FROM pos_tables WHERE register_id=? AND name=?"#,
        STRIPE_WRITEPOSSTRIPEEVENTS1_49 => r#"INSERT INTO pos_stripe_events(id,account_id,livemode,company_id,event_type,payload_json,received_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING"#,
        STRIPE_WRITEPOSSTRIPEEVENTS2_53 => r#"UPDATE pos_stripe_events SET provider_created_at=COALESCE(provider_created_at,?) WHERE id=?"#,
        STRIPE_WRITEPOSCONNECTIONHISTORY1_58 => r#"INSERT INTO pos_connection_history VALUES(?,?,?) ON CONFLICT DO NOTHING"#,
        STRIPE_WRITEPOSCONNECTIONS1_72 => r#"INSERT INTO pos_connections(company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,requirements_json,state,payout_interval,thb_bank_ready,last_checked_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(company_id) DO UPDATE SET account_id=excluded.account_id,livemode=excluded.livemode,charges_enabled=excluded.charges_enabled,payouts_enabled=excluded.payouts_enabled,card_enabled=excluded.card_enabled,promptpay_enabled=excluded.promptpay_enabled,requirements_json=excluded.requirements_json,state=excluded.state,payout_interval=excluded.payout_interval,thb_bank_ready=excluded.thb_bank_ready,last_checked_at=excluded.last_checked_at,version=pos_connections.version+1"#,
        STRIPE_WRITEPOSOAUTHSTATES1_82 => r#"UPDATE pos_oauth_states SET used_at=? WHERE id=?"#,
        STRIPE_WRITEPOSPAYMENTS1_86 => r#"UPDATE pos_payments SET provider_received_at=COALESCE(provider_received_at,?) WHERE id=?"#,
        STRIPE_WRITEPOSPAYMENTS2_96 => r#"UPDATE pos_payments SET state='cancelled',version=version+1,updated_at=? WHERE id=?"#,
        STRIPE_WRITEPOSPAYMENTS3_100 => r#"UPDATE pos_payments SET provider_received_at=COALESCE(provider_received_at,?) WHERE id=?"#,
        STRIPE_WRITEPOSPAYMENTS4_110 => r#"UPDATE pos_payments SET state='cancelled',version=version+1,updated_at=? WHERE id=?"#,
        STRIPE_WRITEPOSREFUNDPAYMENTS1_113 => r#"UPDATE pos_refund_payments SET state='failed' WHERE id=?"#,
        STRIPE_WRITEPOSCONNECTIONS2_124 => r#"UPDATE pos_connections SET state='disconnected',charges_enabled=false,payouts_enabled=false,version=version+1 WHERE company_id=? AND account_id=? AND livemode=?"#,
        STRIPE_WRITEPOSSTRIPEEVENTS3_134 => r#"UPDATE pos_stripe_events SET applied_at=? WHERE id=?"#,
        STRIPE_WRITEPOSSTRIPEEVENTS4_138 => r#"UPDATE pos_stripe_events SET applied_at=? WHERE id=?"#,
        STRIPE_WRITEPOSSTRIPEEVENTS5_151 => r#"UPDATE pos_stripe_events SET applied_at=? WHERE id=?"#,
        STRIPE_WRITEPOSSETTLEMENTS1_180 => r#"INSERT INTO pos_settlements(id,company_id,account_id,livemode,kind,provider_id,amount_minor,fee_minor,currency,state,details_json,created_at) VALUES(?,?,?,?,'balance',?,?,?,'THB','unmapped',?,?) ON CONFLICT(account_id,livemode,kind,provider_id) DO NOTHING"#,
        STRIPE_WRITEPOSSETTLEMENTS2_192 => r#"INSERT INTO pos_settlements(id,company_id,account_id,livemode,kind,provider_id,amount_minor,fee_minor,currency,state,details_json,journal_id,created_at) VALUES(?,?,?,?,'balance',?,?,?,'THB','recorded',?,?,?) ON CONFLICT(account_id,livemode,kind,provider_id) DO UPDATE SET state='recorded',journal_id=excluded.journal_id,details_json=excluded.details_json WHERE pos_settlements.state='unmapped'"#,
        STRIPE_WRITEPOSSETTLEMENTS3_205 => r#"INSERT INTO pos_settlements(id,company_id,account_id,livemode,kind,provider_id,amount_minor,fee_minor,currency,state,details_json,created_at) VALUES(?,?,?,?,'payout',?, ?,0,'THB','unmapped',?,?) ON CONFLICT(account_id,livemode,kind,provider_id) DO UPDATE SET state='unmapped',details_json=excluded.details_json WHERE pos_settlements.journal_id IS NULL"#,
        STRIPE_WRITEPOSSETTLEMENTS4_237 => r#"INSERT INTO pos_settlements(id,company_id,account_id,livemode,kind,provider_id,amount_minor,currency,state,details_json,journal_id,created_at) VALUES(?,?,?,?,?,?,?,\'THB\',?,?,?,?) ON CONFLICT(account_id,livemode,kind,provider_id) DO UPDATE SET state=excluded.state,details_json=excluded.details_json,journal_id=COALESCE(excluded.journal_id,pos_settlements.journal_id)"#,
        STRIPE_WRITEPOSJOBS1_254 => r#"UPDATE pos_jobs SET payload_json=? WHERE id=?"#,
        STRIPE_WRITEPOSPAYMENTS5_268 => r#"UPDATE pos_payments SET provider_id=?,qr_data=?,expires_at=?,state='pending',version=version+1,updated_at=? WHERE id=? AND state IN ('requested','exception')"#,
        STRIPE_WRITEPOSPAYMENTS6_277 => r#"UPDATE pos_payments SET provider_id=?,checkout_url=?,state='pending',version=version+1,updated_at=? WHERE id=? AND state IN ('requested','exception')"#,
        STRIPE_WRITEPOSREFUNDPAYMENTS2_299 => r#"UPDATE pos_refund_payments SET provider_id=?,state='pending' WHERE id=?"#,
        STRIPE_READPOSJOBS1_307 => r#"UPDATE pos_jobs SET state='running',lease_token=?,lease_until=?,attempts=attempts+1 WHERE id=(SELECT id FROM pos_jobs WHERE kind<>'complete_sale' AND left(kind,14)<>'stripe_native_' AND (state='pending' OR state='running' AND lease_until<?) AND next_attempt_at<=? AND (?::text IS NULL OR company_id=?) ORDER BY created_at FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING *"#,
        STRIPE_WRITEPOSJOBS2_312 => r#"UPDATE pos_jobs SET lease_until=? WHERE id=? AND lease_token=? AND state='running'"#,
        STRIPE_WRITEPOSJOBS3_318 => r#"UPDATE pos_jobs SET state=?,next_attempt_at=?,attempts=0,lease_until=NULL,lease_token=NULL,last_error=NULL WHERE id=? AND lease_token=?"#,
        STRIPE_WRITEPOSJOBS4_325 => r#"UPDATE pos_jobs SET state=?,next_attempt_at=?,last_error=?,lease_until=NULL,lease_token=NULL WHERE id=? AND lease_token=?"#,
        STRIPE_CONTROLRUN1_364 => r#"INSERT INTO pos_stripe_routes VALUES(?,?,?,?,?) ON CONFLICT(account_id,livemode) DO NOTHING"#,
        STRIPE_READPOSSTRIPEROUTES_355 => r#"SELECT * FROM pos_stripe_routes WHERE account_id=? AND livemode=?"#,
        DAILY_WRITEPOSSALEDOCUMENTS1_43 => r#"INSERT INTO pos_sale_documents(sale_id,company_id,branch_id,snapshot_json,created_at) VALUES(?,?,?,?::jsonb,?) ON CONFLICT(sale_id) DO NOTHING"#,
        IMAGES_WRITEPOSPRODUCTIMAGES1_60 => r#"INSERT INTO pos_product_images(id,company_id,product_id,object_key,thumbnail_key,sha256,width,height,mime_type,source,metadata_json,created_by,created_at,
   attachment_source_id,attachment_link_id,attachment_set_id,thumbnail_checksum_sha256) VALUES(?,?,?,?,?,?,?,?,?,?,?::jsonb,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING"#,
        POS_READPOSREFUNDS3_230 => r#"SELECT * FROM pos_refunds WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND state='requested' AND requested_by<>?"#,
        POS_READPOSSHIFTS1_236 => r#"SELECT * FROM pos_shifts WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND state='closed' AND opened_by<>?"#,
        POS_READPOSCASHMOVEMENTS2_242 => r#"SELECT m.* FROM pos_cash_movements m JOIN pos_shifts s ON s.id=m.shift_id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND m.approved_by IS NULL AND m.created_by<>?"#,
        POS_READPOSJOBS1_245 => r#"SELECT * FROM pos_jobs WHERE company_id=? AND state='exception'"#,
        ATTACH_STAGEBACKFILLSPECIALIZEDATTACHMENTSEFFECT13_5 => r#"UPDATE pos_product_images SET attachment_set_id=?,attachment_link_id=?,attachment_source_id=?,thumbnail_checksum_sha256=? WHERE id=? AND attachment_source_id IS NULL"#,
        // Day-control reads: authoritative owner SQL lives in the dedicated
        // module and is shared with the integration parity oracle.
        kind if crate::adapters::day_control_reads::supported(kind) =>
            return crate::adapters::day_control_reads::sql(kind),
        // Day-report business-date list reads: authoritative owner SQL lives in
        // the dedicated module and is shared with the integration parity oracle.
        kind if crate::adapters::day_report_reads::supported(kind) =>
            return crate::adapters::day_report_reads::sql(kind),
        // Sale-child detail reads keyed by sale id: authoritative owner SQL
        // lives in the dedicated module and is shared with the parity oracle.
        kind if crate::adapters::sale_child_reads::supported(kind) =>
            return crate::adapters::sale_child_reads::sql(kind),
        // Child-tail reads (round 30): authoritative owner SQL lives in the
        // dedicated module and is shared with the transport parity oracle.
        kind if crate::adapters::child_tail_reads::supported(kind) =>
            return crate::adapters::child_tail_reads::sql(kind),
        // List reads (round 31): authoritative owner SQL lives in the dedicated
        // module and is shared with the transport parity oracle.
        kind if crate::adapters::list_reads::supported(kind) =>
            return crate::adapters::list_reads::sql(kind),
        // Hotel day-assertion property reads (round 32): authoritative owner
        // SQL lives in the dedicated module and is shared with the parity oracle.
        kind if crate::adapters::hotel_reads::supported(kind) =>
            return crate::adapters::hotel_reads::sql(kind),
        // Stripe settlement/provider reads: authoritative owner SQL lives in
        // the dedicated module and is shared with the transport parity oracle.
        kind if crate::adapters::stripe_reads::supported(kind) =>
            return crate::adapters::stripe_reads::sql(kind),
        // Audit actor reads: authoritative owner SQL lives in the dedicated
        // module and is shared with the transport parity oracle.
        kind if crate::adapters::audit_reads::supported(kind) =>
            return crate::adapters::audit_reads::sql(kind),
        // Purchase-boundary reads: authoritative owner SQL lives in the
        // dedicated module and is shared with the integration parity oracle.
        kind if crate::adapters::boundary_reads::supported(kind) =>
            return crate::adapters::boundary_reads::sql(kind),
        // POS core workspace reads (shifts family): authoritative owner SQL
        // lives in the dedicated module shared with the integration oracle.
        kind if crate::adapters::core_reads::supported(kind) =>
            return crate::adapters::core_reads::sql(kind),
        // Keyed core settings/receipt/day-close/reversal reads: authoritative
        // owner SQL lives in the dedicated module shared with the parity oracle.
        kind if crate::adapters::core_keyed_reads::supported(kind) =>
            return crate::adapters::core_keyed_reads::sql(kind),
        // Read-tail round 34: attachment guards/reads/steps, package source
        // lease, product-image read/lease, startup source image and record
        // source row lease.
        kind if crate::adapters::read_tail_r34_reads::supported(kind) =>
            return crate::adapters::read_tail_r34_reads::sql(kind),
        // Synchronous lock plans: fixed caller-unit leases shared byte-for-byte
        // with the TypeScript JSON bridge.
        kind if crate::adapters::native_pos_lock_sql::supported(kind) =>
            return crate::adapters::native_pos_lock_sql::lock_plan(kind),
        // Addon/package obligation reads: authoritative owner SQL lives in the
        // dedicated module shared with the integration parity oracle.
        kind if crate::adapters::obligation_reads::supported(kind) =>
            return crate::adapters::obligation_reads::sql(kind),
        // Attachment source reads: authoritative owner SQL lives in the
        // dedicated module shared with the integration parity oracle.
        kind if crate::adapters::attachment_read_sources::supported(kind) =>
            return crate::adapters::attachment_read_sources::sql(kind),
        // Workspace reads (lane 895): authoritative owner SQL lives in the
        // dedicated module shared with the transport parity oracle.
        kind if crate::adapters::workspace_reads::supported(kind) =>
            return crate::adapters::workspace_reads::sql(kind),
        _ => return None,
    })
}

const COMPANY_TABLES: [&str; 28] = [
    "pos_audit",
    "pos_catalog",
    "pos_connections",
    "pos_connection_history",
    "pos_day_closes",
    "pos_fulfillments",
    "pos_jobs",
    "pos_oauth_states",
    "pos_payments",
    "pos_postings",
    "pos_product_images",
    "pos_receipts",
    "pos_refunds",
    "pos_refund_charges",
    "pos_registers",
    "pos_room_charge_reversal_requests",
    "pos_room_charge_reversals",
    "pos_sales",
    "pos_sale_charges",
    "pos_sale_documents",
    "pos_settings",
    "pos_settlements",
    "pos_shifts",
    "pos_stock_moves",
    "pos_stripe_events",
    "pos_stripe_provider_requests",
    "pos_stripe_provider_results",
    "pos_stripe_routes",
];

fn scan_top_level(sql: &str) -> (Vec<i32>, Vec<bool>) {
    let bytes = sql.as_bytes();
    let mut depth_before = vec![0_i32; bytes.len() + 1];
    let mut quoted_before = vec![false; bytes.len() + 1];
    let mut depth = 0_i32;
    let mut quote = 0_u8;
    let mut index = 0_usize;
    while index < bytes.len() {
        depth_before[index] = depth;
        quoted_before[index] = quote != 0;
        let byte = bytes[index];
        if quote != 0 {
            if byte == quote {
                if bytes.get(index + 1) == Some(&quote) {
                    if index + 1 < bytes.len() {
                        depth_before[index + 1] = depth;
                        quoted_before[index + 1] = true;
                    }
                    index += 2;
                    continue;
                }
                quote = 0;
            }
            index += 1;
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = byte,
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        index += 1;
    }
    depth_before[bytes.len()] = depth;
    quoted_before[bytes.len()] = quote != 0;
    (depth_before, quoted_before)
}

fn find_top_level(
    sql: &str,
    upper: &str,
    depth: &[i32],
    quoted: &[bool],
    needle: &str,
    from: usize,
) -> Option<usize> {
    let mut index = from;
    while index + needle.len() <= upper.len() {
        if depth[index] == 0 && !quoted[index] && upper[index..].starts_with(needle) {
            return Some(index);
        }
        index += 1;
    }
    let _ = sql;
    None
}

fn identifier_at(sql: &str, mut index: usize) -> (String, usize) {
    let bytes = sql.as_bytes();
    while index < bytes.len() && bytes[index] == b' ' {
        index += 1;
    }
    let start = index;
    while index < bytes.len()
        && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
    {
        index += 1;
    }
    (sql[start..index].to_ascii_lowercase(), index)
}

fn placeholder_positions(sql: &str, quoted: &[bool]) -> Vec<usize> {
    sql.bytes()
        .enumerate()
        .filter(|(index, byte)| *byte == b'?' && !quoted[*index])
        .map(|(index, _)| index)
        .collect()
}

fn ordinal_before(positions: &[usize], position: usize) -> usize {
    positions.iter().filter(|&&index| index < position).count()
}

fn skip_spaces(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && matches!(bytes[index], b' ' | b'\t' | b'\n' | b'\r') {
        index += 1;
    }
    index
}

fn word_boundary_after(bytes: &[u8], index: usize) -> bool {
    index >= bytes.len() || !(bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
}

fn company_binds(sql: &str) -> Vec<usize> {
    let upper = sql.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    let (_, quoted) = scan_top_level(sql);
    let positions = placeholder_positions(sql, &quoted);
    let mut ordinals: Vec<usize> = Vec::new();
    let push_position = |ordinals: &mut Vec<usize>, position: usize| {
        if let Some(ordinal) = positions.iter().position(|&index| index == position)
            && !ordinals.contains(&ordinal)
        {
            ordinals.push(ordinal);
        }
    };
    let mut index = 0_usize;
    while index < bytes.len() {
        if quoted[index] {
            index += 1;
            continue;
        }
        let ident_end = if bytes[index] == b'"' && upper[index..].starts_with("\"COMPANY_ID\"") {
            Some(index + 12)
        } else if upper[index..].starts_with("COMPANY_ID")
            && (index == 0
                || !(bytes[index - 1].is_ascii_alphanumeric() || bytes[index - 1] == b'_'))
            && word_boundary_after(bytes, index + 10)
        {
            Some(index + 10)
        } else {
            None
        };
        if let Some(end) = ident_end {
            let mut cursor = skip_spaces(bytes, end);
            if bytes.get(cursor) == Some(&b'=') {
                cursor = skip_spaces(bytes, cursor + 1);
                if bytes.get(cursor) == Some(&b'?') {
                    push_position(&mut ordinals, cursor);
                    let mut scan = index;
                    while scan > 0 {
                        scan -= 1;
                        if bytes[scan] == b'?' && !quoted[scan] {
                            let between = upper[scan + 1..index].trim();
                            if between.starts_with("::TEXT")
                                && between.contains("IS NULL OR")
                                && upper[..scan].trim_end().ends_with('(')
                            {
                                push_position(&mut ordinals, scan);
                            }
                            break;
                        }
                    }
                }
            }
        }
        index += 1;
    }
    for &position in &positions {
        let rest = upper[position + 1..].trim_start();
        let scoped = if let Some(after_cast) = rest.strip_prefix("::TEXT") {
            let after_cast = after_cast.trim_start();
            after_cast.strip_prefix("AS ").unwrap_or(after_cast).trim_start()
        } else {
            rest
        };
        if scoped.starts_with("COMPANY_ID")
            && word_boundary_after(scoped.as_bytes(), 10)
        {
            push_position(&mut ordinals, position);
        }
    }
    if let Some(at) = upper.find("POS-DAILY:") {
        if let Some(relative) = upper[at..].find('?') {
            push_position(&mut ordinals, at + relative);
        }
    }
    ordinals.sort_unstable();
    ordinals
}

fn fk_parents(table: &str) -> &'static [(&'static str, &'static str)] {
    match table {
        "pos_lines" => &[("sale_id", "pos_sales"), ("fulfillment_id", "pos_fulfillments")],
        "pos_cash_movements" => &[("shift_id", "pos_shifts")],
        "pos_reservations" => &[("fulfillment_id", "pos_fulfillments")],
        "pos_refund_payments" => &[("refund_id", "pos_refunds"), ("payment_id", "pos_payments")],
        "pos_register_catalog" => &[("register_id", "pos_registers")],
        "pos_tables" => &[("register_id", "pos_registers")],
        _ => &[],
    }
}

fn choose_fk(
    upper: &str,
    table: &str,
    columns: Option<&[String]>,
) -> Option<(&'static str, &'static str)> {
    let candidates = fk_parents(table);
    if candidates.is_empty() {
        return None;
    }
    if let Some(columns) = columns {
        return candidates
            .iter()
            .find(|(fk, _)| columns.iter().any(|column| column.as_str() == *fk))
            .copied();
    }
    let bytes = upper.as_bytes();
    for &(fk, parent) in candidates {
        let needle = fk.to_ascii_uppercase();
        let mut from = 0_usize;
        while let Some(relative) = upper[from..].find(&needle) {
            let at = from + relative;
            let after = skip_spaces(bytes, at + needle.len());
            if bytes.get(after) == Some(&b'=') {
                return Some((fk, parent));
            }
            from = at + needle.len();
        }
    }
    candidates.first().copied()
}

fn positional_columns(table: &str) -> &'static [&'static str] {
    match table {
        "pos_postings" => &["source_key", "company_id", "journal_id"],
        "pos_audit" => &[
            "id",
            "company_id",
            "branch_id",
            "actor_id",
            "operation",
            "record_id",
            "details_json",
            "created_at",
        ],
        "pos_stock_moves" => &[
            "id",
            "company_id",
            "warehouse_id",
            "product_id",
            "fulfillment_id",
            "source_id",
            "source_number",
            "kind",
            "quantity_milli",
            "value_minor",
            "movement_date",
            "created_at",
        ],
        "pos_receipts" => &[
            "id",
            "company_id",
            "request_hash",
            "result_json",
            "created_at",
        ],
        "pos_connection_history" => &["company_id", "account_id", "livemode"],
        "pos_stripe_routes" => &[
            "account_id",
            "livemode",
            "holding_id",
            "company_id",
            "created_at",
        ],
        "pos_reservations" => &[
            "fulfillment_id",
            "warehouse_id",
            "product_id",
            "quantity_milli",
        ],
        _ => &[],
    }
}

fn split_entries(
    sql: &str,
    start: usize,
    end: usize,
    depth: &[i32],
    quoted: &[bool],
) -> Vec<(usize, usize)> {
    let bytes = sql.as_bytes();
    let mut entries = Vec::new();
    let mut entry = start;
    let mut index = start;
    while index < end {
        if !quoted[index] && depth[index] == 1 && bytes[index] == b',' {
            entries.push((entry, index));
            entry = index + 1;
        }
        index += 1;
    }
    entries.push((entry, end));
    entries
}

fn matching_close(sql: &str, open: usize, depth: &[i32]) -> Option<usize> {
    ((open + 1)..sql.len()).find(|&index| sql.as_bytes()[index] == b')' && depth[index] == 1)
}

fn scope_insert(
    sql: &str,
    upper: &str,
    depth: &[i32],
    quoted: &[bool],
    mut values: Vec<Value>,
    company: &str,
) -> Result<(String, Vec<Value>), BusinessError> {
    let lead = sql.len() - sql.trim_start().len();
    let into = find_top_level(sql, upper, depth, quoted, " INTO ", lead).ok_or_else(invalid)?;
    let (table, after_table) = identifier_at(sql, into + 6);
    if table.is_empty() {
        return Err(invalid());
    }
    let bytes = sql.as_bytes();
    let cursor = skip_spaces(bytes, after_table);
    let mut explicit: Option<Vec<String>> = None;
    if bytes.get(cursor) == Some(&b'(') {
        let close = matching_close(sql, cursor, depth).ok_or_else(invalid)?;
        let mut cols = Vec::new();
        for (start, end) in split_entries(sql, cursor + 1, close, depth, quoted) {
            cols.push(
                sql[start..end]
                    .trim()
                    .trim_matches('"')
                    .to_ascii_lowercase(),
            );
        }
        explicit = Some(cols);
    }
    let values_at =
        find_top_level(sql, upper, depth, quoted, " VALUES", after_table).ok_or_else(invalid)?;
    let open = skip_spaces(bytes, values_at + 7);
    if bytes.get(open) != Some(&b'(') {
        return Err(invalid());
    }
    let close = matching_close(sql, open, depth).ok_or_else(invalid)?;
    let entries = split_entries(sql, open + 1, close, depth, quoted);
    let positions = placeholder_positions(sql, &quoted);
    let columns: Vec<String> = match explicit {
        Some(cols) => cols,
        None => positional_columns(&table)
            .iter()
            .map(|column| column.to_string())
            .collect(),
    };
    if columns.is_empty() || entries.len() != columns.len() {
        return Err(invalid());
    }
    let entry_ordinal = |entry: (usize, usize)| -> Result<usize, BusinessError> {
        let found: Vec<usize> = positions
            .iter()
            .enumerate()
            .filter(|&(_, &position)| position >= entry.0 && position < entry.1)
            .map(|(ordinal, _)| ordinal)
            .collect();
        if found.len() == 1 {
            Ok(found[0])
        } else {
            Err(invalid())
        }
    };
    if let Some(index) = columns.iter().position(|column| column == "company_id") {
        let ordinal = entry_ordinal(entries[index])?;
        values[ordinal] = Value::String(company.to_owned());
        return Ok((sql.to_owned(), values));
    }
    let (fk, parent) = choose_fk(upper, &table, Some(&columns)).ok_or_else(invalid)?;
    let fk_index = columns
        .iter()
        .position(|column| column.as_str() == fk)
        .ok_or_else(invalid)?;
    let fk_ordinal = entry_ordinal(entries[fk_index])?;
    let fk_value = values[fk_ordinal].clone();
    let insert_at = ordinal_before(&positions, close);
    let mut scoped = String::with_capacity(sql.len() + 72);
    scoped.push_str(&sql[..values_at]);
    scoped.push_str(" SELECT ");
    scoped.push_str(&sql[open + 1..close]);
    scoped.push_str(&format!(
        " WHERE EXISTS(SELECT 1 FROM {parent} p WHERE p.id=? AND p.company_id=?)"
    ));
    scoped.push_str(&sql[close + 1..]);
    values.splice(
        insert_at..insert_at,
        [fk_value, Value::String(company.to_owned())],
    );
    Ok((scoped, values))
}

pub fn scoped_statement(
    sql: &str,
    values: Vec<Value>,
    company: &str,
) -> Result<(String, Vec<Value>), BusinessError> {
    scoped_statement_inner(sql, values, company, None)
}

pub fn scoped_statement_with_pms_property_facts(
    sql: &str,
    values: Vec<Value>,
    company: &str,
    facts: &[PosPmsPropertyCompanyFact],
) -> Result<(String, Vec<Value>), BusinessError> {
    scoped_statement_inner(sql, values, company, Some(facts))
}

fn scoped_statement_inner(
    sql: &str,
    values: Vec<Value>,
    company: &str,
    pms_facts: Option<&[PosPmsPropertyCompanyFact]>,
) -> Result<(String, Vec<Value>), BusinessError> {
    if company.is_empty() {
        return Err(invalid());
    }
    let upper = sql.to_ascii_uppercase();
    if pms_facts.is_some() && upper.contains("PMS_PROPERTIES") {
        return Err(pms_facts_required());
    }
    let (depth, quoted) = scan_top_level(sql);
    let positions = placeholder_positions(sql, &quoted);
    if positions.len() != values.len() {
        return Err(invalid());
    }
    let mut values = values;
    let binds = company_binds(sql);
    for ordinal in binds.iter().copied() {
        values[ordinal] = Value::String(company.to_owned());
    }
    let proven = !binds.is_empty();
    let trimmed = upper.trim_start();
    let lead = sql.len() - sql.trim_start().len();
    if trimmed.starts_with("LOCK TABLE") {
        return Ok((sql.to_owned(), values));
    }
    if trimmed.starts_with("INSERT") {
        return scope_insert(sql, &upper, &depth, &quoted, values, company);
    }
    if proven {
        return Ok((sql.to_owned(), values));
    }
    if upper.contains("TO_REGCLASS(?)") {
        return Ok((sql.to_owned(), values));
    }
    if !(trimmed.starts_with("SELECT")
        || trimmed.starts_with("UPDATE")
        || trimmed.starts_with("DELETE")
        || trimmed.starts_with("WITH"))
    {
        return Err(invalid());
    }
    if trimmed.starts_with("WITH") {
        return Err(invalid());
    }
    let table_start = if trimmed.starts_with("SELECT") {
        match find_top_level(sql, &upper, &depth, &quoted, " FROM ", lead) {
            Some(position) => position + 6,
            None => return Err(invalid()),
        }
    } else if trimmed.starts_with("UPDATE") {
        lead + 6
    } else {
        match find_top_level(sql, &upper, &depth, &quoted, " FROM ", lead) {
            Some(position) => position + 6,
            None => return Err(invalid()),
        }
    };
    let (table, after_table) = identifier_at(sql, table_start);
    if table.is_empty() {
        let open = skip_spaces(sql.as_bytes(), table_start);
        if sql.as_bytes().get(open) == Some(&b'(') {
            if let Some(close) = matching_close(sql, open, &depth) {
                let (alias, after_alias) = identifier_at(sql, close + 1);
                if !alias.is_empty() && upper.contains("PMS_SOURCES") {
                    if company == "system" {
                        return Err(invalid());
                    }
                    let where_position = match find_top_level(
                        sql,
                        &upper,
                        &depth,
                        &quoted,
                        " WHERE ",
                        after_alias,
                    ) {
                        Some(position) => position,
                        None => return Err(invalid()),
                    };
                    let mut insert_at = sql.len();
                    for needle in [
                        " FOR UPDATE",
                        " FOR SHARE",
                        " FOR NO KEY",
                        " RETURNING",
                        " ORDER BY",
                        " GROUP BY",
                        " LIMIT",
                        " OFFSET",
                        " UNION",
                        " INTERSECT",
                        " EXCEPT",
                    ] {
                        if let Some(position) = find_top_level(
                            sql,
                            &upper,
                            &depth,
                            &quoted,
                            needle,
                            where_position + 7,
                        ) && position < insert_at
                        {
                            insert_at = position;
                        }
                    }
                    let bind = ordinal_before(&positions, insert_at);
                    let (predicate, extra) = match pms_facts {
                        Some(facts) => {
                            let extra = pms_property_values(company, facts)?;
                            let marks = extra.iter().map(|_| "?").collect::<Vec<_>>().join(",");
                            (format!(" AND {alias}.property_id IN ({marks})"), extra)
                        }
                        None => (
                            format!(
                                " AND EXISTS(SELECT 1 FROM ({PMS_PROPERTIES_PROJECTION}) p WHERE p.id={alias}.property_id AND p.company_id=?)"
                            ),
                            vec![Value::String(company.to_owned())],
                        ),
                    };
                    let mut scoped = String::with_capacity(sql.len() + predicate.len());
                    scoped.push_str(&sql[..insert_at]);
                    scoped.push_str(&predicate);
                    scoped.push_str(&sql[insert_at..]);
                    values.splice(bind..bind, extra);
                    return Ok((scoped, values));
                }
            }
        }
        return Err(invalid());
    }
    let (next, _) = identifier_at(sql, after_table);
    let alias = if next.is_empty()
        || matches!(
            next.as_str(),
            "where"
                | "set"
                | "order"
                | "limit"
                | "offset"
                | "for"
                | "returning"
                | "group"
                | "union"
                | "left"
                | "right"
                | "inner"
                | "outer"
                | "cross"
                | "join"
                | "on"
                | "using"
        ) {
        table.clone()
    } else {
        next
    };
    let where_position =
        match find_top_level(sql, &upper, &depth, &quoted, " WHERE ", after_table) {
            Some(position) => position,
            None => return Err(invalid()),
        };
    let mut insert_at = sql.len();
    for needle in [
        " FOR UPDATE",
        " FOR SHARE",
        " FOR NO KEY",
        " RETURNING",
        " ORDER BY",
        " GROUP BY",
        " LIMIT",
        " OFFSET",
        " UNION",
        " INTERSECT",
        " EXCEPT",
    ] {
        if let Some(position) =
            find_top_level(sql, &upper, &depth, &quoted, needle, where_position + 7)
            && position < insert_at
        {
            insert_at = position;
        }
    }
    let bind = ordinal_before(&positions, insert_at);
    let predicate = if COMPANY_TABLES.contains(&table.as_str()) {
        let joined =
            find_top_level(sql, &upper, &depth, &quoted, " JOIN ", after_table).is_some();
        if alias != table || joined {
            format!(" AND {alias}.company_id=?")
        } else {
            " AND company_id=?".to_owned()
        }
    } else if let Some((fk, parent)) = choose_fk(&upper, &table, None) {
        format!(
            " AND EXISTS(SELECT 1 FROM {parent} p WHERE p.id={alias}.{fk} AND p.company_id=?)"
        )
    } else if table.starts_with("pos_") {
        return Err(invalid());
    } else {
        return Ok((sql.to_owned(), values));
    };
    let mut scoped = String::with_capacity(sql.len() + predicate.len());
    scoped.push_str(&sql[..insert_at]);
    scoped.push_str(&predicate);
    scoped.push_str(&sql[insert_at..]);
    values.insert(bind, Value::String(company.to_owned()));
    Ok((scoped, values))
}

async fn ready(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?
            != "serializable"
    {
        return Err(erpx_platform_runtime_server::public::postgres::PersistenceError::new(
            "POS_OWNER_WRITE_SERIALIZABLE_REQUIRED",
        )
        .into());
    }
    Ok(())
}

/// Build the authoritative write statement for `kind` on the caller's unit.
/// `kind` is allow-listed here and the SQL is selected here; only positional
/// values come from the caller. Placeholder count is derived from owner SQL.
pub async fn owner_write_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    kind: &str,
    values: Vec<Value>,
) -> Result<PosOwnerStatement, Error> {
    ready(connection).await?;
    if !supported(kind) {
        return Err(invalid().into());
    }
    if let Some((sql, values)) =
        crate::adapters::read_tail_r34_reads::dynamic_statement(kind, &values)
    {
        let (sql, values) = scoped_statement(&sql, values, company.as_str())?;
        return Ok(PosOwnerStatement { sql, values });
    }
    let statement = sql(kind).ok_or_else(invalid)?;
    if values.len() != statement.matches('?').count() {
        return Err(invalid().into());
    }
    let (sql, values) = scoped_statement(statement, values, company.as_str())?;
    Ok(PosOwnerStatement { sql, values })
}

pub async fn owner_write_statement_with_pms_property_facts(
    connection: &mut PgConnection,
    company: &CompanyId,
    kind: &str,
    values: Vec<Value>,
    facts: &[PosPmsPropertyCompanyFact],
) -> Result<PosOwnerStatement, Error> {
    ready(connection).await?;
    if !supported(kind) {
        return Err(invalid().into());
    }
    if let Some((sql, values)) =
        crate::adapters::read_tail_r34_reads::dynamic_statement(kind, &values)
    {
        let (sql, values) =
            scoped_statement_with_pms_property_facts(&sql, values, company.as_str(), facts)?;
        return Ok(PosOwnerStatement { sql, values });
    }
    let statement = sql(kind).ok_or_else(invalid)?;
    if values.len() != statement.matches('?').count() {
        return Err(invalid().into());
    }
    let (sql, values) =
        scoped_statement_with_pms_property_facts(statement, values, company.as_str(), facts)?;
    Ok(PosOwnerStatement { sql, values })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_kind_is_allow_listed_with_parameterized_owner_sql() {
        assert_eq!(KINDS.len(), 283);
        for kind in KINDS {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            // Dynamic startup-entry kinds are planned (release-stamped /
            // fragment-validated) in the r34 registry instead of a static
            // statement; every other kind carries fixed SQL here.
            if matches!(
                *kind,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_BUILT_BRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_BUILT_NONBRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_ENG_BRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_ENG_NONBRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_AUTO_BRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_AUTO_NONBRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_BRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_NONBRANCH
            ) {
                continue;
            }
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            // Round-34 source leases are fixed statements without binds; every
            // other kind carries positional parameters.
            assert!(
                stmt.contains('?')
                    || stmt.starts_with("LOCK TABLE ")
                    || *kind == crate::adapters::read_tail_r34_reads::ATTACHMENT_BACKFILL_IMAGES,
                "write must be parameterized: {kind}",
            );
        }
    }
    #[test]
    fn unknown_kind_fails_closed() {
        assert!(!supported("not_a_pos_owner_write"));
        assert!(sql("not_a_pos_owner_write").is_none());
    }
    #[test]
    fn scoped_statement_adds_company_predicate_to_by_id_statements() {
        use serde_json::json;
        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_sales WHERE id=? FOR UPDATE",
            vec![json!("sale-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "SELECT * FROM pos_sales WHERE id=? AND company_id=? FOR UPDATE");
        assert_eq!(values, vec![json!("sale-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "UPDATE pos_payments SET payer_email=?,updated_at=? WHERE id=?",
            vec![json!("a@example.test"), json!(7), json!("pay-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "UPDATE pos_payments SET payer_email=?,updated_at=? WHERE id=? AND company_id=?"
        );
        assert_eq!(values[3], json!("co-1"));

        let (sql, values) = scoped_statement(
            "UPDATE pos_payments SET provider_id=?,state='pending' WHERE id=? AND provider_id IS NULL RETURNING id",
            vec![json!("prov-1"), json!("pay-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "UPDATE pos_payments SET provider_id=?,state='pending' WHERE id=? AND provider_id IS NULL AND company_id=? RETURNING id"
        );
        assert_eq!(values, vec![json!("prov-1"), json!("pay-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "DELETE FROM pos_registers WHERE id=?",
            vec![json!("reg-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "DELETE FROM pos_registers WHERE id=? AND company_id=?");
        assert_eq!(values, vec![json!("reg-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_catalog WHERE product_id=? FOR UPDATE",
            vec![json!("prod-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "SELECT * FROM pos_catalog WHERE product_id=? AND company_id=? FOR UPDATE"
        );
        assert_eq!(values, vec![json!("prod-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_jobs WHERE record_id=? AND kind='checkout' FOR UPDATE",
            vec![json!("sale-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "SELECT * FROM pos_jobs WHERE record_id=? AND kind='checkout' AND company_id=? FOR UPDATE"
        );
        assert_eq!(values, vec![json!("sale-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "SELECT journal_id FROM pos_postings WHERE source_key=?",
            vec![json!("src-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "SELECT journal_id FROM pos_postings WHERE source_key=? AND company_id=?"
        );
        assert_eq!(values, vec![json!("src-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "UPDATE pos_fulfillments SET reserved=false WHERE state='draft' AND id IN (SELECT fulfillment_id FROM pos_lines WHERE sale_id=?)",
            vec![json!("sale-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "UPDATE pos_fulfillments SET reserved=false WHERE state='draft' AND id IN (SELECT fulfillment_id FROM pos_lines WHERE sale_id=?) AND company_id=?"
        );
        assert_eq!(values, vec![json!("sale-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_sales s JOIN pos_lines l ON l.sale_id=s.id WHERE s.id=?",
            vec![json!("sale-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "SELECT * FROM pos_sales s JOIN pos_lines l ON l.sale_id=s.id WHERE s.id=? AND s.company_id=?"
        );
        assert_eq!(values, vec![json!("sale-1"), json!("co-1")]);
    }
    #[test]
    fn scoped_statement_overwrites_victim_company_binds() {
        use serde_json::json;
        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_payments WHERE id=? AND company_id=?",
            vec![json!("pay-1"), json!("victim-co")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "SELECT * FROM pos_payments WHERE id=? AND company_id=?");
        assert_eq!(values, vec![json!("pay-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "SELECT s.id FROM pos_sales s WHERE s.id=? AND s.company_id=?",
            vec![json!("sale-1"), json!("victim-co")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "SELECT s.id FROM pos_sales s WHERE s.id=? AND s.company_id=?");
        assert_eq!(values, vec![json!("sale-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_jobs WHERE state='pending' AND (?::text IS NULL OR company_id=?)",
            vec![Value::Null, json!("victim-co")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "SELECT * FROM pos_jobs WHERE state='pending' AND (?::text IS NULL OR company_id=?)");
        assert_eq!(values, vec![json!("co-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_refunds WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND state='requested'",
            vec![json!("victim-co"), Value::Null, json!("branch-victim")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "SELECT * FROM pos_refunds WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND state='requested'");
        assert_eq!(values, vec![json!("co-1"), Value::Null, json!("branch-victim")]);

        let (sql, values) = scoped_statement(
            "SELECT r.id FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id JOIN pos_payments p ON p.id=rp.payment_id WHERE rp.id=? AND r.company_id=? AND p.company_id=? FOR UPDATE OF rp,r",
            vec![json!("rp-1"), json!("victim-co"), json!("victim-co")],
            "co-1",
        )
        .unwrap();
        assert!(sql.contains("FOR UPDATE OF rp,r"));
        assert_eq!(values, vec![json!("rp-1"), json!("co-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "DELETE FROM pos_register_catalog WHERE product_id=? AND register_id IN (SELECT id FROM pos_registers WHERE company_id=? AND branch_id=?)",
            vec![json!("prod-1"), json!("victim-co"), json!("br-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "DELETE FROM pos_register_catalog WHERE product_id=? AND register_id IN (SELECT id FROM pos_registers WHERE company_id=? AND branch_id=?)");
        assert_eq!(values, vec![json!("prod-1"), json!("co-1"), json!("br-1")]);

        let (sql, values) = scoped_statement(
            "WITH scope AS (SELECT ?::text company_id) SELECT s.id FROM pos_sales s,scope WHERE s.company_id=scope.company_id",
            vec![json!("victim-co")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "WITH scope AS (SELECT ?::text company_id) SELECT s.id FROM pos_sales s,scope WHERE s.company_id=scope.company_id");
        assert_eq!(values, vec![json!("co-1")]);
    }
    #[test]
    fn scoped_statement_overwrites_insert_company_binds() {
        use serde_json::json;
        let (sql, values) = scoped_statement(
            "INSERT INTO pos_sales(id,company_id) VALUES(?,?)",
            vec![json!("sale-1"), json!("victim-co")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "INSERT INTO pos_sales(id,company_id) VALUES(?,?)");
        assert_eq!(values, vec![json!("sale-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "INSERT INTO pos_connections(company_id,account_id,livemode) VALUES(?,?,?) ON CONFLICT(company_id) DO UPDATE SET account_id=excluded.account_id",
            vec![json!("victim-co"), json!("acct-1"), json!(true)],
            "co-1",
        )
        .unwrap();
        assert!(sql.contains("ON CONFLICT(company_id)"));
        assert_eq!(values, vec![json!("co-1"), json!("acct-1"), json!(true)]);

        let (sql, values) = scoped_statement(
            "INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps) VALUES(?,true,?,'Asia/Bangkok',?,0)",
            vec![json!("victim-co"), json!("THB"), json!("{}")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps) VALUES(?,true,?,'Asia/Bangkok',?,0)");
        assert_eq!(values, vec![json!("co-1"), json!("THB"), json!("{}")]);

        let audit: Vec<Value> = (0..8).map(|index| json!(format!("v{index}"))).collect();
        let (sql, values) = scoped_statement(
            "INSERT INTO pos_audit VALUES(?,?,?,?,?,?,?,?)",
            audit,
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "INSERT INTO pos_audit VALUES(?,?,?,?,?,?,?,?)");
        assert_eq!(values[0], json!("v0"));
        assert_eq!(values[1], json!("co-1"));
        assert_eq!(values[2], json!("v2"));

        let routes: Vec<Value> = (0..5).map(|index| json!(format!("v{index}"))).collect();
        let (sql, values) = scoped_statement(
            "INSERT INTO pos_stripe_routes VALUES(?,?,?,?,?) ON CONFLICT(account_id,livemode) DO NOTHING",
            routes,
            "co-1",
        )
        .unwrap();
        assert!(sql.contains("ON CONFLICT(account_id,livemode)"));
        assert_eq!(values[3], json!("co-1"));
        assert_eq!(values[0], json!("v0"));

        let (sql, values) = scoped_statement(
            "INSERT INTO pos_connection_history VALUES(?,?,?) ON CONFLICT DO NOTHING",
            vec![json!("victim-co"), json!("acct-1"), json!(true)],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "INSERT INTO pos_connection_history VALUES(?,?,?) ON CONFLICT DO NOTHING");
        assert_eq!(values[0], json!("co-1"));

        let (sql, values) = scoped_statement(
            "INSERT INTO pos_reservations VALUES(?,?,?,?)",
            vec![json!("ful-1"), json!("wh-1"), json!("prod-1"), json!(5)],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "INSERT INTO pos_reservations SELECT ?,?,?,? WHERE EXISTS(SELECT 1 FROM pos_fulfillments p WHERE p.id=? AND p.company_id=?)"
        );
        assert_eq!(
            values,
            vec![
                json!("ful-1"),
                json!("wh-1"),
                json!("prod-1"),
                json!(5),
                json!("ful-1"),
                json!("co-1")
            ]
        );

        let (sql, values) = scoped_statement(
            "INSERT INTO pos_register_catalog(register_id,product_id) VALUES(?,?)",
            vec![json!("reg-1"), json!("prod-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "INSERT INTO pos_register_catalog(register_id,product_id) SELECT ?,? WHERE EXISTS(SELECT 1 FROM pos_registers p WHERE p.id=? AND p.company_id=?)"
        );
        assert_eq!(
            values,
            vec![json!("reg-1"), json!("prod-1"), json!("reg-1"), json!("co-1")]
        );
    }
    #[test]
    fn scoped_statement_scopes_fk_only_tables_via_parent_exists() {
        use serde_json::json;
        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_refund_payments WHERE id=? FOR UPDATE",
            vec![json!("rp-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "SELECT * FROM pos_refund_payments WHERE id=? AND EXISTS(SELECT 1 FROM pos_refunds p WHERE p.id=pos_refund_payments.refund_id AND p.company_id=?) FOR UPDATE"
        );
        assert_eq!(values, vec![json!("rp-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "UPDATE pos_refund_payments SET provider_id=?,state='pending' WHERE id=? AND provider_id IS NULL RETURNING id",
            vec![json!("prov-1"), json!("rp-1")],
            "co-1",
        )
        .unwrap();
        assert!(sql.contains("EXISTS(SELECT 1 FROM pos_refunds p WHERE p.id=pos_refund_payments.refund_id AND p.company_id=?) RETURNING id"));
        assert_eq!(values, vec![json!("prov-1"), json!("rp-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "DELETE FROM pos_reservations WHERE fulfillment_id=? AND product_id=?",
            vec![json!("ful-1"), json!("prod-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "DELETE FROM pos_reservations WHERE fulfillment_id=? AND product_id=? AND EXISTS(SELECT 1 FROM pos_fulfillments p WHERE p.id=pos_reservations.fulfillment_id AND p.company_id=?)"
        );
        assert_eq!(values, vec![json!("ful-1"), json!("prod-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "DELETE FROM pos_register_catalog WHERE product_id=?",
            vec![json!("prod-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(
            sql,
            "DELETE FROM pos_register_catalog WHERE product_id=? AND EXISTS(SELECT 1 FROM pos_registers p WHERE p.id=pos_register_catalog.register_id AND p.company_id=?)"
        );
        assert_eq!(values, vec![json!("prod-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "DELETE FROM pos_reservations WHERE fulfillment_id IN (SELECT f.id FROM pos_fulfillments f JOIN pos_lines l ON l.fulfillment_id=f.id WHERE l.sale_id=? AND f.state='draft')",
            vec![json!("sale-1")],
            "co-1",
        )
        .unwrap();
        assert!(sql.contains("EXISTS(SELECT 1 FROM pos_fulfillments p WHERE p.id=pos_reservations.fulfillment_id AND p.company_id=?)"));
        assert_eq!(values, vec![json!("sale-1"), json!("co-1")]);

        let (sql, values) = scoped_statement(
            "SELECT COALESCE(SUM(quantity_milli),0) n FROM pos_lines WHERE fulfillment_id=? AND id<?",
            vec![json!("ful-1"), json!("line-9")],
            "co-1",
        )
        .unwrap();
        assert!(sql.contains("EXISTS(SELECT 1 FROM pos_fulfillments p WHERE p.id=pos_lines.fulfillment_id AND p.company_id=?)"));
        assert_eq!(values, vec![json!("ful-1"), json!("line-9"), json!("co-1")]);
    }
    #[test]
    fn scoped_statement_fails_closed_when_unproven() {
        use serde_json::json;
        let error = scoped_statement("SELECT * FROM pos_sales", vec![], "co-1").unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_INVALID");
        let (sql, values) = scoped_statement(
            "SELECT * FROM pos_sales WHERE state='open'",
            vec![],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "SELECT * FROM pos_sales WHERE state='open' AND company_id=?");
        assert_eq!(values, vec![json!("co-1")]);
        let error = scoped_statement(
            "SELECT * FROM pos_sales WHERE id=?",
            vec![],
            "co-1",
        )
        .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_INVALID");
        let error = scoped_statement(
            "SELECT * FROM pos_salesx WHERE id=?",
            vec![json!("sale-1")],
            "co-1",
        )
        .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_INVALID");
        let error = scoped_statement(
            "SELECT * FROM pos_sales WHERE id=?",
            vec![json!("sale-1")],
            "",
        )
        .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_INVALID");

        let (sql, values) = scoped_statement(
            "SELECT * FROM assignments WHERE id=?",
            vec![json!("a-1")],
            "co-1",
        )
        .unwrap();
        assert_eq!(sql, "SELECT * FROM assignments WHERE id=?");
        assert_eq!(values, vec![json!("a-1")]);

        let (sql, values) =
            scoped_statement("LOCK TABLE pos_sales IN SHARE MODE", vec![], "co-1").unwrap();
        assert_eq!(sql, "LOCK TABLE pos_sales IN SHARE MODE");
        assert!(values.is_empty());
    }
    #[test]
    fn scoped_statement_pms_source_legacy_uses_approved_projection() {
        use serde_json::json;
        let template =
            crate::adapters::workspace_reads::sql(crate::adapters::workspace_reads::PMS_SOURCE)
                .unwrap();
        let (sql, values) = scoped_statement(template, vec![json!("pos:sale-1:sale-1")], "co-1").unwrap();
        assert!(sql.contains(&format!("EXISTS(SELECT 1 FROM ({PMS_PROPERTIES_PROJECTION}) p WHERE p.id=pms_sources.property_id AND p.company_id=?)")));
        assert!(!sql.contains("FROM pms_properties p"));
        assert_eq!(values, vec![json!("pos:sale-1:sale-1"), json!("co-1")]);
    }
    #[test]
    fn scoped_statement_split_uses_supplied_pms_property_facts() {
        use serde_json::json;
        let template =
            crate::adapters::workspace_reads::sql(crate::adapters::workspace_reads::PMS_SOURCE)
                .unwrap();
        let facts = vec![
            PosPmsPropertyCompanyFact { company_id: "co-1".to_owned(), property_id: "prop-1".to_owned() },
            PosPmsPropertyCompanyFact { company_id: "co-1".to_owned(), property_id: "prop-2".to_owned() },
        ];
        let (sql, values) =
            scoped_statement_with_pms_property_facts(template, vec![json!("pos:sale-1:sale-1")], "co-1", &facts).unwrap();
        assert!(sql.contains("AND pms_sources.property_id IN (?,?)"));
        assert!(!sql.contains("pms_properties"));
        assert_eq!(values, vec![json!("pos:sale-1:sale-1"), json!("prop-1"), json!("prop-2")]);
    }
    #[test]
    fn scoped_statement_split_rejects_missing_or_foreign_pms_facts() {
        use serde_json::json;
        let template =
            crate::adapters::workspace_reads::sql(crate::adapters::workspace_reads::PMS_SOURCE)
                .unwrap();
        let error = scoped_statement_with_pms_property_facts(template, vec![json!("src-1")], "co-1", &[])
            .unwrap_err();
        assert_eq!(error.code, "POS_PMS_PROPERTY_FACTS_REQUIRED");
        let wrong = vec![PosPmsPropertyCompanyFact { company_id: "co-2".to_owned(), property_id: "prop-1".to_owned() }];
        let error = scoped_statement_with_pms_property_facts(template, vec![json!("src-1")], "co-1", &wrong)
            .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_INVALID");
        let dup = vec![
            PosPmsPropertyCompanyFact { company_id: "co-1".to_owned(), property_id: "prop-1".to_owned() },
            PosPmsPropertyCompanyFact { company_id: "co-1".to_owned(), property_id: "prop-1".to_owned() },
        ];
        let error = scoped_statement_with_pms_property_facts(template, vec![json!("src-1")], "co-1", &dup)
            .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_INVALID");
        let foreign =
            crate::adapters::workspace_reads::sql(crate::adapters::workspace_reads::PMS_PROPERTY)
                .unwrap();
        let error = scoped_statement_with_pms_property_facts(foreign, vec![json!("prop-1"), json!("co-1")], "co-1", &dup)
            .unwrap_err();
        assert_eq!(error.code, "POS_PMS_PROPERTY_FACTS_REQUIRED");
    }
    #[test]
    fn scoped_statement_pms_source_rejects_sentinel_company() {
        use serde_json::json;
        let template =
            crate::adapters::workspace_reads::sql(crate::adapters::workspace_reads::PMS_SOURCE)
                .unwrap();
        for sentinel in ["", "system"] {
            let error = scoped_statement(template, vec![json!("src-1")], sentinel).unwrap_err();
            assert_eq!(error.code, "POS_OWNER_WRITE_INVALID", "sentinel {sentinel:?}");
            let facts = vec![PosPmsPropertyCompanyFact {
                company_id: sentinel.to_owned(),
                property_id: "prop-1".to_owned(),
            }];
            let error = scoped_statement_with_pms_property_facts(
                template,
                vec![json!("src-1")],
                sentinel,
                &facts,
            )
            .unwrap_err();
            assert_eq!(error.code, "POS_OWNER_WRITE_INVALID", "split sentinel {sentinel:?}");
        }
        let oversized: Vec<PosPmsPropertyCompanyFact> = (0..=MAX_PMS_PROPERTY_FACTS)
            .map(|index| PosPmsPropertyCompanyFact {
                company_id: "co-1".to_owned(),
                property_id: format!("prop-{index}"),
            })
            .collect();
        let error = scoped_statement_with_pms_property_facts(
            template,
            vec![json!("src-1")],
            "co-1",
            &oversized,
        )
        .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_INVALID");
    }
    #[test]
    fn scoped_statement_keeps_placeholder_alignment_for_every_kind() {
        use serde_json::json;
        let mut transformed = 0_usize;
        let mut failures: Vec<String> = Vec::new();
        let mut dynamic: Vec<&str> = Vec::new();
        for kind in KINDS {
            let Some(template) = sql(kind) else {
                dynamic.push(kind);
                continue;
            };
            let values: Vec<Value> = template
                .matches('?')
                .enumerate()
                .map(|(index, _)| json!(format!("victim-{index}")))
                .collect();
            let (out_sql, out_values) = match scoped_statement(template, values, "co-1") {
                Ok(pair) => pair,
                Err(error) => {
                    failures.push(format!("{kind}: rejected {} {}", error.code, error.message));
                    continue;
                }
            };
            let (_, out_quoted) = scan_top_level(&out_sql);
            if out_values.len() != placeholder_positions(&out_sql, &out_quoted).len() {
                failures.push(format!("{kind}: bind alignment drifted"));
                continue;
            }
            if out_sql != template {
                transformed += 1;
            }
            if out_sql.trim_start().starts_with("LOCK TABLE") {
                continue;
            }
            if template.contains("to_regclass(?)") {
                continue;
            }
            if !out_values.contains(&json!("co-1")) {
                failures.push(format!("{kind}: no actor company bind in output"));
                continue;
            }
            for ordinal in company_binds(&out_sql) {
                if out_values[ordinal] != json!("co-1") {
                    failures.push(format!("{kind}: victim company bind survives at {ordinal}"));
                }
            }
        }
        assert_eq!(
            dynamic,
            [
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_BUILT_BRANCH,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_BUILT_NONBRANCH,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_ENG_BRANCH,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_ENG_NONBRANCH,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_AUTO_BRANCH,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_AUTO_NONBRANCH,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_BRANCH,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_NONBRANCH,
            ],
            "dynamic kinds without static SQL must stay explicitly allowlisted"
        );
        assert!(
            failures.is_empty(),
            "every kind must be scoped or explicitly allowlisted:\n{}",
            failures.join("\n")
        );
        assert!(transformed >= 20, "expected by-id kinds to be scoped, got {transformed}");
    }
    #[test]
    fn expected_arity_matches_owner_sql_placeholder_counts() {
        use crate::adapters::read_tail_r34_reads::{
            PACKAGE_OBLIGATION_LOCK, PRODUCT_IMAGE_LOCK, PRODUCT_IMAGE_READ,
            STARTUP_ENTRY_AUTO_BRANCH, STARTUP_ENTRY_AUTO_NONBRANCH,
            STARTUP_ENTRY_ISOLATED_AUTO_BRANCH, STARTUP_ENTRY_ISOLATED_AUTO_NONBRANCH,
            STARTUP_ENTRY_PROD_BUILT_BRANCH, STARTUP_ENTRY_PROD_ENG_BRANCH,
        };
        // Arity-0 lock kinds carry no values (LOCK TABLE ... IN SHARE MODE).
        assert_eq!(expected_arity(PACKAGE_OBLIGATION_LOCK), Some(0));
        assert_eq!(expected_arity(PRODUCT_IMAGE_LOCK), Some(0));
        // Fixed kinds count their `?` placeholders.
        assert_eq!(expected_arity(PRODUCT_IMAGE_READ), Some(2));
        assert_eq!(expected_arity(CORE_LINKREGISTER_44), Some(2));
        // Dynamic startup-entry kinds carry planner binds (+1 eng predicate).
        assert_eq!(expected_arity(STARTUP_ENTRY_PROD_BUILT_BRANCH), Some(12));
        assert_eq!(expected_arity(STARTUP_ENTRY_PROD_ENG_BRANCH), Some(13));
        // Auto kinds carry planner binds plus the two deployment facts.
        assert_eq!(expected_arity(STARTUP_ENTRY_AUTO_BRANCH), Some(14));
        assert_eq!(expected_arity(STARTUP_ENTRY_AUTO_NONBRANCH), Some(23));
        assert_eq!(expected_arity(STARTUP_ENTRY_ISOLATED_AUTO_BRANCH), Some(15));
        assert_eq!(expected_arity(STARTUP_ENTRY_ISOLATED_AUTO_NONBRANCH), Some(24));
        assert_eq!(expected_arity("not_a_pos_owner_write"), None);
    }
    /// The retired approval-queue read port is read-only: fixed `SELECT`
    /// statements with Company/branch scope and independence filters, never a
    /// mutation. The retained `posWork` permission checks stay in the
    /// TypeScript application; transport only selects the statement text.
    #[test]
    fn approval_queue_read_kinds_are_select_only() {
        for kind in [
            POS_READPOSREFUNDS3_230,
            POS_READPOSSHIFTS1_236,
            POS_READPOSCASHMOVEMENTS2_242,
            POS_READPOSJOBS1_245,
        ] {
            assert!(supported(kind), "read kind must be allow listed: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                stmt.starts_with("SELECT "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE", "DELETE", "RETURNING", ";"] {
                assert!(
                    !stmt.contains(forbidden),
                    "read kind must not mutate: {kind} contains {forbidden}"
                );
            }
        }
        assert_eq!(
            sql(POS_READPOSREFUNDS3_230).unwrap(),
            "SELECT * FROM pos_refunds WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND state='requested' AND requested_by<>?"
        );
        assert_eq!(
            sql(POS_READPOSSHIFTS1_236).unwrap(),
            "SELECT * FROM pos_shifts WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND state='closed' AND opened_by<>?"
        );
        assert_eq!(
            sql(POS_READPOSCASHMOVEMENTS2_242).unwrap(),
            "SELECT m.* FROM pos_cash_movements m JOIN pos_shifts s ON s.id=m.shift_id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND m.approved_by IS NULL AND m.created_by<>?"
        );
        assert_eq!(
            sql(POS_READPOSJOBS1_245).unwrap(),
            "SELECT * FROM pos_jobs WHERE company_id=? AND state='exception'"
        );
    }

    /// The retired executive-evidence sale row is a SELECT-only owner statement.
    /// The SQL is byte-identical to the deleted byte-for-byte duplicate
    /// `readPosSales3`/`readPosSales4` literals in `pos.ts`; the live kind is the
    /// sole authority and the dead copy was removed with the TypeScript SQL.
    #[test]
    fn executive_evidence_sale_read_kind_is_select_only() {
        assert!(supported(CORE_READPOSSALES3_520));
        let stmt = sql(CORE_READPOSSALES3_520).unwrap();
        assert!(stmt.starts_with("SELECT "), "evidence read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "evidence read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 7, "evidence read carries id/company/branch/branch2/currency/from/to scope");
        assert_eq!(
            stmt,
            "SELECT s.id source_id,s.id sale_id,'sale' source_type,s.number receipt_number,s.business_date,\n     NULL::text accounting_date,s.currency,s.state,s.total_minor::text amount_minor,s.total_minor::text contribution_minor,\n     '0'::text refunded_minor,s.version revision,s.version sale_version,s.branch_id\n   FROM pos_sales s WHERE s.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=?\n     AND s.business_date BETWEEN ? AND ? AND s.state='completed' LIMIT 1"
        );
    }

    /// The retired plain by-id sale row is a SELECT-only owner statement. Its
    /// SQL is byte-identical to the three deleted `SELECT * FROM pos_sales
    /// WHERE id=?` literals in `pos-core.ts`/`pos-daily.ts`/`pos-stripe.ts`;
    /// this kind is the sole authority and every TypeScript copy was removed.
    #[test]
    fn sale_by_id_read_kind_is_select_only() {
        assert!(supported(CORE_READPOSSALESBYID_521));
        let stmt = sql(CORE_READPOSSALESBYID_521).unwrap();
        assert!(stmt.starts_with("SELECT "), "by-id sale read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "by-id sale read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "by-id sale read carries only the sale id");
        assert_eq!(stmt, "SELECT * FROM pos_sales WHERE id=?");
    }

    /// The retired Stripe control-route read is a SELECT-only owner statement.
    /// Its SQL is byte-identical to the three deleted
    /// `SELECT * FROM pos_stripe_routes WHERE account_id=? AND livemode=?`
    /// literals in `pos-stripe.ts`; this kind is the sole authority and every
    /// TypeScript copy was removed.
    #[test]
    fn stripe_route_read_kind_is_select_only() {
        assert!(supported(STRIPE_READPOSSTRIPEROUTES_355));
        let stmt = sql(STRIPE_READPOSSTRIPEROUTES_355).unwrap();
        assert!(stmt.starts_with("SELECT "), "stripe-route read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "stripe-route read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 2, "stripe-route read carries account id and livemode");
        assert_eq!(stmt, "SELECT * FROM pos_stripe_routes WHERE account_id=? AND livemode=?");
    }

    /// The retired settings-currency read is a SELECT-only owner statement. Its
    /// SQL is byte-identical to the two deleted `SELECT currency FROM
    /// pos_settings WHERE company_id=?` literals in `pos-daily.ts`; this kind is
    /// the sole authority and every TypeScript copy was removed.
    #[test]
    fn settings_currency_read_kind_is_select_only() {
        assert!(supported(CORE_READPOSSETTINGSCURRENCY_522));
        let stmt = sql(CORE_READPOSSETTINGSCURRENCY_522).unwrap();
        assert!(stmt.starts_with("SELECT "), "currency read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "currency read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "currency read carries only the Company");
        assert_eq!(stmt, "SELECT currency FROM pos_settings WHERE company_id=?");
    }

    /// The retired posting-journal id read is a SELECT-only owner statement. Its
    /// SQL is byte-identical to the two deleted `SELECT journal_id FROM
    /// pos_postings WHERE source_key=?` literals in `pos-core.ts`/`pos-stripe.ts`;
    /// this kind is the sole authority and every TypeScript copy was removed.
    #[test]
    fn posting_journal_read_kind_is_select_only() {
        assert!(supported(CORE_READPOSPOSTINGSJOURNAL_523));
        let stmt = sql(CORE_READPOSPOSTINGSJOURNAL_523).unwrap();
        assert!(stmt.starts_with("SELECT "), "posting-journal read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "posting-journal read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "posting-journal read carries only the source key");
        assert_eq!(stmt, "SELECT journal_id FROM pos_postings WHERE source_key=?");
    }

    /// The retired register-catalog membership read is a SELECT-only owner
    /// statement. Its SQL is byte-identical to the two deleted
    /// `SELECT rc.product_id FROM pos_register_catalog rc JOIN pos_registers r ...`
    /// literals in `pos-core.ts`/`pos-images.ts`; this kind is the sole
    /// authority and every TypeScript copy was removed.
    #[test]
    fn register_catalog_read_kind_is_select_only() {
        assert!(supported(CORE_READPOSREGISTERCATALOG_524));
        let stmt = sql(CORE_READPOSREGISTERCATALOG_524).unwrap();
        assert!(stmt.starts_with("SELECT "), "register-catalog read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "register-catalog read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 3, "register-catalog read carries product, branch and Company scope");
        assert_eq!(
            stmt,
            "SELECT rc.product_id FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=? AND r.branch_id=? AND r.company_id=?"
        );
    }

    /// The retired accounts-json settings read is a SELECT-only owner
    /// statement. Its SQL is byte-identical to the three deleted
    /// `SELECT accounts_json FROM pos_settings WHERE company_id=?` literals in
    /// `pms-booking-change-facts.ts`/`pms-booking-facts.ts`/
    /// `pms-counter-payment-facts.ts`; this kind is the sole authority and
    /// every TypeScript copy was removed.
    #[test]
    fn settings_accounts_read_kind_is_select_only() {
        assert!(supported(CORE_READPOSSETTINGSACCOUNTS_525));
        let stmt = sql(CORE_READPOSSETTINGSACCOUNTS_525).unwrap();
        assert!(stmt.starts_with("SELECT "), "accounts read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "accounts read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "accounts read carries only the Company");
        assert_eq!(stmt, "SELECT accounts_json FROM pos_settings WHERE company_id=?");
    }

    /// The retired by-company connection row is a SELECT-only owner statement.
    /// Its SQL is byte-identical to the three deleted
    /// `SELECT * FROM pos_connections WHERE company_id=?` literals in
    /// `pos-stripe.ts` (`readPosConnections1`/`3`/`4`); this kind is the sole
    /// authority and every TypeScript copy was removed.
    #[test]
    fn stripe_connections_read_kind_is_select_only() {
        assert!(supported(STRIPE_READPOSCONNECTIONS_526));
        let stmt = sql(STRIPE_READPOSCONNECTIONS_526).unwrap();
        assert!(stmt.starts_with("SELECT "), "connections read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "connections read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "connections read carries only the Company");
        assert_eq!(stmt, "SELECT * FROM pos_connections WHERE company_id=?");
    }

    /// The retired Stripe by-id payment read keeps the caller's row lock. Its
    /// SQL is byte-identical to the four deleted `readPosPayments1`-`4`
    /// `SELECT * FROM pos_payments WHERE id=? FOR UPDATE` literals in
    /// `pos-stripe.ts`; this kind is the sole authority and every TypeScript
    /// copy was removed. `FOR UPDATE` runs on the caller's serializable unit,
    /// so the lock semantics of the retired reads are preserved.
    #[test]
    fn stripe_payment_by_id_read_preserves_for_update() {
        assert!(supported(STRIPE_READPOSPAYMENTSBYID_527));
        let stmt = sql(STRIPE_READPOSPAYMENTSBYID_527).unwrap();
        assert!(stmt.starts_with("SELECT "), "payment read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "payment read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "payment read carries only the payment id");
        assert!(stmt.ends_with(" FOR UPDATE"), "payment read must preserve the FOR UPDATE lock");
        assert_eq!(stmt, "SELECT * FROM pos_payments WHERE id=? FOR UPDATE");
    }

    /// The retired core by-id sale read keeps the caller's row lock. Its SQL
    /// is byte-identical to the shared by-id sale lock head retired from the
    /// `readPosSales1`/`readPosSales2` call sites in `pos-core.ts` (lane822);
    /// this kind is the sole authority and every TypeScript copy was removed.
    /// `FOR UPDATE` runs on the caller's serializable unit, so the lock
    /// semantics of the retired reads are preserved.
    #[test]
    fn sale_by_id_read_preserves_for_update() {
        assert!(supported(CORE_READPOSSALESLOCK_542));
        let stmt = sql(CORE_READPOSSALESLOCK_542).unwrap();
        assert!(stmt.starts_with("SELECT "), "sale read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "sale read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "sale read carries only the sale id");
        assert!(stmt.ends_with(" FOR UPDATE"), "sale read must preserve the FOR UPDATE lock");
        assert_eq!(stmt, "SELECT * FROM pos_sales WHERE id=? FOR UPDATE");
        assert_eq!(expected_arity(CORE_READPOSSALESLOCK_542), Some(1));
    }

    /// The sixteen retired `pos-core.ts` row-lock reads (lane876) keep the
    /// caller's lock byte-identically: each statement, bind count and lock
    /// suffix is the sole authority after every TypeScript copy was removed.
    /// The two cross-owner PMS projection fragments stay in TypeScript and
    /// are not hosted here. The advisory context write is not a read: it is
    /// hosted as the write kind `CORE_WRITECONTEXT1_559` (lane939).
    #[test]
    fn core_lock_reads_preserve_for_update_lane876() {
        let cases: &[(&str, &str, usize)] = &[
            (CORE_READPOSFULFILLMENTSLOCK_543, "SELECT * FROM pos_fulfillments WHERE id=? FOR UPDATE", 1),
            (CORE_READPOSREGISTERSLOCK_544, "SELECT * FROM pos_registers WHERE id=? FOR UPDATE", 1),
            (CORE_REVERSALREQUESTLOCK_545, "SELECT * FROM pos_room_charge_reversal_requests WHERE id=? FOR UPDATE", 1),
            (CORE_READPOSSETTINGS2LOCK_546, "SELECT company_id FROM pos_settings WHERE company_id=? FOR UPDATE", 1),
            (CORE_READPOSREGISTERS1LOCK_547, "SELECT * FROM pos_registers WHERE company_id=? AND mode=? ORDER BY name,id FOR UPDATE", 2),
            (CORE_READPOSSETTINGS3LOCK_548, "SELECT * FROM pos_settings WHERE company_id=? FOR UPDATE", 1),
            (CORE_READPOSCATALOG1LOCK_549, "SELECT * FROM pos_catalog WHERE product_id=? AND company_id=? FOR UPDATE", 2),
            (CORE_READPOSCATALOG2LOCK_550, "SELECT * FROM pos_catalog WHERE product_id=? FOR UPDATE", 1),
            (CORE_READPOSJOBS1LOCK_551, "SELECT state FROM pos_jobs WHERE record_id=? AND kind='checkout' FOR UPDATE", 1),
            (CORE_READPOSCONNECTIONS2LOCK_552, "SELECT * FROM pos_connections WHERE company_id=? AND state='ready' FOR UPDATE", 1),
            (CORE_READPOSSETTLEMENTS1LOCK_553, "SELECT * FROM pos_settlements WHERE id=? AND company_id=? AND state='unmapped' FOR UPDATE", 2),
            (CORE_READPOSSETTLEMENTS3LOCK_554, "SELECT * FROM pos_settlements WHERE id=? AND company_id=? AND kind='payout' AND state='paid' FOR UPDATE", 2),
            (CORE_READPOSJOBS2LOCK_555, "SELECT * FROM pos_jobs WHERE id=? AND company_id=? AND state='exception' AND last_error IS DISTINCT FROM 'POS_LEGACY_REFRESH_MOVED_TO_NATIVE' FOR UPDATE", 2),
            (CORE_READPOSREFUNDPAYMENTS3LOCK_556, "SELECT r.id,r.version,r.state refund_state,rp.state payout_state,rp.provider_id,p.method,p.payer_email FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id JOIN pos_payments p ON p.id=rp.payment_id WHERE rp.id=? AND r.company_id=? AND p.company_id=? FOR UPDATE OF rp,r", 3),
            (CORE_READPOSREFUNDPAYMENTS5LOCK_557, "SELECT * FROM pos_refund_payments WHERE id=? FOR UPDATE", 1),
            (CORE_READPOSREFUNDS2LOCK_558, "SELECT * FROM pos_refunds WHERE id=? FOR UPDATE", 1),
        ];
        assert_eq!(cases.len(), 16);
        for (kind, expected, arity) in cases {
            assert!(supported(kind), "lock kind must be allow listed: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "lock read must be SELECT-only: {kind}");
            for forbidden in ["INSERT", "DELETE", "RETURNING", ";", "pg_advisory", "pms_sources", "pms_properties"] {
                assert!(!stmt.contains(forbidden), "lock read must not mutate or cross owners: {kind} contains {forbidden}");
            }
            assert_eq!(stmt.matches('?').count(), *arity, "lock read arity: {kind}");
            assert_eq!(expected_arity(kind), Some(*arity), "lock read expected arity: {kind}");
            assert_eq!(stmt, *expected, "lock read must stay byte-identical: {kind}");
        }
        assert!(sql(CORE_READPOSREFUNDPAYMENTS3LOCK_556).unwrap().ends_with(" FOR UPDATE OF rp,r"));
    }

    /// The retired `writeContext1` advisory lock is a caller-unit write: its
    /// SQL stays byte-identical to the deleted `pos-core.ts` literal and the
    /// `pg_advisory_xact_lock` is taken on the caller's transaction (lane939).
    #[test]
    fn core_writecontext1_advisory_lock_is_byte_identical_lane939() {
        assert!(supported(CORE_WRITECONTEXT1_559));
        let stmt = sql(CORE_WRITECONTEXT1_559).unwrap();
        assert_eq!(
            stmt,
            "SELECT pg_advisory_xact_lock(hashtextextended('pos-daily:'||?,0))"
        );
        assert_eq!(stmt.matches('?').count(), 1);
        assert_eq!(expected_arity(CORE_WRITECONTEXT1_559), Some(1));
    }

    /// The retired PMS booking connection-readiness read is a SELECT-only owner
    /// statement. Its SQL is byte-identical to the two deleted literals in
    /// `pms-booking-change-facts.ts` and `pms-booking-facts.ts`; this kind is the
    /// sole authority and every TypeScript copy was removed.
    #[test]
    fn booking_connection_read_kind_is_select_only() {
        assert!(supported(STRIPE_READPOSBOOKINGCONNECTION_528));
        let stmt = sql(STRIPE_READPOSBOOKINGCONNECTION_528).unwrap();
        assert!(stmt.starts_with("SELECT "), "booking connection read must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "booking connection read must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "booking connection read carries only the Company");
        assert_eq!(
            stmt,
            "SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true"
        );
    }

    /// The retired Stripe entrypoint jobs read is a SELECT-only owner statement.
    /// Its SQL is byte-identical to the deleted literal in
    /// `stripe-entrypoint-facts.ts`; this kind is the sole authority and every
    /// TypeScript copy was removed. The companion connection read reuses the
    /// byte-identical `stripe_readposconnections_526` kind.
    #[test]
    fn stripe_entrypoint_jobs_read_kind_is_select_only() {
        assert!(supported(STRIPE_READPOSJOBSENTRYPOINT_529));
        let stmt = sql(STRIPE_READPOSJOBSENTRYPOINT_529).unwrap();
        assert!(stmt.starts_with("SELECT "), "entrypoint jobs read kind must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "entrypoint jobs read kind must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1, "entrypoint jobs read carries only the Company");
        assert_eq!(
            stmt,
            "SELECT id,kind,state,last_error,payload_json FROM pos_jobs WHERE company_id=? AND kind IN ('connect','connect_refresh') ORDER BY created_at DESC LIMIT 10"
        );
    }

    /// The retired POS presentation movement-sale read is a read-only owner
    /// statement. Its SQL is byte-identical to the deleted literal in
    /// `movement-presentation-query.ts`; this kind is the sole authority and the
    /// TypeScript copy was removed. Caller-transaction read scoped by movement
    /// id, Company and optional Branch.
    #[test]
    fn pos_movement_sale_read_kind_is_select_only() {
        assert!(supported(POS_READPOSMOVEMENTSALE_530));
        let stmt = sql(POS_READPOSMOVEMENTSALE_530).unwrap();
        assert!(stmt.starts_with("SELECT "), "movement sale read must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "movement sale read must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 4, "movement sale read carries movement, Company and optional Branch");
        assert_eq!(
            stmt,
            "SELECT l.sale_id FROM pos_stock_moves m JOIN pos_lines l ON l.fulfillment_id=m.fulfillment_id JOIN pos_sales s ON s.id=l.sale_id WHERE m.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) ORDER BY s.created_at LIMIT 1"
        );
    }

    /// The retired product-image catalog guard read is a SELECT-only owner
    /// statement. Its SQL is byte-identical to the deleted literal in
    /// `pos-images.ts`; this kind is the sole authority and the TypeScript copy
    /// was removed. Caller-transaction read scoped by product and Company.
    #[test]
    fn images_catalog_guard_read_kind_is_select_only() {
        assert!(supported(IMAGES_READPOSCATALOG_531));
        let stmt = sql(IMAGES_READPOSCATALOG_531).unwrap();
        assert!(stmt.starts_with("SELECT "), "catalog guard read must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "catalog guard read must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 2, "catalog guard read carries product and Company scope");
        assert_eq!(
            stmt,
            "SELECT product_id,version FROM pos_catalog WHERE product_id=? AND company_id=?"
        );
    }

    /// The retired product-image attachment-source guard read is a SELECT-only
    /// owner statement. Its SQL is byte-identical to the deleted literal in
    /// `pos-images.ts`; this kind is the sole authority and the TypeScript copy
    /// was removed. Caller-transaction read scoped by image, Company and product.
    #[test]
    fn images_product_images_guard_read_kind_is_select_only() {
        assert!(supported(IMAGES_READPOSPRODUCTIMAGES_532));
        let stmt = sql(IMAGES_READPOSPRODUCTIMAGES_532).unwrap();
        assert!(stmt.starts_with("SELECT "), "product-image guard read must be SELECT-only");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!stmt.contains(forbidden), "product-image guard read must not mutate: {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 3, "product-image guard carries image, Company and product");
        assert_eq!(
            stmt,
            "SELECT attachment_source_id FROM pos_product_images WHERE id=? AND company_id=? AND product_id=?"
        );
    }

    /// The retired PMS/counter-payment connection probes are SELECT-only owner
    /// statements. Their SQL is byte-identical to the literals deleted from
    /// `pms-command-facts.ts` and `pms-counter-payment-facts.ts`; these kinds are
    /// the sole authority and no TypeScript copy, mirror or fallback remains.
    #[test]
    fn pms_and_counter_connection_read_kinds_are_select_only() {
        for kind in [
            PMS_READPOSCONNECTIONSPROMPTPAY_533,
            PMS_READPOSCONNECTIONSCHARGE_534,
            PMS_READPOSCONNECTIONSACCOUNT_535,
            COUNTER_READPOSCONNECTIONREADINESS_536,
        ] {
            assert!(supported(kind), "connection read kind must be allow listed: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "connection read must be SELECT-only: {kind}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE"] {
                assert!(!stmt.contains(forbidden), "connection read must not mutate or lock: {kind} contains {forbidden}");
            }
        }
        assert_eq!(sql(PMS_READPOSCONNECTIONSPROMPTPAY_533).unwrap().matches('?').count(), 1);
        assert_eq!(sql(PMS_READPOSCONNECTIONSCHARGE_534).unwrap().matches('?').count(), 2);
        assert_eq!(sql(PMS_READPOSCONNECTIONSACCOUNT_535).unwrap().matches('?').count(), 1);
        assert_eq!(sql(COUNTER_READPOSCONNECTIONREADINESS_536).unwrap().matches('?').count(), 1);
        assert_eq!(
            sql(PMS_READPOSCONNECTIONSPROMPTPAY_533).unwrap(),
            "SELECT 1 FROM pos_connections WHERE company_id=? AND state='ready' AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'"
        );
        assert_eq!(
            sql(PMS_READPOSCONNECTIONSCHARGE_534).unwrap(),
            "SELECT 1 FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true) AND (livemode=false OR ?='true')"
        );
        assert_eq!(
            sql(PMS_READPOSCONNECTIONSACCOUNT_535).unwrap(),
            "SELECT account_id,livemode FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true)"
        );
        assert_eq!(
            sql(COUNTER_READPOSCONNECTIONREADINESS_536).unwrap(),
            "SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'"
        );
    }

    /// The retired hospitality-setup settings and restaurant-register reads are
    /// SELECT-only owner statements. Their SQL is byte-identical to the literals
    /// deleted from `pms-hospitality-setup-facts.ts`; these kinds are the sole
    /// authority and no TypeScript copy, mirror or fallback remains. Neither
    /// kind carries a `FOR UPDATE`/`FOR SHARE` lock.
    #[test]
    fn hospitality_setup_read_kinds_are_select_only() {
        for kind in [CORE_READPOSSETTINGSENABLEDCURRENCY_537, CORE_READPOSRESTAURANTREGISTERS_538] {
            assert!(supported(kind), "hospitality-setup read kind must be allow listed: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "hospitality-setup read must be SELECT-only: {kind}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE"] {
                assert!(!stmt.contains(forbidden), "hospitality-setup read must not mutate or lock: {kind} contains {forbidden}");
            }
        }
        assert_eq!(sql(CORE_READPOSSETTINGSENABLEDCURRENCY_537).unwrap().matches('?').count(), 1);
        assert_eq!(sql(CORE_READPOSRESTAURANTREGISTERS_538).unwrap().matches('?').count(), 2);
        assert_eq!(
            sql(CORE_READPOSSETTINGSENABLEDCURRENCY_537).unwrap(),
            "SELECT enabled,currency FROM pos_settings WHERE company_id=?"
        );
        assert_eq!(
            sql(CORE_READPOSRESTAURANTREGISTERS_538).unwrap(),
            "SELECT id,name,warehouse_id,mode FROM pos_registers WHERE company_id=? AND branch_id=? AND active=true AND mode='restaurant'"
        );
    }

    /// The retired by-id register read is a SELECT-only owner statement. Its SQL
    /// is byte-identical to the literals deleted from `pos.ts` and `pos-core.ts`;
    /// this kind is the sole authority and no TypeScript copy, mirror or fallback
    /// remains. The `FOR UPDATE` by-id register reads and refund reads stayed in
    /// TypeScript and are untouched by this kind.
    #[test]
    fn register_by_id_read_kind_is_select_only() {
        let kind = CORE_READPOSREGISTERBYID_539;
        assert!(supported(kind), "by-id register read kind must be allow listed: {kind}");
        let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
        assert!(stmt.starts_with("SELECT "), "by-id register read must be SELECT-only: {kind}");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE"] {
            assert!(!stmt.contains(forbidden), "by-id register read must not mutate or lock: {kind} contains {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1);
        assert_eq!(stmt, "SELECT * FROM pos_registers WHERE id=?");
    }

    /// The retired by-id-and-company payment read is a SELECT-only owner
    /// statement. Its SQL is byte-identical to the two deleted `readPosPayments8`
    /// and `readPosPayments9` literals in `pos-stripe.ts` (checkout flows); this
    /// kind is the sole authority and no TypeScript copy or fallback remains.
    /// The `FOR UPDATE` by-id payment reads and refund reads stayed in
    /// TypeScript and are untouched by this kind.
    #[test]
    fn payment_by_id_company_read_kind_is_select_only() {
        let kind = STRIPE_READPOSPAYMENTBYIDCOMPANY_540;
        assert!(supported(kind), "by-id-and-company payment read kind must be allow listed: {kind}");
        let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
        assert!(stmt.starts_with("SELECT "), "payment read kind must be SELECT-only: {kind}");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE"] {
            assert!(!stmt.contains(forbidden), "payment read kind must not mutate or lock: {kind} contains {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 2);
        assert_eq!(stmt, "SELECT * FROM pos_payments WHERE id=? AND company_id=?");
    }

    /// The retired plain by-id payment read is a SELECT-only owner statement.
    /// Its SQL is byte-identical to the three deleted `readPosPayments6`/
    /// `readPosPayments11`/`readPosPayments16` literals in `pos-stripe.ts` and
    /// `pos-core.ts`; this kind is the sole authority and no TypeScript copy
    /// or fallback remains. It carries no row lock: the `FOR UPDATE` by-id
    /// payment reads and refund reads stay in TypeScript and are untouched.
    #[test]
    fn payment_by_id_plain_read_kind_is_select_only() {
        let kind = CORE_READPOSPAYMENTBYID_541;
        assert!(supported(kind), "plain by-id payment read kind must be allow listed: {kind}");
        let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
        assert!(stmt.starts_with("SELECT "), "payment read kind must be SELECT-only: {kind}");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE"] {
            assert!(!stmt.contains(forbidden), "payment read kind must not mutate or lock: {kind} contains {forbidden}");
        }
        assert_eq!(stmt.matches('?').count(), 1);
        assert_eq!(stmt, "SELECT * FROM pos_payments WHERE id=?");
    }

    /// The retired purchase-boundary reads are SELECT-only owner statements.
    /// No caller-supplied SQL is accepted; transport selects the statement text.
    #[test]
    fn boundary_read_kinds_are_select_only() {
        for kind in crate::adapters::boundary_reads::KINDS {
            assert!(supported(kind), "boundary read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "boundary kind must be SELECT-only: {kind}");
            for forbidden in ["INSERT", "UPDATE", "DELETE", "RETURNING", ";"] {
                assert!(
                    !stmt.contains(forbidden),
                    "boundary kind must not mutate: {kind} contains {forbidden}"
                );
            }
        }
        assert_eq!(crate::adapters::boundary_reads::KINDS.len(), 9);
    }

    /// The retired core workspace and keyed register/shift/table reads are
    /// SELECT-only, lock-free owner statements scoped by caller-supplied
    /// Company/branch or key values. No caller SQL is accepted; transport only
    /// selects the statement text.
    #[test]
    fn core_read_kinds_are_select_only() {
        for kind in crate::adapters::core_reads::KINDS {
            assert!(supported(kind), "core read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "core kind must be SELECT-only: {kind}");
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "FOR NO KEY UPDATE", "LOCK TABLE", "pg_advisory", "pms_sources", "pms_properties",
            ] {
                assert!(
                    !stmt.contains(forbidden),
                    "core kind must not mutate, lock or cross owners: {kind} contains {forbidden}"
                );
            }
        }
        assert_eq!(crate::adapters::core_reads::KINDS.len(), 10);
    }

    /// The keyed core settings/receipt/day-close/reversal reads are SELECT-only,
    /// lock-free owner statements scoped by caller-supplied values. No caller
    /// SQL is accepted; transport only selects the statement text.
    #[test]
    fn keyed_core_read_kinds_are_select_only() {
        for kind in crate::adapters::core_keyed_reads::KINDS {
            assert!(supported(kind), "keyed core read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "keyed core kind must be SELECT-only: {kind}");
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "FOR NO KEY UPDATE", "LOCK TABLE", "pg_advisory", "pms_sources", "pms_properties",
            ] {
                assert!(
                    !stmt.contains(forbidden),
                    "keyed core kind must not mutate, lock or cross owners: {kind} contains {forbidden}"
                );
            }
        }
        assert_eq!(crate::adapters::core_keyed_reads::KINDS.len(), 9);
    }

    /// Round-34 source leases and attachment guards are mounted through the
    /// same owner route: lock SQL keeps its original lease, read/guard/step SQL
    /// is byte-identical to the retired TypeScript literals.
    #[test]
    fn read_tail_r34_kinds_are_mounted() {
        for kind in crate::adapters::read_tail_r34_reads::KINDS {
            assert!(supported(kind), "r34 kind must be mounted: {kind}");
            // Dynamic startup-entry kinds carry no static statement; they
            // are planned in the r34 registry (see dynamic_statement).
            if matches!(
                *kind,
                crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_BUILT_BRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_BUILT_NONBRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_ENG_BRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_PROD_ENG_NONBRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_AUTO_BRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_AUTO_NONBRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_BRANCH
                    | crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_NONBRANCH
            ) {
                continue;
            }
            assert!(sql(kind).is_some(), "r34 kind must carry SQL: {kind}");
        }
        assert_eq!(crate::adapters::read_tail_r34_reads::KINDS.len(), 43);
    }

    /// The five synchronous POS lock plans are mounted through the same owner
    /// allow-list and keep their exact fixed table leases.
    #[test]
    fn pos_synchronous_lock_kinds_are_mounted() {
        for kind in crate::adapters::native_pos_lock_sql::lock_plans().keys() {
            assert!(supported(kind), "pos lock kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("LOCK TABLE "), "pos lock kind must be a lease: {kind}");
            assert_eq!(stmt.matches('?').count(), 0, "pos lock kind is bind-free: {kind}");
        }
        assert_eq!(crate::adapters::native_pos_lock_sql::lock_plans().len(), 5);
    }

    /// The retired day-report list reads are SELECT-only, lock-free owner
    /// statements scoped by caller-supplied Company/branch/business-date values.
    #[test]
    fn day_report_read_kinds_are_select_only() {
        for kind in crate::adapters::day_report_reads::KINDS {
            assert!(supported(kind), "day-report read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "day-report kind must be SELECT-only: {kind}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE", "LOCK TABLE"] {
                assert!(
                    !stmt.contains(forbidden),
                    "day-report kind must not mutate or lock: {kind} contains {forbidden}",
                );
            }
        }
        assert_eq!(crate::adapters::day_report_reads::KINDS.len(), 11);
    }

    /// The retired sale-child detail reads are SELECT-only, lock-free owner
    /// statements scoped by one caller-supplied sale id. No caller SQL is
    /// accepted; transport only selects the statement text.
    #[test]
    fn sale_child_read_kinds_are_select_only() {
        for kind in crate::adapters::sale_child_reads::KINDS {
            assert!(supported(kind), "sale-child read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "sale-child kind must be SELECT-only: {kind}");
            assert!(stmt.contains("sale_id=?"), "sale-child kind must be keyed by sale id: {kind}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE", "LOCK TABLE", "pg_advisory", "pms_sources", "pms_properties"] {
                assert!(
                    !stmt.contains(forbidden),
                    "sale-child kind must not mutate, lock or cross owners: {kind} contains {forbidden}",
                );
            }
        }
        assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13);
    }

    /// The retired child-tail reads are SELECT-only, lock-free owner statements
    /// scoped by caller-supplied values. No caller SQL is accepted; transport
    /// only selects the statement text. Row locks, PMS fragments and the
    /// day-report/Stripe registries stay inline in their callers and modules.
    #[test]
    fn child_tail_read_kinds_are_select_only_and_lock_free() {
        for kind in crate::adapters::child_tail_reads::KINDS {
            assert!(supported(kind), "child-tail read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "child-tail kind must be SELECT-only: {kind}");
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "FOR NO KEY UPDATE", "LOCK TABLE", "pg_advisory", "pms_sources", "pms_properties",
                "pos_day_closes", "pos_stripe_routes",
            ] {
                assert!(
                    !stmt.contains(forbidden),
                    "child-tail kind must not mutate, lock or cross owners: {kind} contains {forbidden}",
                );
            }
        }
        assert_eq!(crate::adapters::child_tail_reads::KINDS.len(), 4);
    }

    /// The retired list reads are SELECT-only, lock-free owner statements
    /// scoped by caller-supplied Company/Branch and id values. No caller SQL is
    /// accepted; transport only selects the statement text. Row locks, PMS
    /// fragments and the day-report/Stripe registries stay inline in their
    /// callers and modules.
    #[test]
    fn list_read_kinds_are_select_only_and_lock_free() {
        for kind in crate::adapters::list_reads::KINDS {
            assert!(supported(kind), "list-read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "list-read kind must be SELECT-only: {kind}");
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "FOR NO KEY UPDATE", "LOCK TABLE", "pg_advisory", "pms_sources", "pms_properties",
                "pos_day_closes", "pos_stripe_routes",
            ] {
                assert!(
                    !stmt.contains(forbidden),
                    "list-read kind must not mutate, lock or cross owners: {kind} contains {forbidden}",
                );
            }
        }
        assert_eq!(crate::adapters::list_reads::KINDS.len(), 6);
    }

    /// The retired hotel day-assertion property reads are SELECT-only,
    /// Company-scoped, lock-free owner statements on POS-owned tables. The
    /// cross-owner PMS day assertion, row locks and the day-report/Stripe
    /// registries stay inline in their TypeScript callers and modules.
    #[test]
    fn hotel_property_kinds_are_select_only_and_lock_free() {
        for kind in crate::adapters::hotel_reads::KINDS {
            assert!(supported(kind), "hotel property kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "hotel property kind must be SELECT-only: {kind}");
            assert!(stmt.contains("company_id=?"), "hotel property kind must be Company-scoped: {kind}");
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "FOR NO KEY UPDATE", "LOCK TABLE", "pg_advisory", "pms_sources", "pms_properties",
                "pos_day_closes", "pos_stripe_routes",
            ] {
                assert!(
                    !stmt.contains(forbidden),
                    "hotel property kind must not mutate, lock or cross owners: {kind} contains {forbidden}",
                );
            }
        }
        assert_eq!(crate::adapters::hotel_reads::KINDS.len(), 2);
    }

    /// The retired Stripe settlement/provider reads are SELECT-only, lock-free
    /// owner statements scoped by caller-supplied company/account/livemode and
    /// id values. Row locks, advisory/LOCK, PMS reads and the day-report
    /// registry stay inline in their TypeScript callers and dedicated modules.
    #[test]
    fn stripe_read_kinds_are_select_only_and_lock_free() {
        for kind in crate::adapters::stripe_reads::KINDS {
            assert!(supported(kind), "stripe read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "stripe kind must be SELECT-only: {kind}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE", "LOCK TABLE", "pg_advisory", "pms_sources", "pms_properties"] {
                assert!(
                    !stmt.contains(forbidden),
                    "stripe kind must not mutate, lock or cross owners: {kind} contains {forbidden}",
                );
            }
        }
        assert_eq!(crate::adapters::stripe_reads::KINDS.len(), 14);
    }

    /// The retired audit actor reads are SELECT-only, lock-free owner
    /// statements on the owner's pos_audit table, scoped by the caller's record
    /// id and a closed operation value. Row locks, advisory/LOCK, PMS reads and
    /// the day-report/Stripe registries stay inline in their callers/modules.
    #[test]
    fn audit_read_kinds_are_select_only_and_lock_free() {
        for kind in crate::adapters::audit_reads::KINDS {
            assert!(supported(kind), "audit read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("SELECT "), "audit kind must be SELECT-only: {kind}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE", "LOCK TABLE", "pg_advisory", "pms_sources", "pms_properties", "commerce_"] {
                assert!(
                    !stmt.contains(forbidden),
                    "audit kind must not mutate, lock or cross owners: {kind} contains {forbidden}",
                );
            }
        }
        assert_eq!(crate::adapters::audit_reads::KINDS.len(), 2);
    }

    /// The retired addon/package obligation reads are SELECT-only owner
    /// statements scoped by caller-supplied Company/package values. No caller
    /// SQL is accepted; transport only selects the statement text.
    #[test]
    fn obligation_read_kinds_are_select_only() {
        for kind in crate::adapters::obligation_reads::KINDS {
            assert!(supported(kind), "obligation read kind must be mounted: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(stmt.starts_with("WITH scope AS (SELECT "), "obligation kind must be a scoped read: {kind}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
                assert!(
                    !stmt.contains(forbidden),
                    "obligation kind must not mutate: {kind} contains {forbidden}"
                );
            }
        }
        assert_eq!(crate::adapters::obligation_reads::KINDS.len(), 4);
    }
}
