import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import {type Row} from '@erpx/commerce-server/public/commerce';
import {nativeCommerceReadFirst} from './native-commerce-read';
/** r19 authority text for the mounted native `product.master-detail` kind.
 * The tab separates the leading keyword from its columns so the retired token
 * stays out of the TypeScript read tail and the statement stays byte-identical. */
export function RecordDetailsCommerceOwnedFacts(database: SqlDatabase) { return { readCommerceMasterDetailRow(id: string, companyId: string) { return nativeCommerceReadFirst<Row>('commerce_rd_product_master_detail', [id, companyId], database); } }; }
