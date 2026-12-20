import { invoke } from '@tauri-apps/api/core'
import { reactive } from 'vue'
export const heads = reactive<Record<string, { branch: string; head: string }>>({})
export const branchChanges = reactive<Record<string, { before: string; after: string; files: string[] }>>({})
export function estimate(states: Record<string, any>, items: { heap?: number | null }[]) {
  const used = Object.values(states).reduce((sum, v) => sum + (v.memory || 0), 0),
    additional = items.reduce((sum, s) => sum + (s.heap || 512), 0)
  return { used, additional, over: limits.value.budget > 0 && used + additional > limits.value.budget }
}
import { stored } from './studio'
export const limits = stored('limits', { parallel: 3, builds: 1, budget: 0 })
export const loadLimits = () => invoke('limits', { ...limits.value })
export const timings = stored<{ id: string; time: number; ms: number }[]>('launchTimings', [])
export function recordRuns(latest: Record<string, any>, before: Record<string, any>) {
  for (const [id, s] of Object.entries(latest))
    if (
      s.phase === 'running' &&
      s.startup_ms &&
      s.started &&
      (before[id]?.phase !== 'running' || before[id]?.started !== s.started) &&
      !timings.value.some((t) => t.id === id && t.time === s.started)
    )
      timings.value = [{ id, time: s.started, ms: s.startup_ms }, ...timings.value].slice(0, 250)
}
