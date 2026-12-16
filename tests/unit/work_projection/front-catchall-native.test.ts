import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// Owner-local parity pins for the native Front catch-all ingress
// (impl.r16w22.front-catchall). Green before integration: they pin the
// Rust owner surface; TS handler deleted at lead integration (S7).

const root = new URL("../../../", import.meta.url).pathname;
const read = (path: string) => readFileSync(`${root}${path}`, "utf8");

const domain = read("modules/work-projection/server/src/domain/front_catchall.rs");
const application = read(
  "modules/work-projection/server/src/application/front_catchall.rs",
);
const http = read("modules/work-projection/server/src/adapters/front_catchall_http.rs");

describe("native Front catch-all ingress (owner)", () => {
  it("registers the exact wildcard route for GET, POST and PUT", () => {
    expect(http).toContain('"/api/v1/front/{*tail}"');
    for (const verb of ["get(front_get)", "post(front_post)", "put(front_put)"]) {
      expect(http).toContain(verb);
    }
    expect(http).toContain("pub fn front_catch_all_router(");
    expect(read("modules/work-projection/server/src/public/front_catchall.rs")).toContain(
      "front_catch_all_router",
    );
  });

  it("mirrors every retained dispatch branch", () => {
    for (const branch of [
      "RoomChargeReversals",
      "PmsAttachment",
      "TaxDocuments",
      "PmsHome",
      "PosImage",
      "PmsWorkspace",
      "BookingChanges",
      "GuestOperations",
    ]) {
      expect(domain).toContain(branch);
      expect(application).toContain(branch);
    }
    for (const code of [
      "FRONT_NOT_FOUND",
      "FRONT_LOCATION_NOT_FOUND",
      "FRONT_ACCESS_DENIED",
      "FRONT_ROUTE_FORBIDDEN",
      "FRONT_COMMAND_FORBIDDEN",
      "ASSIGNMENT_UNAVAILABLE",
      "NATIVE_POS_COMMAND_REQUIRED",
      "NATIVE_COLLABORATION_UNAVAILABLE",
      "HANDOVER_VERSION_INVALID",
      "FRONT_CONTEXT_CHANGED",
      "IDEMPOTENCY_KEY_REQUIRED",
      "ORIGIN_FORBIDDEN",
    ]) {
      expect(application).toContain(code);
    }
  });

  it("pins the closed native POS command set and attachment kinds", () => {
    expect(domain).toContain('"connection.create"');
    expect(domain).toContain('"room_charge_reversal.reject_pos"');
    expect(domain).toContain("pub fn native_pos_command_required");
    for (const kind of ['"attachment-sets"', '"attachment-links"', '"uploads"']) {
      expect(domain).toContain(kind);
    }
    // `cash.create` joins the closed set at the route, as retained.
    expect(domain).toContain('operation == "cash.create"');
  });

  it("deletes the TS handler at lead integration (S7)", () => {
    expect(existsSync(`${root}${"platform/workplace/src/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route.ts"}`)).toBe(false);
    expect(
      existsSync(`${root}${"apps/pms/src/app/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route.ts"}`),
    ).toBe(false);
    expect(
      existsSync(`${root}${"apps/pos/src/app/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route.ts"}`),
    ).toBe(false);
    const workplace = JSON.parse(
      readFileSync(`${root}platform/workplace/package.json`, "utf8"),
    ) as { exports?: Record<string, string> };
    expect(
      workplace.exports?.[
        "./routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route"
      ],
    ).toBeUndefined();
  });

  it("never falls back to owner SQL inside the ingress", () => {
    expect(application).not.toMatch(/SELECT |INSERT INTO|UPDATE |DELETE FROM/);
    expect(http).not.toMatch(/SELECT |INSERT INTO|UPDATE |DELETE FROM/);
    expect(application).toContain("FrontCatchAllBackend");
  });
});
