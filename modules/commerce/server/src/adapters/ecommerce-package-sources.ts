import 'server-only';
import {salesCommerceSettlementSourcesAsync} from '@erpx/commerce-server/adapters/sales-package-sources';
import {nativeCommerceReadPlan} from './native-commerce-read';
/** Closed subset of the native Sales owner, never a caller-selected kind,
 * Company label or arbitrary SQL source. Unrelated Sales remains independent.
 * The eight ecommerce-restricted fragments are planned from the mounted
 * native kinds (`commerce_rd_ecommerce_settlement_*` in
 * `native_commerce_read_sql.rs`); no SQL text lives here. The pass-through
 * keys keep their Sales package fragments. */
const ECOMMERCE_SETTLEMENT_KINDS = {
 orders: 'commerce_rd_ecommerce_settlement_orders',
 deliveries: 'commerce_rd_ecommerce_settlement_deliveries',
 deliveryLines: 'commerce_rd_ecommerce_settlement_delivery_lines',
 returns: 'commerce_rd_ecommerce_settlement_returns',
 returnLines: 'commerce_rd_ecommerce_settlement_return_lines',
 returnLots: 'commerce_rd_ecommerce_settlement_return_lots',
 goodsValuations: 'commerce_rd_ecommerce_settlement_goods_valuations',
 invoiceCarrying: 'commerce_rd_ecommerce_settlement_invoice_carrying',
} as const;
type EcommerceCommerceSettlementSources = Readonly<{[K in keyof typeof ECOMMERCE_SETTLEMENT_KINDS]: string}>;
export async function ecommerceCommerceSettlementSourcesAsync(){
 const sales = await salesCommerceSettlementSourcesAsync();
 const entries = await Promise.all((Object.entries(ECOMMERCE_SETTLEMENT_KINDS) as [keyof typeof ECOMMERCE_SETTLEMENT_KINDS, string][]).map(async ([key, kind]) => [key, (await nativeCommerceReadPlan(kind, [])).sql] as const));
 const restricted = Object.fromEntries(entries) as EcommerceCommerceSettlementSources;
 return {...sales, ...restricted} as const;
}
