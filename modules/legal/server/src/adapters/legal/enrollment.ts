import "server-only";
import { SignJWT, jwtVerify } from "jose";
import { runtimeEnv, holdingBindingBySlug, holdingResources } from "../../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { createLegalEnrollmentAccess } from "@erpx/legal-server/application/enrollment";
import { legalEnrollmentAudience } from "@erpx/legal-server/domain/enrollment";
import {legalEnrollmentReadPlan} from '@erpx/legal-server/adapters/portal-purchases';
import {nativeLegalReadFirst} from '../native-legal-read';
export function enrollmentToken(secret: string, slug: string, shareId: string, expiresAt: number) { return new SignJWT({ slug, shareId }).setProtectedHeader({ alg: "HS256" }).setAudience(legalEnrollmentAudience).setIssuedAt().setExpirationTime(Math.floor(expiresAt / 1000)).sign(new TextEncoder().encode(secret)); }
export async function enrollmentAccess(token: string) {
  const env = await runtimeEnv();
  return createLegalEnrollmentAccess({ verify: async token => (await jwtVerify(token, new TextEncoder().encode(env.BETTER_AUTH_SECRET), { algorithms: ["HS256"], audience: legalEnrollmentAudience })).payload, clock: { now: () => Date.now() }, error: (status, code, message) => new ApiError(status, code, message), load: async slug => {
    const binding = await holdingBindingBySlug(slug), { write } = await holdingResources(binding.id);
    return { resource: { write, env }, share: async (id, now) => { const plan = await legalEnrollmentReadPlan({open:'legal_rd_enrollment_share_open',enf:'legal_rd_enrollment_share_enf',prod:'legal_rd_enrollment_share_prod',eng:'legal_rd_enrollment_share_eng'}); if (!plan) throw new ApiError(500, 'NATIVE_LEGAL_READ_PLAN_INVALID', 'The native Legal read plan was invalid.'); return nativeLegalReadFirst<{ email: string; id: string }>(plan.kind, [id, now, ...plan.extra], write); } };
  } })(token);
}
