import { createHash, randomUUID } from "node:crypto";
import { beforeAll, expect, it, vi } from "vitest";
import { applyMigrations, env } from "../../support/runtime-env";
import { iamThrottle } from "@erpx/identity-access-server/public/iam-throttle";

vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({ runtimeEnv: async () => env }));
export const postgresFixtureSlots = ['CONTROL_DB', 'H001_DB', 'H001_READ_DB'] as const;
// The native proxy server is bound to the declared H001 slot, so this suite
// requires the staff (holding-write) schema there as well as Control. Naming
// STAFF_TEST_MIGRATIONS makes catalogue inference template-clone H001_DB
// migrated instead of replaying every holding migration inside the hook.
beforeAll(async () => {
  await applyMigrations(env.CONTROL_DB, env.CONTROL_TEST_MIGRATIONS);
  await applyMigrations(env.H001_DB, env.STAFF_TEST_MIGRATIONS);
});

it("allows exactly the configured number of concurrent attempts across one PostgreSQL counter", async () => {
  const identity = `${randomUUID()}@example.test`, category = `login-${randomUUID()}`;
  const results = await Promise.allSettled(Array.from({ length: 10 }, (_, index) => iamThrottle(category, index % 2 ? identity.toUpperCase() : identity, 3)));
  expect(results.filter(result => result.status === "fulfilled")).toHaveLength(3);
  const rejected = results.filter(result => result.status === "rejected");
  expect(rejected).toHaveLength(7);
  expect(rejected.every(result => result.status === "rejected" && result.reason.code === "IAM_RATE_LIMIT" && result.reason.status === 429)).toBe(true);
  const key = createHash("sha256").update(category).update(":").update(identity).digest("hex");
  expect(await env.CONTROL_DB.prepare("SELECT attempts FROM iam_throttles WHERE key=?").bind(key).first<number>("attempts")).toBe(10);
});

it("resets only an expired window and isolates independent categories", async () => {
  const category = `login-${randomUUID()}`, identity = `${randomUUID()}@example.test`;
  await iamThrottle(category, identity, 1);
  await expect(iamThrottle(category, identity, 1)).rejects.toMatchObject({ code: "IAM_RATE_LIMIT" });
  const key = createHash("sha256").update(category).update(":").update(identity).digest("hex");
  await env.CONTROL_DB.prepare("UPDATE iam_throttles SET window_start=? WHERE key=?").bind(Date.now() - 300001, key).run();
  await expect(iamThrottle(category, identity, 1)).resolves.toBeUndefined();
  await expect(iamThrottle(`mfa-${category}`, identity, 1)).resolves.toBeUndefined();
  expect(await env.CONTROL_DB.prepare("SELECT attempts FROM iam_throttles WHERE key=?").bind(key).first<number>("attempts")).toBe(1);
});
