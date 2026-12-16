import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from '@erpx/commerce-server/public/commerce';
import {nativeFinanceReadAll} from './native-finance-read';

export async function ecommerceCustomerCandidates(db: SqlDatabase, companyId: string) {
  return (await nativeFinanceReadAll<Row>('finance_rd_ecommerce_customer_candidates',[companyId],db)).results;
}
