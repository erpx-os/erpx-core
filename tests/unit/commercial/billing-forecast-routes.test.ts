import { expect, it } from "vitest";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expandNativeApiPaths, loadNativeApiPaths } from "../../../scripts/local/native-api-paths";
import { nativeApiPath } from "../../../scripts/local/native-api-proxy";

it("keeps the retired Holding forecast Next route gone and its native gateway path live", () => {
  for (const file of [
    "products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/billing/forecast/route.ts",
    "apps/admin/src/app/api/v1/holdings/[holdingSlug]/billing/forecast/route.ts",
    "apps/compat/src/app/api/v1/holdings/[holdingSlug]/billing/forecast/route.ts",
  ]) expect(existsSync(new URL(`../../../${file}`, import.meta.url)), file).toBe(false);
  const config = loadNativeApiPaths(fileURLToPath(new URL("../../../scripts/local/native-api-paths.json", import.meta.url)));
  const { paths } = expandNativeApiPaths(config, [{ hostname: "acme.jesadakorn.com", holdingSlug: "acme" }]);
  const environment = { NODE_ENV: "test" as const, ERPX_DEV_NATIVE_PATHS: paths };
  expect(nativeApiPath(environment, "/api/v1/holdings/acme/billing/forecast", "acme.jesadakorn.com", "GET")).toBe(true);
  expect(nativeApiPath(environment, "/api/v1/holdings/acme/billing/target", "acme.jesadakorn.com", "GET")).toBe(false);
});
