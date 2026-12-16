import { expect, it } from "vitest";
import { createCustomerAccessApplication, type AccessRepository } from "@erpx/customer-authority-server/application/access";
import { createCustomerDuplicateApplication, type DuplicateRepository } from "@erpx/customer-authority-server/application/duplicates";
import { createCustomerIdentityApplication, type IdentityRepository } from "@erpx/customer-authority-server/application/identity";

function repository<T extends object>(operations: Partial<T>): T { return new Proxy(operations as T, { get(target, name) { if (name === "then") return undefined; if (name in target) return Reflect.get(target, name); return () => { throw new Error(`unexpected operation: ${String(name)}`); }; } }); }
const error = (_status: number, code: string) => new Error(code);
const common = { actorId: "reviewer", companyScope: true, require: () => {}, canApprove: () => true, canSales: () => true, canRead: () => true, clock: { now: () => 100 }, error };
const access = (source: AccessRepository, overrides: Partial<Parameters<typeof createCustomerAccessApplication>[0]> = {}) => createCustomerAccessApplication({ ...common, repository: async () => source, ...overrides });
const duplicates = (source: DuplicateRepository, overrides: Partial<Parameters<typeof createCustomerDuplicateApplication>[0]> = {}) => createCustomerDuplicateApplication({ ...common, repository: async () => source, ...overrides });
const identity = (source: IdentityRepository, overrides: Partial<Parameters<typeof createCustomerIdentityApplication>[0]> = {}) => createCustomerIdentityApplication({ ...common, repository: async () => source, ...overrides });

it("does not advertise Portal invitation for an approved binding whose source order is canceled", async () => {
  const source = repository<AccessRepository>({ binding: async () => ({ id: "binding", number: "Q-1", email: "customer@example.test", status: "approved", expires_at: 500, version: 2, created_by: "reviewer", approved_by: "manager", reviewed_at: 90, order_id: "order", order_state: "cancelled", branch_id: "branch", department_id: null, updated_at: 90, actor_eligible: 1 }) });
  expect(await access(source).customerAccessBinding("binding")).toMatchObject({ canInvite: false });
});
it("customer authority Work projections acquire no repository outside Sales/read access", async () => {
  const overrides = { canSales: () => false, repository: async () => { throw new Error("unexpected repository"); } };
  expect(await access(repository<AccessRepository>({}), overrides).customerAccessWork()).toEqual([]);
  expect(await duplicates(repository<DuplicateRepository>({}), overrides).customerDuplicateWork()).toEqual([]);
  expect(await identity(repository<IdentityRepository>({}), overrides).customerIdentityWork()).toEqual([]);
});

it("preserves the customer access schema's Unicode, control and email input rules in the native owner", async () => {
  const { existsSync, readFileSync } = await import("node:fs");
  const { resolve } = await import("node:path");
  const srcRoot = resolve(__dirname, "../../../modules/customer-authority/server/src");
  const rust = readFileSync(resolve(srcRoot, "domain", "access.rs"), "utf8");
  expect(rust).toContain("pub const MAX_REASON: usize = 2_000;");
  expect(rust).toContain("pub const MAX_EMAIL: usize = 254;");
  expect(rust).toContain("pub fn normalize_reason(value: &str) -> Result<String, BusinessError>");
  const tsApplication = readFileSync(resolve(srcRoot, "application", "access.ts"), "utf8");
  expect(tsApplication).not.toContain("customerAccessRequestSchema");
  expect(tsApplication).not.toContain("customerAccessChangeSchema");
  expect(tsApplication).toContain("type AccessRow=");
  expect(existsSync(resolve(srcRoot, "domain", "access.ts"))).toBe(false);
  expect(existsSync(resolve(srcRoot, "domain", "duplicates.ts"))).toBe(false);
  expect(existsSync(resolve(srcRoot, "domain", "identity.ts"))).toBe(false);
});
