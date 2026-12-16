import type { PermissionActor, RoleRevision } from "@erpx/platform-contracts/iam";
import type { IdentityError } from "@erpx/identity-access-server/application/authorization";
export type IamAuthorityMember = {
    status: string;
    login_policy: string;
    version: number;
    person_id: string | null;
    principal_id: string;
    enabled: boolean;
    observed_at: number;
    connection_status: string;
};
interface IamAuthorityPorts {
    role(companyId: string, id: string): Promise<RoleRevision | null>;
    member(companyId: string, userId: string): Promise<IamAuthorityMember | null>;
    person(companyId: string, userId: string): Promise<string | null>;
    aliases(companyId: string, personId: string): Promise<string[]>;
    emergency(companyId: string, userId: string, sessionId: string, now: number): Promise<{
        expires_at: number;
    } | null>;
    hrAppointment(companyId: string, userId: string, now: number): Promise<{
        version: number;
    } | null>;
    now(): number;
    error: IdentityError;
}
export function createIamAuthority(ports: IamAuthorityPorts) { return async (companyId: string, userId: string, roleId: string, sessionId?: string): Promise<NonNullable<PermissionActor['iam']>> => { const [role, member] = await Promise.all([ports.role(companyId, roleId), ports.member(companyId, userId)]); if (!role)
    throw ports.error(403, 'ROLE_UNAVAILABLE', 'This role is unavailable.'); if (member && member.status !== 'active')
    throw ports.error(403, 'IDENTITY_SUSPENDED', 'This identity no longer has access to this company.'); if (member?.login_policy === 'directory' && (!member.enabled || member.connection_status !== 'active' || member.observed_at <= ports.now() - 300000))
    throw ports.error(403, 'DIRECTORY_ACCESS_UNAVAILABLE', 'Your directory access needs a successful refresh. Contact your administrator.'); const personId = member?.person_id ?? (companyId === 'platform' ? null : await ports.person(companyId, userId)), aliases = personId ? await ports.aliases(companyId, personId) : []; let emergencyUntil: number | null = null; if (member?.login_policy === 'emergency') {
    const elevation = await ports.emergency(companyId, userId, sessionId ?? '', ports.now());
    if (!elevation)
        throw ports.error(403, 'EMERGENCY_ACCESS_REQUIRED', 'Verify MFA and activate a temporary emergency session in account security.');
    emergencyUntil = Number(elevation.expires_at);
} const hrAppointment = companyId === 'platform' ? null : await ports.hrAppointment(companyId, userId, ports.now()), permissions = effectiveAuthorityPermissions(roleId, role.permissions, !!hrAppointment); return { personUserIds: [...new Set([userId, ...aliases])], emergencyUntil, roleRevision: role.revision, identityVersion: member?.version ?? 0, permissions, hrAppointmentVersion: hrAppointment?.version, grantablePermissions: role.grantablePermissions, principalId: member?.principal_id ?? `local:${userId}`, personId, freshUntil: member?.login_policy === 'directory' ? Number(member.observed_at) + 300000 : null }; }; }
export function effectiveAuthorityPermissions(roleId: string, permissions: readonly string[], hasHrAppointment: boolean) {
  const appointment = ["people.read", "people.manage", "leave.policy.manage", "module.people_payroll.read"];
  const base = roleId === "hr_admin" && !hasHrAppointment ? permissions.filter(permission => !appointment.includes(permission)) : [...permissions];
  return hasHrAppointment ? [...new Set([...base, ...appointment])] : base;
}
