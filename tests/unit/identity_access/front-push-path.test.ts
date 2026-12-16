import { describe, expect, it, vi } from "vitest";
import { frontPushLandingPath } from "@erpx/platform-shared-ui/lib/front-host";

describe("Front push landing path", () => {
  it("stays on the Front origin and preserves each authorized scope", () => {
    expect(frontPushLandingPath({ kind: "holding", holdingSlug: "acme" }, "hotel"))
      .toBe("/acme/hotel/holding/notifications");
    expect(frontPushLandingPath({ kind: "branch", holdingSlug: "acme", branchSlug: "bangkok" }, "hotel"))
      .toBe("/acme/hotel/branches/bangkok/notifications");
    expect(frontPushLandingPath({ kind: "department", holdingSlug: "acme", branchSlug: "bangkok", departmentSlug: "rooms" }, "hotel"))
      .toBe("/acme/hotel/branches/bangkok/departments/rooms/notifications");
    expect(frontPushLandingPath({ kind: "department", holdingSlug: "acme", departmentSlug: "rooms" }, "hotel"))
      .toBe("/acme/hotel/departments/rooms/notifications");
  });
  it('uses the Company-first app path on a registered Holding address',()=>{
    vi.stubEnv('ERPX_COMPANY_ADDRESS_ROUTING','acme');
    vi.stubEnv('NEXT_PUBLIC_ERPX_COMPANY_ADDRESS_ROUTING','acme');
    try {
      expect(frontPushLandingPath({kind:'branch',holdingSlug:'acme',branchSlug:'bangkok'},'acme-co','pos')).toBe('/acme-co/bangkok/pos/notifications');
      expect(frontPushLandingPath({kind:'holding',holdingSlug:'acme'},'acme-co','pms')).toBe('/acme-co/pms/notifications');
    } finally {
      vi.unstubAllEnvs();
    }
  });
});
