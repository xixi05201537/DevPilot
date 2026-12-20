<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { fold, sql, source, type Pair } from './logTools'
import { utility } from './runtime'
const props = defineProps<{
  sources: { id: string; title: string; name: string }[]
  active: string
  query: string
}>()
const emit = defineEmits(['close', 'ai'])
const left = ref(props.query ? '' : props.active),
  right = ref(props.sources.find((s) => s.id !== props.active)?.id || ''),
  split = ref(false),
  term = ref(props.query),
  compact = ref(true),
  pretty = ref(true),
  slow = ref(1000),
  stats = ref(false),
  pause = ref(false),
  history = ref(false),
  message = ref(''),
  time = ref(''),
  day = ref(new Date(Date.now() - new Date().getTimezoneOffset() * 60000).toISOString().slice(0, 10))
const data = ref<Pair[]>([]),
  archived = ref<Pair[]>([]),
  pending = ref<Pair[]>([]),
  follow = ref(true),
  body = ref<HTMLElement>()
const names = new Map(props.sources.map((s) => [s.id, s.title]))
let alive = true,
  after = 0,
  timer = 0
async function read() {
  try {
    const rows = await invoke<Pair[]>('merged_logs', { ids: [...names.keys()], after })
    if (rows.length) {
      after = rows.at(-1)![1].seq
      const target = pause.value ? pending : data
      target.value = [...target.value, ...rows].slice(-2400)
      scroll()
    }
  } catch (e) {
    message.value = String(e)
  } finally {
    if (alive) timer = window.setTimeout(read, 1100)
  }
}
function scroll() {
  if (follow.value && !pause.value && !history.value)
    requestAnimationFrame(() =>
      body.value?.querySelectorAll('section').forEach((el) => (el.scrollTop = el.scrollHeight)),
    )
}
function toggle() {
  pause.value = !pause.value
  if (!pause.value) {
    data.value = [...data.value, ...pending.value].slice(-2400)
    pending.value = []
    scroll()
  }
}
onMounted(read)
onUnmounted(() => {
  alive = false
  clearTimeout(timer)
})
async function disk() {
  message.value = '读取中…'
  try {
    const ids = props.sources.map((s) => [...s.id.split('|'), s.name])
    archived.value = await invoke<Pair[]>('history', { ids, day: day.value, keyword: term.value, context: 0 })
    history.value = true
    message.value = ''
  } catch (e) {
    message.value = String(e)
  }
}
const rows = computed(() => (history.value ? archived.value : data.value))
const filtered = computed(() =>
  rows.value.filter(
    ([key, l]) =>
      (!left.value || key === left.value || (split.value && (!right.value || key === right.value))) &&
      (!time.value || l.time >= time.value) &&
      l.text.toLowerCase().includes(term.value.trim().toLowerCase()),
  ),
)
const panes = computed(() =>
  (split.value ? [left.value, right.value] : [left.value]).map((id) =>
    fold(
      filtered.value.filter(([key]) => !id || key === id),
      compact.value,
    ),
  ),
)
const counts = computed(() => {
  const map = new Map<string, number>()
  for (const [, l] of filtered.value) {
    const err =
      l.text.match(/[\w.$]+(?:Exception|Error)\b/)?.[0] ||
      (l.kind === 'err' || /ERROR/.test(l.text) ? l.text.slice(0, 80) : '')
    if (err) map.set(err, (map.get(err) || 0) + 1)
  }
  return [...map].sort((a, b) => b[1] - a[1]).slice(0, 12)
})
function track(v: string) {
  term.value = v
  left.value = ''
  split.value = false
}
async function jump(id: string, text: string) {
  const [file, line] = source(text) || []
  if (!file) return
  try {
    await utility('goto', { root: id.split('|')[0], file, line: Number(line) })
    message.value = '已请求 VS Code 打开 ' + file
  } catch (e) {
    message.value = String(e)
  }
}
</script>
<template>
  <div class="overlay lab" @click.self="emit('close')">
    <div class="lab-main">
      <div class="bar">
        <h2>日志分析</h2>
        <input v-model="term" placeholder="关键词 / TraceId" /><button @click="track('')">全部服务</button
        ><button @click="split = !split">{{ split ? '合并' : '分屏' }}</button
        ><button @click="stats = !stats">异常统计</button
        ><button :disabled="history" @click="toggle">{{ pause ? '继续 · ' + pending.length : '暂停' }}</button
        ><button class="end" title="关闭日志分析" @click="emit('close')"><Icon n="X" /></button>
      </div>
      <div class="bar">
        <input type="date" v-model="day" /><input
          type="time"
          step="1"
          v-model="time"
          title="只显示此时间之后的记录"
        /><button @click="disk">查历史</button><button v-if="history" @click="history = false">回实时</button
        ><label><input type="checkbox" v-model="compact" />折叠堆栈和重复行</label
        ><label><input type="checkbox" v-model="pretty" />SQL</label
        ><label>慢请求 <input type="number" min="1" v-model.number="slow" style="width: 78px" /> ms</label
        ><label><input type="checkbox" v-model="follow" />跟随</label>
      </div>
      <small
        >{{ message || (history ? '历史最多 1200 行' : '实时缓冲 2400 行') }} · 匹配 {{ filtered.length }} 行
        · 点击请求 ID 跨服务检索，点击源码位置打开 VS Code</small
      >
      <div v-if="stats" class="bar stats">
        <b>当前匹配范围</b><span v-if="!counts.length">无异常</span
        ><button v-for="[name, count] in counts" @click="track(name)">{{ name }} × {{ count }}</button>
      </div>
      <div class="lab-panes" ref="body">
        <div v-for="(rows, i) in panes" :key="i">
          <div class="bar">
            <select
              :value="i ? right : left"
              @change="
                i
                  ? (right = ($event.target as HTMLSelectElement).value)
                  : (left = ($event.target as HTMLSelectElement).value)
              "
            >
              <option value="">全部服务</option>
              <option v-for="s in sources" :value="s.id">{{ s.title }}</option></select
            ><small>{{ rows.length }} 条</small>
          </div>
          <section>
            <div v-if="!rows.length">暂无匹配日志</div>
            <div
              v-for="r in rows"
              :key="r.id + r.l.seq"
              :class="[r.l.kind, { slow: r.ms >= slow && r.ms > 0 }]"
            >
              <small>{{ r.l.time }}　{{ names.get(r.id) }}</small>
              <button v-if="r.trace" @click="track(r.trace)">{{ r.trace }}</button
              ><b v-if="r.n > 1"> × {{ r.n }}</b>
              <pre @dblclick="jump(r.id, r.l.text)">{{ pretty ? sql(r.l.text) : r.l.text }}</pre>
              <button v-if="source(r.l.text)" @click="jump(r.id, r.l.text)">
                {{ source(r.l.text)?.join(':') }}
              </button>
              <details v-if="r.stack.length">
                <summary>堆栈 / 参数 · {{ r.stack.length }} 行</summary>
                <pre v-for="t in r.stack" :class="{ jump: source(t) }" @click="jump(r.id, t)">{{ t }}</pre>
              </details>
            </div>
          </section>
        </div>
      </div>
    </div>
  </div>
</template>
<style>
.lab {
  z-index: 8;
}
.lab-main {
  display: flex;
  flex-direction: column;
  background: var(--surface);
  width: 96vw;
  height: 94vh;
  padding: 18px;
  gap: 10px;
  border-radius: 14px;
}
.lab-main > .bar {
  flex-wrap: wrap;
}
.lab-main h2 {
  margin: 0;
}
.lab-panes {
  display: flex;
  gap: 10px;
  flex: 1;
  min-height: 0;
}
.lab-panes > div {
  min-width: 0;
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.lab-panes section {
  overflow: auto;
  flex: 1;
  padding: 14px;
  background: #101c2c;
  color: #dbe8fa;
  border-radius: 10px;
  user-select: text;
}
.lab-panes pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  margin: 4px 0 9px;
  line-height: 1.55;
}
.lab-panes .err {
  color: #ff9e99;
}
.lab-panes .slow {
  background: #60451f;
}
.lab-panes section small {
  color: #9db2cf;
}
.lab-panes section button,
.lab-panes summary,
.lab .jump {
  color: #78dfcd;
  cursor: pointer;
  height: auto;
  padding: 1px 5px;
}
.lab .stats {
  max-height: 14vh;
  overflow: auto;
}
.lab .stats button {
  background: var(--tint);
  color: var(--accent-text);
}
.lab select {
  max-width: 80%;
}
</style>
