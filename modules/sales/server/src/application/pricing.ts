import { evaluateSalesDiscounts, type SalesPricingInput, type SalesPricingRow } from "@erpx/sales-server/domain/pricing";
import { BusinessRuleError } from "@erpx/platform-shared-server/domain/error";
interface SalesPricingPorts {
  list(input: SalesPricingInput): Promise<SalesPricingRow | null>;
  items(priceListId: string | number | null, productIds: string[]): Promise<SalesPricingRow[]>;
}
export function createSalesPricingApplication(ports: SalesPricingPorts) {
  return async (input: SalesPricingInput) => {
    if (input.kind === "purchase") return { list: null as SalesPricingRow | null, items: new Map<string, SalesPricingRow>(), requiresApproval: false };
    const list = await ports.list(input);
    if (input.priceListId && !list) throw new BusinessRuleError(422, "PRICE_LIST_INVALID", "Choose an active price list valid for this customer and order date.");
    if (!list) return { list: null, items: new Map<string, SalesPricingRow>(), requiresApproval: false };
    const items = new Map((await ports.items(list.id, [...new Set(input.lines.map((line) => line.productId))])).map((item) => [String(item.product_id), item]));
    return { list, items, requiresApproval: evaluateSalesDiscounts(list, items, input) };
  };
}
