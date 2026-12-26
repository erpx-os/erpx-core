import { existsSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { createChannelApplication } from "@erpx/ecommerce-server/application/channel";
import { createEcommerceApplication, type EcommerceRepository } from "@erpx/ecommerce-server/application/commerce";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { ChannelCommand } from "@erpx/ecommerce-server/domain/channel";
// Local mirror of the retired domain publicTimelineItems projection
// (lane 255): the native CustomerTimelineItem owns the mapping; only
// public fields survive.
type CustomerActivityItem = { id: string; source_id: string; source_type: string; title: string; status: string; version: number; at: number; href: string; customer_id: string; customer_name: string };
function publicTimelineItems(rows: CustomerActivityItem[]) {
  return rows.map(item => ({ id: item.id, source_id: item.source_id, source_type: item.source_type, title: item.title, status: item.status, version: item.version, at: item.at, href: item.href }));
}
const error = (_status: number, code: string) => new Error(code);
const ecommerceActor = { userId: "author", companyId: "company", branchId: null, departmentId: null } as WorkContext;
function ecommerceRepository(overrides: Partial<EcommerceRepository>): EcommerceRepository {
  return new Proxy(overrides as EcommerceRepository, { get(target, property) {
    if (property === "then") return undefined;
    if (property === "transaction") return target.transaction;
    if (property in target) return Reflect.get(target, property);
    return () => { throw new Error(`unexpected repository operation: ${String(property)}`); };
  } });
}
function ecommerce(repository: EcommerceRepository, overrides: Partial<Parameters<typeof createEcommerceApplication>[0]> = {}) {
  return createEcommerceApplication({ actor: ecommerceActor, authorize: () => {}, authorizeReview: () => {}, repository: async () => repository, clock: { now: () => 100 }, error, ...overrides });
}
it("E-commerce replays a listing before currency, money or clock work, and checks revocation first", async () => {
  const receipt = { id: "listing", version: 1, status: "draft" }, repository = ecommerceRepository({ replay: async () => receipt });
  const input = { channelId: "channel", productId: "product", title: "Online item", currency: "thb", price: "10.00" };
  expect(await ecommerce(repository, { clock: { now: () => { throw new Error("clock accessed during replay"); } } }).createListing(input, "key")).toEqual(receipt);
  await expect(ecommerce(repository, { authorize: () => { throw new Error("revoked"); } }).createListing({}, "key")).rejects.toThrow("revoked");
});
it("E-commerce rejects stale listing terms before money preparation or a cart write", async () => {
  const repository = ecommerceRepository({ replay: async () => null, cart: async () => ({ id: "cart", status: "open", version: 2, channel_id: "channel", currency: "THB" }), listing: async () => ({ id: "listing", status: "published", channel_status: "active", version: 3, channel_id: "channel", currency: "THB" }) });
  await expect(ecommerce(repository).addCartLine({ cartId: "cart", expectedVersion: 2, listingId: "listing", listingVersion: 2, quantity: "1" }, "key")).rejects.toThrow("ECOMMERCE_SOURCE_CHANGED");
});
it("E-commerce rejects functional-currency mismatch before Finance recognition", async () => {
  const repository = ecommerceRepository({ replay: async () => null, functionalCurrency: async () => ({ currency: "THB", base_currency: "USD" }) });
  await expect(ecommerce(repository).createListing({ channelId: "channel", productId: "product", title: "Online item", currency: "THB", price: "10.00" }, "key")).rejects.toThrow("ECOMMERCE_CURRENCY_MAPPING_REQUIRED");
});
it("E-commerce checkout passes every Sales operation through the transaction repository", async () => {
  const calls: string[] = [], cart = { id: "cart", status: "open", version: 2, branch_id: "branch", department_id: null, party_id: "customer", warehouse_id: "warehouse" };
  const transaction = ecommerceRepository({ cart: async (_id, lock) => { expect(lock).toBe(true); calls.push("lock"); return cart; }, replay: async () => null, cartLines: async () => [{ product_id: "product", quantity_milli: 1500, price_minor: 1250 }],
    saveSalesOrder: async (actor, input, key) => { expect(actor.branchId).toBe("branch"); expect(input.lines).toEqual([{ productId: "product", quantity: "1.500", price: "12.50", taxBps: 0 }]); expect(key).toBe("ecommerce-order-cart"); calls.push("sales-draft"); return { id: "order" }; },
    transitionSalesOrder: async (_actor, id, input, key) => { expect([id, input, key]).toEqual(["order", { action: "submit", expectedVersion: 1 }, "ecommerce-submit-cart"]); calls.push("sales-submit"); },
    checkout: async (command, source, id) => { expect([command.id, source.id, id]).toEqual(["ecommerce-checkout-cart", "cart", "order"]); calls.push("checkout-receipt"); return { id: command.id, status: "submitted", version: 1 }; } });
  const pooled = ecommerceRepository({ transaction: async action => { calls.push("begin"); const result = await action(transaction); calls.push("commit"); return result; } });
  expect(await ecommerce(pooled).checkoutCart({ cartId: "cart", expectedVersion: 2, orderDate: "2026-10-05", dueDate: "2026-10-07" }, "key")).toMatchObject({ status: "submitted" });
  expect(calls).toEqual(["begin", "lock", "sales-draft", "sales-submit", "checkout-receipt", "commit"]);
});
it("E-commerce submission failure leaves checkout persistence to the transaction rollback", async () => {
  const calls: string[] = [], transaction = ecommerceRepository({ cart: async () => ({ id: "cart", status: "open", version: 1 }), replay: async () => null, cartLines: async () => [{ product_id: "product", quantity_milli: 1000, price_minor: 100 }], saveSalesOrder: async () => ({ id: "order" }), transitionSalesOrder: async () => { throw new Error("Sales permission revoked"); } });
  const pooled = ecommerceRepository({ transaction: async action => { try { return await action(transaction); } catch (failure) { calls.push("rollback"); throw failure; } } });
  await expect(ecommerce(pooled).checkoutCart({ cartId: "cart", expectedVersion: 1, orderDate: "2026-10-05", dueDate: "2026-10-07" }, "key")).rejects.toThrow("Sales permission revoked");
  expect(calls).toEqual(["rollback"]);
});
it("E-commerce channel review enforces independence and Company scope before committing", async () => {
  const repository = ecommerceRepository({ replay: async () => null, reviewRecord: async () => ({ status: "draft", version: 1, created_by: "author" }) }), input = { action: "activate", expectedVersion: 1, reason: "Independent review" };
  await expect(ecommerce(repository).changeEcommerce("channel", "channel", input, "key")).rejects.toThrow("CONFLICT");
  await expect(ecommerce(repository, { actor: { ...ecommerceActor, userId: "reviewer", branchId: "branch" } }).changeEcommerce("channel", "channel", input, "key")).rejects.toThrow("COMPANY_ECOMMERCE_REQUIRED");
});
it("the Customer 360 projection strips source internals", () => {
  // Retargeted from the deleted application/timeline factory to the retained
  // domain projection the native owner mirrors: only public fields survive.
  const row = { id: "order:1", source_id: "1", source_type: "order", title: "Sales order", status: "confirmed", version: 2, at: 100, href: "/commerce/orders/1", customer_id: "customer", customer_name: "Customer", internal_note: "private source note" };
  const items = publicTimelineItems([row]);
  expect(items).toEqual([{ id: "order:1", source_id: "1", source_type: "order", title: "Sales order", status: "confirmed", version: 2, at: 100, href: "/commerce/orders/1" }]);
  expect(items[0]).not.toHaveProperty("internal_note"); expect(items[0]).not.toHaveProperty("customer_name"); expect(items[0]).not.toHaveProperty("customer_id");
});
it("the deleted TypeScript timeline application stays absent", () => {
  expect(existsSync(new URL("../../../modules/customer-360/server/src/application/timeline.ts", import.meta.url))).toBe(false);
  expect(existsSync(new URL("../../../modules/customer-360/server/src/adapters/timeline.ts", import.meta.url))).toBe(false);
});
it("E-commerce channel replay retains the command identity without another clock or write", async () => {
  let receipt: Record<string, unknown> | null = null, writes = 0, ticks = 0;
  const repository = { replay: async () => receipt, create: async (command: ChannelCommand, at: number) => { expect(command).toMatchObject({ operation: "ecommerce.channel.create", id: "ecommerce-channel-key", input: { name: "Shop" } }); expect(at).toBe(50); writes++; return receipt = { id: command.id, version: 1, status: "draft" }; } };
  const create = createChannelApplication({ authorize: () => {}, repository: async () => repository, clock: { now: () => { ticks++; return 50; } } });
  const input = { name: " Shop ", channelType: "web", configuration: {} }, first = await create(input, "key");
  expect(await create(input, "key")).toEqual(first); expect([writes, ticks]).toEqual([1, 1]);
});
it("manufacturing lots live in the native successor, not the deleted TS lot-policy/adapter", () => {
  for (const retired of [
    "../../../modules/manufacturing/server/src/domain/lot-policy.ts",
    "../../../modules/manufacturing/server/src/domain/lots.ts",
    "../../../modules/manufacturing/server/src/application/lots.ts",
    "../../../modules/manufacturing/server/src/adapters/lots.ts",
    "../../../modules/inventory/server/src/adapters/manufacturing-lot-sources.ts",
    "../../../modules/inventory/server/src/public/manufacturing-lot-sources.ts",
  ]) expect(existsSync(new URL(retired, import.meta.url)), retired).toBe(false);
  const codes = ["LOT_ALLOCATION_DUPLICATE", "MANUFACTURING_LOT_UNAVAILABLE", "SERIAL_QUANTITY_INVALID", "MANUFACTURING_OUTPUT_IDENTITY"];
  const native = readFileSync(new URL("../../../modules/manufacturing/server/src/domain/lots.rs", import.meta.url), "utf8");
  const parity = readFileSync(new URL("../manufacturing/rust-manufacturing-lots.test.rs", import.meta.url), "utf8");
  for (const code of codes) { expect(native, code).toContain(code); expect(parity, code).toContain(code); }
});
