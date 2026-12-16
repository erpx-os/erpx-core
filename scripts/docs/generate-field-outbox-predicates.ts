import {readFile,writeFile} from 'node:fs/promises';
const d={field_service:'field-service',operations:'operations',collaboration:'collaboration',files:'files',finance:'finance'} as const;
const retired=new Set(['files','finance','operations']);
for(const dir of Object.values(d)){
 if(retired.has(dir))continue;
 const root=`modules/${dir}/server/src/public/`;
 const source=await readFile(root+'field_outbox_quarantine.sql','utf8');
 const output=`// Generated from owner field_outbox_quarantine.sql; scripts/docs/generate-field-outbox-predicates.ts\nexport const fieldOutboxQuarantine = ${JSON.stringify(source)};\n`;
 const path=root+'field-outbox-predicate.generated.ts';
 if(process.argv.includes('--check')){if(await readFile(path,'utf8')!==output)throw Error('FIELD_OUTBOX_PREDICATE_DRIFT');}else await writeFile(path,output);
}

// The migration is immutable after delivery. Fail on later owner-policy drift;
// a changed runtime ownership policy needs a new reviewed migration.
const migration=await readFile('migrations/postgres/holding-write/1097_native_field_journal_flow.sql','utf8');
for(const path of ['modules/inventory/server/src/public/service_count_outbox_quarantine.sql',...Object.values(d).map(dir=>`modules/${dir}/server/src/public/field_outbox_quarantine.sql`)]){
 if(!migration.includes('('+((await readFile(path,'utf8')).trim())+')'))throw Error('NATIVE_OUTBOX_DATABASE_POLICY_DRIFT');
}
