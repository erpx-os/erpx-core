import 'server-only';
import {nativeFinanceReadFirst,nativeFinanceReadStatement} from './native-finance-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {inventoryFinanceRecordSources} from '@erpx/inventory-server/public/finance-record-sources';
import {purchasedCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
export const manufacturingInitialStockJournalCapabilities=['manufacturing.materials','manufacturing.costs','inventory.stock-core','finance.production-costing'] as const;
/** Book-root and owner-join segments are Finance-owned zero-bind fragments
 * (retire.finance.read-tail-fragments-sql), planned once through the native
 * Finance read registry and spliced around the Inventory-owned source text. */
const fragmentCache=new Map<string,Promise<string>>();
function planFragment(kind:string){let sql=fragmentCache.get(kind);if(!sql){sql=nativeFinanceReadStatement(kind,[]).then(s=>s.sql);sql.catch(()=>fragmentCache.delete(kind));fragmentCache.set(kind,sql);}return sql;}
const bookRootsKinds:Record<string,string>={d:'finance_rd_document_book_roots_d',initial_finance_document:'finance_rd_document_book_roots_initial_finance_document',workspace_records:'finance_rd_document_book_roots_workspace_records',j:'finance_rd_document_book_roots_j'};
async function rootOwnerBook(alias:string,src:string,joinAlias:string){const kind=bookRootsKinds[alias];if(!kind)throw new Error(`Unsupported finance journal alias: ${alias}`);const [head,root,join]=await Promise.all([planFragment('finance_rd_document_owner_exists_head'),planFragment(kind),planFragment('finance_rd_document_owner_exists_join')]);return `${head}${root}${join}${src}) ${joinAlias} ON ${joinAlias}.id=root.id AND ${joinAlias}.company_id=root.company_id)`;}
export const manufacturingInitialStockJournalMarkedPredicate=async(alias:string)=>rootOwnerBook(alias,inventoryFinanceRecordSources.manufacturingInitialPhysicalCountMarkedJournal,'marker');
export const manufacturingInitialStockJournalPredicate=async(alias:string)=>rootOwnerBook(alias,inventoryFinanceRecordSources.manufacturingInitialPhysicalCountJournal,'source');
export const manufacturingInitialStockJournalReadPredicate=async(alias:string,clock:string)=>`(${await manufacturingInitialStockJournalPredicate(alias)} AND ${manufacturingInitialStockJournalCapabilities.map(cap=>purchasedCapabilityPredicate(`${alias}.company_id`,cap,'history',clock)).join(' AND ')} AND ${['manufacturing','inventory','finance'].map(module=>scheduledFeaturePredicate(`${alias}.company_id`,module)).join(' AND ')})`;
export async function manufacturingInitialStockJournalMarked(database:SqlDatabase,companyId:string,id:string){return !!await nativeFinanceReadFirst<Record<string,unknown>>('finance_rd_manufacturing_initial_stock_journal_marked',[id,companyId],database);}
