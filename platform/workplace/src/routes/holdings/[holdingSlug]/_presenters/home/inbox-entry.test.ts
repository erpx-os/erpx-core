import { describe, expect, it } from "vitest";
import { contextLine, firstParam, inboxHref, modeLine } from "./inbox-entry-model";

describe("contextLine", () => {
  it("holding scope shows organization and role", () => {
    expect(contextLine("Acme", { kind: "holding" }, "payroll_approver")).toBe("Acme · payroll_approver");
  });
  it("branch scope adds the branch name", () => {
    expect(contextLine("Acme", { kind: "branch", branchName: "North" }, "payroll_approver")).toBe("Acme · North · payroll_approver");
  });
  it("department scope adds branch and department names", () => {
    expect(contextLine("Acme", { kind: "department", branchName: "North", departmentName: "Sales" }, "payroll_approver")).toBe("Acme · North · Sales · payroll_approver");
  });
  it("department scope without a branch omits it", () => {
    expect(contextLine("Acme", { kind: "department", departmentName: "Sales" }, "payroll_approver")).toBe("Acme · Sales · payroll_approver");
  });
  it("blank parts are dropped", () => {
    expect(contextLine("Acme", { kind: "holding" }, "  ")).toBe("Acme");
  });
});

describe("modeLine", () => {
  it("loopback and contributor profiles are Local", () => {
    expect(modeLine("loopback")).toBe("Local");
    expect(modeLine("contributor")).toBe("Local");
  });
  it("public profiles are Server", () => {
    expect(modeLine("public")).toBe("Server");
    expect(modeLine("oasis-demo-staging")).toBe("Server");
  });
  it("unknown profiles claim no mode", () => {
    expect(modeLine("lan")).toBeNull();
    expect(modeLine("")).toBeNull();
  });
});

describe("firstParam", () => {
  it("takes the first value and trims it", () => {
    expect(firstParam(["  t-1 ", "t-2"])).toBe("t-1");
    expect(firstParam(" t-1 ")).toBe("t-1");
  });
  it("blank or missing values are undefined", () => {
    expect(firstParam("  ")).toBeUndefined();
    expect(firstParam([])).toBeUndefined();
    expect(firstParam(undefined)).toBeUndefined();
  });
});

describe("inboxHref", () => {
  it("carries task and tiles to the inbox origin", () => {
    expect(inboxHref("https://acme.example", "t 1", true)).toBe("https://acme.example/?task=t%201&tiles=1");
  });
  it("omits empty task and disabled tiles", () => {
    expect(inboxHref("https://acme.example", undefined, false)).toBe("https://acme.example/");
  });
  it("falls back to a relative path without an origin", () => {
    expect(inboxHref(undefined, "t-1", false)).toBe("/?task=t-1");
  });
});
