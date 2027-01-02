"use client";
import {RoutineSchedules} from "@erpx/operations-ui/components/routine-schedule-controls";
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";

import { Button, Field, Select, TextArea, TextInput } from "@erpx/platform-ui/components/foundation";

import { useEffect, useLayoutEffect, useRef, useState, type ComponentProps } from "react";
import { PreferredDateTimeField } from "@erpx/people-payroll-ui/components/time/preferred-date-time-field";
import { TimeText } from "@erpx/people-payroll-ui/components/time/time-preference-context";
import { useStaffCommand } from "@erpx/work-projection-ui/components/use-staff-command";

import type { StaffPerson } from "@erpx/operations-server/public/staff-policy";
import type {TaskDetail,TaskRow,ProjectRow} from '@erpx/operations-server/public/staff-tasks';
import type { TemplateRow } from "@erpx/operations-server/public/routines";
import type {ApprovalView} from '@erpx/workflow-server/public/approvals';
import {
  AttachmentPanel,
  type AttachmentPanelChange,
} from "@erpx/files-ui/components/attachment-panel";
import { type UiAppearance } from "@erpx/platform-ui/components/foundation";

export type StaffOptions = {
  people: StaffPerson[];
  levels: {
    id: string;
    name: string;
    rank: number;
    level_number?: number | null;
    active: number;
    version: number;
    code: string;
  }[];
  departments: {
    id: string;
    display_name: string;
    person_id: string | null;
    version: number | null;
    head_name: string;
  }[];
};
type StaffPickerOptions={
 people:readonly Pick<StaffPerson,'user_id'|'legal_name'|'department_id'|'level_id'|'level_name'>[];
 levels:readonly Pick<StaffOptions['levels'][number],'id'|'name'|'rank'>[];
 departments:readonly Pick<StaffOptions['departments'][number],'id'|'display_name'>[];
};
export function StaffPicker({ appearance = "legacy",
  label,
  value,
  onChange,
  options,
  exclude = [],
  required = true,
}: ({
  label: string;
  value: string;
  onChange: (value: string) => void;
  options: StaffPickerOptions;
  exclude?: string[];
  required?: boolean;
}) & { appearance?: UiAppearance }) {
  const [department, setDepartment] = useState(""),
    [level, setLevel] = useState("");
  const seen = new Set<string>(),
    people = options.people.filter((p) => {
      if (seen.has(p.user_id)) return false;
      seen.add(p.user_id);
      return true;
    });
  const visible = people.filter(
    (p) =>
      !exclude.includes(p.user_id) &&
      (!department || p.department_id === department) &&
      (!level || (level === "unset" ? !p.level_id : p.level_id === level)),
  );
  const selected = people.find((p) => p.user_id === value);
  return (
    <fieldset data-ui-appearance={appearance} className="staff-picker">
      <legend data-ui-appearance={appearance}>{label}</legend>
      <div data-ui-appearance={appearance} className={appearance === "standard" ? "ui-form-grid" : "business-form"}>
        <Field appearance={appearance}>
          Department filter
          <Select appearance={appearance} value={department} onChange={(e) => setDepartment(e.target.value)}>
            <option data-ui-appearance={appearance} value="">All departments</option>
            {options.departments.map((d) => (
              <option data-ui-appearance={appearance} key={d.id} value={d.id}>
                {d.display_name}
              </option>
            ))}
          </Select>
        </Field>
        <Field appearance={appearance}>
          Level filter
          <Select appearance={appearance} value={level} onChange={(e) => setLevel(e.target.value)}>
            <option data-ui-appearance={appearance} value="">All levels</option>
            <option data-ui-appearance={appearance} value="unset">Not set</option>
            {options.levels.map((l) => (
              <option data-ui-appearance={appearance} key={l.id} value={l.id}>
                {l.name} · rank {l.rank}
              </option>
            ))}
          </Select>
        </Field>
      </div>
      <Field appearance={appearance}>
        {label}
        <Select appearance={appearance} value={value} onChange={(e) => onChange(e.target.value)} required={required}>
          <option data-ui-appearance={appearance} value="">Choose staff</option>
          {value && !visible.some((p) => p.user_id === value) && (
            <option data-ui-appearance={appearance} value={value}>{selected?.legal_name ?? "Unavailable staff"} · selected</option>
          )}
          {visible.map((p) => (
            <option data-ui-appearance={appearance} key={p.user_id} value={p.user_id}>
              {p.legal_name} · {p.level_name ?? "Not set"}
            </option>
          ))}
        </Select>
      </Field>
    </fieldset>
  );
}
export function Approvers({ appearance = "legacy",
  label,
  values,
  onChange,
  options,
  exclude,
}: ({
  label: string;
  values: string[];
  onChange: (values: string[]) => void;
  options: StaffPickerOptions;
  exclude: string[];
}) & { appearance?: UiAppearance }) {
  return (
    <fieldset data-ui-appearance={appearance}>
      <legend data-ui-appearance={appearance}>{label}</legend>
      {values.map((value, index) => (
        <div data-ui-appearance={appearance} className="staff-step" key={index}>
          <StaffPicker appearance={appearance}
            label={`Step ${index + 1} approver`}
            value={value}
            onChange={(user) => onChange(values.map((v, i) => (i === index ? user : v)))}
            options={options}
            exclude={[...exclude, ...values.filter((_, i) => i !== index)]}
          />
          <div data-ui-appearance={appearance} className={appearance === "standard" ? "ui-form-actions" : "form-actions"}>
            <Button appearance={appearance}
              variant="secondary"
              type="button"

              disabled={index === 0}
              onClick={() => {
                const next = [...values];
                [next[index - 1], next[index]] = [next[index], next[index - 1]];
                onChange(next);
              }}
            >
              Move step {index + 1} up
            </Button>
            <Button appearance={appearance}
              variant="ghost"
              type="button"

              onClick={() => onChange(values.filter((_, i) => i !== index))}
            >
              Remove step {index + 1}
            </Button>
          </div>
        </div>
      ))}
      <Button appearance={appearance}
        variant="secondary"
        type="button"

        disabled={values.length >= 20}
        onClick={() => onChange([...values, ""])}
      >
        Add {label.toLowerCase()} step
      </Button>
    </fieldset>
  );
}
export function TaskActions({ appearance = "legacy", base, detail }: ({ base: string; detail: TaskDetail }) & { appearance?: UiAppearance }) {
  const { send, busy, error } = useStaffCommand(base),
    [note, setNote] = useState(detail.task.completion_note),
    [evidence, setEvidence] = useState<AttachmentPanelChange>({
      setId: null,
      links: [],
      readyCount: 0,
      requiredCount: 0,
      bindable: true,
    });
  const ordinaryTask =
    detail.task.template_id === null &&
    detail.task.schedule_id === null &&
    detail.task.start_approvers_json === "[]" &&
    detail.task.completion_approvers_json === "[]";
  const labels: Record<string, string> = {
    submit: "Submit task",
    start: "Start work",
    "save-progress": "Save progress",
    complete: ordinaryTask ? "Mark complete" : "Submit completion",
    approve: "Approve current step",
    reject: "Reject with reason",
    cancel: "Cancel task",
  };
  const actions = detail.permittedActions.filter((a) => labels[a]);
  const canUpload =
    detail.permittedActions.includes("edit") ||
    detail.permittedActions.includes("save-progress") ||
    (ordinaryTask && detail.task.state === "ready" && detail.permittedActions.includes("complete"));
  const activeEvidence = evidence.links.filter(
    (link) => !["withdrawn", "expired"].includes(link.linkState),
  );
  const hasEvidence = activeEvidence.length > 0,
    evidencePending = hasEvidence && !evidence.bindable;
  const evidenceActions = new Set(["submit", "save-progress", "complete"]);
  return (
    <>
      {(actions.length > 0 || detail.blockedReason) && (
        <section data-ui-appearance={appearance} className={appearance === "standard" ? "ui-panel" : "card"}>
          <h2 data-ui-appearance={appearance}>Next action</h2>
          {detail.blockedReason && (
            <p data-ui-appearance={appearance} className="notice" role="status">
              Blocked: {detail.blockedReason}
            </p>
          )}
          {actions.length > 0 && (
            <>
              <Field appearance={appearance}>
                {ordinaryTask
                  ? "Completion note (optional; cancellation needs a reason)"
                  : "Completion or decision note"}
                <TextArea appearance={appearance}
                  aria-label="Completion or decision note"
                  value={note}
                  onChange={(e) => setNote(e.target.value)}
                  maxLength={10000}
                />
              </Field>
              <div data-ui-appearance={appearance} className={appearance === "standard" ? "ui-form-actions" : "form-actions"}>
                {actions.map((action) => (
                  <Button appearance={appearance}
                    clientManaged type="submit"
                    variant="plain"
                    key={action}
                    className={`button ${["reject", "cancel", "save-progress"].includes(action) ? "secondary" : ""}`}
                    disabled={
                      busy || evidencePending || (hasEvidence && !evidenceActions.has(action))
                    }
                    onClick={() =>
                      void send(`staff-tasks/${detail.task.id}/transition`, {
                        action,
                        expectedVersion: detail.task.version,
                        note,
                        attachmentSetIds:
                          hasEvidence &&
                          evidence.bindable &&
                          evidence.setId &&
                          evidenceActions.has(action)
                            ? [evidence.setId]
                            : [],
                      })
                    }
                  >
                    {labels[action]}
                  </Button>
                ))}
              </div>
            </>
          )}
          {error && (
            <p data-ui-appearance={appearance} role="alert" className="error">
              {error}
            </p>
          )}
        </section>
      )}
      <section data-ui-appearance={appearance} className={appearance === "standard" ? "ui-panel" : "card"}>
        <AttachmentPanel appearance={appearance}
          key={`${detail.task.id}:${detail.task.version}`}
          base={base}
          targetType="staff_task"
          targetId={detail.task.id}
          expectedTargetVersion={detail.task.version}
          componentKind="action"
          componentRef={`task:${detail.task.state}`}
          purposeKey="task_evidence"
          title="Task evidence"
          description="Attach clean photos or documents to the next submit, progress, or completion action. Bound evidence cannot be replaced in place."
          visibility="Available only to people who may read this task. A revoked delegate loses access immediately."
          readOnly={!canUpload}
          frozen={!canUpload}
          showHistory
          onChange={setEvidence}
        />
        {evidencePending && (
          <p data-ui-appearance={appearance} className="notice" role="status">
            Wait for every selected file to pass security scanning before changing the task.
          </p>
        )}
        {hasEvidence && evidence.bindable && (
          <p data-ui-appearance={appearance} className="notice" role="status">
            Clean evidence will be locked to the next supported task action.
          </p>
        )}
        {detail.attachments.length > 0 && (
          <details data-ui-appearance={appearance}>
            <summary data-ui-appearance={appearance}>Legacy task attachments</summary>
            {detail.attachments.map((file) => (
              <a data-ui-appearance={appearance}
                className={appearance === "standard" ? "ui-record-item" : "row"}
                key={file.id}
                href={`/api/v1${base}/attachments/${file.id}/content`}
              >
                {file.original_name} · {Math.ceil(file.bytes / 1024)} KB
              </a>
            ))}
          </details>
        )}
      </section>
    </>
  );
}
export function TaskDelegationControls({ appearance = "legacy",
  base,
  detail,
  options,
}: ({
  base: string;
  detail: TaskDetail;
  options: StaffPickerOptions;
}) & { appearance?: UiAppearance }) {
  const { send, busy, error } = useStaffCommand(base),
    canDelegate = detail.permittedActions.includes("delegate"),
    [defaultExpiry] = useState(() => Date.now() + 86_400_000),
    [delegate, setDelegate] = useState(""),
    [reason, setReason] = useState(""),
    [revokeReason, setRevokeReason] = useState("");
  const timestamp = (value: number) => <TimeText appearance={appearance} value={value} />;
  return (
    <section data-ui-appearance={appearance} className={appearance === "standard" ? "ui-panel" : "card"}>
      <h2 data-ui-appearance={appearance}>Temporary delegation</h2>
      {detail.delegation ? (
        <>
          <p data-ui-appearance={appearance} className="notice">
            This task is delegated to <strong data-ui-appearance={appearance}>{detail.delegation.delegate_name}</strong> until{" "}
            {timestamp(detail.delegation.expires_at)}.
          </p>
          <p data-ui-appearance={appearance} className="muted">Reason: {detail.delegation.reason}</p>
          {canDelegate && (
            <form data-ui-appearance={appearance}
              className={appearance === "standard" ? "ui-form-grid" : "business-form"}
              onSubmit={(event) => {
                event.preventDefault();
                void send(
                  `staff-tasks/${detail.task.id}/delegate/revoke/${detail.delegation!.id}`,
                  {
                    expectedVersion: detail.task.version,
                    reason: revokeReason,
                  },
                ).then((result) => {
                  if (result) setRevokeReason("");
                });
              }}
            >
              <Field appearance={appearance}>
                Reason for revoking
                <TextArea appearance={appearance}
                  value={revokeReason}
                  onChange={(event) => setRevokeReason(event.target.value)}
                  minLength={3}
                  maxLength={2000}
                  required
                />
              </Field>
              <Button appearance={appearance} clientManaged type="submit" variant="secondary" disabled={busy}>
                Revoke delegation
              </Button>
            </form>
          )}
        </>
      ) : canDelegate ? (
        <form data-ui-appearance={appearance}
          className={appearance === "standard" ? "ui-form-grid" : "business-form"}
          onSubmit={(event) => {
            event.preventDefault();
            void send(`staff-tasks/${detail.task.id}/delegate`, {
              delegateUserId: delegate,
              expiresAt: String(new FormData(event.currentTarget).get("expiry")),
              expectedVersion: detail.task.version,
              reason,
            });
          }}
        >
          <Field appearance={appearance}>
            Delegate to
            <Select appearance={appearance} value={delegate} onChange={(event) => setDelegate(event.target.value)} required>
              <option data-ui-appearance={appearance} value="">Choose active staff</option>
              {options.people
                .filter(
                  (person, index, people) =>
                    people.findIndex((candidate) => candidate.user_id === person.user_id) ===
                      index && person.user_id !== detail.task.assignee_user_id,
                )
                .map((person) => (
                  <option data-ui-appearance={appearance} key={person.user_id} value={person.user_id}>
                    {person.legal_name}
                  </option>
                ))}
            </Select>
          </Field>
          <PreferredDateTimeField appearance={appearance}
            name="expiry"
            label="Expires"
            required
            initialInstant={defaultExpiry}
          />
          <Field appearance={appearance}>
            Reason
            <TextArea appearance={appearance}
              value={reason}
              onChange={(event) => setReason(event.target.value)}
              minLength={3}
              maxLength={2000}
              required
            />
          </Field>
          {error && (
            <p data-ui-appearance={appearance} className="error" role="alert">
              {error}
            </p>
          )}
          <Button appearance={appearance} clientManaged type="submit" variant="primary" disabled={busy || !delegate}>
            Delegate task
          </Button>
        </form>
      ) : (
        <p data-ui-appearance={appearance} className="muted">
          No active delegation. The creator or project owner can temporarily assign coverage.
        </p>
      )}
      {error && detail.delegation && (
        <p data-ui-appearance={appearance} className="error" role="alert">
          {error}
        </p>
      )}
      {detail.delegationHistory.length > 0 && (
        <details data-ui-appearance={appearance}>
          <summary data-ui-appearance={appearance}>Delegation history</summary>
          {detail.delegationHistory.length === 50 && (
            <p data-ui-appearance={appearance} className="muted">Showing the 50 most recent delegations.</p>
          )}
          <ol data-ui-appearance={appearance}>
            {detail.delegationHistory.map((entry) => (
              <li data-ui-appearance={appearance} key={entry.id}>
                <p data-ui-appearance={appearance}>
                  <strong data-ui-appearance={appearance}>{entry.delegate_name}</strong> · {entry.status}
                </p>
                <p data-ui-appearance={appearance}>
                  Delegated by {entry.delegator_name} from {timestamp(entry.starts_at)} until{" "}
                  {timestamp(entry.expires_at)}.
                </p>
                <p data-ui-appearance={appearance}>Reason: {entry.reason}</p>
                {entry.status === "revoked" && (
                  <p data-ui-appearance={appearance}>
                    Revoked by {entry.revoked_by_name}{" "}
                    {entry.revoked_at ? <>at {timestamp(entry.revoked_at)}</> : ""}. Reason:{" "}
                    {entry.revoke_reason ?? "No reason retained for this earlier revocation."}
                  </p>
                )}
              </li>
            ))}
          </ol>
        </details>
      )}
    </section>
  );
}
export function RoutineScheduleControls(props:ComponentProps<typeof RoutineSchedules>){return <RoutineSchedules {...props}/>;}
export function RerouteControl({ appearance = "legacy",
  base,
  approval,
  version,
  options,
}: ({
  base: string;
  approval: ApprovalView;
  version: number;
  options: StaffOptions;
}) & { appearance?: UiAppearance }) {
  const { send, busy, error } = useStaffCommand(base),
    [user, setUser] = useState("");
  if (!approval.instance || !approval.currentApprover) return null;
  return (
    <details data-ui-appearance={appearance} className={appearance === "standard" ? "ui-panel" : "card"}>
      <summary data-ui-appearance={appearance}>Administratively reroute current step</summary>
      <form data-ui-appearance={appearance}
        onSubmit={(e) => {
          e.preventDefault();
          void send(`approvals/${approval.instance!.id}/reroute`, {
            approverUserId: user,
            expectedVersion: version,
            instanceVersion: approval.instance!.version,
            reason: new FormData(e.currentTarget).get("reason"),
          });
        }}
      >
        <StaffPicker appearance={appearance}
          label="Replacement approver"
          value={user}
          onChange={setUser}
          options={options}
        />
        <Field appearance={appearance}>
          Rerouting reason
          <TextArea appearance={appearance} name="reason" minLength={3} maxLength={2000} required />
        </Field>
        <Button appearance={appearance} clientManaged type="submit" variant="secondary" disabled={busy}>
          Record rerouting
        </Button>
        {error && (
          <p data-ui-appearance={appearance} role="alert" className="error">
            {error}
          </p>
        )}
      </form>
    </details>
  );
}
export function StaffTaskLinks({ appearance = "legacy", base }: ({ base: string }) & { appearance?: UiAppearance }) {
  return (
    <nav data-ui-appearance={appearance} className={appearance === "standard" ? "ui-form-actions" : "form-actions"} aria-label="Staff work">
      <UiActionLink appearance={appearance} variant="secondary" href={canonicalUiHref(`${base}/work?type=staff_task`)}>
        Tasks
      </UiActionLink>
      <UiActionLink appearance={appearance} variant="secondary" href={canonicalUiHref(`${base}/projects`)}>
        Projects
      </UiActionLink>
    </nav>
  );
}

export function ReadNotification({ appearance = "legacy", base, id }: ({ base: string; id: string }) & { appearance?: UiAppearance }) {
  const { send, busy, error } = useStaffCommand(base);
  return (
    <span data-ui-appearance={appearance}>
      <Button appearance={appearance}
        clientManaged type="submit"
        variant="ghost"

        disabled={busy}
        onClick={() => void send(`staff/notifications/${id}/read`, {})}
      >
        Mark read
      </Button>
      {error && <span data-ui-appearance={appearance} role="alert">{error}</span>}
    </span>
  );
}
