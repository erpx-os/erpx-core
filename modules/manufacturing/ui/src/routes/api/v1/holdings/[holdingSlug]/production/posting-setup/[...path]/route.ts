import {manufacturingExistingPostingSetup,confirmExistingManufacturingPostingSetup,manufacturingExistingPostingSetupSchema} from '@erpx/commerce-server/public/manufacturing-existing-posting-setup';
import {requireWorkContext} from '@erpx/identity-access-server/public/authorization';
import {requestPublicOrigin} from '@erpx/manage-erpx-server/public/public-origin';
import {ApiError,errorResponse} from '@erpx/platform-runtime-server/public/http';
import {createManufacturingPostingChart,createManufacturingPostingAccount,createManufacturingPostingPeriod,confirmManufacturingPostingRate,manufacturingPostingChartSchema,manufacturingPostingAccountSchema,manufacturingPostingPeriodSchema,manufacturingPostingRateSchema} from '@erpx/finance-server/public/manufacturing-posting-prerequisites';
import {nativeManufacturingPostingPrerequisites} from '@erpx/manufacturing-ui/adapters/server/native-manufacturing-posting-prerequisites';
import {manufacturingPostingProfiles,manufacturingPostingProfileSchema,manufacturingPostingProfileDecisionSchema} from '@erpx/manufacturing-server/public/posting-profiles';
import {nativeAccountingProfileCommand,nativeManufacturingWave3Available} from '@erpx/manufacturing-ui/adapters/server/native-manufacturing-wave3';
type Context={params:Promise<{holdingSlug:string;path:string[]}>};
const headers={'Cache-Control':'private, no-store'};
const missing=()=>new ApiError(404,'NOT_FOUND','Manufacturing setup action not found.');
const failure=(error:unknown)=>{const response=errorResponse(error);response.headers.set('Cache-Control',headers['Cache-Control']);return response;};
export async function GET(request:Request,context:Context){
 try{const {holdingSlug,path}=await context.params,actor=await requireWorkContext(holdingSlug);if(path.length!==1||!['prerequisites','profiles','existing'].includes(path[0]))throw missing();return Response.json({data:path[0]==='existing'?await manufacturingExistingPostingSetup(actor):path[0]==='profiles'?await manufacturingPostingProfiles(actor):await nativeManufacturingPostingPrerequisites(request,actor,holdingSlug)},{headers});}catch(error){return failure(error);}
}
export async function POST(request:Request,context:Context){
 try{
  const origin=request.headers.get('origin');if(origin&&origin!==requestPublicOrigin(request))throw new ApiError(403,'ORIGIN_FORBIDDEN','Use the application origin for this action.');
  const {holdingSlug,path}=await context.params,actor=await requireWorkContext(holdingSlug);if(!(path.length===1&&['charts','accounts','periods','rates','profiles'].includes(path[0])||path.length===2&&path[0]==='existing'&&path[1]==='confirm'||path.length===3&&path[0]==='profiles'&&path[2]==='decide'))throw missing();
  const key=request.headers.get('Idempotency-Key');if(!key)throw new ApiError(422,'COMMAND_KEY_REQUIRED','Idempotency-Key is required.');const input=await request.json();let data;
  if(path[0]==='existing')data=await confirmExistingManufacturingPostingSetup(actor,manufacturingExistingPostingSetupSchema.parse(input),key);
  else if(path[0]==='charts')data=await createManufacturingPostingChart(actor,manufacturingPostingChartSchema.parse(input),key);
  else if(path[0]==='accounts')data=await createManufacturingPostingAccount(actor,manufacturingPostingAccountSchema.parse(input),key);
  else if(path[0]==='periods')data=await createManufacturingPostingPeriod(actor,manufacturingPostingPeriodSchema.parse(input),key);
  else if(path[0]==='rates')data=await confirmManufacturingPostingRate(actor,manufacturingPostingRateSchema.parse(input),key);
  else if(path.length===1||path.length===3){
   // Wave 3: the axum accounting-profile route is the only writer. No TS SQL fallback.
   if(!nativeManufacturingWave3Available())throw new ApiError(503,'NATIVE_MANUFACTURING_UNAVAILABLE','The native Manufacturing profile command is unavailable.');
   const review=path.length===3?manufacturingPostingProfileDecisionSchema.safeParse(input):null;
   const parsed=manufacturingPostingProfileSchema.safeParse(input);
   const profileInput=review?.success?review.data.input:parsed.success?parsed.data.input:undefined;
   if(!profileInput)throw new ApiError(422,'MANUFACTURING_ACCOUNTING_REQUEST_INVALID','Review the accounting profile details.');
   const result=await nativeAccountingProfileCommand(request.headers,actor,holdingSlug,path.length===3?{review:path[1]}:{create:true},profileInput as Record<string,unknown>,key);
   if(!result)throw new ApiError(503,'NATIVE_MANUFACTURING_UNAVAILABLE','The native Manufacturing profile command is unavailable.');
   data=result;
  }
  return Response.json({data},{status:path.length===3?200:201,headers});
 }catch(error){return failure(error);}
}
