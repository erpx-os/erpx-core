import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import type { HoldingPeopleDirectory } from "@erpx/organization-server/public/holding-people-directory";

/**
 * Byte-parity oracle for the native Holding people-public-directory read.
 * The fixture, field order and SHA-256 below must stay in sync with
 * `payload_matches_the_retired_typescript_output` in
 * `modules/people-payroll/server/src/adapters/holding_directory/http.rs`.
 * Changing either side without the other fails this suite.
 */
const directory: HoldingPeopleDirectory = {
  companies: [{ id: "c1", slug: "acme", name: "Acme" }],
  nodes: [
    {
      id: "n1",
      companyId: "c1",
      kind: "company",
      slug: "acme",
      name: "Acme HQ",
      parentId: null,
      branchId: null,
    },
  ],
  levels: [{ id: "l1", companyId: "c1", code: "L1", name: "One", number: 1 }],
  positions: [
    {
      id: "p1",
      companyId: "c1",
      branchId: null,
      departmentId: null,
      title: "CEO",
      levelId: "l1",
      reportsToPositionId: null,
      isCeo: true,
    },
  ],
  people: [
    {
      id: "e1",
      personId: "person-1",
      userId: "user-1",
      engagementId: "e1",
      companyId: "c1",
      branchId: null,
      departmentId: null,
      positionId: "p1",
      legalName: "Ada Lovelace",
      jobTitle: "CEO",
      workEmail: "ada@example.test",
      workPhone: null,
    },
  ],
};

const expectedBody =
  "{\"data\":{\"companies\":[{\"id\":\"c1\",\"slug\":\"acme\",\"name\":\"Acme\"}],\"nodes\":[{\"id\":\"n1\",\"companyId\":\"c1\",\"kind\":\"company\",\"slug\":\"acme\",\"name\":\"Acme HQ\",\"parentId\":null,\"branchId\":null}],\"levels\":[{\"id\":\"l1\",\"companyId\":\"c1\",\"code\":\"L1\",\"name\":\"One\",\"number\":1}],\"positions\":[{\"id\":\"p1\",\"companyId\":\"c1\",\"branchId\":null,\"departmentId\":null,\"title\":\"CEO\",\"levelId\":\"l1\",\"reportsToPositionId\":null,\"isCeo\":true}],\"people\":[{\"id\":\"e1\",\"personId\":\"person-1\",\"userId\":\"user-1\",\"engagementId\":\"e1\",\"companyId\":\"c1\",\"branchId\":null,\"departmentId\":null,\"positionId\":\"p1\",\"legalName\":\"Ada Lovelace\",\"jobTitle\":\"CEO\",\"workEmail\":\"ada@example.test\",\"workPhone\":null}]}}";

const expectedSha256 =
  "7fdd3261202ff75d9822102d8d7e7ecba59990a6793a542342ee564804a101dc";

describe("holding people-public-directory parity", () => {
  test("serializes the retired TypeScript payload byte-for-byte", () => {
    const body = JSON.stringify({ data: directory });
    expect(body).toBe(expectedBody);
    expect(createHash("sha256").update(body).digest("hex")).toBe(expectedSha256);
  });

  test("Rust oracle still pins this fixture and names this suite", () => {
    const rust = readFileSync(
      new URL(
        "../../../modules/people-payroll/server/src/adapters/holding_directory/http.rs",
        import.meta.url,
      ),
      "utf8",
    );
    expect(rust).toContain(expectedSha256);
    // The Rust oracle stores the payload as an escaped string literal.
    expect(rust).toContain(JSON.stringify(expectedBody).slice(1, -1));
    expect(rust).toContain("tests/unit/organization/holding-people-directory-parity.test.ts");
  });

  test("the retired Next route stays deleted", () => {
    expect(
      existsSync(
        new URL(
          "../../../platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people-public-directory/route.ts",
          import.meta.url,
        ),
      ),
    ).toBe(false);
  });
});
