import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {identitySourceSql,planIdentityStatement} from "./native-control-read-plan";
/** Lifecycle-owned review identity only. Standing Organization grants and
 * independent IT preparation do not belong to the People product. The review
 * source is planned by its native zero-bind kind. */
export const peoplePackageReviewSources=()=>identitySourceSql('pc_src_iam_reviews');
export function peoplePackageReviewSourceReadLocks(database:SqlDatabase){return [planIdentityStatement(database,'pc_lock_iam_reviews_share',[])];}
