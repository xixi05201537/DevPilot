import { invoke } from '@tauri-apps/api/core'
import { ref } from 'vue'
export type Endpoint = { protocol:'chat'|'responses'|'anthropic'; baseUrl:string; model:string; automatic:boolean }
export const diagnostics = <T>(op:string, args:object={}) => invoke<T>('diagnostics', {op,args})
export const autoAnalysis = ref(false)
export async function readEndpoint(){
  const saved = await diagnostics<Endpoint|null>('get')
  autoAnalysis.value = !!saved?.automatic
  return saved
}
