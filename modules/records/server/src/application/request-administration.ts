import type { resourceRequestRoute } from "@erpx/people-payroll-server/public/expense-routing";
type RequestRow = {id:string;state:string;kind:string;requester_user_id:string;created_by:string};
type RequestDetail = {request:RequestRow;blockedReason:string|null};

interface RequestAdministrationPorts {
  prepare(): Promise<void>;
  owner(): Promise<boolean>;
  list(): Promise<readonly RequestRow[]>;
  detail(id: string): Promise<RequestDetail>;
  route(request: RequestRow): ReturnType<typeof resourceRequestRoute>;
}
export function createRequestAdministrationQuery(ports: RequestAdministrationPorts) {
  return async (record?: string) => {
    await ports.prepare();
    if (!await ports.owner()) return null;
    const rows = record ? [(await ports.detail(record)).request] : (await ports.list()).filter(row => !["draft", "returned", "closed", "cancelled", "rejected"].includes(row.state));
    const details = await Promise.all(rows.map(row => ports.detail(row.id)));
    const issues = record ? details : details.filter(detail => !!detail.blockedReason);
    return Promise.all(issues.map(async detail => ({ ...detail, route: detail.request.kind !== "service" ? await ports.route(detail.request) : null })));
  };
}
