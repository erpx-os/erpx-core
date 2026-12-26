import { platformOwnerProjectionSources as financePlatformSources } from "@erpx/finance-server/public/platform-owner-projection-sources";
import { platformOwnerProjectionSources as commercePlatformSources } from "@erpx/commerce-server/public/platform-owner-projection-sources";
import { platformOwnerProjectionSources as posPlatformSources } from "@erpx/pos-server/public/platform-owner-projection-sources";
import { platformOwnerProjectionSources as pmsPlatformSources } from "@erpx/pms-server/public/platform-owner-projection-sources";
import { platformOwnerProjectionSources as people_payrollPlatformSources } from "@erpx/people-payroll-server/public/platform-owner-projection-sources";
import { platformOwnerProjectionSources as identity_accessPlatformSources } from "@erpx/identity-access-server/public/platform-owner-projection-sources";
import { platformOwnerProjectionSources as organizationPlatformSources } from "@erpx/organization-server/public/platform-owner-projection-sources";
import "server-only";
import artifact from "@erpx/platform-catalogue/release-artifact.json";
import {productionScope,legalProductionScope,criteriaForScope,type ReleaseScopeVersion} from "@erpx/platform-catalogue/production-scope";
import {fillReadHead,platformReadHeads} from "./platform-read-heads";
import predicateContract from "./release-predicate-sources.json" with { type: "json" };

/** r23: the currency wrapper, accepted-release predicate and required-gate
 * templates are the last static statement bytes that lived inline here.
 * They now live once in the Rust-owned contract
 * `release-predicate-sources.json` (bound into Rust by
 * `release_predicate.rs`, which renders the same templates); this retained
 * TypeScript generator only fills owner-controlled fragments into them.
 * The pg_catalog engineering fence likewise lives in the Rust-owned
 * `engineering-verification-sources.json` contract. */
const predicateTemplates = predicateContract as {
  readonly currencyPredicate: string;
  readonly acceptedPredicate: string;
  readonly requiredGate: string;
};

export function releaseRevisionTable(scope: ReleaseScopeVersion) {
  return scope === legalProductionScope.version ? 'company_legal_release_revisions' : 'company_release_revisions';
}

/** The single release-acceptance existence guard shared by the version, latest
 * and attachment-owner checks. Kept here once so this parameterized family has
 * one owner-local definition; each caller supplies only its WHERE predicate.
 * The rendered SQL is byte-identical to the former inline copies. */
export function releaseAcceptanceExistsSql(where: string) {
  return releaseTableExistsSql('company_release_acceptances', where);
}

/** The single owner-local one-row `FROM … WHERE …` head shared by every table
 * EXISTS guard and derived-source probe. Both callers previously inlined the
 * same head; this one definition renders byte-identical SQL for each and only
 * FROM, WHERE and their separator vary. Fixed-table wrappers, projection reads,
 * row heads, locks and native reads are unchanged. */
function selectOneFromWhereSql(from: string, where: string, gap = ' ') {
  return fillReadHead(platformReadHeads.selectOneFromWhere, { from, gap, where });
}

/** The parameterized EXISTS select-head shared by the release-configuration
 * guard and the PMS rollout feature-release guard. It composes the shared
 * select-1 head; the rendered SQL stays byte-identical for every caller. */
export function releaseTableExistsSql(from: string, where: string, gap = ' ') {
  return `EXISTS(${selectOneFromWhereSql(from, where, gap)})`;
}

/** The derived-source EXISTS row head shared by the reviews authority guard and
 * the required-permission gate. It composes the same select-1 head with a
 * derived FROM expression; every rendering stays byte-identical. */
export function derivedSourceExistsSql(source: string, alias: string, predicate: string) {
  return selectOneFromWhereSql(`(${source}) ${alias}`, predicate);
}

/** The revision read is the same parameterized row-head as the acceptance read;
 * the scope table is the only difference. It now composes the shared renderer,
 * so callers still supply just a suffix and every rendering stays
 * byte-identical. Row locks select their statement from the native lock-plan
 * registry instead of appending a suffix here. */
export function releaseRevisionReadSql(scope: ReleaseScopeVersion, suffix = '') {
  return releaseAcceptanceRowSql('revision', 'company_id=?', suffix, releaseRevisionTable(scope));
}

/** The single closed head shared by every owner-projection source read. Kept
 * here once so active-branch counts, Company setup reads and currency probes
 * emit byte-identical SQL from one owner-local definition; only columns,
 * projection, alias and predicate vary per caller. */
function projectionSourceHeadSql(columns: string, projection: string, alias: string, predicate: string) {
  return fillReadHead(platformReadHeads.selectProjectionFrom, { columns, projection, alias, predicate });
}

/** The single active-branch count subquery shared by release acceptance guards,
 * inputs reads and the native acceptance predicate. Kept here once so the
 * "exactly one active branch" rule has one owner-local definition. */
export function activeBranchCountSql(companyExpression: string, options: {qualifier?: string; countAlias?: string} = {}) {
  const q = options.qualifier ? `${options.qualifier}.` : '';
  const count = options.countAlias ? `count(*) ${options.countAlias}` : 'count(*)';
  return projectionSourceHeadSql(count, organizationPlatformSources.organization_nodes, options.qualifier ?? 'organization_nodes', `${q}company_id=${companyExpression} AND ${q}kind='branch' AND ${q}status='active'`);
}

/** The single Company setup (business acceptance) projection read shared by
 * release acceptance guards and inputs reads. Kept here once so the accepted
 * setup rule has one owner-local definition. */
export function businessAcceptanceSetupSql(companyExpression: string, options: { columns?: string; acceptedVersion?: string } = {}) {
  const columns = options.columns ?? '1';
  const suffix = options.acceptedVersion ? ` AND status='accepted' AND version=${options.acceptedVersion}` : '';
  return projectionSourceHeadSql(columns, organizationPlatformSources.company_business_acceptance, 'company_business_acceptance', `company_id=${companyExpression}${suffix}`);
}

/** The single latest-acceptance subquery shared by release acceptance guards and
 * the native release predicate. It composes the parameterized row head with an
 * alias and ORDER BY/LIMIT suffix; the rendered SQL stays byte-identical. */
export function latestReleaseIdSql(companyExpression: string, scopeExpression: string) {
  return `(${releaseAcceptanceRowSql('latest.id', `latest.company_id=${companyExpression} AND latest.scope_version=${scopeExpression}`, ' ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1', 'company_release_acceptances latest')})`;
}

/** The single parameterized row-read head shared by the latest-lookup, the base
 * evidence/finance-attachment reads and the revision read. The former acceptance
 * and revision heads were byte-identical apart from the table name, so the table
 * is now a parameter with the acceptance table as its default: every existing
 * caller renders exactly the same SQL, and no duplicate row-head is retained. */
export function releaseAcceptanceRowSql(columns: string, predicate: string, suffix = '', table = 'company_release_acceptances') {
  return fillReadHead(platformReadHeads.selectRowByPredicate, { columns, predicate, suffix, table });
}

/** The latest-acceptance row lookup composes the same byte-identical head with
 * its ORDER BY/LIMIT suffix. */
export function latestReleaseRowSql(columns: string, idPredicate: string) {
  return releaseAcceptanceRowSql(columns, `company_id=? ${idPredicate}`, ' ORDER BY created_at DESC,id DESC LIMIT 1');
}

/** The single THB-currency probe shared by every release-currency source. Kept
 * here once so this parameterized family has one owner-local definition; each
 * caller supplies only its closed source projection and company predicate. The
 * rendered SQL is byte-identical to the former inline copies. */
function thbCurrencyProbeSql(source: string, condition: string) {
  return projectionSourceHeadSql('1', source, 'c', `c.company_id=scope_company.id AND ${condition}`);
}

export async function releaseCurrencyPredicate(companyExpression: string) {
  const finance = await financePlatformSources();
  const commerce = await commercePlatformSources();
  // The scalar wrapper uses a parameter expression exactly once.
  return fillReadHead(predicateTemplates.currencyPredicate, {
    financeProbe: thbCurrencyProbeSql(finance.finance_charts, "c.base_currency<>'THB'"),
    commerceProbe: thbCurrencyProbeSql(commerce.commerce_settings, "c.currency<>'THB'"),
    posProbe: thbCurrencyProbeSql(posPlatformSources.pos_settings, "c.currency<>'THB'"),
    pmsProbe: thbCurrencyProbeSql(pmsPlatformSources.pms_properties, "c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB'"),
    peopleProbe: thbCurrencyProbeSql(people_payrollPlatformSources.hr_pay_groups, "c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB')"),
    companyExpression,
  });
}

export async function acceptedReleasePredicate(companyExpression: string, scope: ReleaseScopeVersion = productionScope.version) {
  if (artifact.softwareVersion === 'unbuilt') return 'FALSE';
  const literal = (value: string) => `'${value.replaceAll("'", "''")}'`;
  const criteria = criteriaForScope(scope).map(row => `(${literal(row.id)},${literal(row.permission)})`).join(',');
  const identityAccess = await identity_accessPlatformSources();
  const requiredGate = fillReadHead(predicateTemplates.requiredGate, {
    assignmentsProjection: identityAccess.assignments,
  });
  return fillReadHead(predicateTemplates.acceptedPredicate, {
    revisionTable: releaseRevisionTable(scope),
    setupProjection: organizationPlatformSources.company_business_acceptance,
    companyExpression,
    scopeLiteral: literal(scope),
    softwareLiteral: literal(artifact.softwareVersion),
    latestReleaseId: latestReleaseIdSql('release.company_id', 'release.scope_version'),
    branchCurrency: scope === productionScope.version ? `AND (${activeBranchCountSql('release.company_id', { qualifier: 'branch' })})=1 AND ${await releaseCurrencyPredicate('release.company_id')}` : '',
    requiredGate: derivedSourceExistsSql(`VALUES ${criteria}`,'AS required(id,permission)', requiredGate),
  });
}
