import { expect, it, vi } from "vitest";

const posPost = vi.hoisted(() => vi.fn(async () => new Response(JSON.stringify({ data: { id: "job" } }), { status: 200, headers: { "content-type": "application/json" } })));
vi.mock("@erpx/pos-ui/routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route", () => ({ POST: posPost }));
import { POST } from "@erpx/product-admin-ui/routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route";

const context = (path: string[]) => ({ params: Promise.resolve({ holdingSlug: "ezze", path }) });
const request = () => new Request("https://ezze-dev.jesadakorn.com/api/v1/holdings/ezze/pos/connection/refresh", { method: "POST" });

it("forwards only the two Company Stripe provider operations", async () => {
  for (const path of [["connection", "create"], ["connection", "refresh"]]) {
    const response = await POST(request(), context(path));
    expect(response.status).toBe(200);
  }
  expect(posPost).toHaveBeenCalledTimes(2);
});

it("does not expose other POS owner commands through the admin app", async () => {
  for (const path of [["payment", "retry"], ["sale", "complete"], ["settings", "save"]]) {
    const response = await POST(request(), context(path));
    expect(response.status).toBe(404);
  }
  expect(posPost).not.toHaveBeenCalled();
});
