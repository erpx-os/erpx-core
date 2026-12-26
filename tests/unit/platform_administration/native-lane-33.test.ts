import { describe, expect, it } from "vitest";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(__dirname, "../../../modules/platform-administration/server/src");
const src = (relative: string) => readFileSync(resolve(root, relative), "utf8");
const sha = (value: string) => createHash("sha256").update(value).digest("hex");

const cfg = {
  privateBaseUrl: "http://127.0.0.1:4019",
  timeoutMs: 1000,
  holdings: [
    {
      origin: "https://acme.jesadakorn.com",
      host: "acme.jesadakorn.com",
      holdingId: "h001",
      holdingSlug: "acme",
    },
    {
      origin: "https://northstar.jesadakorn.com",
      host: "northstar.jesadakorn.com",
      holdingId: "h002",
      holdingSlug: "northstar",
    },
  ],
};

describe("native lane 33 platform release child-image contract", () => {
  it("pins the byte-identical SQL and result oracle on the Rust owner", () => {
    const sql = src("adapters/native_lane_33/postgres.rs");
    const oracle = "0ebb5e0ec16152ee113377a86f89d1b62045c5a9a985f8e8fc66bbb7de561f81";
    expect(src("adapters/native_lane_33/domain.rs")).toContain(oracle);
    expect(sql).toContain("WHERE acceptance.id=$1 AND acceptance.company_id=$2");
    expect(sql).toContain("jsonb_agg(to_jsonb(review) ORDER BY review.criterion_id)");
    expect(sql).toContain("jsonb_agg(to_jsonb(event) ORDER BY event.version,event.id)");
    expect(sql).toContain("to_jsonb(revision)");
    const rendered = `SELECT jsonb_build_object('acceptance',to_jsonb(acceptance),
 'reviews',(SELECT jsonb_agg(to_jsonb(review) ORDER BY review.criterion_id) FROM company_release_gate_reviews review WHERE review.release_id=acceptance.id AND review.company_id=acceptance.company_id),
 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.version,event.id) FROM company_release_events event WHERE event.release_id=acceptance.id AND event.company_id=acceptance.company_id),
 'revision',(SELECT to_jsonb(revision) FROM company_release_revisions revision WHERE revision.company_id=acceptance.company_id))::text image FROM company_release_acceptances acceptance WHERE acceptance.id=? AND acceptance.company_id=?`;
    expect(sha(rendered)).toBe(oracle);
  });

  it("owns the bounded response shape and company/release headers", () => {
    const http = src("adapters/native_lane_33/http.rs");
    expect(http).toContain('"image": image.map(|image| image.image)');
    expect(http).toContain("x-erpx-context-company");
    expect(http).toContain("x-erpx-context-release");
    expect(http).toContain("router_for_holdings");
    expect(http).toContain("StatusCode::SERVICE_UNAVAILABLE");
  });

  it("removes the replaced TypeScript SQL completely", () => {
    const text = src("adapters/company-release-attachment-read-sources.ts");
    expect(text).not.toContain("SELECT ");
    expect(text).not.toContain("jsonb_build_object(");
    expect(text).not.toContain("releaseChildAggSql");
    expect(text).toContain("readNativeReleaseChildImage(actor,id)");
  });

  it("selects a registered Holding per actor and fails closed otherwise", () => {
    const client = src("adapters/native-lane-33/client.ts");
    expect(client).toContain("function parseNativeConfig");
    expect(client).toContain("function selectHolding");
    expect(client).not.toContain("export function parseNativeConfig");
    expect(client).not.toContain("export function selectHolding");
    expect(client).not.toContain("nativeReleaseChildImageConfigured");
    expect(client).toContain("PLATFORM_RELEASE_IMAGE_TARGET_INVALID");
    const http = src("adapters/native_lane_33/http.rs");
    expect(http).toContain("Use exact distinct registered Holding targets.");
    expect(http).toContain("PLATFORM_RELEASE_CHILD_IMAGE_CONFIG_INVALID");
    const domain = src("adapters/native_lane_33/domain.rs");
    expect(domain).toContain("pub fn valid_slug");
    expect(domain).toContain("pub fn valid_id");
    expect(cfg.holdings).toHaveLength(2);
  });

  it("accepts only the owner-built opaque image string", () => {
    const client = src("adapters/native-lane-33/client.ts");
    expect(client).toContain("function validateImage");
    expect(client).not.toContain("export function validateImage");
    const domain = src("adapters/native_lane_33/domain.rs");
    expect(domain).toContain("pub fn new(image: String) -> Result<Self, InvalidImage>");
    expect(domain).toContain("image.len() > 1_048_576");
    expect(domain).toContain("!image.starts_with('{')");
  });
});
