export type RecordField = {
    key: string;
    label: string;
    type: string;
    value: string | number | boolean;
    options?: string[];
};
export type WorkspaceRecord = {
    moduleId: string;
    id: string;
    sectionId: string;
    title: string;
    description: string;
    status: "draft" | "in_review" | "approved" | "completed" | "rejected";
    fields: RecordField[];
    version: number;
    createdBy: string;
    updatedAt: number;
};
export type RecordRow = {
    module_id: string;
    id: string;
    section_id: string;
    title: string;
    description: string;
    status: WorkspaceRecord["status"];
    fields_json: string;
    version: number;
    created_by: string;
    updated_at: number;
};
export type RecordScopeSelection = {
    companyId: string;
    branchId: string | null;
    departmentId: string | null;
    args: string[];
};
