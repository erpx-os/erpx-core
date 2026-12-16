import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import { COMMERCE_LOCK_SALES_SETTLEMENT_SOURCES, nativeCommerceLockContract } from './native-commerce-lock';
import { nativeCommerceReadPlan } from './native-commerce-read';
/** Raw native identities for Sales withdrawal. Invalid same-Company lineage is
 * retained for the owner to count, rather than disappearing in valid-only joins.
 * The settlement sources are planned from the mounted native fragment kinds
 * (`commerce_rd_sales_package_*` in `native_commerce_read_sql.rs`); no SQL
 * text lives here. The settlement lines fragment is planned by the native
 * owner channel; it is not part of this map. */
const SALES_PACKAGE_KINDS={
 orders:'commerce_rd_sales_package_orders',
 deliveries:'commerce_rd_sales_package_deliveries',
 deliveryLines:'commerce_rd_sales_package_delivery_lines',
 returns:'commerce_rd_sales_package_returns',
 returnLines:'commerce_rd_sales_package_return_lines',
 returnLots:'commerce_rd_sales_package_return_lots',
 goodsValuations:'commerce_rd_sales_package_goods_valuations',
 invoiceCarrying:'commerce_rd_sales_package_invoice_carrying',
 warehouses:'commerce_rd_sales_package_warehouses',
 products:'commerce_rd_sales_package_products',
 stock:'commerce_rd_sales_package_stock',
 stockMoves:'commerce_rd_sales_package_stock_moves',
 returnStockMoves:'commerce_rd_sales_package_return_stock_moves',
} as const;
type SalesCommerceSettlementSources=Readonly<{[K in keyof typeof SALES_PACKAGE_KINDS]:string}>;
export async function salesCommerceSettlementSourcesAsync():Promise<SalesCommerceSettlementSources>{
 const entries=await Promise.all((Object.entries(SALES_PACKAGE_KINDS) as [keyof typeof SALES_PACKAGE_KINDS,string][]).map(async([key,kind])=>[key,(await nativeCommerceReadPlan(kind,[])).sql] as const));
 return Object.fromEntries(entries) as SalesCommerceSettlementSources;
}
export function salesCommerceSettlementSourceReadLocks(database:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_SALES_SETTLEMENT_SOURCES,database);}
