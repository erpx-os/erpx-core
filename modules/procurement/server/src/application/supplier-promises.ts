import { BusinessRuleError } from "@erpx/platform-shared-server/index";
import { promiseDetailLines, promiseWorkItems, type PromiseRow } from "@erpx/procurement-server/domain/supplier-promises";
export interface SupplierPromisePorts {
  canRead: boolean; canPurchase: boolean;
  authorizeRead(): Promise<void>;
  order(id: string): Promise<PromiseRow | null>;
  detail(id: string): Promise<{ lines: PromiseRow[]; history: PromiseRow[]; schedule: PromiseRow[]; open: PromiseRow[] }>;
  workRows(): Promise<PromiseRow[]>;
}
export function createSupplierPromiseApplication(ports: SupplierPromisePorts) {
  const order = async (id: string) => { await ports.authorizeRead(); const value = await ports.order(id); if (!value) throw new BusinessRuleError(404, "PURCHASE_ORDER_NOT_FOUND", "Purchase order not found in this scope."); return value; };
  return {
    order,
    async detail(id: string) { const value = await order(id), data = await ports.detail(id); return { order: value, ...data, lines: promiseDetailLines(data.lines, data.open), canRecord: ports.canPurchase && ["confirmed", "partially_fulfilled"].includes(String(value.state)) }; },
    async work() { if (!ports.canRead) return []; return promiseWorkItems(await ports.workRows(), ports.canPurchase); },
  };
}
