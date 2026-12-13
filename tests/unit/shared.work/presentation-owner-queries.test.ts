import { beforeEach, describe, expect, it, vi } from "vitest";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";

const state = vi.hoisted(() => ({
  db: { identity: "provided Holding database" }, read: { identity: "private read replica" }, files: { identity: "private file store" },
  actor: { userId: "user", holdingId: "holding", companyId: "company", branchId: null },
  holding: vi.fn(), env: vi.fn(), iam: vi.fn(), staff: vi.fn(), booking: vi.fn(),
  settings: vi.fn(), organization: vi.fn(), lifecycle: vi.fn(), management: vi.fn(), project: vi.fn(),
  nativePayment: vi.fn(), provisioning: vi.fn(), bindings: vi.fn(), operations: vi.fn(),
  workspace: vi.fn(),
}));
vi.mock("@erpx/platform-runtime-server/public/runtime", () => ({ holdingResources: state.holding, runtimeEnv: state.env, activeHoldingBindings: state.bindings }));
vi.mock("@erpx/operations-server/public/staff-settings", () => ({ staffSettings: state.settings }));
vi.mock("@erpx/organization-server/public/organization", () => ({ organizationOverview: state.organization }));
vi.mock("@erpx/people-payroll-server/public/people-lifecycle", () => ({ peopleLifecycleData: state.lifecycle }));
vi.mock("@erpx/identity-access-server/public/iam-context", () => ({ iamContext: state.iam }));
vi.mock("@erpx/identity-access-server/public/user-management", () => ({ readManagement: state.management }));
vi.mock("@erpx/work-projection-server/adapters/staff-page", () => ({ staffPage: state.staff }));
vi.mock("@erpx/operations-server/public/staff-tasks", () => ({ getProject: state.project, listTasks: vi.fn(), taskDetail: vi.fn() }));
vi.mock("@erpx/pms-server/public/pms-booking", () => ({ bookingDatabase: state.booking }));
vi.mock("@erpx/pms-server/adapters/native-public-booking-command", () => ({ nativeBookingPaymentStatusCommand: state.nativePayment }));
vi.mock("@erpx/work-projection-server/public/workspace-preferences", () => ({ readWorkspacePreference: state.workspace }));
import { peoplePayrollPresentationQueries } from "@erpx/people-payroll-server/public/presentation-queries";
import { iamPresentationQueries } from "@erpx/identity-access-server/public/presentation-context-queries";
import { staffPresentationQueries } from "@erpx/work-projection-server/public/presentation-context-queries";
import { bookingPaymentPresentationQueries } from "@erpx/pms-server/public/presentation-context-queries";
import { publicBetaEnabled } from "@erpx/platform-runtime-server/public/presentation-configuration";
import { savedWorkspaceForPresentation } from "@erpx/work-projection-server/public/workspace-entry-presentation-query";
const actor = state.actor as unknown as WorkContext;
beforeEach(() => {
  vi.clearAllMocks();
  state.holding.mockResolvedValue({ write: state.db, read: state.read, files: state.files });
  state.env.mockResolvedValue({ CONTROL_DB: state.db, CONTROL_READ_DB: state.read, ERPX_PUBLIC_BETA: "true" });
  state.iam.mockResolvedValue({ db: state.db, actor });
  state.staff.mockResolvedValue({ write: state.db, actor, base: "/holdings/acme", options: { levels: [] }, projects: [], staff: null });
  state.booking.mockResolvedValue(state.db);
  for (const mock of [state.settings, state.organization, state.lifecycle, state.management, state.project, state.workspace]) mock.mockResolvedValue([]);
});

describe("Owner presentation query composition", () => {
  it("keeps Holding acquisition lazy and hides database and file capabilities", async () => {
    const query = await peoplePayrollPresentationQueries("holding");
    expect(state.holding).toHaveBeenCalledExactlyOnceWith("holding");
    expect(state.settings).not.toHaveBeenCalled();
    expect(Object.values(query).every(value => typeof value === "function")).toBe(true);
    expect(query).not.toHaveProperty("write"); expect(query).not.toHaveProperty("read"); expect(query).not.toHaveProperty("files");
    await query.staffSettings(actor);
    expect(state.settings).toHaveBeenCalledExactlyOnceWith(state.db, actor);
  });
  it("passes the same prepared connection across People Organization and Operations reads", async () => {
    const query = await peoplePayrollPresentationQueries("holding");
    state.holding.mockResolvedValue({ write: { identity: "later scope" } });
    await Promise.all([query.staffSettings(actor), query.organizationOverview(actor), query.peopleLifecycleData(actor)]);
    for (const mock of [state.settings, state.organization, state.lifecycle]) expect(mock).toHaveBeenCalledExactlyOnceWith(state.db, actor);
    expect(state.holding).toHaveBeenCalledTimes(1);
  });
  it("propagates resource and reader failures without converting visibility errors", async () => {
    const failure = Error("Holding unavailable"); state.holding.mockRejectedValueOnce(failure);
    await expect(peoplePayrollPresentationQueries("holding")).rejects.toBe(failure);
    const query = await peoplePayrollPresentationQueries("holding"), denied = { status: 403, code: "PERMISSION_REQUIRED" };
    state.organization.mockRejectedValueOnce(denied);
    await expect(query.organizationOverview(actor)).rejects.toBe(denied);
  });
  it("retains the IAM actor and provided native connection while hiding its database", async () => {
    const query = await iamPresentationQueries("acme");
    expect(query.actor).toBe(actor); expect(query).not.toHaveProperty("db");
    await query.queries.readManagement(query.actor);
    expect(state.management).toHaveBeenCalledExactlyOnceWith(state.db, actor);
    expect(state.iam).toHaveBeenCalledExactlyOnceWith("acme");
  });
  it("retains staff page data and lazy cross-owner readers without returning its write handle", async () => {
    const query = await staffPresentationQueries("acme");
    expect(query).toMatchObject({ actor, base: "/holdings/acme", options: { levels: [] }, projects: [], staff: null });
    expect(query).not.toHaveProperty("write"); expect(state.project).not.toHaveBeenCalled();
    await query.queries.getProject(actor, "project");
    expect(state.project).toHaveBeenCalledExactlyOnceWith(state.db, actor, "project");
  });
  it('preserves the default required context call',async()=>{
    await staffPresentationQueries('acme');expect(state.staff).toHaveBeenCalledExactlyOnceWith('acme');
  });
  it('requests optional Project choices explicitly for standalone Tasks without exposing the server-only picker mode',async()=>{
    state.staff.mockResolvedValueOnce({write:state.db,actor,base:'/holdings/acme',options:{levels:[]},projects:[],staff:null,projectPickerStrict:true});
    const query=await staffPresentationQueries('acme',{projectOptions:'optional'});expect(state.staff).toHaveBeenCalledExactlyOnceWith('acme',{projectOptions:'optional'});expect(query).not.toHaveProperty('projectPickerStrict');expect(query).not.toHaveProperty('write');
  });
  it("delegates the booking payment poll to the native owner behind the page shape", async () => {
    const payload = { hotel: { id: "prop-1", name: "Published hotel" }, number: "BOOKING-001", state: "confirmed", paymentState: "received", checkoutUrl: null, managementToken: "management.token", refundState: null, attemptToken: "pay.sig" };
    state.nativePayment.mockResolvedValue(payload);
    const query = await bookingPaymentPresentationQueries("acme");
    expect(Object.keys(query)).toEqual(["bookingPaymentStatus"]);
    expect(state.booking).toHaveBeenCalledExactlyOnceWith("acme");
    await expect(query.bookingPaymentStatus("pay.sig")).resolves.toEqual(payload);
    expect(state.nativePayment).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ get: expect.any(Function) }), "acme", "pay.sig");
    expect(state.nativePayment.mock.calls[0]![0].get("cookie")).toBeNull();
  });
  it("propagates the native payment poll failure and refuses a malformed native payload", async () => {
    const query = await bookingPaymentPresentationQueries("acme");
    const unconfigured = { status: 503, code: "NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_REQUIRED" };
    state.nativePayment.mockRejectedValueOnce(unconfigured);
    await expect(query.bookingPaymentStatus("pay.sig")).rejects.toBe(unconfigured);
    state.nativePayment.mockResolvedValueOnce({ state: "confirmed" });
    await expect(query.bookingPaymentStatus("pay.sig")).rejects.toMatchObject({ status: 503, code: "NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID" });
  });
  it("projects public registration and onboarding scalars without exposing the runtime environment", async () => {
    expect(await publicBetaEnabled()).toBe(true);
    state.env.mockResolvedValueOnce({ CONTROL_DB: state.db, ERPX_PUBLIC_BETA: "false" });
    expect(await publicBetaEnabled()).toBe(false);
  });
  it("reads the saved workspace through the private Control connection with the original account identity", async () => {
    state.workspace.mockResolvedValueOnce({ workspace_path: "/holdings/acme/home" });
    expect(await savedWorkspaceForPresentation("user")).toEqual({ workspace_path: "/holdings/acme/home" });
    expect(state.workspace).toHaveBeenCalledExactlyOnceWith(state.db, "user");
  });
});
