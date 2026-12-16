import {serviceInitialPhysicalStockCountSourceRows,serviceInitialPhysicalStockMarkedRows} from '@erpx/inventory-server/adapters/service-initial-physical-stock-count-source-sql';
import {posInitialPhysicalStockCountSourceRows,posInitialPhysicalStockMarkedRows} from '@erpx/inventory-server/adapters/pos-initial-physical-stock-count-source-sql';
import {supplyInventoryTerminalReceipts} from '@erpx/inventory-server/adapters/supply-terminal-receipts';
import {manufacturingInitialPhysicalStockCountSourceRows,manufacturingInitialPhysicalStockMarkedRows} from '@erpx/inventory-server/adapters/manufacturing-initial-physical-stock-count-source-sql';
import {initialPhysicalStockCountSourceRows,initialPhysicalStockMarkedRows} from '@erpx/inventory-server/adapters/initial-physical-stock-count-source-sql';
import {nativeCommercialCapabilityPredicate} from "@erpx/commercial-server/public/purchased-capability-sql";
import "server-only";
import {landedCostPurchaseSourceRowsSql,landedCostSourceReadLocks} from "@erpx/inventory-server/adapters/landed-cost-purchases";
import {INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES,nativeInventoryLockContract} from './native-inventory-lock';
import {qualityDisposalCountRows} from "@erpx/inventory-server/adapters/quality-count-purchases";
import {qualityPurchaseSourceReadLocks} from "@erpx/quality-server/public/purchase-sources";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {clockCteSql,countMarkedJournalSql,allInitialPhysicalStockMarkedRowsSql,initialPhysicalCountJournalSql,journalAccountLineExistsSql,terminalReceiptMatchSql,journalLineSumSql} from './read-tail-sql';
import contract from "./finance-record-head-sources.json" with { type: "json" };
/** Fixed journal segments live in the Rust-owned contract `finance-record-head-sources.json` (`include_str!` in adapters/finance_record_head.rs); no statement token remains in TypeScript. */
const heads = contract as { readonly initialPhysicalCountJournalTail: readonly string[]; readonly countJournal: readonly string[]; readonly transitLossJournal: readonly string[]; readonly salesQualityCountJournal: readonly string[]; readonly landedCostJournal: readonly string[] };

/** r11: the posted-count journal tail is byte-identical for the manufacturing,
 * pos and service initial-physical-count variants. Only the literal text is
 * shared; each statement keeps its own source rows, binds and execution. */
const initialPhysicalCountJournalTail=`${heads.initialPhysicalCountJournalTail[0]}${journalAccountLineExistsSql('inventoryAccountId','debit_minor','credit_minor')}${heads.initialPhysicalCountJournalTail[1]}${journalAccountLineExistsSql('varianceAccountId','credit_minor','debit_minor')}${heads.initialPhysicalCountJournalTail[2]}${terminalReceiptMatchSql(supplyInventoryTerminalReceipts,'count','c.id','c.company_id','c.status','c.version')}${heads.initialPhysicalCountJournalTail[3]}`;

/** Exact posted physical-count ownership. Count commands own independent
 * stock/GL posting; keeping this alias preserves its established history port. */
const countJournal=`${heads.countJournal[0]}${allInitialPhysicalStockMarkedRowsSql(initialPhysicalStockMarkedRows,manufacturingInitialPhysicalStockMarkedRows,posInitialPhysicalStockMarkedRows,serviceInitialPhysicalStockMarkedRows)}${heads.countJournal[1]}`;
/** A source label cannot establish loss ownership. The immutable approval,
 * original proposal/line and retained same-Company transport/approved transfer
 * must all point at the exact posted journal, chart, currency and loss value. */
const transitLossJournal=`${heads.transitLossJournal[0]}${journalLineSumSql('debit_minor')}${heads.transitLossJournal[1]}${journalLineSumSql('credit_minor')}${heads.transitLossJournal[2]}`;
export async function salesQualityCountJournal(){const rows=await qualityDisposalCountRows();return `${heads.salesQualityCountJournal[0]}${rows}${heads.salesQualityCountJournal[1]}`;}
const salesInitialPhysicalCountJournal=initialPhysicalCountJournalSql(initialPhysicalStockCountSourceRows,'');
let landedCostJournalCache: Promise<string> | undefined;
function landedCostJournalSql(): Promise<string> {
 if (!landedCostJournalCache) {
  landedCostJournalCache = landedCostPurchaseSourceRowsSql().then(async rows => `${heads.landedCostJournal[0]}${clockCteSql('landed_finance_clock')}${heads.landedCostJournal[1]}${rows}${heads.landedCostJournal[2]}${await nativeCommercialCapabilityPredicate('source.company_id','supply.advanced-inventory','history','landed_finance_clock.now_ms')}${heads.landedCostJournal[3]}${journalLineSumSql('debit_minor')}${heads.landedCostJournal[4]}${journalLineSumSql('credit_minor')}${heads.landedCostJournal[5]}`);
  landedCostJournalCache.catch(() => { landedCostJournalCache = undefined; });
 }
 return landedCostJournalCache;
}
let manufacturingJournalCache: Promise<string> | undefined;
function manufacturingInitialPhysicalCountJournalSql(): Promise<string> {
 if (!manufacturingJournalCache) {
  manufacturingJournalCache = manufacturingInitialPhysicalStockCountSourceRows().then(rows => initialPhysicalCountJournalSql(rows,initialPhysicalCountJournalTail));
  manufacturingJournalCache.catch(() => { manufacturingJournalCache = undefined; });
 }
 return manufacturingJournalCache;
}
const manufacturingInitialPhysicalCountMarkedJournal=countMarkedJournalSql(manufacturingInitialPhysicalStockMarkedRows);
const posInitialPhysicalCountJournal=initialPhysicalCountJournalSql(posInitialPhysicalStockCountSourceRows,initialPhysicalCountJournalTail);
const posInitialPhysicalCountMarkedJournal=countMarkedJournalSql(posInitialPhysicalStockMarkedRows);
let serviceJournalCache: Promise<string> | undefined;
function serviceInitialPhysicalCountJournalSql(): Promise<string> {
 if (!serviceJournalCache) {
  serviceJournalCache = serviceInitialPhysicalStockCountSourceRows().then(rows => initialPhysicalCountJournalSql(rows,initialPhysicalCountJournalTail));
  serviceJournalCache.catch(() => { serviceJournalCache = undefined; });
 }
 return serviceJournalCache;
}
const serviceInitialPhysicalCountMarkedJournal=countMarkedJournalSql(serviceInitialPhysicalStockMarkedRows);
const initialPhysicalCountMarkedJournal=countMarkedJournalSql(initialPhysicalStockMarkedRows);
export const inventoryFinanceRecordSources={serviceInitialPhysicalCountJournal:serviceInitialPhysicalCountJournalSql,serviceInitialPhysicalCountMarkedJournal,posInitialPhysicalCountJournal,posInitialPhysicalCountMarkedJournal,manufacturingInitialPhysicalCountJournal:manufacturingInitialPhysicalCountJournalSql,manufacturingInitialPhysicalCountMarkedJournal,initialPhysicalCountMarkedJournal,countJournal,transitLossJournal,salesInitialPhysicalCountJournal} as const;
export async function salesCountJournal(){return `${await salesQualityCountJournal()} UNION ${salesInitialPhysicalCountJournal}`;}
export async function inventoryFinanceRecordSourcesJournal(){const landedCostJournal=await landedCostJournalSql();return `${countJournal} UNION ${transitLossJournal} UNION (${landedCostJournal})`;}
/** Relation leases precede the first business snapshot, including an absent
 * Company source. Files/Finance may then inspect stable actual relationships. */
export async function inventoryFinanceSourceReadLocks(database:SqlDatabase){return [...await qualityPurchaseSourceReadLocks(database),...landedCostSourceReadLocks(database),...nativeInventoryLockContract(INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES,database)];}


