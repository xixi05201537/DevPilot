<script setup lang="ts">
import { launchService } from './runtime'
import { ref, computed, nextTick, onMounted, onUnmounted, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { effectiveImports, memberIds, runGroup, type Group, type GroupData } from './groups'
import { labels, summary } from './status'
type Service = { dir: string; name: string; port: number | null; module: string; args?: string }
type Project = GroupData & {
  name: string
  root: string
  jdk: string
  services: Service[]
}
type Item = { project: Project; name: string; items: {p:Project;s:Service}[]; detail: string; group?: Group }
const query = ref(''),
  idx = ref(0),
  projects = ref<Project[]>([]),
  input = ref<HTMLInputElement>(),
  busy = ref(false),
  note = ref('')
const states = ref<Record<string, { pid: number | null; phase: string }>>({})
const status = (p: Project, s: Service) => states.value[p.root + '|' + s.dir]
const count = (i: Item) => i.items.filter(({p,s}) => status(p,s)?.pid || ['waiting','retrying'].includes(status(p,s)?.phase)).length
function display(i: Item) {
  const phases = i.items.map(({p,s}) => status(p,s)?.phase || 'stopped')
  const { phase, ready } = summary(phases)
  const detail = i.group ? ready + ' / ' + phases.length : ''
  return { phase, text: i.group ? detail : labels[phase] }
}
const results = computed(() => {
  const out: Item[] = []
  const catalog = new Map(projects.value.flatMap(p=>p.services.map(s=>[p.root+'|'+s.dir,{p,s}] as const)))
  for (const project of projects.value) {
    for (const g of [...effectiveImports(project), ...(project.custom || [])]) {
      const items = memberIds(g,project.root).map(id=>catalog.get(id)!)
      if (items.length && items.every(Boolean))
        out.push({ project, name: g.name, items, detail: items.length + ' 个服务', group: g })
    }
    for (const s of project.services)
      out.push({
        project,
        name: s.name,
        items: [{p:project,s}],
        detail: s.module + (s.port ? ' · ' + s.port : ''),
      })
  }
  const word = query.value.toLowerCase().trim()
  return out
    .filter((i) =>
      [i.name, i.project.name, i.detail, ...(i.group ? [] : [i.items[0].s.dir])]
        .join(' ')
        .toLowerCase()
        .includes(word),
    )
    .sort((a, b) => Number(b.name.toLowerCase() === word) - Number(a.name.toLowerCase() === word))
})
const selected = computed(() => results.value[idx.value])
const windowAction = (action: string, service?: string[]) => invoke('window_action', { action, service })
function logs(i?: Item) {
  return windowAction('main', i ? [i.items[0].p.root, i.items[0].s.dir] : undefined)
}
async function refresh() {
  const [s] = await invoke<[typeof states.value, unknown]>('snapshot', { id: '', after: 0 })
  states.value = s
}
let timer: number | undefined
function reset() {
  projects.value = JSON.parse(localStorage.getItem('projects') || '[]')
  query.value = ''
  idx.value = 0
  note.value = ''
  nextTick(() => {
    input.value?.focus()
    input.value?.select()
  })
  clearInterval(timer)
  refresh()
  timer = window.setInterval(refresh, 850)
}
function move(by: number) {
  if (!results.value.length) return
  idx.value = (idx.value + by + results.value.length) % results.value.length
  nextTick(() => document.querySelector('.quick .picked')?.scrollIntoView({ block: 'nearest' }))
}
async function run(i: Item, op: string) {
  if (!i || busy.value) return
  busy.value = true
  note.value = ''
  try {
    if (i.group) await runGroup(i.group,op,i.items)
    else for (const {p,s} of i.items) {
      if (op === 'start' && status(p, s)?.pid) continue
      await invoke('control', {
        op,
        spec: {
          root: p.root,
          service: launchService(p,s),
          jdk: p.jdk,
          args: (s.args || '')
            .split('\n')
            .map((x) => x.trim())
            .filter(Boolean),
        },
      })
    }
    await refresh()
    note.value =
      i.name + ' · ' + ({ start: '已请求启动', stop: '已停止', restart: '已请求重启' }[op] || '')
  } catch (e) {
    note.value = String(e)
  } finally {
    busy.value = false
  }
}
function key(e: KeyboardEvent) {
  if (e.isComposing || (e.repeat && e.key === 'Enter')) return
  if (e.key === 'Escape') windowAction('dismiss')
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault()
    move(e.key === 'ArrowDown' ? 1 : -1)
  }
  if (e.key === 'Enter' && selected.value && e.target === input.value) {
    e.preventDefault()
    const i = selected.value
    if (e.ctrlKey || e.metaKey) run(i, 'restart')
    else if (count(i) === i.items.length) logs(i)
    else run(i, 'start')
  }
}
watch(query, () => {
  idx.value = 0
  note.value = ''
  document.querySelector('.quick-list')?.scrollTo(0, 0)
})
onMounted(() => {
  window.addEventListener('storage', e => {
    if (e.key !== 'projects') return
    projects.value = JSON.parse(e.newValue || '[]')
    idx.value = 0
    note.value = ''
  })
  listen('mini-open', reset)
  window.addEventListener('keydown', key)
  window.addEventListener('focus', reset)
  window.addEventListener('blur', () => clearInterval(timer))
  if (document.hasFocus()) reset()
})
onUnmounted(() => clearInterval(timer))
</script>
<template>
  <div class="quick">
    <div class="quick-search" data-tauri-drag-region>
      <Icon n="Search" /><input
        ref="input"
        v-model="query"
        placeholder="搜索服务、组合、项目或端口"
        autofocus
      />
      <button @click="logs()" title="打开工作台"><Icon n="PanelsTopLeft" /></button
      ><button @click="windowAction('dismiss')" title="收起"><Icon n="X" /></button>
    </div>
    <div class="quick-list">
      <div v-if="!results.length" class="quick-empty">
        {{ projects.length ? '没有匹配的服务' : '先在工作台导入一个项目'
        }}<button class="primary" @click="logs()">打开工作台</button>
      </div>
      <div
        v-for="(i, index) in results"
        :key="index"
        class="quick-row"
        :class="{ picked: idx === index }"
        @click="idx = index"
        @dblclick="logs(i)"
      >
        <div class="quick-symbol"><Icon :n="i.group ? 'Layers' : 'Box'" /></div>
        <div class="quick-title">
          <b>{{ i.name }}</b><small>{{ i.project.name }}　/　{{ i.detail }}</small>
        </div>
        <small class="quick-state" :title="i.group ? '运行中 / 全部服务' : display(i).text">
          <i class="dot" :class="display(i).phase" />{{ display(i).text }}
        </small>
        <button
          v-if="count(i) < i.items.length"
          :disabled="busy"
          title="启动"
          @click.stop="run(i, 'start')"
        >
          <Icon n="Play" />
        </button>
        <button v-if="count(i)" :disabled="busy" title="停止" @click.stop="run(i, 'stop')">
          <Icon n="Square" />
        </button>
        <button
          :disabled="busy || i.items.some(({p,s}) => status(p,s)?.phase === 'installing')"
          title="重启"
          @click.stop="run(i, 'restart')"
        >
          <Icon n="RotateCw" />
        </button>
        <button title="打开日志" @click.stop="logs(i)"><Icon n="Terminal" /></button>
      </div>
    </div>
    <div class="quick-bottom" :title="note">
      <b>DevPilot</b
      ><span>{{ note || '↑ ↓ 选择　 Enter 启动或查看日志　 Ctrl + Enter 重启　 Esc 收起' }}</span>
    </div>
  </div>
</template>
<style>
.quick {
  height: 100vh;
  display: flex;
  flex-direction: column;
  border: 1px solid #d4dee6;
  background: white;
  overflow: hidden;
}
.quick-search,
.quick-row,
.quick-bottom,
.quick-state {
  display: flex;
  align-items: center;
}
.quick-search {
  padding: 12px 15px 12px 22px;
  gap: 8px;
  border-bottom: 1px solid var(--line);
  color: var(--mut);
}
.quick-search input {
  flex: 1;
  outline: none;
  border: 0;
  font-size: 18px;
}
.quick-search > .icon svg {
  width: 22px;
  height: 22px;
}
.quick-list {
  overflow: auto;
  flex: 1;
  padding: 9px 12px;
  scrollbar-width: thin;
}
.quick-row {
  height: 56px;
  gap: 4px;
  border-radius: 10px;
  padding: 0 11px;
  cursor: pointer;
}
.quick-row:hover {
  background: #f4f7fa;
}
.quick-row.picked {
  background: #e8f7f3;
  color: #086859;
}
.quick-symbol {
  display: grid;
  place-items: center;
  width: 37px;
  height: 37px;
  border-radius: 9px;
  background: #eff2f8;
  color: #54667c;
}
.picked .quick-symbol {
  background: #cef0e6;
  color: #087e70;
}
.quick-title {
  display: grid;
  gap: 3px;
  margin: 0 9px;
  flex: 1;
  min-width: 0;
}
.quick-title b,
.quick-title small,
.quick-bottom span {
  white-space: nowrap;
  text-overflow: ellipsis;
  overflow: hidden;
}
.quick-title b {
  font-size: 15px;
}
.quick-state {
  gap: 6px;
  margin-right: 9px;
}
.quick-row button:hover {
  background: #d6eae8;
}
.quick-empty {
  height: 100%;
  display: grid;
  justify-items: center;
  align-content: center;
  gap: 16px;
  color: var(--mut);
}
.quick-bottom {
  border-top: 1px solid var(--line);
  padding: 0 20px;
  background: #f8fafc;
  gap: 24px;
  height: 44px;
  justify-content: space-between;
  color: #65768d;
  font-size: 13px;
}
.quick-bottom b {
  color: var(--green);
}
</style>
