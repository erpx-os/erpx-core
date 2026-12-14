import { expect,it,vi } from "vitest";
import { leavePushForWorkspaceChange } from "@erpx/platform-shared-ui/lib/push-client";

// Permanent pins retained after the TS web-push writers were deleted
// (Rust web-push codec + push_session router own registration/removal;
// owner-level PG behavior is covered by the Rust push suites). The
// browser-client cleanup case and the route-retirement assertion stay.

it("requires prior workspace Push cleanup before a company switch, and keeps same-company navigation",async()=>{
  const current={kind:"holding" as const,holdingSlug:"test",companyId:"company-a"};
  const cleanup=vi.fn(async()=>{});
  await leavePushForWorkspaceChange(current,{holdingSlug:"test",companyId:"company-a"},cleanup);
  expect(cleanup).not.toHaveBeenCalled();
  await leavePushForWorkspaceChange(current,{holdingSlug:"test",companyId:"company-b"},cleanup);
  expect(cleanup).toHaveBeenCalledExactlyOnceWith("test");
  const failed=vi.fn(async()=>{throw new Error("cleanup failed");});
  await expect(leavePushForWorkspaceChange(current,{holdingSlug:"test",companyId:"company-b"},failed))
    .rejects.toThrow("cleanup failed");
});

// OC738: the workplace push/session TS route was deleted; the mounted Rust
// push_session_router owns DELETE /push/session (route behavior is covered by
// the Rust push-session suites).

it("retires the push/session route file to the native push-session router", async () => {
  const { existsSync, readFileSync } = await import("node:fs");
  const { resolve } = await import("node:path");
  const file = "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/push/session/route.ts";
  expect(existsSync(resolve(process.cwd(), file)), file).toBe(false);
  const http = readFileSync(resolve(process.cwd(), "modules/collaboration/server/src/adapters/push_session_http.rs"), "utf8");
  expect(http).toContain("pub fn push_session_router(");
  expect(http).toContain('"/api/v1/holdings/{holding_slug}/push/session"');
  expect(readFileSync(resolve(process.cwd(), "platform/composition/src/private_development_api.rs"), "utf8")).toContain("push_session_http::push_session_router(");
});
