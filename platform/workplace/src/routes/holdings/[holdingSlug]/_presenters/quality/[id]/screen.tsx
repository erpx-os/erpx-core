import { createHash } from "node:crypto";
import {QualityEnvironment} from "@erpx/quality-ui/components/quality-purchase-context";
import {qualityPurchaseControls} from "@erpx/quality-server/public/purchases";
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { TimeText } from "@erpx/people-payroll-ui/components/time/time-preference-context";
import { RecordLink as Link } from "@erpx/records-ui/components/record-link";
import { notFound } from "next/navigation";
import { QualityConsole } from "@erpx/records-ui/components/loaders/modules--quality-console";
import { StatusBadge } from "@erpx/platform-ui/components/primitives";
import { OperationSummary } from "@erpx/platform-workplace/components/operation-summary";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { requireWorkContext, publicScope } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { QualityCancellationHistory } from "@erpx/quality-ui/components/quality-cancellation-history";
import { nativeQualityAlerts, nativeQualityCancellationHistory, nativeQualityDetailCore, type NativeQualityDetailCore, type NativeQualityQueueAlert } from "@erpx/quality-ui/public/native-quality";
import { nativeFilesReadAll } from "@erpx/files-server/public/native-files-command";
import { holdingWrite } from "@erpx/platform-workplace/lib/holding-write";
import { accessPage } from "@erpx/work-projection-server/public/page-error";
import styles from "@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/quality/[id]/quality-detail.module.css";

export const dynamic = "force-dynamic";

function formatDate(value: string) {
  return new Intl.DateTimeFormat("en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "Asia/Bangkok",
  }).format(new Date(`${value}T00:00:00Z`));
}


export default async function Page({
  params,
  searchParams,
}: {
  params: Promise<{ holdingSlug: string; id: string }>;
  searchParams: Promise<{ return?: string }>;
}) {
  const { holdingSlug, id } = await params;
  const actor = await requireWorkContext(holdingSlug);
  const base = workspaceBase(publicScope(actor));
  let data: NativeQualityDetailCore;
  let alerts: readonly NativeQualityQueueAlert[];
  let attachments: Record<string, string | number | null>[];
  let cancellationHistory:
    | Awaited<ReturnType<typeof nativeQualityCancellationHistory>>
    | undefined;

  try {
    const native = await nativeQualityDetailCore(holdingSlug, id);
    if (!native)
      throw new ApiError(
        503,
        "NATIVE_QUALITY_UNAVAILABLE",
        "The native Quality service is unavailable.",
      );
    cancellationHistory = await nativeQualityCancellationHistory(holdingSlug, id);
    if (!cancellationHistory)
      throw new ApiError(
        503,
        "NATIVE_QUALITY_UNAVAILABLE",
        "The native Quality service is unavailable.",
      );
    data = native;
    attachments = (
      await nativeFilesReadAll<Record<string, string | number | null>>(
        "RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS",
        [id],
        await holdingWrite(actor.holdingId),
        actor.companyId,
      )
    ).results;
    const queue = await nativeQualityAlerts(holdingSlug);
    if (!queue)
      throw new ApiError(
        503,
        "NATIVE_QUALITY_UNAVAILABLE",
        "The native Quality service is unavailable.",
      );
    alerts = queue.filter((alert) => alert.hold_id === id);
  } catch (error) {
    if (error instanceof ApiError && error.status === 403) {
      return accessPage("permission", actor.holdingSlug);
    }
    if (error instanceof ApiError && error.status === 404) notFound();
    throw error;
  }

  const query = await searchParams;
  const returnQuery = new URLSearchParams(query.return ?? "");
  for (const key of [...returnQuery.keys()]) {
    if (!["view", "q", "queue", "type", "responsibility"].includes(key)) {
      returnQuery.delete(key);
    }
  }
  const returnToWork = returnQuery.size > 0;
  const returnHref = returnToWork
    ? canonicalUiHref(`${base}/work?${returnQuery}`)
    : canonicalUiHref(`${base}/quality`);
  const returnLabel = returnToWork ? "← Back to work" : "← Quality holds";

  const hold = data.hold;
  const status = String(hold.status);
  const complete = ["released", "cancelled", "disposed"].includes(status);
  const blockedReason =
    !complete && status !== "disposition_pending" && !Number(hold.eligibleCount)
      ? "No eligible independent recipient. The Company administrator must assign quality authority."
      : null;
  const nextAction = hold.decision.canDisposition
    ? "Request controlled scrap disposal"
    : hold.decision.canRelease
      ? "Approve release of the passing inspection"
      : hold.decision.canReviewCancellation
        ? "Review cancellation of the incorrect hold"
        : hold.decision.canInspect
          ? "Record an independent inspection"
          : hold.decision.canCancel
            ? "Request cancellation of the incorrect hold"
            : complete
              ? "Review the recorded outcome"
              : status === "disposition_pending"
                ? "Wait for Company Finance to review the controlled scrap"
                : "Wait for an eligible independent Quality reviewer";
  const responsible = complete
    ? "Completed"
    : status === "disposition_pending"
      ? "Company Finance"
      : status === "held" && hold.lastResult === "fail"
        ? "Independent Quality manager"
        : status === "held"
          ? "Quality inspector"
          : "Independent Quality manager";
  const quantity = (Number(hold.heldQuantityMilli ?? 0) / 1000).toLocaleString(
    "en-GB",
    { maximumFractionDigits: 3 },
  );
  const unit = String(hold.productUnit ?? "");
  const scope = hold.serialNumber
    ? `Serial ${String(hold.serialNumber)}`
    : hold.lotCode
      ? `Lot ${String(hold.lotCode)}`
      : "Entire product";

  const purchase=await qualityPurchaseControls(actor,id);
  return (
    <QualityEnvironment purchase={purchase}><div className={`content-stack ${styles.page}`}>
      <Link className={styles.backLink} href={returnHref}>
        {returnLabel}
      </Link>

      <header className={styles.pageHeader}>
        <div>
          <p className={styles.eyebrow}>Quality hold</p>
          <h1>{String(hold.productName)}</h1>
          <p className={styles.headerMeta}>
            {String(hold.warehouseName)} <span aria-hidden="true">·</span> Due{" "}
            {formatDate(String(hold.dueDate))}
          </p>
        </div>
        <StatusBadge appearance="standard" status={status} />
      </header>

      <div className={styles.recordLayout}>
        <div className={styles.contextColumn}>
          <section className={`card ${styles.holdCard}`} aria-labelledby="hold-details-heading">
            <div className={styles.sectionHeading}>
              <h2 id="hold-details-heading">Hold details</h2>
              <span>Version {String(hold.version)}</span>
            </div>

            <dl className={styles.facts}>
              <div>
                <dt>Warehouse</dt>
                <dd>{String(hold.warehouseName)}</dd>
              </div>
              <div>
                <dt>Held quantity</dt>
                <dd>{quantity}{unit ? ` ${unit}` : ""}</dd>
              </div>
              <div>
                <dt>Hold scope</dt>
                <dd>{scope}</dd>
              </div>
              <div>
                <dt>Review due</dt>
                <dd>{formatDate(String(hold.dueDate))}</dd>
              </div>
              {hold.expiryDate && (
                <div>
                  <dt>Stock expiry</dt>
                  <dd>{formatDate(String(hold.expiryDate))}</dd>
                </div>
              )}
            </dl>

            <div className={styles.reason}>
              <span>Reason for hold</span>
              <p>{String(hold.reason)}</p>
            </div>

            <div className={styles.recordMeta}>
              <span>Created by {String(hold.createdBy)}</span>
              {hold.specId && (
                <span>
                  Specification {String(hold.specId)} · version {String(hold.specVersion)}
                </span>
              )}
            </div>

            {status === "cancelled" && (
              <p className={styles.outcome}>
                Cancelled by {String(hold.cancelledBy)} after independent review. This is
                not a passing inspection.
              </p>
            )}
            {status === "released" && (
              <p className={styles.outcome}>
                Released by {String(hold.releasedBy)}: {String(hold.releaseReason)}
              </p>
            )}
            {status === "disposed" && (
              <p className={styles.outcome}>
                Disposed by {String(hold.disposedBy)} through the linked inventory and
                accounting adjustment.
              </p>
            )}
          </section>

          <section
            className={`card ${styles.inspectionSection}`}
            aria-labelledby="inspection-history-heading"
          >
            <div className={styles.sectionHeading}>
              <h2 id="inspection-history-heading">Inspection history</h2>
              <span>
                {data.inspections.length} {data.inspections.length === 1 ? "record" : "records"}
              </span>
            </div>

            {data.inspections.length ? (
              <div className={styles.inspections}>
                {data.inspections.map((inspection) => {
                  const createdAt = Number(inspection.createdAt);
                  const measurements = data.measurements.filter(
                    (measurement) => measurement.inspectionId === inspection.id,
                  );
                  const inspectionAttachments = attachments.filter(
                    (attachment) => attachment.inspection_id === inspection.id,
                  );

                  return (
                    <article className={styles.inspection} key={String(inspection.id)}>
                      <header className={styles.inspectionHeader}>
                        <div>
                          <StatusBadge appearance="standard" status={String(inspection.result)} />
                          <span>Recorded by {String(inspection.inspectedBy)}</span>
                        </div>
                        {Number.isFinite(createdAt) ? <TimeText appearance="standard" value={createdAt} /> : "Time unavailable"}
                      </header>

                      <p className={styles.evidenceText}>{String(inspection.evidence)}</p>

                      {measurements.length > 0 && (
                        <dl className={styles.measurements}>
                          {measurements.map((measurement) => (
                            <div key={String(measurement.id)}>
                              <dt>{String(measurement.label)}</dt>
                              <dd>
                                <strong>
                                  {String(measurement.measuredValue)} {String(measurement.unit)}
                                </strong>
                                <span>
                                  Accepted {measurement.minimum ?? "–"} to{" "}
                                  {measurement.maximum ?? "–"} ·{" "}
                                  {measurement.passed ? "Pass" : "Fail"}
                                </span>
                              </dd>
                            </div>
                          ))}
                        </dl>
                      )}

                      {inspectionAttachments.length > 0 && (
                        <ul className={styles.attachments}>
                          {inspectionAttachments.map((attachment) => (
                            <li key={String(attachment.id)}>
                              <Link href={`/api/v1${base}/attachments/${attachment.id}/content`}>
                                Evidence file · {String(attachment.original_name)}
                              </Link>
                              <details>
                                <summary>File integrity</summary>
                                <code>{String(attachment.checksum_sha256)}</code>
                              </details>
                            </li>
                          ))}
                        </ul>
                      )}

                      <p className={styles.reviewedVersion}>
                        Reviewed hold version {String(inspection.reviewedVersion)}
                      </p>
                    </article>
                  );
                })}
              </div>
            ) : (
              <p className={styles.emptyEvidence}>
                {status === "cancelled"
                  ? "No inspection was performed."
                  : "Awaiting independent inspection."}
              </p>
            )}
          </section>

          {cancellationHistory &&
            (cancellationHistory.items.length > 0 ||
              status === "cancel_pending" ||
              status === "cancelled") && (
              <QualityCancellationHistory
                holdId={id}
                endpoint={`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/quality/${encodeURIComponent(id)}/cancellations`}
                initialPage={cancellationHistory}
                contextResetKey={
                  actor.authority
                    ? createHash("sha256").update(JSON.stringify([
                        actor.holdingId, actor.companyId, actor.branchId, actor.departmentId,
                        actor.userId, actor.assignmentId, actor.authority.sessionId,
                        actor.authority.assignmentVersion, actor.authority.revision,
                      ])).digest("hex")
                    : ""
                }
              />
            )}
        </div>

        <aside className={styles.workflowColumn} aria-label="Quality workflow">
          <OperationSummary
            operation={{
              status,
              responsible,
              currentStep: complete ? null : status.replaceAll("_", " "),
              nextAction,
              blockedReason,
              dueAt: null,
              recordHref: null,
              actionKind: "work",
            }}
          >
            <p className="muted">Review due {formatDate(String(hold.dueDate))}</p>
          </OperationSummary>
          <QualityConsole base={base} detail={data} alerts={alerts} />
        </aside>
      </div>
    </div></QualityEnvironment>
  );
}
