import 'server-only';
import { canEnterManageErpx, currentSession, requireAccountAccess, requirePlatformContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { holdingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { initializeWorkSelection } from '@erpx/work-projection-server/public/work-role-store';
import { workspaceChoices, workspaceChoicesForAssignment } from '@erpx/organization-server/public/workspace-choices';
import { createAccountWorkContext } from '@erpx/identity-access-server/application/account-work-context';
export const accountWorkContext = createAccountWorkContext({ session: currentSession, choices: workspaceChoices, manage: canEnterManageErpx, platform: requirePlatformContext, access: requireAccountAccess,
    selection: async (access, input, assignments, eligible) => { const { write } = await holdingResources(access.scope.holdingId); try { return await initializeWorkSelection(write, input, assignments, eligible, access.requestHeaders); } catch (error) { if (error instanceof ApiError && error.code === 'WORKSPACE_UNAVAILABLE') return null; throw error; } },
    assignmentChoices: async (holdingId, assignmentId) => workspaceChoicesForAssignment(holdingId as Parameters<typeof workspaceChoicesForAssignment>[0], assignmentId), now: Date.now, error: (...args) => new ApiError(...args), apiError: (error): error is ApiError => error instanceof ApiError });
