"use client";
import { Button, Field, FormLayout, InlineNotice, TextArea, TextInput } from "@erpx/platform-ui/components/foundation";
import { useState } from "react";
import { workFetch } from "@erpx/work-projection-ui/lib/work-fetch";

type AccessChange = {
  field: string;
  action: string;
  sensitive: boolean;
  tags: string[];
};

type PermissionImpact = {
  menuId: string;
  companyId: string;
  assessment: {
    impact: { level: string; reasons: string[] };
    publishedVersion: number;
    draftVersion: number;
  };
  affectedFields: { name: string; sensitive: boolean; added: boolean; removed: boolean }[];
  deniedByChange: AccessChange[];
  gainedByChange: AccessChange[];
  affectedRecords: number;
  recordsExamined: number;
};

export function MenuPermissionImpact({ base }: { base: string }) {
  const [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    [impact, setImpact] = useState<PermissionImpact | null>(null);

  async function check(menuId: string, definitionText: string) {
    let definition: unknown;
    try {
      definition = JSON.parse(definitionText);
    } catch {
      setError("Paste a valid menu definition as JSON.");
      return;
    }
    setBusy(true);
    setError("");
    setImpact(null);
    try {
      const r = await workFetch(`/api/v1${base}/agent/supplementary-menus/${encodeURIComponent(menuId)}/permission-impact`, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "Idempotency-Key": crypto.randomUUID(),
        },
        body: JSON.stringify({ definition }),
      }),
        j = await r.json();
      if (!r.ok) throw new Error(j.error?.message ?? "Unable to check permission impact.");
      setImpact(j.data as PermissionImpact);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Unable to check permission impact.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      {error && <InlineNotice tone="danger" role="alert">{error}</InlineNotice>}
      <FormLayout
        className="ui-panel ui-form-grid"
        onSubmit={(e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          void check(String(f.get("menuId") ?? ""), String(f.get("definition") ?? ""));
        }}
      >
        <h2>Menu permission impact</h2>
        <p>
          Compare a draft menu definition with the published version before publishing.
          Shows which fields change read, write, or export access, who loses access,
          and how many stored records use an affected field.
        </p>
        <Field appearance="standard">
          Menu id
          <TextInput appearance="standard" name="menuId" required />
        </Field>
        <Field appearance="standard">
          Draft definition (JSON)
          <TextArea appearance="standard" name="definition" required minLength={2} />
        </Field>
        <Button appearance="standard" type="submit" clientManaged variant="primary" disabled={busy}>
          Check permission impact
        </Button>
      </FormLayout>
      {impact && (
        <section className="ui-panel" aria-live="polite">
          <h3>
            {impact.menuId} · impact {impact.assessment.impact.level} · published v
            {impact.assessment.publishedVersion} → draft v{impact.assessment.draftVersion}
          </h3>
          <p>Reasons: {impact.assessment.impact.reasons.join(", ") || "none"}</p>
          <p>
            Affected fields: {impact.affectedFields.length === 0
              ? "none"
              : impact.affectedFields.map((f) => `${f.name}${f.sensitive ? " (money)" : ""}${f.added ? " (added)" : ""}${f.removed ? " (removed)" : ""}`).join(", ")}
          </p>
          <p>
            Stored records using an affected field: {impact.affectedRecords} of {impact.recordsExamined} examined
          </p>
          <h4>Denied by this change</h4>
          {impact.deniedByChange.length === 0 ? (
            <p>Nothing loses access.</p>
          ) : (
            <ul>
              {impact.deniedByChange.map((c) => (
                <li key={`${c.field}-${c.action}`}>
                  {c.field} {c.action}{c.sensitive ? " (money field)" : ""} — loses {c.tags.join(", ")}
                </li>
              ))}
            </ul>
          )}
          <h4>Gained by this change</h4>
          {impact.gainedByChange.length === 0 ? (
            <p>Nothing gains access.</p>
          ) : (
            <ul>
              {impact.gainedByChange.map((c) => (
                <li key={`${c.field}-${c.action}`}>
                  {c.field} {c.action}{c.sensitive ? " (money field)" : ""} — gains {c.tags.join(", ")}
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
    </>
  );
}
