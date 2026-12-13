import 'server-only';
import contract from './pp-read-tail-r18-sources.json' with { type: 'json' };
import { ppRdRound9ProjectionFragment } from './pp-read-tail-round9-sources';
/** Canonical byte-identical read-only owner projections shared across People Payroll
 * adapters (G4 read-tail r18): the two hr_people literals' exact bytes now live in
 * the Rust-owned `pp-read-tail-r18-sources.json` contract (`pp_read_tail_r18_sources`);
 * this adapter carries no statement token for them and keeps the export shape
 * unchanged. The hr_engagements pair stays renderer-built via round-9 (mirrors r19).
 * Pure reads: no writes, locks or binds. */
/** FROM (hr_people projection, alias hr_people) */
export const PP_RD18_HR_PEOPLE_FROM_SQL = contract.ppRd18HrPeopleFrom;
/** The 21-column hr_engagements projection, byte-identical in JOIN and FROM forms. */
const HR_ENGAGEMENT_COLUMNS = '"id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level"';
/** JOIN (21-col hr_engagements projection, alias e) */
export const PP_RD18_HR_ENGAGEMENTS_E_JOIN_SQL = ppRdRound9ProjectionFragment('JOIN', HR_ENGAGEMENT_COLUMNS, 'hr_engagements', 'e');
/** FROM (21-col hr_engagements projection, alias e) */
export const PP_RD18_HR_ENGAGEMENTS_E_FROM_SQL = ppRdRound9ProjectionFragment('FROM', HR_ENGAGEMENT_COLUMNS, 'hr_engagements', 'e');
/** compact quoted hr_people projection */
export const PP_RD18_HR_PEOPLE_PROJ_SQL = contract.ppRd18HrPeopleProj;
