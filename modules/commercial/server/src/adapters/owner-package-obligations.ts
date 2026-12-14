import {posAddonPackageObligations} from "@erpx/pos-server/public/addon-package-obligations";
import {pmsAddonPackageObligations} from "@erpx/pms-server/public/addon-package-obligations";
import {hospitalityAddonFinancePackageObligations,lockHospitalityAddonFinancePackageObligationSources} from "@erpx/finance-server/public/hospitality-addon-package-obligations";
import {hospitalityAddonInventoryPackageObligations,lockHospitalityAddonInventoryPackageObligationSources} from "@erpx/inventory-server/public/hospitality-addon-package-obligations";
import {peopleAddonPackageObligations,lockPeopleAddonPackageObligationSources} from "@erpx/people-payroll-server/public/addon-package-obligations";
import {peopleAddonFinancePackageObligations,lockPeopleAddonFinancePackageObligationSources} from "@erpx/finance-server/public/people-addon-package-obligations";
import {performancePackageObligations,lockPerformancePackageObligationSources} from "@erpx/people-payroll-server/public/performance-package-obligations";
import {portalAuthorityPackageObligations,lockPortalAuthorityPackageObligationSources} from "@erpx/customer-authority-server/public/package-obligations";
import {portalCustomerPackageObligations,lockPortalCustomerPackageObligationSources} from "@erpx/customer-360-server/public/package-obligations";
import {ecommercePackageObligations,lockEcommercePackageObligationSources} from "@erpx/ecommerce-server/public/package-obligations";
import {ecommerceSalesPackageObligations,lockEcommerceSalesPackageObligationSources} from "@erpx/sales-server/public/ecommerce-package-obligations";
import {ecommerceInventoryPackageObligations,lockEcommerceInventoryPackageObligationSources} from "@erpx/inventory-server/public/ecommerce-package-obligations";
import {ecommerceFinancePackageObligations,lockEcommerceFinancePackageObligationSources} from "@erpx/finance-server/public/ecommerce-package-obligations";
import {supplyProcurementPackageObligations,lockSupplyProcurementPackageObligationSources} from "@erpx/procurement-server/public/package-obligations";
import {supplyInventoryPackageObligations,lockSupplyInventoryPackageObligationSources} from "@erpx/inventory-server/public/supply-package-obligations";
import {supplyQualityPackageObligations,lockSupplyQualityPackageObligationSources} from "@erpx/quality-server/public/supply-package-obligations";
import {supplyFinancePackageObligations,lockSupplyFinancePackageObligationSources} from "@erpx/finance-server/public/supply-package-obligations";
import {workOperationsPackageObligations,lockWorkOperationsPackageObligationSources} from "@erpx/operations-server/public/work-package-obligations";
import {workCollaborationPackageObligations,lockWorkCollaborationPackageObligationSources} from "@erpx/collaboration-server/public/work-package-obligations";
import {salesPackageObligations,lockSalesPackageObligationSources} from "@erpx/sales-server/public/package-obligations";
import {salesCRMPackageObligations,lockSalesCRMPackageObligationSources} from "@erpx/crm-server/public/sales-package-obligations";
import {salesInventoryPackageObligations,lockSalesInventoryPackageObligationSources} from "@erpx/inventory-server/public/sales-package-obligations";
import {salesFinancePackageObligations,lockSalesFinancePackageObligationSources} from "@erpx/finance-server/public/sales-package-obligations";
import {benefitPackageObligations,lockBenefitPackageObligationSources} from "@erpx/benefits-server/public/package-obligations";
import {benefitPeoplePackageObligations,lockBenefitPeoplePackageObligationSources} from "@erpx/people-payroll-server/public/benefits-package-obligations";
import {benefitFinancePackageObligations,lockBenefitFinancePackageObligationSources} from "@erpx/finance-server/public/benefits-package-obligations";
import {marketingPackageObligations,lockMarketingPackageObligationSources} from "@erpx/marketing-server/public/package-obligations";
import {marketingCRMPackageObligations,lockMarketingCRMPackageObligationSources} from "@erpx/crm-server/public/marketing-package-obligations";
import {marketingFinancePackageObligations,lockMarketingFinancePackageObligationSources} from "@erpx/finance-server/public/marketing-package-obligations";
import {peoplePackageObligations,lockPeoplePackageObligationSources} from "@erpx/people-payroll-server/public/package-obligations";
import {peopleBenefitsPackageObligations,lockPeopleBenefitsPackageObligationSources} from "@erpx/benefits-server/public/people-package-obligations";
import {peopleFinancePackageObligations,lockPeopleFinancePackageObligationSources} from "@erpx/finance-server/public/people-package-obligations";
import {assetPackageObligations,lockAssetPackageObligationSources} from "@erpx/assets-server/public/package-obligations";
import {maintenancePackageObligations,lockMaintenancePackageObligationSources} from "@erpx/maintenance-server/adapters/package-obligations";
import {assetsFinancePackageObligations,lockAssetsFinancePackageObligationSources} from "@erpx/finance-server/public/assets-package-obligations";
import {projectPackageObligations,lockProjectPackageObligationSources} from "@erpx/projects-server/public/package-obligations";
import {projectPeoplePackageObligations,lockProjectPeoplePackageObligationSources} from "@erpx/people-payroll-server/public/project-package-obligations";
import {projectFinancePackageObligations,lockProjectFinancePackageObligationSources} from "@erpx/finance-server/public/project-package-obligations";
import {legalPackageObligations,lockLegalPackageObligationSources} from "@erpx/legal-server/public/package-obligations";
import {talentPackageObligations,lockTalentPackageObligationSources} from "@erpx/talent-server/public/package-obligations";
import {talentPeoplePackageObligations,lockTalentPeoplePackageObligationSources} from "@erpx/people-payroll-server/public/talent-package-obligations";
import {learningPackageObligations,lockLearningPackageObligationSources} from "@erpx/learning-server/public/package-obligations";
import {learningPeoplePackageObligations,lockLearningPeoplePackageObligationSources} from "@erpx/people-payroll-server/public/learning-package-obligations";
import {manufacturingPackageObligations,lockManufacturingPackageObligationSources} from "@erpx/manufacturing-server/public/package-obligations";
import {nativePlanningPackageObligations} from "@erpx/commercial-server/adapters/native-planning-package-obligations";
import {manufacturingQualityPackageObligations,lockManufacturingQualityPackageObligationSources} from "@erpx/quality-server/public/manufacturing-package-obligations";
import {manufacturingInventoryPackageObligations,lockManufacturingInventoryPackageObligationSources} from "@erpx/inventory-server/public/manufacturing-package-obligations";
import {manufacturingFinancePackageObligations,lockManufacturingFinancePackageObligationSources} from "@erpx/finance-server/public/manufacturing-package-obligations";
import { flushFinanceDeferredEffects } from "@erpx/finance-server/public/finance-transactions";
import "server-only";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { supportPackageObligations, lockSupportPackageObligationSources } from "@erpx/support-server/public/package-obligations";
import { posPackageObligations, lockPosPackageObligationSources } from "@erpx/pos-server/public/package-obligations";
import { posFinancePackageObligations, lockPosFinancePackageObligationSources } from "@erpx/finance-server/public/pos-package-obligations";
import { posInventoryPackageObligations, lockPosInventoryPackageObligationSources } from "@erpx/inventory-server/public/pos-package-obligations";
import { pmsPackageObligations, lockPmsPackageObligationSources } from "@erpx/pms-server/public/package-obligations";
import { pmsPosPackageObligations } from "@erpx/pos-server/public/pms-package-obligations";
import { pmsFinancePackageObligations, lockPmsFinancePackageObligationSources } from "@erpx/finance-server/public/pms-package-obligations";
import { pmsInventoryPackageObligations, lockPmsInventoryPackageObligationSources } from "@erpx/inventory-server/public/pms-package-obligations";
import { financePackageObligations, lockFinancePackageObligationSources } from "@erpx/finance-server/public/package-obligations";
import { withPackageSettlementSources, type PackageSettlementSourceLock } from "@erpx/commercial-server/adapters/package-settlement-sources";
import { readPackageObligations, type PackageObligationInput } from "@erpx/commercial-server/adapters/package-obligations";
import { readCompanyPackageGrants } from "@erpx/commercial-server/adapters/package-grants";
import { requiresPackageSettlementReview } from "@erpx/commercial-server/domain/packages";

/** Lifecycle Preview/Apply composes its normal Commercial service in this unit.
 * Additional owners must supply their source locks before registering a package.
 */
type SettlementInput = Pick<PackageObligationInput, "companyId" | "packageId" | "packageVersion">;
const hasOwnerPackageObligationSources = (input: Pick<SettlementInput, "packageId" | "packageVersion">) => input.packageVersion === 1 && ["work", "work-social", "work-messages", "work-routines", "support", "support-portal", "pos", "pos-restaurant", "pos-hotel-charge", "pms", "pms-minibar-linen", "finance", "finance-advanced", "manufacturing", "manufacturing-mrp", "recruit", "legal", "learn", "assets", "assets-preventive", "assets-parts-costs", "projects", "projects-costs", "people", "people-workforce", "people-payroll", "people-expenses", "people-performance", "sales-marketing", "people-benefits", "sales", "supply", "supply-quality", "supply-advanced", "sales-ecommerce", "sales-portal"].includes(input.packageId);
export function withOwnerPackageObligations<Result>(owner: PostgresDatabase,
  input: SettlementInput | readonly SettlementInput[],
  run: (transaction: SqlDatabase) => Promise<Result>,
  finalize?: (transaction: SqlDatabase) => Promise<void>) {
  const inputs: readonly SettlementInput[] = Array.isArray(input) ? input : [input as SettlementInput];
  if (!inputs.length || inputs.some(item => !hasOwnerPackageObligationSources(item) || !item.companyId || item.companyId !== inputs[0].companyId) ||
    new Set(inputs.map(item => item.packageId)).size !== inputs.length)
    throw new Error("PACKAGE_OBLIGATION_SOURCES_REQUIRED");
  const companyId = inputs[0].companyId, sourceLocks: ((lock: PackageSettlementSourceLock) => Promise<void>)[] = [];
  if(inputs.some(item=>["work","work-social","work-routines"].includes(item.packageId)))sourceLocks.push(lock=>lockWorkOperationsPackageObligationSources(owner,lock));
  if(inputs.some(item=>["work","work-social","work-messages","work-routines"].includes(item.packageId)))sourceLocks.push(lock=>lockWorkCollaborationPackageObligationSources(owner,lock));
  if(inputs.some(item=>["supply","supply-quality","supply-advanced"].includes(item.packageId))){
    sourceLocks.push(lock=>lockSupplyProcurementPackageObligationSources(owner,lock),lock=>lockSupplyInventoryPackageObligationSources(owner,lock));
    if(inputs.some(item=>item.packageId!=="supply-advanced"&&["supply","supply-quality"].includes(item.packageId)))sourceLocks.push(lock=>lockSupplyQualityPackageObligationSources(owner,lock));
    sourceLocks.push(lock=>lockSupplyFinancePackageObligationSources(owner,lock));
  }
  // Shared hospitality units acquire native Hotel then POS sources once,
  // before their included Finance/Stock owners, even in a mixed batch.
  if(inputs.some(item=>["pms","pos-hotel-charge","pms-minibar-linen"].includes(item.packageId)))sourceLocks.push(lock=>lockPmsPackageObligationSources(owner,lock));
  if(inputs.some(item=>["pos","pms","pos-restaurant","pos-hotel-charge"].includes(item.packageId)))sourceLocks.push(lock=>lockPosPackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="pos"))sourceLocks.push(lock=>lockPosFinancePackageObligationSources(owner,lock),lock=>lockPosInventoryPackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="pms"))sourceLocks.push(lock=>lockPmsFinancePackageObligationSources(owner,lock),lock=>lockPmsInventoryPackageObligationSources(owner,lock));
  if(inputs.some(item=>["pos-restaurant","pos-hotel-charge","pms-minibar-linen"].includes(item.packageId)))sourceLocks.push(lock=>lockHospitalityAddonFinancePackageObligationSources(owner,lock),lock=>lockHospitalityAddonInventoryPackageObligationSources(owner,lock));
  if (inputs.some(item => ["support","support-portal"].includes(item.packageId))) sourceLocks.push(lock => lockSupportPackageObligationSources(owner, lock));
  if (inputs.some(item => item.packageId === "finance" || item.packageId === "finance-advanced")) sourceLocks.push(lock => lockFinancePackageObligationSources(owner, lock));
  if(inputs.some(item=>item.packageId==="manufacturing"||item.packageId==="manufacturing-mrp"))sourceLocks.push(lock=>lockManufacturingPackageObligationSources(owner,lock),lock=>lockManufacturingQualityPackageObligationSources(owner,lock),lock=>lockManufacturingInventoryPackageObligationSources(owner,lock),lock=>lockManufacturingFinancePackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="learn"))sourceLocks.push(lock=>lockLearningPackageObligationSources(owner,lock),lock=>lockLearningPeoplePackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="recruit"))sourceLocks.push(lock=>lockTalentPackageObligationSources(owner,lock),lock=>lockTalentPeoplePackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="legal"))sourceLocks.push(lock=>lockLegalPackageObligationSources(owner,lock));
  if(inputs.some(item=>["assets","assets-preventive","assets-parts-costs"].includes(item.packageId)))sourceLocks.push(lock=>lockAssetPackageObligationSources(owner,lock),lock=>lockMaintenancePackageObligationSources(owner,lock),lock=>lockAssetsFinancePackageObligationSources(owner,lock));
  if(inputs.some(item=>["projects","projects-costs"].includes(item.packageId)))sourceLocks.push(lock=>lockProjectPackageObligationSources(owner,lock),lock=>lockProjectPeoplePackageObligationSources(owner,lock),lock=>lockProjectFinancePackageObligationSources(owner,lock));
  if(inputs.some(item=>["people","people-workforce"].includes(item.packageId)))sourceLocks.push(lock=>lockPeoplePackageObligationSources(owner,lock),lock=>lockPeopleBenefitsPackageObligationSources(owner,lock),lock=>lockPeopleFinancePackageObligationSources(owner,lock));
  if(inputs.some(item=>["people-payroll","people-expenses"].includes(item.packageId)))sourceLocks.push(lock=>lockPeopleAddonPackageObligationSources(owner,lock),lock=>lockPeopleAddonFinancePackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="people-performance"))sourceLocks.push(lock=>lockPerformancePackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="people-benefits"))sourceLocks.push(lock=>lockBenefitPackageObligationSources(owner,lock),lock=>lockBenefitPeoplePackageObligationSources(owner,lock),lock=>lockBenefitFinancePackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="sales-marketing"))sourceLocks.push(lock=>lockMarketingPackageObligationSources(owner,lock),lock=>lockMarketingCRMPackageObligationSources(owner,lock),lock=>lockMarketingFinancePackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="sales-portal"))sourceLocks.push(lock=>lockPortalAuthorityPackageObligationSources(owner,lock),lock=>lockPortalCustomerPackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="sales-ecommerce"))sourceLocks.push(lock=>lockEcommercePackageObligationSources(owner,lock),lock=>lockEcommerceSalesPackageObligationSources(owner,lock),lock=>lockEcommerceInventoryPackageObligationSources(owner,lock),lock=>lockEcommerceFinancePackageObligationSources(owner,lock));
  if(inputs.some(item=>item.packageId==="sales"))sourceLocks.push(lock=>lockSalesPackageObligationSources(owner,lock),lock=>lockSalesCRMPackageObligationSources(owner,lock),lock=>lockSalesInventoryPackageObligationSources(owner,lock),lock=>lockSalesFinancePackageObligationSources(owner,lock));
  return withPackageSettlementSources(owner, companyId, sourceLocks, async transaction => {
    const before = await readCompanyPackageGrants(transaction, companyId);
    const result = await run(transaction);
    // Own writes and deferred owner projections are not excluded by source
    // SHARE locks. Flush them, then inspect the final image while all fences
    // remain held. A committed receipt replay does not repeat a withdrawal.
    await flushFinanceDeferredEffects(transaction);
    const after = await readCompanyPackageGrants(transaction, companyId);
    for (const item of inputs) {
      const previous = before.find(grant => grant.packageId === item.packageId) ?? null, current = after.find(grant => grant.packageId === item.packageId);
      if (current && current.version !== previous?.version && requiresPackageSettlementReview(previous, current)) {
        const observation = await readOwnerPackageObligations(owner, transaction, { ...item, packageVersion: previous?.packageVersion ?? current.packageVersion, now: Date.now() });
        if (observation.total !== 0) throw new Error("PACKAGE_OBLIGATIONS_REMAIN");
      }
    }
    if (finalize) await finalize(transaction);
    return result;
  });
}

/** Only concrete owner readers are registered. Missing owners remain errors. */
export function readOwnerPackageObligations(owner: PostgresDatabase, transaction: SqlDatabase, input: PackageObligationInput) {
  if(["service","service-parts-assets"].includes(input.packageId))throw new Error("NATIVE_SERVICE_PACKAGE_REQUIRED");
  owner.assertActiveTransaction(transaction);
  return readPackageObligations(transaction, input, {
    ...(["pos-restaurant","pos-hotel-charge","pms-minibar-linen"].includes(input.packageId)&&input.packageVersion===1?{
      ...(input.packageId!=="pms-minibar-linen"?{pos:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>posAddonPackageObligations(owner,database,request)}:{}),
      ...(input.packageId!=="pos-restaurant"?{pms:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>pmsAddonPackageObligations(owner,database,request)}:{}),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>hospitalityAddonFinancePackageObligations(owner,database,request),
      inventory:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>hospitalityAddonInventoryPackageObligations(owner,database,request),
    }:{}),
    ...(["supply","supply-quality","supply-advanced"].includes(input.packageId)&&input.packageVersion===1?{
      ...(input.packageId==="supply"?{procurement:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>supplyProcurementPackageObligations(owner,database,request)}:{}),
      inventory:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>supplyInventoryPackageObligations(owner,database,request),
      ...(input.packageId!=="supply-advanced"?{quality:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>supplyQualityPackageObligations(owner,database,request)}:{}),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>supplyFinancePackageObligations(owner,database,request),
    }:{}),
    ...(["work","work-social","work-messages","work-routines"].includes(input.packageId)&&input.packageVersion===1?{
      collaboration:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>workCollaborationPackageObligations(owner,database,request),
      ...(input.packageId!=="work-messages"?{operations:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>workOperationsPackageObligations(owner,database,request)}:{}),
    }:{}),
    ...(input.packageId==="sales-portal"&&input.packageVersion===1?{
      customer_authority:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>portalAuthorityPackageObligations(owner,database,request),
      customer_360:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>portalCustomerPackageObligations(owner,database,request),
    }:{}),
    ...(input.packageId==="sales-ecommerce"&&input.packageVersion===1?{
      ecommerce:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>ecommercePackageObligations(owner,database,request),
      sales:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>ecommerceSalesPackageObligations(owner,database,request),
      inventory:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>ecommerceInventoryPackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>ecommerceFinancePackageObligations(owner,database,request),
    }:{}),
    ...(input.packageId==="sales"&&input.packageVersion===1?{
      sales:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>salesPackageObligations(owner,database,request),
      crm:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>salesCRMPackageObligations(owner,database,request),
      inventory:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>salesInventoryPackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>salesFinancePackageObligations(owner,database,request),
    }:{}),
    support: (database:SqlDatabase, request:PackageObligationInput & {moduleId:string}) => supportPackageObligations(owner,database,request),
    ...(["people-payroll","people-expenses"].includes(input.packageId)&&input.packageVersion===1?{
      people_payroll:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>peopleAddonPackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>peopleAddonFinancePackageObligations(owner,database,request),
    }:{}),
    ...(input.packageId==="people-performance"&&input.packageVersion===1?{people_payroll:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>performancePackageObligations(owner,database,request)}:{}),
    ...(input.packageId==="people-benefits"&&input.packageVersion===1?{
      benefits:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>benefitPackageObligations(owner,database,request),
      people_payroll:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>benefitPeoplePackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>benefitFinancePackageObligations(owner,database,request),
    }:{}),
    ...(input.packageId==="sales-marketing"&&input.packageVersion===1?{
      marketing:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>marketingPackageObligations(owner,database,request),
      crm:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>marketingCRMPackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>marketingFinancePackageObligations(owner,database,request),
    }:{}),
    ...(["people","people-workforce"].includes(input.packageId)&&input.packageVersion===1?{
      people_payroll:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>peoplePackageObligations(owner,database,request),
      benefits:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>peopleBenefitsPackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>peopleFinancePackageObligations(owner,database,request),
    }:{}),
    ...(["projects","projects-costs"].includes(input.packageId)&&input.packageVersion===1?{
      projects:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>projectPackageObligations(owner,database,request),
      people_payroll:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>projectPeoplePackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>projectFinancePackageObligations(owner,database,request),
    }:{}),
    ...(input.packageId==="learn"&&input.packageVersion===1?{
      learning:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>learningPackageObligations(owner,database,request),
      people_payroll:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>learningPeoplePackageObligations(owner,database,request),
    }:{}),
    ...(input.packageId === "finance" || input.packageId === "finance-advanced" ? {
      finance: (database: SqlDatabase, request: PackageObligationInput & { moduleId: string }) => financePackageObligations(owner, database, request),
    } : {}),
    ...(["manufacturing","manufacturing-mrp"].includes(input.packageId)&&input.packageVersion===1?{
      manufacturing:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>manufacturingPackageObligations(owner,database,request),
      planning:(_database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>nativePlanningPackageObligations(request),
      quality:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>manufacturingQualityPackageObligations(owner,database,request),
      inventory:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>manufacturingInventoryPackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>manufacturingFinancePackageObligations(owner,database,request),
    }:{}),
    ...(input.packageId==="recruit"&&input.packageVersion===1?{
      talent:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>talentPackageObligations(owner,database,request),
      people_payroll:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>talentPeoplePackageObligations(owner,database,request),
    }:{}),
    ...(input.packageId==="legal"&&input.packageVersion===1?{legal:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>legalPackageObligations(owner,database,request)}:{}),
    ...(["assets","assets-preventive","assets-parts-costs"].includes(input.packageId)&&input.packageVersion===1?{
      assets:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>assetPackageObligations(owner,database,request),
      maintenance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>maintenancePackageObligations(owner,database,request),
      finance:(database:SqlDatabase,request:PackageObligationInput & {moduleId:string})=>assetsFinancePackageObligations(owner,database,request),
    }:{}),
    // Included POS handoffs do not certify the full Finance/Stock products or
    // another product's foundation. Register them only for the exact package.
    ...(input.packageId === "pos" && input.packageVersion === 1 ? {
      pos: (database: SqlDatabase, request: PackageObligationInput & { moduleId: string }) => posPackageObligations(owner, database, request),
      finance: (database: SqlDatabase, request: PackageObligationInput & { moduleId: string }) => posFinancePackageObligations(owner, database, request),
      inventory: (database: SqlDatabase, request: PackageObligationInput & { moduleId: string }) => posInventoryPackageObligations(owner, database, request),
    } : {}),
    ...(input.packageId === "pms" && input.packageVersion === 1 ? {
      pms: (database: SqlDatabase, request: PackageObligationInput & { moduleId: string }) => pmsPackageObligations(owner, database, request),
      pos: (database: SqlDatabase, request: PackageObligationInput & { moduleId: string }) => pmsPosPackageObligations(owner, database, request),
      finance: (database: SqlDatabase, request: PackageObligationInput & { moduleId: string }) => pmsFinancePackageObligations(owner, database, request),
      inventory: (database: SqlDatabase, request: PackageObligationInput & { moduleId: string }) => pmsInventoryPackageObligations(owner, database, request),
    } : {}),
  });
}

/** Normal Commercial lifecycle port, using the persisted version in this unit. */
export async function ownerPackageObligations(owner: PostgresDatabase, transaction: SqlDatabase, companyId: string, packageId: string) {
  owner.assertActiveTransaction(transaction);
  const current = (await readCompanyPackageGrants(transaction, companyId)).find(grant => grant.packageId === packageId);
  if (!current) throw new Error("PACKAGE_GRANT_REQUIRED");
  return (await readOwnerPackageObligations(owner, transaction, {
    companyId, packageId, packageVersion: current.packageVersion, now: Date.now(),
  })).total;
}
