import {portalCommand,portalContext} from '@erpx/legal-server/adapters/legal/portal';
import {createAuth} from '@erpx/identity-access-server/public/auth';
import {ApiError,errorResponse} from '@erpx/platform-runtime-server/public/http';
import {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';

export async function portalPost(req:Request,portal:string){
  try{
    const {write,actor}=await portalContext('test');
    if(!(write instanceof PostgresDatabase))throw Error('LEGAL_PORTAL_POSTGRES_REQUIRED');
    const auth=await createAuth(portal),session=await auth.api.getSession({headers:req.headers}),assertCurrent=async()=>{const current=await auth.api.getSession({headers:req.headers});if(!current||current.session.id!==session?.session.id||current.user.id!==actor.userId||!(current.user as {emailVerified?:unknown}).emailVerified)throw new ApiError(401,'SESSION_REVOKED','Session revoked.');},data=await portalCommand(write,actor,JSON.parse(await req.text()),req.headers.get('Idempotency-Key')!,assertCurrent);
    return Response.json({data},{headers:{'Cache-Control':'private, no-store'}});
  }catch(error){return errorResponse(error);}
}
