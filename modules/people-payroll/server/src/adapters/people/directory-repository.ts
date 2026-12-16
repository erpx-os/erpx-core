import {peoplePayrollFinalOwnerProjections as organizationFinalOwnerProjections} from "@erpx/organization-server/public/people-payroll-final-owner-projections";
const organizationFinalSources=organizationFinalOwnerProjections();
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { type PersonRow, type DirectorySelection, type SelectedPersonRow } from '@erpx/people-payroll-server/domain/directory-projection';
import { createDirectoryProjectionApplication, type DirectoryProjectionRepository } from '@erpx/people-payroll-server/application/directory-projection';
import { peopleDirectoryAssignmentFacts } from '@erpx/identity-access-server/public/directory-projection-facts';
import { peopleDirectoryHierarchyFacts } from '@erpx/organization-server/public/directory-projection-facts';
import {nativePeoplePayrollReadAll} from '../native-people-payroll-read';
export type {DirectorySelection} from "@erpx/people-payroll-server/domain/directory-projection";

function application(database: SqlDatabase) {
    const repository: DirectoryProjectionRepository = { readDirectoryFacts1(...args) { return peopleDirectoryAssignmentFacts(database).readDirectoryFacts1(...args); },
        readDirectoryFacts7(value: (string | null)[]) {
            return nativePeoplePayrollReadAll<PersonRow>('people_payroll_rd_directory_archived',value,database);
        },
        readDirectoryFacts8(id: string) {
            return nativePeoplePayrollReadAll<SelectedPersonRow>('people_payroll_rd_directory_selected_current',[id],database).then(result=>result.results[0]??null);
        },
        readDirectoryFacts9(value: (string | null)[], id: string) {
            return nativePeoplePayrollReadAll<SelectedPersonRow>('people_payroll_rd_directory_selected_archived',[...value,id],database).then(result=>result.results[0]??null);
        },
        readDirectoryFacts10(...args) { return peopleDirectoryHierarchyFacts(database).readDirectoryFacts10(...args); },
        readDirectoryFacts11(...args) { return peopleDirectoryHierarchyFacts(database).readDirectoryFacts11(...args); },
        readDirectoryFacts12(...args) { return peopleDirectoryHierarchyFacts(database).readDirectoryFacts12(...args); },
        readDirectoryFacts13(...args) { return peopleDirectoryHierarchyFacts(database).readDirectoryFacts13(...args); } };
    return createDirectoryProjectionApplication({ repository, clock: { now: Date.now } });
}
export async function directoryAssignmentActive(write: SqlDatabase, actor: WorkContext) { return application(write).directoryAssignmentActive(actor); }
export async function readArchivedPeopleDirectory(write: SqlDatabase, actor: WorkContext) { return application(write).readArchivedPeopleDirectory(actor); }
export async function readDirectorySelection(write: SqlDatabase, actor: WorkContext, selection: DirectorySelection, includeArchived: boolean) { return application(write).readDirectorySelection(actor, selection, includeArchived); }
