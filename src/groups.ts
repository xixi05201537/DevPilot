import { launchService } from './runtime'
import { invoke } from '@tauri-apps/api/core'
export type Group = {
  name:string; members:string[]
  depends?: Record<string,string[]>
  timeouts?: Record<string,number>
  aliases?: Record<string,string>
}
export const qualify = (root:string, id:string) => id.includes('|') ? id : root+'|'+id
export function memberIds(group:Group,root:string) {
  return [...new Set(group.members.map(id=>qualify(root,id)))]
}
export type Source = { id:string; title:string }
export function cyclic(ids:string[], deps:Record<string,string[]>) {
  const pending=new Set(ids)
  while (pending.size) {
    const size=pending.size
    for (const key of pending) if (!deps[key]?.some(id=>pending.has(id))) pending.delete(key)
    if (pending.size===size) return true
  }
  return false
}
export function runGroup(group:Group, op:string, items:{p:{root:string;jdk:string};s:{args?:string;dir:string}}[]) {
  const specs=items.map(({p,s})=>({root:p.root,jdk:p.jdk,service:launchService(p,s),args:(s.args||'').split('\n').map(x=>x.trim()).filter(Boolean)}))
  return invoke('run_group',{group,specs,op})
}
export type GroupData = {
  groups: Group[]
  custom?: Group[]
  groupOverrides?: Record<string, Group | null>
}

// Imported groups keep their source identity when renamed locally. A null override hides one entry.
export function importedGroups(project: GroupData) {
  const occurrences = new Map<string, number>()
  return project.groups.map(original => {
    const index = occurrences.get(original.name) || 0
    occurrences.set(original.name, index + 1)
    const key = JSON.stringify([original.name,index])
    const override = project.groupOverrides?.[key]
    return { key, original, group: override === undefined ? original : override }
  })
}
export function effectiveImports(project: GroupData) {
  return importedGroups(project).flatMap(({group}) => group ? [group] : [])
}
