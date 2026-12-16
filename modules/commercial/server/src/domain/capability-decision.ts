import { type CompanyPackageGrant, type CompanyPackageHistoryRight } from "@erpx/commercial-server/domain/packages";

/** Stable across row order and wall-clock ticks; changes at starts/expiry boundaries. */
export function capabilityRevisionSource(companyId: string, grants: readonly CompanyPackageGrant[], now: number, history: readonly CompanyPackageHistoryRight[] = []) {
  return JSON.stringify({ companyId, grants: grants.filter(grant => grant.companyId === companyId)
    .map(grant => [grant.packageId, grant.packageVersion, grant.version, grant.state, grant.startsAt, grant.endsAt,
      grant.startsAt > now ? "future" : grant.endsAt !== null && grant.endsAt <= now ? "expired" : "current"])
    .sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b))),
    history: history.filter(right => right.companyId === companyId)
      .map(right => [right.packageId, right.packageVersion, right.sourceGrantVersion, right.sourceEventId, right.retainedAt, right.retainedAt > now ? "future" : "retained"])
      .sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b))) });
}
