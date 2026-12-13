import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NativeSupplierBillLinkContentError } from "@erpx/files-server/public/native-attachments";
import { GET as byLinkId } from "../../../platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/attachment-links/[linkId]/content/route";

const mocks = vi.hoisted(() => ({
  legacyContent: vi.fn(),
  sharedLinkContent: vi.fn(),
  actor: { companyId: "company", holdingId: "h001", authority: {}, iam: {} },
}));

vi.mock("server-only", () => ({}));
vi.mock("@erpx/identity-access-server/public/authorization", () => ({
  requireWorkContext: () => mocks.actor,
}));
vi.mock("../../../platform/runtime/server/src/public/runtime", () => ({
  holdingResources: () => ({ write: {}, files: {} }),
}));
vi.mock("@erpx/files-server/public/attachments/service", () => ({
  attachmentContent: mocks.legacyContent,
}));
vi.mock("@erpx/files-server/public/native-attachments", async (importOriginal) => ({
  ...await importOriginal<typeof import("@erpx/files-server/public/native-attachments")>(),
  nativeAttachmentReadConfiguration: () => ({}),
  createNativeAttachmentReadClient: () => ({
    sharedLinkContent: mocks.sharedLinkContent,
  }),
}));
vi.mock("../../../modules/projects/ui/src/public/native-project-wbs-page", () => ({
  nativeProjectsFailure: vi.fn(),
}));

const linkContext = { params: Promise.resolve({ holdingSlug: "acme", linkId: "bill-link" }) };

describe("Supplier Bill link content route", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.stubEnv("ERPX_NATIVE_ATTACHMENT_COMMAND_CONFIG", "{}");
  });

  afterEach(() => vi.unstubAllEnvs());

  it("keeps exact Supplier Bill quarantine status on the link URL", async () => {
    mocks.sharedLinkContent.mockRejectedValue(new NativeSupplierBillLinkContentError(
      "ATTACHMENT_NOT_AVAILABLE", 423, "The file is still quarantined or was rejected.",
    ));
    const response = await byLinkId(
      new Request("https://acme.example.test/api/v1/holdings/acme/attachment-links/bill-link/content"),
      linkContext,
    );
    expect(response.status).toBe(423);
    expect((await response.json()).error.code).toBe("ATTACHMENT_NOT_AVAILABLE");
    expect(mocks.legacyContent).not.toHaveBeenCalled();
  });
});
