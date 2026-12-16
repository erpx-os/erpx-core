import type {PoolClient} from 'pg';
import {transactionDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import {personLegalName} from './pp-read-tail-r69-native';
/** Read through the IAM caller's supplied repeatable-read or command transaction. */
export async function directoryMappingPerson(client:PoolClient,companyId:string,personId:string){return personLegalName<{legal_name:string}>(transactionDatabase(client),personId,companyId);}
