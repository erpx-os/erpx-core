import { describe, expect, it, vi } from "vitest";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { createPayrollStatutoryApplication, type PayrollStatutoryPorts } from "@erpx/people-payroll-server/application/payroll-statutory";
import { thaiPayrollProfileSchema, thaiPayrollProfileDecisionSchema, type Profile } from "@erpx/people-payroll-server/domain/payroll-statutory";

const actor = { userId: "user-1", companyId: "co-1", holdingId: "h001", branchId: null, departmentId: null } as WorkContext;
const input = thaiPayrollProfileSchema.parse({
    engagementId: "eng-1",
    expectedEngagementVersion: 2,
    taxYear: 2026,
    effectiveFrom: "2026-01-01",
    effectiveTo: "2026-12-31",
    verifiedAnnualDeductionsMinor: 7050000,
    scheduledPaysInYear: 12,
    socialSecurityEligible: true,
    openingThroughDate: "2025-12-31",
    openingTaxableMinor: 24000000,
    openingIrregularMinor: 0,
    openingWithheldMinor: 150000,
    priorIncomeComplete: true,
    evidenceRef: "declared-evidence",
});
const existing: Profile = {
    id: "thai-payroll-profile-command-key-1",
    company_id: "co-1",
    engagement_id: "eng-1",
    tax_year: 2026,
    effective_from: "2026-01-01",
    effective_to: "2026-12-31",
    annual_deductions_minor: 7050000,
    scheduled_pays: 12,
    social_security_eligible: true,
    social_security_exemption_evidence: null,
    opening_through_date: "2025-12-31",
    opening_taxable_minor: 24000000,
    opening_irregular_minor: 0,
    opening_withheld_minor: 150000,
    prior_income_complete: true,
    evidence_ref: "declared-evidence",
    status: "draft",
    created_by: "user-1",
    approved_by: null,
    version: 1,
};

function ports(profile: Profile | null): PayrollStatutoryPorts<string> {
    const repository = {
        countryPack: vi.fn(async () => null),
        payGroup: vi.fn(async () => null),
        guardEmployeeEngagement: vi.fn(() => "guard"),
        insertProfile: vi.fn(async () => "insert"),
        profile: vi.fn(async () => profile),
        lockProfile: vi.fn(() => "lock"),
        guardProfileVersion: vi.fn(() => "guard-version"),
        guardNonOverlappingApproval: vi.fn(() => "guard-overlap"),
        decideProfile: vi.fn(async () => "decide"),
        decisionEvidence: vi.fn(() => "evidence"),
        profiles: vi.fn(async () => ({ results: [] })),
        employees: vi.fn(async () => ({ results: [] })),
        employeeProfiles: vi.fn(async () => ({ results: [] })),
        priorItems: vi.fn(async () => ({ results: [] })),
        lockYtd: vi.fn(() => "lock-ytd"),
        guardEffectivePack: vi.fn(() => "guard-pack"),
        guardApprovedProfile: vi.fn(() => "guard-approved"),
        guardRetainedYtdCount: vi.fn(() => "guard-count"),
        guardRetainedYtdItem: vi.fn(() => "guard-item"),
        run: vi.fn(async () => null),
        items: vi.fn(async () => ({ results: [] })),
        retainedPack: vi.fn(async () => null),
    };
    return {
        clock: { now: () => 42 },
        identifiers: { next: () => "evidence-1" },
        hash: vi.fn(async () => "0".repeat(64)),
        authorize: vi.fn((value: WorkContext) => value),
        prepare: vi.fn(async () => undefined),
        commands: {
            replay: vi.fn(async () => null),
            commit: vi.fn(async (_actor: WorkContext, _key: string, _operation: string, _input: unknown, _id: string, _version: number, result: { id: string; status: string; version: number }) => result),
        },
        repository,
    } as unknown as PayrollStatutoryPorts<string>;
}

describe("createThaiPayrollProfile existing profile handling", () => {
    it("returns the existing matching profile without inserting when the receipt is missing", async () => {
        const fake = ports(existing);
        const result = await createPayrollStatutoryApplication(fake).createThaiPayrollProfile(actor, input, "command-key-1");
        expect(result).toEqual({ id: "thai-payroll-profile-command-key-1", status: "draft", version: 1 });
        expect(fake.commands.commit).not.toHaveBeenCalled();
    });

    it("rejects when the existing profile belongs to a different declaration", async () => {
        const fake = ports({ ...existing, engagement_id: "eng-other" });
        await expect(createPayrollStatutoryApplication(fake).createThaiPayrollProfile(actor, input, "command-key-1")).rejects.toMatchObject({ code: "PAYROLL_PROFILE_ID_CONFLICT" });
        expect(fake.commands.commit).not.toHaveBeenCalled();
    });

    it("inserts when no profile exists for the derived id", async () => {
        const fake = ports(null);
        const result = await createPayrollStatutoryApplication(fake).createThaiPayrollProfile(actor, input, "command-key-1");
        expect(result).toEqual({ id: "thai-payroll-profile-command-key-1", status: "draft", version: 1 });
        expect(fake.commands.commit).toHaveBeenCalledOnce();
    });
});

describe("decideThaiPayrollProfile already-decided handling", () => {
    const reviewer = { ...actor, userId: "reviewer-1" } as WorkContext;
    const decision = thaiPayrollProfileDecisionSchema.parse({ action: "approve", expectedVersion: 1, reason: "reviewed-evidence" });

    it("returns the existing decision without committing again when the receipt is missing", async () => {
        const fake = ports({ ...existing, status: "approved", version: 2, approved_by: "reviewer-1" });
        const result = await createPayrollStatutoryApplication(fake).decideThaiPayrollProfile(reviewer, "thai-payroll-profile-command-key-1", decision, "decide-key-1");
        expect(result).toEqual({ id: "thai-payroll-profile-command-key-1", status: "approved", version: 2 });
        expect(fake.commands.commit).not.toHaveBeenCalled();
    });

    it("rejects when the existing decision belongs to a different reviewer", async () => {
        const fake = ports({ ...existing, status: "approved", version: 2, approved_by: "other-reviewer" });
        await expect(createPayrollStatutoryApplication(fake).decideThaiPayrollProfile(reviewer, "thai-payroll-profile-command-key-1", decision, "decide-key-1")).rejects.toMatchObject({ code: "PAYROLL_PROFILE_CHANGED" });
        expect(fake.commands.commit).not.toHaveBeenCalled();
    });

    it("returns the committed decision when a concurrent commit wins and this commit loses", async () => {
        const fake = ports(existing);
        vi.mocked(fake.repository.profile)
            .mockResolvedValueOnce(existing)
            .mockResolvedValueOnce({ ...existing, status: "approved", version: 2, approved_by: "reviewer-1" });
        vi.mocked(fake.commands.commit).mockRejectedValueOnce(new Error("40001"));
        const result = await createPayrollStatutoryApplication(fake).decideThaiPayrollProfile(reviewer, "thai-payroll-profile-command-key-1", decision, "decide-key-2");
        expect(result).toEqual({ id: "thai-payroll-profile-command-key-1", status: "approved", version: 2 });
        expect(fake.repository.decideProfile).toHaveBeenCalledWith("approved", "approved", "reviewer-1", 42, "thai-payroll-profile-command-key-1", "co-1", 1, "draft");
    });

    it("rethrows the commit failure when the winning decision belongs to another reviewer", async () => {
        const fake = ports(existing);
        vi.mocked(fake.repository.profile)
            .mockResolvedValueOnce(existing)
            .mockResolvedValueOnce({ ...existing, status: "approved", version: 2, approved_by: "other-reviewer" });
        vi.mocked(fake.commands.commit).mockRejectedValueOnce(new Error("40001"));
        await expect(createPayrollStatutoryApplication(fake).decideThaiPayrollProfile(reviewer, "thai-payroll-profile-command-key-1", decision, "decide-key-3")).rejects.toThrow("40001");
    });
});
