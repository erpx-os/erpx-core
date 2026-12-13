import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {marketingPresentationReferences as references} from "@erpx/marketing-server/domain/presentation";
import {createMarketingPresentationApplication} from "@erpx/marketing-server/application/public-form";
import {prepareMarketingCreativeGuards,approvedMarketingCreative} from "@erpx/files-server/public/marketing-creative";
import {checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {withPublicMarketingFormRead} from '@erpx/marketing-server/adapters/public-form-read';
import {nativeMarketingLock} from './native-marketing-read';
import {nativeMarketingGuard} from './native-marketing-guard';
import {readNativePublicFormSource} from './native-public-form-source';
import { LANE40_FORM_CONTENT_ROW, readMarketingLane40ForCompany } from './native-lane-40/client';
function translate(error:unknown):never{if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}
export function marketingPresentationReferences(configuration:unknown){try{return references(configuration);}catch(error){return translate(error);}}
export async function marketingPresentationAssertions(db:SqlDatabase,key:string,companyId:string,configuration:unknown):Promise<SqlStatement[]>{
 const refs=marketingPresentationReferences(configuration),steps:SqlStatement[]=[];
 if(refs.contentAssetId){steps.push(await nativeMarketingLock('marketing-lock-form-content',{assetId:refs.contentAssetId,companyId},db),nativeMarketingGuard(db,key,'form-content','marketing_guard_form_content_exists',[refs.contentAssetId,companyId,refs.contentVersion!]));}
 if(refs.mediaPublicationId)steps.push(...prepareMarketingCreativeGuards(db,key,companyId,refs.mediaPublicationId,refs.contentAssetId!));return steps;
}
function application(db:SqlDatabase,holdingSlug:string){return createMarketingPresentationApplication({
async content(companyId,refs){
  const rows=await readMarketingLane40ForCompany(LANE40_FORM_CONTENT_ROW,companyId,{assetId:refs.contentAssetId!,version:refs.contentVersion!});
  const row=rows[0];
  return row&&typeof row.id==='string'&&typeof row.version==='number'&&typeof row.preview_json==='string'
    ?{id:row.id,version:row.version,preview_json:row.preview_json}:null;},
media:(companyId,refs)=>approvedMarketingCreative(db,companyId,refs.mediaPublicationId!,refs.contentAssetId!),
async form(id){
  return readNativePublicFormSource(holdingSlug,id);},
});}
export async function marketingFormReadiness(db:SqlDatabase,holdingSlug:string,companyId:string,configuration:unknown){try{return await application(db,holdingSlug).readiness(companyId,configuration);}catch(error){return translate(error);}}
async function load(db:SqlDatabase,holdingSlug:string,id:string){
 const database=db;
 const mode=await commercePackageEnforcementMode(),form=await application(database,holdingSlug).load(id);
 await checkPurchasedCapability(database,mode,{companyId:form.company_id,capability:'sales.marketing',purpose:'new-work'});await assertProductionModuleEnabled(database,form.company_id,'marketing');return form;
}
export async function loadPublicMarketingForm(db:SqlDatabase,holdingSlug:string,id:string,submissionKey?:string){try{return await withPublicMarketingFormRead(db,id,submissionKey,database=>load(database,holdingSlug,id));}catch(error){return translate(error);}}
