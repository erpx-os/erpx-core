"use client";

import { useState } from "react";
import { workFetch } from "@erpx/work-projection-ui/public/client";
import styles from "./ezze-demo.module.css";

export type EzzeMetrics = {
  salesCount: number;
  salesMinor: number;
  staffCount: number;
  receivableCount: number;
  receivableMinor: number;
  payableCount: number;
  payableMinor: number;
  updatedAt: number;
};

type ReportState = {
  metrics: EzzeMetrics;
  narrative: { status: "idle" | "missing" | "unauthorized" | "unavailable" } | { status: "generated"; content: string };
};

const count = new Intl.NumberFormat("en-US");
const currency = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" });
const time = new Intl.DateTimeFormat("en-US", {
  dateStyle: "medium", timeStyle: "medium", timeZone: "America/Los_Angeles",
});
const usd = (minor: number) => currency.format(minor / 100);

export function EzzeReport({ initial }: { initial: EzzeMetrics }) {
  const [state, setState] = useState<ReportState>({ metrics: initial, narrative: { status: "idle" } });
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  async function run() {
    setPending(true);
    setError("");
    try {
      const response = await workFetch("/api/v1/holdings/ezze/branches/main/executive/ezze-demo", { method: "POST" }, undefined, "caller");
      const result = await response.json() as { data?: ReportState; error?: { message?: string } };
      if (!response.ok || !result.data) throw new Error(result.error?.message ?? "The briefing request could not be completed.");
      setState(result.data);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "The briefing request could not be completed.");
    } finally {
      setPending(false);
    }
  }
  const { metrics, narrative } = state;
  const cards = [
    { label: "POS sales", value: usd(metrics.salesMinor), detail: `${count.format(metrics.salesCount)} completed orders to date · Main branch` },
    { label: "Active staff", value: count.format(metrics.staffCount), detail: "Current engagements · Main branch" },
    { label: "Draft receivables", value: usd(metrics.receivableMinor), detail: `${count.format(metrics.receivableCount)} · Company-wide` },
    { label: "Draft payables", value: usd(metrics.payableMinor), detail: `${count.format(metrics.payableCount)} · Company-wide` },
  ];
  const byStatus = {
    idle: "",
    missing: "No OpenCode Go API key is configured.",
    unauthorized: "OpenCode Go rejected the configured API key (401).",
    unavailable: "OpenCode Go could not generate a briefing this time.",
  };
  return <main className={styles.report}>
    <a className={styles.back} href="/main/apps">← Back to feed</a>
    <header className={styles.reportHeader}>
      <div>
        <p className={styles.kicker}>Ezze Sushi · Main</p>
        <h1>Live executive report</h1>
        <p>Updated <time dateTime={new Date(metrics.updatedAt).toISOString()}>{time.format(metrics.updatedAt)}</time> · Los Angeles time</p>
      </div>
      <button type="button" onClick={run} className={styles.primary} disabled={pending}>{pending ? "Generating…" : "Generate briefing"}</button>
    </header>
    <dl className={styles.metrics}>
      {cards.map(card => <div className={styles.card} key={card.label}>
        <dt>{card.label}</dt><dd>{card.value}</dd><p>{card.detail}</p>
      </div>)}
    </dl>
    <section className={styles.summary} aria-busy={pending} aria-live="polite">
      <h2>Operations briefing</h2>
      <p>{narrative.status === "generated"
        ? narrative.content
        : `Main branch has completed ${count.format(metrics.salesCount)} orders totaling ${usd(metrics.salesMinor)}. The branch has ${count.format(metrics.staffCount)} active staff. Finance has ${count.format(metrics.receivableCount)} draft receivables and ${count.format(metrics.payableCount)} draft payables.`}</p>
      {error && <p className={styles.model}>{error}</p>}
      {narrative.status === "generated" && <p className={styles.model}>HY4 Flash Free · OpenCode Go</p>}
      {narrative.status !== "generated" && narrative.status !== "idle" && <p className={styles.model}>{byStatus[narrative.status]}</p>}
    </section>
  </main>;
}
