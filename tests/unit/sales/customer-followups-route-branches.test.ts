import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath = 'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/customer-followups/route.ts';
const route = read(routePath);
const gate = read('platform/composition/src/private_development_api.rs');
const followupsHttp = read('modules/sales/server/src/adapters/followups_http.rs');
const strictClient = read('modules/sales/ui/src/public/native-sales-followups.ts');
const workspaceHttp = read('modules/sales/server/src/adapters/native_r3_followup_workspace/http.rs');
const workspaceDomain = read('modules/sales/server/src/adapters/native_r3_followup_workspace/domain.rs');

describe('customer-followups route branch ownership', () => {
  it('keeps the shared handler file (no wholesale deletion)', () => {
    expect(existsSync(resolve(root, routePath))).toBe(true);
  });

  it('repoints only the GET branch to the native workspace router, proven mounted', () => {
    expect(route).not.toContain('customerFollowupWorkspace');
    expect(route).not.toContain('@erpx/sales-server/public/customer-followups');
    expect(route).toContain('nativeCustomerFollowupWorkspace');
    expect(route).toContain('ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG');
    expect(route).toContain("'x-erpx-context-company':actor.companyId");
    expect(route).toContain("'x-erpx-context-user':actor.userId");
    expect(route).toContain("'x-erpx-workspace-branch',actor.branchId");
    expect(route).toContain("'x-erpx-workspace-department',actor.departmentId");
    expect(route).toContain("headers.set('origin',origin)");
    expect(route).toContain("ApiError(503,'NATIVE_SALES_FOLLOWUPS_UNAVAILABLE'");
    expect(workspaceDomain).toContain('pub const WORKSPACE_PATH: &str = "/api/v1/holdings/{holding_slug}/customer-followups"');
    expect(workspaceHttp).toContain('.route(WORKSPACE_PATH, get(read))');
    expect(gate).toContain('native_r3_followup_workspace::router_for_holdings');
  });

  it('keeps the collection GET solely on the native_r3 workspace router (no duplicate)', () => {
    expect(followupsHttp).not.toContain('get(workspace_handler)');
    expect(followupsHttp).toContain('workspace_router_builds_without_duplicate_get_route');
    expect(strictClient).toContain('nativeCustomerFollowupWorkspaceRead');
    expect(strictClient).toContain("'x-erpx-context-user': actor.userId");
    expect(strictClient).toContain("transport('GET', url, headers, new Uint8Array()");
  });

  it('keeps both POST branches on the native follow-up bridge untouched', () => {
    expect(route).toContain('nativeCreateCustomerFollowup');
    expect(route).toContain('nativeChangeCustomerFollowup');
    expect(route).toContain('ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG') ;
    expect(route).toContain("'ORIGIN_FORBIDDEN'");
    expect(route).toContain("'COMMAND_KEY_REQUIRED'");
  });

  it('extracts the browser body id into the change path and forwards only the remaining keys', () => {
    expect(route).toContain('const{id,...rest}=input');
    expect(route).toContain('nativeChangeCustomerFollowup(a,id,rest,key');
    expect(route).not.toContain('nativeChangeCustomerFollowup(a,input.id,input,key');
  });
});
