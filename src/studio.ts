import {invoke} from '@tauri-apps/api/core'
import {ref,watch} from 'vue'
export const studio=<T=any>(op:string,args:object={})=>invoke<T>('studio',{op,args})
export function stored<T>(name:string,fallback:T){
 const value=ref<T>(JSON.parse(localStorage.getItem(name)||'null')??fallback)
 watch(value,v=>localStorage.setItem(name,JSON.stringify(v)),{deep:true,flush:'sync'})
 return value
}
export const grants=stored<Record<string,Record<string,boolean>>>('projectPermissions',{})
export const plans=stored<any[]>('workspaces',[])
export const templates=stored<any[]>('starterTemplates',[])
export const policies=stored<Record<string,{limit:number;calls:number;errors:boolean;block:boolean;auto:boolean}>>('aiPolicies',{})
export function policyFor(root:string) {
 policies.value[root] ??= {limit:80,calls:10,errors:false,block:false,auto:false}
 // Read back through Vue so edits to a newly created policy trigger persistence.
 return policies.value[root]
}
export const usage=stored<Record<string,number>>('aiUsage',{})
export const daily=(root:string)=>root+'|'+new Date().toLocaleDateString()
export const scopeKey=(root:string)=>localStorage.getItem('model:'+root)==='true'?root:''
