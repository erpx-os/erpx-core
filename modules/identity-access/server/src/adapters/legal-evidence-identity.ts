import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { planIdentityStatement } from "./native-control-read-plan";
export async function legalEvidenceSamePerson(db: SqlDatabase, companyId: string, actorId: string, authorId: string) { return Boolean(await planIdentityStatement(db, 'pc_legal_evidence_same_person', [actorId, authorId, companyId]).first()); }
