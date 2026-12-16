import {describe,expect,it} from 'vitest';
import {parsePosOptions,validatePosOptionSelections,posSelectionsFromLegacy,parsePosModifierSnapshot,posOptionSummary,parsePosServiceCharge} from '../../../modules/pos/ui/src/lib/pos-options';
const groups={version:2,groups:[
  {id:'base',name:'Base',minSelections:1,maxSelections:1,choices:[{id:'rice',name:'White rice',priceMinor:0}]},
  {id:'extras',name:'Extras',minSelections:0,maxSelections:2,choices:[{id:'fish',name:'Salmon',priceMinor:350,maximumQuantity:2}]},
]};
describe('POS counted option entry',()=>{
  it('parses flat legacy options and keeps quantity-one selection semantics',()=>{
    const catalog=parsePosOptions('[{"id":"extra","name":"Extra","priceMinor":100}]');
    expect(validatePosOptionSelections(catalog,posSelectionsFromLegacy(['extra']))).toMatchObject({valid:true,priceMinor:100,selections:[{choiceId:'extra',quantity:1}]});
  });
  it('requires complete groups and totals counted portions at unit option prices',()=>{
    const catalog=parsePosOptions(groups);
    expect(validatePosOptionSelections(catalog,[])).toMatchObject({valid:false,error:'required',groupId:'base'});
    expect(validatePosOptionSelections(catalog,[{choiceId:'rice',quantity:1},{choiceId:'fish',quantity:2}])).toMatchObject({valid:true,priceMinor:700,selections:[{groupId:'base',choiceId:'rice',quantity:1},{groupId:'extras',choiceId:'fish',quantity:2}]});
  });
  it('rejects duplicate or unknown choices, wrong groups, excessive quantities and unsafe prices',()=>{
    const catalog=parsePosOptions(groups),base={choiceId:'rice',quantity:1};
    for(const selected of [[base,base],[{choiceId:'missing',quantity:1}],[{...base,groupId:'other'}],[base,{choiceId:'fish',quantity:3}],[base,{choiceId:'fish',quantity:1.5}]])expect(validatePosOptionSelections(catalog,selected).valid).toBe(false);
    const expensive=parsePosOptions([{id:'large',name:'Large',priceMinor:Number.MAX_SAFE_INTEGER,maximumQuantity:2}]);
    expect(validatePosOptionSelections(expensive,[{choiceId:'large',quantity:2}])).toMatchObject({valid:false,error:'price'});
  });
  it('rejects malformed or impossible definitions without presenting an empty menu',()=>{
    expect(parsePosOptions('broken')).toBeNull();
    expect(parsePosOptions({version:2,groups:[{id:'base',name:'Base',minSelections:2,maxSelections:2,choices:[{id:'rice',name:'Rice',priceMinor:0}]}]})).toBeNull();
    expect(parsePosOptions([{id:'same',name:'A',priceMinor:0},{id:'same',name:'B',priceMinor:0}])).toBeNull();
  });
  it('shows counted kitchen snapshots while retaining older flat snapshots',()=>{
    expect(posOptionSummary(JSON.stringify([{id:'fish',name:'Salmon',priceMinor:350,groupId:'extras',groupName:'Extras',quantity:2}]))).toBe('Extras: Salmon × 2');
    expect(posOptionSummary('[{"id":"extra","name":"Extra","priceMinor":100}]')).toBe('Extra');
    expect(parsePosModifierSnapshot('not a snapshot')).toBeNull();
  });
});

it('validates schedule entry and exact-cent price edits without using the browser clock for admission',async()=>{
 const {parsePosMenuSchedule,parsePosMenuProfiles,posPriceMinor}=await import('../../../modules/pos/ui/src/lib/pos-options');
 expect(parsePosMenuSchedule({profileId:'happy-hour',demoDefault:true,provenance:'Demo price pending confirmation'})).not.toBeNull();
 for(const invalid of [{availableFromLocal:'24:00'},{availableFromLocal:'15:00',availableUntilLocal:'15:00'},{daysOfWeek:[]},{daysOfWeek:['fri','fri']},{timezone:'UTC'},{demoDefault:true}])expect(parsePosMenuSchedule(invalid)).toBeNull();
 expect(parsePosMenuProfiles({'happy-hour':{availableFromLocal:'15:00',availableUntilLocal:'18:00',daysOfWeek:['fri']}})).not.toBeNull();
 expect(parsePosMenuProfiles({nested:{profileId:'happy-hour'}})).toBeNull();
 expect(posPriceMinor('10.95')).toBe(1095);expect(posPriceMinor('0.01')).toBe(1);expect(posPriceMinor('10.999')).toBeNull();expect(posPriceMinor('900719925474099.99')).toBeNull();
});

it('accepts the complete native catalogue metadata and refuses a foreign or redacted projection',async()=>{
 const {parsePosCatalogueSettings}=await import('../../../modules/pos/ui/src/lib/pos-options');
 const view={companyId:'company',userId:'operator',currency:'USD',timezone:'America/Los_Angeles',settingsVersion:2,products:[{id:'menu',company_id:'company',price_minor:1095,version:3,catalog_version:4,schedule_json:'{"profileId":"happy-hour"}',recipe_json:'[{"productId":"rice","quantityMilli":100}]'}],registers:[{id:'counter',company_id:'company'}]};
 expect(parsePosCatalogueSettings(view,'company')).toEqual(view);
 expect(parsePosCatalogueSettings({...view,companyId:'foreign'},'company')).toBeNull();
 expect(parsePosCatalogueSettings({...view,products:[{...view.products[0],schedule_json:undefined}]},'company')).toBeNull();
 expect(parsePosCatalogueSettings({...view,products:[{...view.products[0],company_id:'foreign'}]},'company')).toBeNull();
});

it('a natively disabled substitution stays visible but cannot become a cashier selection',()=>{
 const catalog=parsePosOptions({version:2,substitutionsAllowed:true,groups:[{id:'protein',name:'Protein',minSelections:1,maxSelections:1,choices:[{id:'standard',name:'Standard fish',priceMinor:0},{id:'substitution',name:'Vegetable replacement',priceMinor:200,substitution:true,disabled:true}]}]});
 expect(catalog?.groups[0]?.choices[1]).toMatchObject({name:'Vegetable replacement',priceMinor:200,disabled:true,substitution:true});
 expect(validatePosOptionSelections(catalog,[{groupId:'protein',choiceId:'substitution',quantity:1}]).valid).toBe(false);
 expect(validatePosOptionSelections(catalog,[{groupId:'protein',choiceId:'standard',quantity:1}])).toMatchObject({valid:true,priceMinor:0});
});

it('native charge parsing accepts stored cents and refuses unbalanced, unsafe or private account facts',()=>{
 const snapshot={label:'Mandatory gratuity (18%)',guestCount:6,baseMinor:10000,subtotalMinor:1800,taxMinor:158,totalMinor:1958,policy:{version:1,rateBps:1800,demoDefault:true}};
 expect(parsePosServiceCharge(JSON.stringify(snapshot))).toEqual(snapshot);
 expect(parsePosServiceCharge(JSON.stringify({...snapshot,totalMinor:1957}))).toBeNull();
 expect(parsePosServiceCharge({...snapshot,baseMinor:Number.MAX_SAFE_INTEGER+1})).toBeNull();
 expect(parsePosServiceCharge({...snapshot,policy:{...snapshot.policy,revenueAccountId:'private-ledger'}})).toBeNull();
 expect(parsePosServiceCharge('not-json')).toBeNull();
});
