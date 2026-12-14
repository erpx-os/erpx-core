import {beforeEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({session:vi.fn(),application:vi.fn(),signup:vi.fn(),accept:vi.fn(),enrollment:vi.fn()}));
vi.mock('@erpx/identity-access-server/public/authorization',()=>({currentSession:owner.session}));
vi.mock('@erpx/customer-360-server/public/verified-portal-account',()=>({createCustomerPortalSessionApplication:owner.application}));
vi.mock('@erpx/platform-runtime-ui/lib/product-hosts',()=>({configuredProductHandoff:()=>null,configuredProductOrigin:()=>'https://account.example.test',productHostForHost:(host:string)=>host==='account.example.test'?'account':null}));
vi.mock('@erpx/manage-erpx-server/public/public-origin',()=>({requestPublicOrigin:()=>'https://account.example.test'}));
vi.mock('../../../platform/runtime/server/src/public/runtime',()=>({runtimeEnv:async()=>({BETTER_AUTH_URL:'https://account.example.test',RESEND_API_KEY:'fixture-key',RESEND_FROM:'fixture@example.test'})}));
vi.mock('../../../products/portal/ui/src/public/native-portal-enrollment',()=>({nativePortalEnrollment:owner.enrollment,nativePortalEnrollmentFailure:(error:unknown)=>(error as {failure?:{status:number;code:string;message:string}}|null)?.failure}));

import {POST} from '@erpx/product-portal-ui/routes/api/customer-portal/enroll/route';

const signupReply={token:null,user:{id:'user-1',name:'Invited Customer',email:'invited@example.test',emailVerified:false,image:null,createdAt:'2027-01-15T08:00:00.000Z',updatedAt:'2027-01-15T08:00:00.000Z'}};
function request(body:unknown,options:{cookie?:string|null;origin?:string}={}){
 const headers=new Headers({host:'account.example.test',origin:options.origin??'https://account.example.test','content-type':'application/json'});
 if(options.cookie!==null)headers.set('cookie',options.cookie??'erpx-account.session_token=fixture-session');
 return new Request('https://account.example.test/api/customer-portal/enroll',{method:'POST',headers,body:typeof body==='string'?body:JSON.stringify(body)});
}
beforeEach(()=>{
 vi.resetAllMocks();
 owner.enrollment.mockReturnValue({signup:owner.signup,accept:owner.accept});
 owner.session.mockRejectedValue(new Error('UNAUTHENTICATED'));
 owner.application.mockImplementation(()=>({verify:vi.fn()}));
 owner.accept.mockResolvedValue({bindingId:'binding-1',holdingSlug:'acme',accepted:true});
 owner.signup.mockResolvedValue(signupReply);
});

describe('customer-portal enroll route native forward',()=>{
 it('accept thin-forwards token and session cookie to the native owner without any TS session read',async()=>{
  const response=await POST(request({action:'accept',token:'signed.token'}));
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:{bindingId:'binding-1',holdingSlug:'acme',accepted:true,portalUrl:'/customer-portal/acme'}});
  expect(response.headers.get('Cache-Control')).toBe('private, no-store');
  expect(owner.accept).toHaveBeenCalledTimes(1);
  expect(owner.accept).toHaveBeenCalledWith('signed.token','erpx-account.session_token=fixture-session');
  expect(owner.session).not.toHaveBeenCalled();
  expect(owner.application).not.toHaveBeenCalled();
 });
 it('accept without a session cookie fails as the native 401 before any native call',async()=>{
  const response=await POST(request({action:'accept',token:'signed.token'},{cookie:null}));
  expect(response.status).toBe(401);
  expect(await response.json()).toMatchObject({error:{code:'CUSTOMER_PORTAL_SESSION_REQUIRED'}});
  expect(owner.accept).not.toHaveBeenCalled();
  expect(owner.session).not.toHaveBeenCalled();
 });
 it('accept maps the native session-required failure (including the email-verified re-proof)',async()=>{
  owner.accept.mockRejectedValueOnce(Object.assign(new Error('native'),{failure:{status:401,code:'CUSTOMER_PORTAL_SESSION_REQUIRED',message:'Sign in again to accept this invitation.'}}));
  const response=await POST(request({action:'accept',token:'signed.token'}));
  expect(response.status).toBe(401);
  expect(await response.json()).toMatchObject({error:{code:'CUSTOMER_PORTAL_SESSION_REQUIRED'}});
  expect(owner.session).not.toHaveBeenCalled();
 });
 it('accept fails closed when the native enrollment configuration is absent',async()=>{
  owner.enrollment.mockReturnValueOnce(undefined);
  const response=await POST(request({action:'accept',token:'signed.token'}));
  expect(response.status).toBe(503);
  expect(await response.json()).toMatchObject({error:{code:'NATIVE_PORTAL_ENROLLMENT_CONFIGURATION_REQUIRED'}});
  expect(owner.accept).not.toHaveBeenCalled();
 });
 it('signup thin-forwards token, name and password to the native owner and returns its reply',async()=>{
  const response=await POST(request({action:'signup',token:'signed.token',name:'Invited Customer',password:'fictional-password-2026!'}));
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual(signupReply);
  expect(response.headers.get('Cache-Control')).toBe('private, no-store');
  expect(owner.signup).toHaveBeenCalledTimes(1);
  expect(owner.signup).toHaveBeenCalledWith('signed.token','Invited Customer','fictional-password-2026!');
  expect(owner.session).not.toHaveBeenCalled();
  expect(owner.application).not.toHaveBeenCalled();
 });
 it('signup maps the native verification-delivery failure after creation',async()=>{
  owner.signup.mockRejectedValueOnce(Object.assign(new Error('native'),{failure:{status:503,code:'VERIFICATION_EMAIL_DELIVERY_FAILED',message:'Your account was created, but its verification email could not be sent. Use Resend verification email for the invited address.'}}));
  const response=await POST(request({action:'signup',token:'signed.token',name:'Invited Customer',password:'fictional-password-2026!'}));
  expect(response.status).toBe(503);
  expect(await response.json()).toEqual({error:{code:'VERIFICATION_EMAIL_DELIVERY_FAILED',message:'Your account was created, but its verification email could not be sent. Use Resend verification email for the invited address.'}});
 });
 it('signup maps the native verification-unconfirmed failure',async()=>{
  owner.signup.mockRejectedValueOnce(Object.assign(new Error('native'),{failure:{status:503,code:'VERIFICATION_EMAIL_DELIVERY_FAILED',message:'Your account could not be confirmed by email. Request a fresh verification email for the invited address and try again.'}}));
  const response=await POST(request({action:'signup',token:'signed.token',name:'Invited Customer',password:'fictional-password-2026!'}));
  expect(response.status).toBe(503);
  expect(await response.json()).toEqual({error:{code:'VERIFICATION_EMAIL_DELIVERY_FAILED',message:'Your account could not be confirmed by email. Request a fresh verification email for the invited address and try again.'}});
 });
 it('signup maps the native attempt-cap rate limit',async()=>{
  owner.signup.mockRejectedValueOnce(Object.assign(new Error('native'),{failure:{status:429,code:'INVITATION_RATE_LIMIT',message:'Too many attempts. Check the invited email or ask the sender to issue a new link.'}}));
  const response=await POST(request({action:'signup',token:'signed.token',name:'Invited Customer',password:'fictional-password-2026!'}));
  expect(response.status).toBe(429);
  expect(await response.json()).toEqual({error:{code:'INVITATION_RATE_LIMIT',message:'Too many attempts. Check the invited email or ask the sender to issue a new link.'}});
 });
 it('signup maps a native rejected reply without changing status, code or message',async()=>{
  owner.signup.mockRejectedValueOnce(Object.assign(new Error('native'),{failure:{status:400,code:'INVALID_PASSWORD',message:'Password is too weak.'}}));
  const response=await POST(request({action:'signup',token:'signed.token',name:'Invited Customer',password:'fictional-password-2026!'}));
  expect(response.status).toBe(400);
  expect(await response.json()).toEqual({error:{code:'INVALID_PASSWORD',message:'Password is too weak.'}});
 });
 it('signup fails closed when the native enrollment configuration is absent',async()=>{
  owner.enrollment.mockReturnValueOnce(undefined);
  const response=await POST(request({action:'signup',token:'signed.token',name:'Invited Customer',password:'fictional-password-2026!'}));
  expect(response.status).toBe(503);
  expect(await response.json()).toMatchObject({error:{code:'NATIVE_PORTAL_ENROLLMENT_CONFIGURATION_REQUIRED'}});
  expect(owner.signup).not.toHaveBeenCalled();
 });
 it('rejects a foreign origin and invalid JSON before any native call',async()=>{
  const foreign=await POST(request({action:'accept',token:'signed.token'},{origin:'https://outside.example.test'}));
  expect(foreign.status).toBe(403);
  expect(await foreign.json()).toMatchObject({error:{code:'ORIGIN_FORBIDDEN'}});
  const invalid=await POST(request('{nope'));
  expect(invalid.status).toBe(422);
  expect(await invalid.json()).toMatchObject({error:{code:'INVALID_JSON'}});
  expect(owner.accept).not.toHaveBeenCalled();
  expect(owner.signup).not.toHaveBeenCalled();
 });
});
