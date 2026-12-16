import {afterEach,describe,it,expect,vi} from 'vitest';
vi.mock('server-only',()=>({}));
import {
  createNativeMarketingPublicClient,
  nativeMarketingPublicConfigured,
  submitNativeMarketingPublicSubmission,
} from '../../../modules/marketing/ui/src/adapters/server/native-marketing-public';

const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44997',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company-1'}],
  ...overrides,
});
const input={
  companyId:'company-1',formId:'form-1',versioned:true,key:'public-key-123456',ip:'203.0.113.7',
  body:{contactName:'Test guest',contactDetail:'guest@example.invalid',brief:'Room inquiry',consentAccepted:true as const,source:'hotel site',formVersion:2},
};
const ok=(value:unknown,status=201)=>new Response(JSON.stringify(value),{status,headers:{'content-type':'application/json'}});

describe('native Marketing anonymous public submission transport',()=>{
  afterEach(()=>{vi.unstubAllGlobals();vi.unstubAllEnvs();});

  it('posts anonymously to the exact native route with no session or context headers',async()=>{
    const fetchImpl=vi.fn().mockResolvedValue(ok({data:{id:'marketing-candidate-1',status:'pending'}}));
    const client=createNativeMarketingPublicClient(config(),fetchImpl);
    await expect(client.submit(input)).resolves.toEqual({id:'marketing-candidate-1',status:'pending'});
    const [url,init]=fetchImpl.mock.calls[0] as [URL,RequestInit];
    expect(url.toString()).toBe('http://127.0.0.1:44997/api/v1/holdings/acme/marketing/public-forms/form-1/submissions');
    expect(init.method).toBe('POST');
    const headers=init.headers as Headers;
    expect(headers.get('host')).toBe('acme.example.com');
    expect(headers.get('origin')).toBe('https://acme.example.com');
    expect(headers.get('idempotency-key')).toBe('public-key-123456');
    expect(headers.get('x-erpx-public-ip')).toBe('203.0.113.7');
    expect(headers.get('cookie')).toBeNull();
    expect(headers.get('x-erpx-context-company')).toBeNull();
    expect(headers.get('x-erpx-context-assignment')).toBeNull();
    expect(JSON.parse(String(init.body))).toEqual({versioned:true,contactName:'Test guest',contactDetail:'guest@example.invalid',brief:'Room inquiry',consentAccepted:true,source:'hotel site',formVersion:2});
  });

  it('preserves owner rejection status, code and message',async()=>{
    for(const [status,code] of [[429,'FORM_RATE_LIMIT'],[409,'FORM_CHANGED'],[422,'FORM_VERSION_REQUIRED']] as const){
      const fetchImpl=vi.fn().mockResolvedValue(ok({error:{code,message:'Owner rejected.'}},status));
      const client=createNativeMarketingPublicClient(config(),fetchImpl);
      await expect(client.submit(input)).rejects.toMatchObject({status,code,message:'Owner rejected.'});
    }
  });

  it('fails closed on an unregistered company without probing the service',async()=>{
    const fetchImpl=vi.fn();
    const client=createNativeMarketingPublicClient(config(),fetchImpl);
    await expect(client.submit({...input,companyId:'foreign-company'})).rejects.toMatchObject({status:503,code:'MARKETING_PUBLIC_NATIVE_UNAVAILABLE'});
    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it('fails closed on a malformed receipt or non-JSON success body',async()=>{
    for(const response of [
      ok({data:{id:'x',status:'pending',extra:true}}),
      ok({data:{id:'x',status:'accepted'}}),
      new Response('{}',{status:201,headers:{'content-type':'text/plain'}}),
    ]){
      const client=createNativeMarketingPublicClient(config(),vi.fn().mockResolvedValue(response));
      await expect(client.submit(input)).rejects.toMatchObject({status:503,code:'MARKETING_PUBLIC_NATIVE_UNAVAILABLE'});
    }
  });

  it('fails closed when the native public configuration is absent or malformed',async()=>{
    vi.stubEnv('ERPX_NATIVE_MARKETING_PUBLIC_CONFIG','');
    expect(nativeMarketingPublicConfigured()).toBe(true);
    await expect(submitNativeMarketingPublicSubmission(input)).rejects.toMatchObject({status:503,code:'MARKETING_PUBLIC_NATIVE_CONFIG_INVALID'});
    vi.unstubAllEnvs();delete process.env.ERPX_NATIVE_MARKETING_PUBLIC_CONFIG;
    expect(nativeMarketingPublicConfigured()).toBe(false);
    await expect(submitNativeMarketingPublicSubmission(input)).rejects.toMatchObject({status:503,code:'MARKETING_PUBLIC_NATIVE_UNAVAILABLE'});
    // The retired generic fallback key must never configure the public client.
    vi.stubEnv('ERPX_NATIVE_MARKETING_CONFIG',config());
    expect(nativeMarketingPublicConfigured()).toBe(false);
    await expect(submitNativeMarketingPublicSubmission(input)).rejects.toMatchObject({status:503,code:'MARKETING_PUBLIC_NATIVE_UNAVAILABLE'});
    vi.unstubAllEnvs();
    expect(()=>createNativeMarketingPublicClient('{not-json',vi.fn())).toThrow();
    expect(()=>createNativeMarketingPublicClient(config({privateBaseUrl:'http://127.0.0.1:3101'}),vi.fn())).toThrow();
  });
});
