import 'server-only';
import {ecommerceNativeOrderRoots} from '@erpx/ecommerce-server/public/package-sources';
import {salesCommerceSettlementSourcesAsync} from '@erpx/commerce-server/adapters/sales-package-sources';
import {COMMERCE_SETTLEMENT_BY_ORDER_SQL} from './read-tail-r15-dedupe-sql';
/** Closed subset of the native Sales owner, never a caller-selected kind,
 * Company label or arbitrary SQL source. Unrelated Sales remains independent.
 * Built asynchronously from the Rust-owned Sales package fragments. */
export async function ecommerceCommerceSettlementSourcesAsync(){
 const sales=await salesCommerceSettlementSourcesAsync();
 const orderIds=`SELECT native.id FROM (${sales.orders}) native JOIN (${ecommerceNativeOrderRoots}) root ON root.order_id=native.id AND root.company_id=native.company_id`;
 const deliveries=COMMERCE_SETTLEMENT_BY_ORDER_SQL(sales.deliveries,orderIds);
 const returns=COMMERCE_SETTLEMENT_BY_ORDER_SQL(sales.returns,orderIds);
 return {...sales,
  orders:COMMERCE_SETTLEMENT_BY_ORDER_SQL(sales.orders,orderIds,'id'),deliveries,
  deliveryLines:COMMERCE_SETTLEMENT_BY_ORDER_SQL(sales.deliveryLines,orderIds),returns,
  returnLines:COMMERCE_SETTLEMENT_BY_ORDER_SQL(sales.returnLines,`SELECT id FROM (${returns}) source`,'return_id'),
  returnLots:COMMERCE_SETTLEMENT_BY_ORDER_SQL(sales.returnLots,`SELECT id FROM (${sales.returnLines}) line WHERE line.return_id IN (SELECT id FROM (${returns}) source)`,'return_line_id'),
  goodsValuations:COMMERCE_SETTLEMENT_BY_ORDER_SQL(sales.goodsValuations,`SELECT id FROM (${deliveries}) source`,'fulfillment_id'),
  invoiceCarrying:COMMERCE_SETTLEMENT_BY_ORDER_SQL(sales.invoiceCarrying,`SELECT invoice_id FROM (${deliveries}) source`,'invoice_id')
 } as const;
}
