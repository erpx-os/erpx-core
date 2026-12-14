import { describe, expect, it } from "vitest";
import { preparedPostFields, preparedTaskFields } from "@erpx/platform-shared-ui/lib/ai/prepared-work";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

describe("guided intake details in owning forms", () => {
  it("only maps an unambiguous task owner and a real Gregorian date", () => {
    const people = [
      { user_id: "user-1", legal_name: "Alex" },
      { user_id: "user-2", legal_name: "Alex" },
      { user_id: "user-3", legal_name: "Mali" },
    ];
    expect(preparedTaskFields({ title: "  Repair display  ", description: "Check the cable",
      assignee: "Mali", dueDate: "2026-10-12" }, people)).toEqual({
      title: "Repair display", description: "Check the cable", assigneeId: "user-3", dueLocal: "2026-10-12T09:00",
    });
    expect(preparedTaskFields({ assignee: "Alex", dueDate: "2026-02-31" }, people)).toMatchObject({
      assigneeId: null, dueLocal: null,
    });
  });

  it("limits post preparation to message and recognized purpose", () => {
    expect(preparedPostFields({ body: "Team update", purpose: "handover", audience: "company" })).toEqual({
      body: "Team update", purpose: "handover",
    });
    expect(preparedPostFields({ body: "x".repeat(3100), purpose: "publish" })).toEqual({
      body: "x".repeat(3000), purpose: "update",
    });
  });
});

describe("projectsClockCte byte-identical read guards", () => {
  // Fam3 retired the TS projectsClockCte fill; the guard CTEs survive
  // byte-exact inside their registered native reads/fragments.
  const clock = "floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
  const native = readFileSync(resolve(__dirname, "../../../modules/projects/server/src/adapters/native_read_sql.rs"), "utf8");
  it("preserves the metric guard CTE", () => {
    expect(native).toContain(
      `WITH project_metric_clock AS MATERIALIZED (SELECT ${clock} now_ms)`
    );
  });
  it("preserves the product-entry guard CTE", () => {
    expect(native).toContain(
      `WITH project_entry_clock AS MATERIALIZED (SELECT ${clock} now_ms)`
    );
  });
});
