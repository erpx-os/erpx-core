import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { CommerceOrderReadUnit } from './commerce';
export type { CommerceOrderReadUnit } from './commerce';
import { roles } from "@erpx/commerce-server/domain/commerce";

export type Row = Record<string, string | number | null>;

export function createCommerceOrderRead<Effect>(ports:{require(actor:WorkContext,permission:string):WorkContext;error(status:number,code:string,message:string):Error;forActor(actor:WorkContext):Promise<CommerceOrderReadUnit<Effect>>;readReturnLines(actor:WorkContext,id:string):Promise<Row[]>}){
function allowed(actor: WorkContext, kind: keyof typeof roles) {
        return ports.require(actor, roles[kind]);
    }
function scope(actor: WorkContext) { return { args: [actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId] }; }
async function orderRow(db: CommerceOrderReadUnit<Effect>, actor: WorkContext, id: string) {
        const s = scope(actor);
        const row = await db.readCommerceOrders1({ id: id, fact1: s.args });
        if (!row)
            throw ports.error(404, "ORDER_NOT_FOUND", "Order not found in this workspace.");
        return row;
    }
async function getOrder(actor: WorkContext, id: string, ownerWrite?: CommerceOrderReadUnit<Effect>) {
        actor = allowed(actor, "read");
        const write = ownerWrite ?? await ports.forActor(actor);
        const order = await orderRow(write, actor, id);
        // A composed owner command shares one PostgreSQL client. Defer each read
        // until the prior one completes while normal pooled page reads stay parallel.
        let readQueue: Promise<unknown> = Promise.resolve();
        const read = <T>(query: () => Promise<T>): Promise<T> => {
            if (!ownerWrite)
                return query();
            const result = readQueue.then(query);
            readQueue = result;
            return result;
        };
        const [lines, fulfillments, returnLines, returns, history, children, reservations, lots, lotAllocations, returnLotAllocations, returnQualityHolds, fulfillmentEvidence, pendingDeliveryEvidence, customerNotifications, customerNotificationSettings] = await Promise.all([
            read(() => write.readInventoryActiveReservations2({ id: id })),
            read(() => write.readCommerceFulfillments1({ id: id })),
            read(() => ports.readReturnLines(actor, id)),
            read(() => write.readCommerceReturns1({ id: id })),
            read(() => write.readHrPeople1({ id: id })),
            read(() => write.readCommerceOrders4({ id: id })),
            read(() => write.readInventoryOrderReservations1({ id: id })),
            read(() => write.readInventoryQualityHolds1({ id: id, warehouse_id: order.warehouse_id })),
            read(() => write.readCommerceReturnLotAllocations1({ id: id })),
            read(() => write.readCommerceReturnLotAllocations2({ id: id })),
            read(() => write.readInventoryQualityHolds2({ id: id })),
            read(() => write.readCommerceFulfillmentEvidence1({ id: id })),
            read(() => write.readAttachments1({ id: id })),
            read(() => write.readCommerceCustomerNotifications1({ id: id })),
            read(() => write.readCommerceCustomerNotificationSettings1({ companyId: actor.companyId })),
        ]);
        return {
            order,
            lines: lines.results,
            fulfillments: fulfillments.results,
            fulfillmentLines: returnLines,
            returns: returns.results,
            history: history.results,
            children: children.results,
            reservations: reservations.results,
            lots: lots.results,
            lotAllocations: lotAllocations.results,
            returnLotAllocations: returnLotAllocations.results,
            returnQualityHolds: returnQualityHolds.results,
            fulfillmentEvidence: fulfillmentEvidence.results,
            pendingDeliveryEvidence: pendingDeliveryEvidence.results,
            customerNotifications: customerNotifications.results,
            customerNotificationSettings: customerNotificationSettings ?? { company_id: actor.companyId, adapter: 'disabled', version: 0 },
        };
    }return{getOrder,allowed,scope,orderRow};}
