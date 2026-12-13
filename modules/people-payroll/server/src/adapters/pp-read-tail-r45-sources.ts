import 'server-only';
/** Canonical read-only owner projection head builders shared across People Payroll
 * adapters (G4 read-tail r45). Each builder owns one literal pattern copied verbatim
 * from its former inline copies; consumers import it and keep no local copy. Every
 * family is a pure read (no writes, row locks or advisory locks) and is not covered
 * by the r1-r44 canonical modules. Lock-bearing reads, native kinds, cross-owner
 * projections and r1-r44 modules stay untouched. Bind order and call-site binds
 * are unchanged. The people and receipt-marker heads were deleted after their
 * callers moved to native read-plan kinds; they had zero TS callers. */

/** Closed owner engagement projection head; the column list is the only fixed
 * owner fragment and the caller keeps no inline copy. */
export const ppRd45EngagementProjection = (cols: string) =>
  `SELECT ${cols} FROM hr_engagements`;

/** Compensation revision projection head; the column list is the fixed owner
 * fragment and the caller keeps no inline copy. */
export const ppRd45CompRevisionProjection = (cols: string) =>
  `SELECT ${cols} FROM hr_compensation_revisions`;
