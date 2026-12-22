/** Runtime-only selection of an explicitly bounded origin profile. */
import * as hosts from '@erpx/platform-contracts/holding-hosts';
export * from '@erpx/platform-contracts/holding-hosts';
export function originProfileForEnvironment(environment: NodeJS.ProcessEnv): hosts.OriginProfile {
  if (hosts.oasisDemoStagingEnabled(environment)) return 'oasis-demo-staging';
  if (environment.NODE_ENV === 'development' && (environment.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE === 'loopback' || environment.ERPX_NATIVE_ORIGIN_PROFILE === 'loopback')) return 'loopback';
  return environment.NODE_ENV === 'development' && environment.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE === 'container-localhost' ? 'contributor' : 'public';
}
export function originProfile(): hosts.OriginProfile {
  return originProfileForEnvironment({
    NODE_ENV: process.env.NODE_ENV,
    NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE: process.env.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE,
    ERPX_NATIVE_ORIGIN_PROFILE: process.env.ERPX_NATIVE_ORIGIN_PROFILE,
    ERPX_OASIS_DEMO_STAGING: process.env.ERPX_OASIS_DEMO_STAGING,
    ERPX_ENVIRONMENT: process.env.ERPX_ENVIRONMENT,
    ERPX_PRODUCT_ENVIRONMENT: process.env.ERPX_PRODUCT_ENVIRONMENT,
  });
}
export function contributorOriginProfile() { return originProfile() === 'contributor'; }
export function activeHoldingHosts() { return hosts.activeHoldingHosts(originProfile()); }
export function accountDevelopmentOrigin() { return hosts.accountDevelopmentOrigin(originProfile()); }
export function contributorExactOrigin(host: string | null | undefined) { return hosts.contributorExactOrigin(host, originProfile()); }
export function holdingHostForHost(host: string | null | undefined) { return hosts.holdingHostForHost(host, originProfile()); }
export function holdingHostForSlug(slug: string) { return hosts.holdingHostForSlug(slug, originProfile()); }
export function holdingOrigin(slug: string) { return hosts.holdingOrigin(slug, originProfile()); }
export function holdingAudience(host: string | null | undefined) { return hosts.holdingAudience(host, originProfile()); }
export function companyAddressRouting(holdingSlug:string) {
  const setting=typeof window==='undefined'
    ? process.env.ERPX_COMPANY_ADDRESS_ROUTING
    : process.env.NEXT_PUBLIC_ERPX_COMPANY_ADDRESS_ROUTING;
  return setting==='enabled'||setting===holdingSlug;
}
export function parseHoldingRoute(holdingSlug: string, pathname: string) { return hosts.parseHoldingRoute(holdingSlug, pathname, originProfile(), companyAddressRouting(holdingSlug)); }
export function holdingUiUrl(value: string, company?: string) { return hosts.holdingUiUrl(value, company, originProfile(), companyAddressRouting(/^\/holdings\/([^/]+)/.exec(new URL(value,'https://owner.invalid').pathname)?.[1]??'')); }
export function holdingPublicUiUrl(value: string) { return hosts.holdingPublicUiUrl(value, originProfile()); }
export function holdingFrontUiUrl(value: string, app: 'pos'|'pms') { return hosts.holdingFrontUiUrl(value, app, originProfile(), companyAddressRouting(/^\/(?:front\/)?([^/]+)/.exec(new URL(value,'https://owner.invalid').pathname)?.[1]??'')); }

/** A Holding login must return to its public app path, rather than the
 * standalone Front address used by the internal page rewrite. */
export function frontSignInReturnPath(next: string, app: 'pos' | 'pms', host: string | null) {
  const holding = holdingHostForHost(host);
  if (!holding) return next;
  const mapped = holdingFrontUiUrl(next, app);
  if (!mapped) return next;
  const target = new URL(mapped);
  return target.host === host ? target.pathname + target.search + target.hash : next;
}
