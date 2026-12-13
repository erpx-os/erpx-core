import {COMMERCE_SALES_FULFILLMENT_FROM_SQL} from "./projection-source-dedupe-sql";
export const salesGoodsPostingFulfillmentSources=`SELECT f.id,f.invoice_id,o.company_id ${COMMERCE_SALES_FULFILLMENT_FROM_SQL}`;
