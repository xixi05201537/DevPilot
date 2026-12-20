export type JvmSample = {
  threads: number
  heap: number | null
  maxHeap?: number | null
  young: number | null
  full: number | null
  seconds: number | null
}
export const defaults = { memory: 2048, cpu: 150, heap: 85, threads: 300, full: 3, gc: 15 }
export type Limits = typeof defaults
export type Alert = { key: string; title: string; detail: string; hint: string; critical: boolean }
type Reading = { time: number; value: JvmSample }
export class Detector {
  private since = new Map<string, number>()
  private samples: Reading[] = []
  private previous = 0
  private alerts = new Map<string, Alert>()
  private set(key: string, on: boolean, title: string, detail: string, hint: string, critical = false) {
    if (on) this.alerts.set(key, { key, title, detail, hint, critical })
    else this.alerts.delete(key)
  }
  private sustained(
    key: string,
    t: number,
    value: number | null,
    limit: number,
    title: string,
    unit: string,
    hint: string,
  ) {
    if (value == null || !limit || value < limit) {
      this.since.delete(key)
      this.alerts.delete(key)
      return
    }
    const start = this.since.get(key) ?? t
    this.since.set(key, start)
    this.set(
      key,
      t - start >= 10000,
      title,
      Math.round(value) +
        unit +
        ' · 阈值 ' +
        limit +
        unit +
        ' · 已持续 ' +
        Math.floor((t - start) / 1000) +
        ' 秒',
      hint,
      key === 'heap' && value >= 95,
    )
  }
  process(t: number, memory: number | null, cpu: number | null, limits: Limits) {
    if (t - this.previous > 6000) {
      for (const k of ['memory', 'cpu']) this.since.delete(k)
    }
    this.previous = t
    this.sustained(
      'memory',
      t,
      memory,
      limits.memory,
      '进程内存偏高',
      ' MB',
      '查看运行检查中的进程树，确认占用来自服务还是子进程。',
    )
    this.sustained(
      'cpu',
      t,
      cpu,
      limits.cpu,
      'CPU 持续偏高',
      '%',
      '100% 约为占满一个核心。检查热点任务、循环或频繁 GC。',
    )
  }
  resetJvm() {
    this.samples = []
    for (const k of ['heap', 'threads', 'full', 'gc']) {
      this.since.delete(k)
      this.alerts.delete(k)
    }
  }
  jvm(t: number, v: JvmSample, limits: Limits) {
    const prev = this.samples.at(-1)
    if (
      prev &&
      (t - prev.time > 35000 ||
        ['full', 'seconds'].some((key) => {
          const k = key as 'full' | 'seconds'
          return v[k] != null && prev.value[k] != null && v[k]! < prev.value[k]!
        }))
    )
      this.resetJvm()
    this.sustained(
      'heap',
      t,
      v.maxHeap && v.heap != null ? (v.heap * 100) / v.maxHeap : null,
      limits.heap,
      'JVM 堆使用率偏高',
      '%',
      '观察 GC 后堆是否回落，检查缓存、批量查询及堆上限。',
    )
    this.sustained(
      'threads',
      t,
      v.threads,
      limits.threads,
      'JVM 线程数偏高',
      ' 个',
      '检查线程池上限，在 JVM 监控中检查阻塞和死锁。',
    )
    this.samples = this.samples.filter((x) => t - x.time <= 60000)
    this.samples.push({ time: t, value: v })
    const base = this.samples[0],
      elapsed = (t - base.time) / 1000
    const full = v.full != null && base.value.full != null ? v.full - base.value.full : 0
    const percent =
      elapsed >= 15 && v.seconds != null && base.value.seconds != null
        ? ((v.seconds - base.value.seconds) * 100) / elapsed
        : 0
    this.set(
      'full',
      limits.full > 0 && full >= limits.full,
      'Full GC 频繁',
      '最近 ' + Math.ceil(elapsed) + ' 秒发生 ' + full + ' 次 · 阈值 ' + limits.full + ' 次/分钟',
      '查看老年代占用、堆上限及是否主动调用 System.gc()。',
      true,
    )
    this.set(
      'gc',
      limits.gc > 0 && percent >= limits.gc,
      'GC 耗时偏高',
      '最近 ' + Math.ceil(elapsed) + ' 秒 GC 耗时占比 ' + percent.toFixed(1) + '% · 阈值 ' + limits.gc + '%',
      '检查对象分配速率和 GC 日志。累计收集时间占比不等于请求暂停比例。',
      percent >= 30,
    )
  }
  get list() {
    return [...this.alerts.values()].sort((a, b) => Number(b.critical) - Number(a.critical))
  }
}
