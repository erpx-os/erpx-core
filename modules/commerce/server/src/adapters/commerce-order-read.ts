import { requireCommerceOrderRead } from "@erpx/commerce-server/adapters/purchase-boundary";



import { commerceFinanceJoinedFacts } from "@erpx/finance-server/public/commerce-joined-facts";
import { commerceInventoryJoinedFacts } from "@erpx/inventory-server/public/commerce-joined-facts";

import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";

import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeCommerceReturnLineReader } from '@erpx/commerce-ui/public/native-commerce-return-lines';
import { nativeCommerceOrdersConfiguration, nativeCommerceOrdersFailure, type NativeCommerceOrdersConfiguration } from '@erpx/commerce-ui/public/native-commerce-orders';

import { type Row } from "@erpx/commerce-server/application/commerce-order-read";
import { nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';

import { CommerceInventoryFacts } from "@erpx/inventory-server/public/commerce-facts";

import { CommerceFilesFacts } from "@erpx/files-server/public/commerce-facts";

import{createCommerceOrderRead,type CommerceOrderReadUnit}from '@erpx/commerce-server/application/commerce-order-read';

const returnLineUnavailable = () => new ApiError(
  503,
  'NATIVE_COMMERCE_RETURN_LINE_UNAVAILABLE',
  'The native Commerce return-line reader is unavailable.',
);
const returnLineFailure = (error: unknown): Error => {
  const failure = nativeCommerceOrdersFailure(error);
  if (!failure) return error instanceof Error ? error : returnLineUnavailable();
  return new ApiError(failure.status, failure.code, failure.message);
};
/**
 * Fail-closed bridge to the mounted owner return-line read. The exact Holding
 * target comes from configuration, never from a caller; a missing, ambiguous
 * or malformed target and every failed HTTP read surface an error rather than
 * reaching any TypeScript statement.
 */
async function nativeReturnLines(actor: WorkContext, id: string): Promise<Row[]> {
  const raw = process.env.ERPX_NATIVE_COMMERCE_ORDER_CONFIG;
  if (raw === undefined) throw returnLineUnavailable();
  let config: NativeCommerceOrdersConfiguration;
  let reader: ReturnType<typeof nativeCommerceReturnLineReader>;
  try {
    config = nativeCommerceOrdersConfiguration(raw);
    reader = nativeCommerceReturnLineReader(raw);
  } catch (error) {
    throw returnLineFailure(error);
  }
  const targets = config.holdings.filter(
    (holding) => holding.holdingSlug === actor.holdingSlug && holding.holdingId === actor.holdingId,
  );
  if (targets.length !== 1) throw returnLineUnavailable();
  let host: string;
  try {
    const origin = new URL(targets[0]!.origin);
    if (origin.protocol !== 'https:' || origin.username || origin.password) throw new Error('origin');
    host = origin.host;
  } catch {
    throw returnLineUnavailable();
  }
  try {
    const lines = await reader.read(new Headers({ host }), actor.holdingSlug, actor.companyId, id);
    return lines.map((line) => ({ ...line }));
  } catch (error) {
    throw returnLineFailure(error);
  }
}

export function nativeCommerceOrderReadRepository(db:SqlDatabase):CommerceOrderReadUnit<SqlStatement>{return{readCommerceOrders1: facts => commerceFinanceJoinedFacts(db).readCommerceOrders1(facts),readInventoryActiveReservations2: facts => CommerceInventoryFacts(db).readInventoryActiveReservations2(facts),readCommerceFulfillments1: facts => commerceFinanceJoinedFacts(db).readCommerceFulfillments1(facts),readCommerceReturns1: facts => commerceFinanceJoinedFacts(db).readCommerceReturns1(facts),readHrPeople1: (facts: {
            id: string;
        }) => nativeCommerceReadAll<Row>('commerce_rd_order_read_history',[facts.id],db).then(results=>({results})),readCommerceOrders4: (facts: {
            id: string;
        }) => nativeCommerceReadAll<Row>('commerce_rd_order_by_source_id',[facts.id],db).then(results=>({results})),readInventoryOrderReservations1: facts => CommerceInventoryFacts(db).readInventoryOrderReservations1(facts),readInventoryQualityHolds1: facts => CommerceInventoryFacts(db).readInventoryQualityHolds1(facts),readCommerceReturnLotAllocations1: facts => commerceInventoryJoinedFacts(db).readCommerceReturnLotAllocations1(facts),readCommerceReturnLotAllocations2: facts => commerceInventoryJoinedFacts(db).readCommerceReturnLotAllocations2(facts),readInventoryQualityHolds2: facts => CommerceInventoryFacts(db).readInventoryQualityHolds2(facts),readCommerceFulfillmentEvidence1: (facts: {
            id: string;
        }) => nativeCommerceReadAll<Row>('commerce_rd_order_read_fulfillment_evidence',[facts.id],db).then(results=>({results})),readAttachments1: facts => CommerceFilesFacts(db).readAttachments1(facts),readCommerceCustomerNotifications1: (facts: {
            id: string;
        }) => nativeCommerceReadAll<Row>('commerce_rd_order_read_customer_notifications',[facts.id],db).then(results=>({results})),readCommerceCustomerNotificationSettings1: (facts: {
            companyId: string;
        }) => nativeCommerceReadFirst<Row>('commerce_rd_order_read_notification_settings',[facts.companyId],db)};}
const application=createCommerceOrderRead<SqlStatement>({require:requirePermission,error:(status,code,message)=>new ApiError(status,code,message),forActor:async actor=>nativeCommerceOrderReadRepository((await holdingResources(actor.holdingId)).write),readReturnLines:nativeReturnLines});
export async function getOrder(actor: WorkContext, id: string, ownerWrite?: SqlDatabase) {
 const database=ownerWrite??(await holdingResources(actor.holdingId)).write;
 await requireCommerceOrderRead(database,actor,id);
 return application.getOrder(actor,id,ownerWrite?nativeCommerceOrderReadRepository(ownerWrite):undefined);
}
