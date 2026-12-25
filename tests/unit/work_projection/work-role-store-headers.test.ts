import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
const {nextHeaders,transport} = vi.hoisted(()=>({nextHeaders:vi.fn(),transport:vi.fn()}));
vi.mock('server-only',()=>({}));
vi.mock('next/headers',()=>({headers:nextHeaders}));
vi.mock('@erpx/identity-access-server/public/native-work-role-transport',()=>({createNativeWorkRoleTransport:()=>transport}));
import {selectWorkRole} from '@erpx/work-projection-server/public/work-role-store';
const input={sessionId:'child-session',userId:'author',companyId:'company',assignmentId:'assignment',assignmentVersion:2,revision:0,expiresAt:Date.now()+60000};
const state={sessionId:'child-session',userId:'author',companyId:'company',selection:{assignmentId:'assignment',assignmentVersion:2,revision:1,expiresAt:Date.now()+60000}};
beforeEach(()=>{transport.mockReset();nextHeaders.mockReset();vi.stubEnv('ERPX_NATIVE_FIELD_SERVICE_WORKSPACE_CONFIG','{}');transport.mockResolvedValue(state);});
afterEach(()=>vi.unstubAllEnvs());
it('passes explicit request headers to the native transport without reading the request scope',async()=>{
 const headers=new Headers({host:'simulation.erpxbrowser.test',origin:'https://simulation.erpxbrowser.test',cookie:'__Host-erpx-product=child-token'});
 const result=await selectWorkRole({} as never,input,headers);
 expect(nextHeaders).not.toHaveBeenCalled();
 expect(transport).toHaveBeenCalledOnce();
 expect(transport.mock.calls[0]![0]).toBe(headers);
 expect(result).toMatchObject({session_id:'child-session',assignment_id:'assignment',revision:1});
});
it('fails typed when called outside a request scope without explicit headers',async()=>{
 nextHeaders.mockRejectedValue(new Error('`headers` was called outside a request scope.'));
 await expect(selectWorkRole({} as never,input)).rejects.toMatchObject({status:503,code:'NATIVE_WORK_ROLE_HEADERS_UNAVAILABLE'});
 expect(transport).not.toHaveBeenCalled();
});
it('preserves the request-scope headers fallback for real requests',async()=>{
 const headers=new Headers({host:'acme.jesadakorn.com',origin:'https://acme.jesadakorn.com'});
 nextHeaders.mockResolvedValue(headers);
 const result=await selectWorkRole({} as never,input);
 expect(nextHeaders).toHaveBeenCalledOnce();
 expect(transport.mock.calls[0]![0]).toBe(headers);
 expect(result.revision).toBe(1);
});
