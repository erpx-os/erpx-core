/** Byte-identical and closed-variant PMS read-tail r29 SQL shared across owner-local sources.
 * Text only: every consumer keeps its own guards, binds, result type and transaction;
 * nothing is cached or executed here.
 * Locking reads (for update / advisory), r17-r28 constants and the day-report registry are untouched. */
import { pmsOwnerProjectionHeadSql } from './pms-read-tail-r53-sql';

/** Closed bare pms_postings projection with explicit owned columns. */
export const PMS_POSTINGS_PROJECTION_SQL = pmsOwnerProjectionHeadSql('postings');

