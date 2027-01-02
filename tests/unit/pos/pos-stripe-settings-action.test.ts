import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it } from "vitest";

const root = resolve(__dirname, "../../..");
const read = (path: string) => readFileSync(resolve(root, path), "utf8");

it("retires the admin and POS TS catch-alls with no app re-exports", () => {
  for (const file of [
    "products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route.ts",
    "modules/pos/ui/src/routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route.ts",
    "apps/admin/src/app/api/v1/holdings/[holdingSlug]/pos/[...path]/route.ts",
    "apps/pos/src/app/api/v1/holdings/[holdingSlug]/pos/[...path]/route.ts",
  ]) {
    expect(existsSync(resolve(root, file)), file).toBe(false);
  }
  expect(read("products/admin/ui/package.json")).not.toContain("./routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route");
  expect(read("modules/pos/ui/package.json")).not.toContain("./routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route\": \"./src/routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route.ts\"");
});

it("serves only the two Company Stripe provider operations as native POS commands", () => {
  const domain = read("modules/pos/server/src/domain/commands.rs");
  expect(domain).toContain('"connection.create" => Self::ConnectionCreate');
  expect(domain).toContain('"connection.refresh" => Self::ConnectionRefresh');
  expect(domain).toContain('Self::ConnectionCreate => "connection.create"');
  expect(domain).toContain('Self::ConnectionRefresh => "connection.refresh"');
  const http = read("modules/pos/server/src/adapters/commands_http.rs");
  expect(http).toContain('"/api/v1/holdings/{holding_slug}/pos/commands/{operation}"');
  expect(http).toContain("post(handler)");
  expect(read("platform/composition/src/private_development_api.rs")).toContain("commands_http::pos_command_router(pos_command_targets)");
});

it("guards the native commands with origin, command key and company authority", () => {
  const http = read("modules/pos/server/src/adapters/commands_http.rs");
  expect(http).toContain('"ORIGIN_FORBIDDEN"');
  expect(http).toContain('"COMMAND_KEY_REQUIRED"');
  expect(http).toContain('"x-erpx-context-company"');
  expect(http).toContain('"idempotency-key"');
  const composition = read("platform/composition/src/pos.rs");
  expect(composition).toContain('"connection.create" | "connection.refresh"');
  expect(composition).toContain('"pos.payments.configure"');
  expect(composition).toContain('"finance.approve"');
});

it("does not expose other POS owner commands through the admin app", () => {
  expect(read("scripts/local/native-api-paths.json")).toContain('"path": "pos/commands/{operation}"');
  expect(existsSync(resolve(root, "products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route.ts"))).toBe(false);
});
