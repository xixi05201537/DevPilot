<script setup lang="ts">
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue'
import type { Health } from './useHealth'
import { ranked, scrape, sqlLogs, type Scrape } from './performance'
import { utility } from './runtime'
import TimingTable from './TimingTable.vue'
const props = defineProps<{
  state?: Health
  port?: number | null
  logs: { text: string; seq: number }[]
  start: number
}>()
const emit = defineEmits(['refresh', 'inspect', 'configureAuth'])
const metrics = computed(() => props.state?.metrics)
const inspection = computed(() => props.state?.inspection)
const time = (ms: number) => new Date(ms).toLocaleTimeString('zh-CN', { hour12: false })
const mb = (n?: number | null) => (n == null ? '—' : n.toFixed(1))
const tab = ref('JVM'),
  current = shallowRef<Scrape>(),
  base = shallowRef<Scrape>(),
  live = ref(false)
const error = ref(''),
  busy = ref(false),
  qps = ref<number>()
let timer = 0,
  generation = 0
function schedule(delay: number) {
  clearTimeout(timer)
  timer = window.setTimeout(read, delay)
}
async function read() {
  if (!props.state || !props.port || busy.value || document.hidden) return
  const token = generation
  clearTimeout(timer)
  busy.value = true
  try {
    const data = await utility<string[]>('java_metrics', { pid: props.state.pid, port: props.port })
    if (token !== generation) return
    const next = scrape(data, Date.now())
    const prev = current.value
    const elapsed = prev ? next.time - prev.time : 0
    qps.value =
      prev && prev.http.size && elapsed > 0 && elapsed < 15000
        ? (ranked(next.http, prev.http).reduce((sum, row) => sum + row.count, 0) * 1000) / elapsed
        : undefined
    if (!base.value || next.time - base.value.time > 15 * 60 * 1000) base.value = next
    current.value = next
    error.value = ''
  } catch (e) {
    if (token !== generation) return
    error.value = String(e)
    current.value = base.value = undefined
    qps.value = undefined
    live.value = false
  } finally {
    if (token === generation) {
      busy.value = false
      schedule(error.value ? 30000 : 5000)
    }
  }
}
function reset() {
  generation++
  clearTimeout(timer)
  current.value = base.value = undefined
  qps.value = undefined
  busy.value = live.value = false
  error.value = ''
}
function visibility() {
  if (!document.hidden) void read()
}
watch(
  () => [props.port, props.state?.pid],
  () => {
    reset()
    void read()
  },
  { immediate: true },
)
document.addEventListener('visibilitychange', visibility)
onUnmounted(() => {
  reset()
  document.removeEventListener('visibilitychange', visibility)
})
function inspect() {
  tab.value = '线程'
  emit('inspect')
}
function refresh() {
  emit('refresh')
  void read()
}
function restartInterval() {
  base.value = current.value
  live.value = true
}
const seconds = computed(() =>
  current.value && base.value && current.value !== base.value
    ? (current.value.time - base.value.time) / 1000
    : undefined,
)
const http = computed(() =>
  current.value ? ranked(current.value.http, live.value ? base.value?.http : undefined) : [],
)
const sql = computed(() => (current.value ? ranked(current.value.sql) : []))
const logRows = computed(() => sqlLogs(props.logs, props.start))
const trend = computed(() => props.state?.trend.filter((x) => x.value.heap != null) || [])
const scale = computed(() => Math.max(1, ...trend.value.map((x) => x.value.heap || 0)))
function curve(key: 'heap' | 'old') {
  const data = trend.value,
    first = data[0].time,
    duration = Math.max(1, data.at(-1)!.time - first)
  return data
    .flatMap((x) =>
      x.value[key] == null
        ? []
        : [((x.time - first) * 700) / duration + ',' + (92 - (x.value[key]! * 86) / scale.value)],
    )
    .join(' ')
}
const fields = computed(() => {
  const m = metrics.value
  return [
    ['Eden', mb(m?.eden)],
    ['Survivor', mb(m?.survivor)],
    ['老年代', mb(m?.old)],
    ['元空间', mb(m?.meta)],
    ['已提交堆', mb(m?.committed)],
    ['直接缓冲区', mb(current.value?.direct)],
  ]
})
</script>
<template>
  <div class="bar jvm-bar">
    <small v-if="!state">Java 服务就绪后开始采样。</small>
    <template v-else>
      <small
        >PID {{ state.pid }} ·
        {{ tab === 'JVM' || tab === '线程' ? 'JVM' : '指标端口 ' + (port || '未配置') }}
        <template v-if="tab === 'JVM' || tab === '线程'">{{
          state.time ? time(state.time) : '采样中'
        }}</template>
        <template v-else-if="current"> · {{ time(current.time) }}</template>
      </small>
      <button
        class="end"
        :aria-busy="state.loading || busy"
        @click="refresh"
      >
        <Icon n="RefreshCw" />刷新
      </button>
      <button :disabled="state.inspecting" @click="inspect">
        {{ state.inspecting ? '采样中…' : '检查线程' }}
      </button>
    </template>
  </div>
  <nav v-if="state" aria-label="服务监控">
    <button
      v-for="n in ['JVM', '接口', '连接池', '线程', 'SQL']"
      :key="n"
      :aria-pressed="tab === n"
      @click="tab = n"
    >
      {{ n }}
    </button>
  </nav>
  <div v-if="state" class="body">
    <template v-if="tab === 'JVM'">
      <p v-if="state.error" class="error">已暂停 JVM 告警。{{ state.error }}</p>
      <template v-if="metrics">
        <div class="stats-row">
          <div>
            <small>堆已用 / 上限 MB</small
            ><strong
              >{{ metrics.heap == null ? '—' : Math.round(metrics.heap) }} /
              {{ metrics.maxHeap ?? '—' }}</strong
            >
          </div>
          <div
            v-for="(name, key) in {
              threads: '线程数',
              young: 'Young GC',
              full: 'Full GC',
              seconds: 'GC 总秒数',
            }"
            :key="key"
          >
            <small>{{ name }}</small
            ><strong>{{
              key === 'seconds' ? (metrics.seconds?.toFixed(2) ?? '—') : (metrics[key] ?? '—')
            }}</strong>
          </div>
        </div>
        <div class="bar legend">
          <b>内存趋势</b><small>MB</small><span>堆已用</span><span v-if="metrics.old != null">老年代</span
          ><small class="end" v-if="trend.length > 1"
            >{{ time(trend[0].time) }} — {{ time(trend.at(-1)!.time) }}</small
          >
        </div>
        <div v-if="trend.length > 1" class="plot">
          <small>{{ Math.ceil(scale) }}</small
          ><small>0</small>
          <svg viewBox="0 0 700 92" preserveAspectRatio="none" role="img" aria-label="堆与老年代使用趋势">
            <polyline
              v-for="k in ['heap', 'old'] as const"
              :key="k"
              :points="curve(k)"
              fill="none"
              :stroke="k === 'heap' ? 'var(--accent-text)' : 'var(--old)'"
              stroke-width="2"
              vector-effect="non-scaling-stroke"
            />
          </svg>
        </div>
        <small v-else>等待下一次采样生成曲线。</small>
        <div class="spaces">
          <div v-for="[label, v] in fields" :key="label">
            <small>{{ label }}</small
            ><b>{{ v }}</b>
          </div>
        </div>
        <p>
          类加载 / 卸载 {{ metrics.loaded ?? '—' }} / {{ metrics.unloaded ?? '—' }}　守护线程
          {{ metrics.daemon ?? '—' }}　线程峰值 {{ metrics.peak ?? '—' }}
        </p>
        <p>老年代低点连续 5 分钟上升且满足 GC 和增长阈值时提示风险。缺失数据以 — 显示。</p>
      </template>
    </template>
    <template v-else-if="tab === '线程'">
      <p v-if="state.inspectionError" class="error">{{ state.inspectionError }}</p>
      <p v-if="state.inspecting">正在比对两次线程快照…</p>
      <p v-else-if="!inspection">点击「检查线程」查看 CPU 排行、阻塞和死锁。只在检查时读取调用栈。</p>
      <template v-if="inspection">
        <p class="thread-result">
          {{ time(inspection.time) }} · {{ inspection.blocked }} 个线程阻塞 ·
          {{ inspection.deadlock ? '检测到死锁' : '本次未发现死锁' }} · 展示 {{ inspection.rows.length }} /
          {{ inspection.total }} 个 Java 线程
        </p>
        <p v-if="!inspection.rows.some((r) => r.cpu != null)">
          当前 JDK 未提供可比较的线程 CPU 时间，建议使用 HotSpot JDK 17 或更高版本。
        </p>
        <small v-else>CPU 为采样期间单核占比，点击线程查看第二次快照的调用栈。</small>
        <details v-for="r in inspection.rows" :key="inspection.time + '-' + r.id">
          <summary>
            <b>{{ r.cpu == null ? '—' : r.cpu.toFixed(1) + '%' }}</b
            ><span>{{ r.name }} #{{ r.id }}</span
            ><small>{{ r.state }}</small>
          </summary>
          <pre>{{ r.stack.join('\n') || '未采集到 Java 栈帧' }}</pre>
        </details>
      </template>
    </template>
    <template v-else>
      <p v-if="!port">请在「服务策略」设置监控端口。</p>
      <p v-else-if="error">
        /actuator/prometheus · {{ error }}
        <button v-if="/^HTTP (401|403)\b/.test(error)" @click="emit('configureAuth')">
          配置指标认证
        </button>
      </p>
      <p v-else-if="!current">正在读取本机指标…</p>
      <template v-if="tab === '接口' && current">
        <div class="bar">
          <select aria-label="统计区间" v-model="live">
            <option :value="false">进程累计</option>
            <option :value="true">本轮采样</option>
          </select>
          <small v-if="live && base">从 {{ time(base.time) }} 起 · 最长 15 分钟</small
          ><small v-else>QPS 按最近两次采样计算</small>
          <button
            class="end"
            @click="restartInterval"
          >
            重新计时
          </button>
        </div>
        <p v-if="!current.http.size">
          还没有 HTTP 计时指标。请先访问业务接口，再确认已启用 http.server.requests。
        </p>
        <p v-else-if="live && !seconds">等待下一次采样…</p>
        <TimingTable v-else :rows="http" web :qps="qps" />
      </template>
      <template v-if="tab === '连接池' && current">
        <p v-if="!current.pools.length">
          尚未发现连接池指标。请确认数据源已绑定 Micrometer 并导出 JDBC 或连接池指标。
        </p>
        <div v-for="pool in current.pools" :key="pool.name" class="pool">
          <div class="bar">
            <b>{{ pool.name }}</b
            ><b class="end" v-if="pool.max && pool.active != null"
              >{{ ((pool.active * 100) / pool.max).toFixed(1) }}%</b
            >
          </div>
          <progress
            v-if="pool.max && pool.active != null"
            :value="pool.active"
            :max="pool.max"
            :class="{ hot: pool.pending || pool.active >= pool.max * 0.9 }"
          />
          <div class="spaces">
            <div
              v-for="(label, k) in {
                active: '活跃',
                idle: '空闲',
                max: '上限',
                pending: '等待线程',
                timeouts: '累计超时',
              }"
              :key="k"
            >
              <small>{{ label }}</small
              ><b>{{ pool[k] ?? '—' }}</b>
            </div>
            <div>
              <small>平均获取 ms</small
              ><b>{{
                pool.samples && pool.acquire != null ? ((1000 * pool.acquire) / pool.samples).toFixed(2) : '—'
              }}</b>
            </div>
          </div>
          <p v-if="pool.pending">有线程正在等待连接，请检查慢查询和长事务。</p>
        </div>
      </template>
      <template v-if="tab === 'SQL'">
        <b>运行日志 · 本次启动</b>
        <TimingTable v-if="logRows.length" :rows="logRows" logs />
        <p v-else>
          最近的运行日志中没有带耗时的 SQL。支持 Druid 慢 SQL、P6Spy、MyBatis-Plus 和 log4jdbc
          的单行计时日志。
        </p>
        <small>只统计当前日志缓冲区内的记录，最多 1200 行。相同语句合并计算。</small>
        <template v-if="sql.length"
          ><p>SQL / Mapper 计时指标 · 进程累计</p>
          <TimingTable :rows="sql"
        /></template>
      </template>
    </template>
  </div>
</template>
<style scoped>
.jvm-bar {
  flex-wrap: wrap;
  margin-bottom: 6px;
}
.jvm-bar button,
nav button,
.body button {
  font-size: 13px;
  min-height: 29px;
}
nav {
  display: flex;
  border-bottom: 1px solid var(--line);
  margin: 0 -4px 10px;
  gap: 4px;
}
nav button {
  padding: 0 15px 6px;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  color: var(--mut);
}
nav button[aria-pressed='true'] {
  color: var(--accent-text);
  border-color: currentColor;
  font-weight: 600;
}
.body {
  --old: #cd842a;
  font-size: 13px;
  line-height: 1.6;
  user-select: text;
}
.body p {
  margin: 10px 0;
  color: var(--mut);
}
.body select {
  padding: 5px 8px;
}
.stats-row,
.spaces {
  display: grid;
  grid-template-columns: 1.35fr repeat(4, 1fr);
  gap: 8px;
  padding: 6px 0;
}
.stats-row strong,
.spaces b {
  display: block;
  font-size: 19px;
  font-weight: 600;
}
.spaces {
  grid-template-columns: repeat(6, 1fr);
  border-bottom: 1px solid var(--line);
}
.spaces b {
  font-size: 15px;
}
.legend {
  margin: 9px 0;
  gap: 14px;
}
.legend span:before {
  content: '';
  display: inline-block;
  width: 15px;
  height: 3px;
  vertical-align: middle;
  background: var(--accent-text);
  margin-right: 5px;
}
.legend span + span:before {
  background: var(--old);
}
.plot {
  height: 94px;
  position: relative;
  margin: 0 4px 6px 52px;
  background: linear-gradient(var(--line) 1px, transparent 1px) 0 0/100% 50%;
  border-bottom: 1px solid var(--line);
}
.plot svg {
  width: 100%;
  height: 100%;
}
.plot small {
  position: absolute;
  right: calc(100% + 9px);
  top: -6px;
  font-size: 11px;
}
.plot small + small {
  top: auto;
  bottom: -5px;
}
.pool {
  margin: 14px 0;
}
progress {
  accent-color: var(--accent-text);
  width: 100%;
  height: 10px;
}
progress.hot {
  accent-color: var(--old);
}
summary {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 7px 0;
  cursor: pointer;
  border-bottom: 1px solid var(--line);
}
summary:hover {
  background: var(--soft);
}
summary b {
  min-width: 60px;
  color: var(--accent-text);
  text-align: right;
}
summary span {
  flex: 1;
  overflow-wrap: anywhere;
}
summary:after {
  content: '▸';
  color: var(--mut);
}
details[open] summary:after {
  transform: rotate(90deg);
}
pre {
  padding: 10px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--soft);
  font:
    13px/1.6 Consolas,
    monospace;
}
@container (max-width:740px) {
  .spaces {
    grid-template-columns: repeat(3, 1fr);
  }
  .stats-row strong {
    font-size: 16px;
  }
}
</style>
