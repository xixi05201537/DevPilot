import { reactive, markRaw, onUnmounted, watch, type Ref } from 'vue'
import { defaults, Detector, type Alert, type JvmSample, type Limits } from './health'
import { utility, type BasicService, type Stats } from './runtime'
export type Health = {
  trend: { time: number; value: JvmSample }[]
  pid: number
  started?: number
  loading: boolean
  error: string
  time: number
  metrics?: JvmSample
  alerts: Alert[]
  inspection?: {
    blocked: number
    deadlock: boolean
    time: number
    total: number
    rows: { name: string; id: string; state: string; stack: string[]; cpu: number | null }[]
  }
  inspecting: boolean
  inspectionError: string
}
type Entry = Health & { detector: Detector; signature: string; checked: number; last: number }
type Target = { s: BasicService; p: { jdk: string } }
export function useHealth(
  catalog: Ref<Map<string, Target>>,
  states: Ref<Record<string, Stats>>,
  current: Ref<string>,
  jvm: Ref<boolean>,
) {
  const entries = reactive<Record<string, Entry>>({})
  let pending = false,
    closed = false
  const same = (id: string, e: Entry) =>
    !closed &&
    entries[id] === e &&
    states.value[id]?.pid === e.pid &&
    states.value[id]?.started === e.started &&
    states.value[id]?.phase === 'running'
  function publish(e: Entry) {
    e.trend = markRaw(e.detector.trend)
    const alerts = e.detector.list
    if (e.inspection?.deadlock)
      alerts.unshift({
        key: 'lock',
        title: 'JVM 检测到死锁',
        detail: '线程检查发现循环等待',
        hint: '检查锁的获取顺序及嵌套同步调用。',
        critical: true,
      })
    if (JSON.stringify(alerts) !== JSON.stringify(e.alerts)) e.alerts = alerts
  }
  async function sample(id: string, manual = false) {
    const e = entries[id],
      item = catalog.value.get(id)
    if (!e || !item || !same(id, e) || e.loading || item.s.manual || item.s.dir === '@web') return
    e.loading = true
    if (!manual) pending = true
    try {
      const metrics = await utility<JvmSample>('jvm', {
        pid: e.pid,
        root: states.value[id]?.jdk || item.p.jdk,
        limits: !e.time || (!e.metrics?.maxHeap && manual),
      })
      if (!same(id, e)) return
      metrics.maxHeap ??= e.metrics?.maxHeap
      e.metrics = metrics
      e.time = Date.now()
      e.error = ''
      e.detector.jvm(e.time, metrics, { ...defaults, ...item.s.policy?.alerts })
      publish(e)
    } catch (err) {
      if (same(id, e)) {
        e.error = String(err)
        e.detector.resetJvm()
        publish(e)
      }
    } finally {
      e.loading = false
      e.last = Date.now()
      if (!manual) pending = false
    }
  }
  async function inspect(id: string) {
    const e = entries[id]
    if (!e || !same(id, e) || e.inspecting) return
    e.inspecting = true
    e.inspectionError = ''
    try {
      const r = await utility<NonNullable<Health['inspection']>>('jvm_threads', {
        pid: e.pid,
        root: states.value[id]?.jdk || catalog.value.get(id)?.p.jdk,
      })
      if (same(id, e)) {
        e.inspection = { ...r, time: Date.now() }
        publish(e)
      }
    } catch (err) {
      e.inspectionError = String(err)
    } finally {
      e.inspecting = false
    }
  }
  function tick() {
    const t = Date.now(),
      active = new Set<string>()
    let next = '',
      oldest = Infinity
    for (const [id, st] of Object.entries(states.value)) {
      const item = catalog.value.get(id)
      if (!item || !st.pid || st.phase !== 'running') continue
      active.add(id)
      const s = item.s,
        limits = { ...defaults, ...s.policy?.alerts }
      const signature = JSON.stringify([st.jdk || item.p.jdk, limits])
      if (
        entries[id]?.pid !== st.pid ||
        entries[id]?.started !== st.started ||
        entries[id]?.signature !== signature
      ) {
        entries[id] = {
          pid: st.pid,
          started: st.started,
          checked: 0,
          signature,
          detector: markRaw(new Detector()),
          time: 0,
          last: 0,
          loading: false,
          error: '',
          alerts: [],
          trend: [],
          inspecting: false,
          inspectionError: '',
        }
      }
      const e = entries[id]
      if (t - e.checked >= 1500) {
        e.checked = t
        e.detector.process(t, st.memory, st.cpu, limits)
        if (t - e.last > 35000) e.detector.resetJvm()
        publish(e)
      }
      if (s.manual || s.dir === '@web' || e.loading || document.hidden) continue
      const focused = jvm.value && id === current.value
      if (!focused && !limits.heap && !limits.threads && !limits.gc && !limits.full && !limits.growth)
        continue
      const due = e.last + (e.error ? 60000 : focused ? 5000 : 15000)
      if (t >= due && due < oldest) {
        next = id
        oldest = due
      }
    }
    for (const id of Object.keys(entries)) if (!active.has(id)) delete entries[id]
    if (next && !pending) void sample(next)
  }
  watch(states, tick, { immediate: true })
  watch(jvm, (show) => {
    if (show) void sample(current.value, true)
  })
  onUnmounted(() => {
    closed = true
  })
  return { entries, refresh: (id: string) => sample(id, true), inspect }
}
