<script setup lang="ts">
import { ref, computed } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { layout, tags, keys, assign } from './desktopPrefs'
import ProjectEnvironment from './ProjectEnvironment.vue'
import { limits, loadLimits, estimate } from './operations'
import { drawer, reportHistory, clearReports, diagnose } from './logDiagnosis'
import { studio } from './studio'
import { launchService } from './runtime'
const props = defineProps<{
  tab: string
  project: any
  selected: any
  states: Record<string, any>
  changed: any[]
  timings: any[]
}>()
const emit = defineEmits(['close', 'restart', 'save', 'restore-services'])
const validationLabel: Record<string, string> = { checking: '验证中', passed: '验证成功', failed: '验证失败' }
const audit = ref<any[]>([])
async function refresh() {
  audit.value = await studio('audit')
}
async function validate() {
  const p = props.project
  try {
    await invoke('control', {
      op: 'validate',
      spec: { root: p.root, jdk: p.jdk, args: [], service: launchService(p, props.selected) },
    })
    note.value = '验证已提交，请查看运行日志'
  } catch (e) {
    note.value = String(e)
  }
}
async function context() {
  const ids = props.project.services.map(id)
  const logs = await invoke<any[]>('merged_logs', { ids, after: 0 })
  const target = id(props.selected)
  let idx = logs.length - 1
  while (
    idx >= 0 &&
    (logs[idx][0] !== target || !(logs[idx][1].kind === 'err' || /error|exception/i.test(logs[idx][1].text)))
  )
    idx--
  if (idx < 0) {
    note.value = '当前服务尚未发现错误'
    return
  }
  const rows = logs
    .slice(Math.max(0, idx - 25), idx + 12)
    .map(([key, l]: any) => ({ ...l, text: '[' + key.split('|')[1] + '] ' + l.text }))
  emit('close')
  diagnose(target, props.selected.name, '同项目异常上下文', rows)
}
const page = ref(props.tab),
  result = ref<any[]>([]),
  busy = ref(false),
  note = ref('')
const id = (s: any) => props.project.root + '|' + s.dir
const now = computed(() => props.states[id(props.selected)])
const tag = ref(
  tags.value[id(props.selected)] ? { ...tags.value[id(props.selected)] } : { note: '', color: '#159879' },
)
const yesterday = new Date()
yesterday.setDate(yesterday.getDate() - 1)
const yesterdayIds = computed(() => [
  ...new Set<string>(
    props.timings
      .filter(
        (t) =>
          new Date(t.time).toDateString() === yesterday.toDateString() &&
          props.project.services.some((s: any) => id(s) === t.id),
      )
      .map((t) => t.id),
  ),
])
const history = computed(() => props.timings.filter((t) => t.id === id(props.selected)).slice(0, 10))
const budget = computed(() =>
  estimate(
    props.states,
    props.project.services.filter((s: any) => !props.states[id(s)]?.pid),
  ),
)
async function check(all = false, changes?: string[]) {
  page.value = '运行检查'
  busy.value = true
  note.value = ''
  try {
    const p = props.project,
      items = all ? p.services : [props.selected]
    const report = await invoke<any[]>('preflight', {
      changes,
      specs: items.map((s: any) => ({ root: p.root, jdk: p.jdk, args: [], service: launchService(p, s) })),
    })
    result.value = report.map((v, i) => ({ ...v, name: items[i].name }))
  } catch (e) {
    note.value = String(e)
  } finally {
    busy.value = false
  }
}
async function apply() {
  try {
    await loadLimits()
    note.value = '调度设置已生效'
  } catch (e) {
    note.value = String(e)
  }
}
</script>
<template>
  <div class="overlay ops" @click.self="emit('close')">
    <section role="dialog" aria-label="项目运行检查">
      <header class="bar">
        <div>
          <small>{{ project.name }}</small>
          <h2>{{ selected.name }}</h2>
        </div>
        <button class="end" title="关闭检查" @click="emit('close')"><Icon n="X" /></button>
      </header>
      <nav class="bar">
        <button
          v-for="t in ['运行检查', '变更', '调度', 'AI 协作', '环境', '个性化']"
          :class="{ chosen: page === t }"
          @click="
            page = t;
            note = '';
            if (t === 'AI 协作') refresh()
          "
        >
          {{ t }}
        </button>
      </nav>
      <div class="ops-body">
        <ProjectEnvironment
          v-if="page === '环境'"
          :project="project"
          :states="states"
          @save="emit('save')"
          @restore-services="emit('restore-services', $event)"
          @check-branch="check(true, $event)"
        />
        <template v-if="page === '运行检查'">
          <div class="bar">
            <button class="primary" :disabled="busy" @click="check()">检查当前服务</button
            ><button :disabled="busy" @click="check(true)">检查整个项目</button>
          </div>
          <small>{{
            busy ? '正在检查…' : '检查工具链、构建文件、端口、前端依赖及 Git 变更。运行中的服务也会占用端口。'
          }}</small>
          <article v-for="r in result">
            <b>{{ r.name }}</b> ·
            {{ r.issues.length ? '请核对 ' + r.issues.length + ' 项' : '未发现常见问题' }}
            <div v-for="x in r.issues">{{ x }}</div>
            <details v-if="r.affected.length">
              <summary>可能相关的 Git 变更（{{ r.affected.length }}）</summary>
              <div v-for="f in r.affected">{{ f }}</div>
            </details>
          </article>
          <p>
            托管进程已用 {{ budget.used }} MB，启动项目其余服务预计再用
            {{ budget.additional }} MB（按堆上限估算，缺省 512 MB/个）。<b v-if="budget.over"
              >预计超出预算，将限制并发。</b
            >
          </p>
          <h3>进程树</h3>
          <small v-if="!now?.processes?.length">服务启动后显示进程及子进程的占用。</small>
          <div v-for="p in now?.processes" class="bar proc">
            <b>{{ p.name }}</b
            ><small>PID {{ p.pid }} ← {{ p.parent }}</small
            ><span class="end">{{ p.cpu.toFixed(1) }}%　{{ p.memory }} MB</span>
          </div>
          <h3>昨天启动过的服务</h3>
          <small>{{
            project.services
              .filter((s: any) => yesterdayIds.includes(id(s)))
              .map((s: any) => s.name)
              .join('、') || '暂无记录'
          }}</small
          ><button v-if="yesterdayIds.length" @click="emit('restore-services', yesterdayIds)">
            启动昨天的服务
          </button>
          <h3>最近启动耗时</h3>
          <small v-if="!history.length">服务就绪后记录耗时</small>
          <div class="bar proc" v-for="(t, i) in history">
            <span>{{ new Date(t.time).toLocaleString() }}</span
            ><meter min="0" :max="Math.max(...history.map((h) => h.ms))" :value="t.ms" /><b
              >{{ (t.ms / 1000).toFixed(1) }} 秒</b
            ><small v-if="history[i + 1] && t.ms > history[i + 1].ms * 1.3">变慢</small>
          </div>
        </template>
        <template v-if="page === '变更'"
          ><h3>运行中受影响的服务 · {{ changed.length }}</h3>
          <p>按模块源码和公共依赖检测。确认后才会编译并切换。</p>
          <article v-for="s in changed">
            <b>{{ s.name }}</b>
            <div v-for="f in states[id(s)].changes">{{ f }}</div>
            <small v-if="states[id(s)].edits">编辑锁生效中</small>
          </article>
          <button
            class="primary"
            :disabled="
              !changed.length || changed.some((s) => states[id(s)].edits || states[id(s)].rebuilding)
            "
            @click="emit('restart')"
          >
            确认编译并重启变更服务
          </button></template
        >
        <form v-if="page === '调度'" @submit.prevent="apply">
          <h3>全局并发与内存预算</h3>
          <label
            >同时启动上限<input
              type="number"
              v-model.number="limits.parallel"
              min="1"
              max="12"
              required /></label
          ><label
            >并行编译上限<input
              type="number"
              v-model.number="limits.builds"
              min="1"
              max="6"
              required /></label
          ><label
            >内存预算（MB，0 为不设预算）<input type="number" v-model.number="limits.budget" min="0" required
          /></label>
          <p>同一项目串行编译。可用内存低于 2 GB 或预计超出预算时，启动并发降为 1。</p>
          <small v-if="now?.available_mb">系统可用 {{ now.available_mb }} MB</small
          ><button class="primary">应用调度设置</button>
        </form>
        <template v-if="page === 'AI 协作'"
          ><h3>编辑任务</h3>
          <small>名称由 MCP 客户端登记，不代表已验证的编辑者身份。</small>
          <div v-for="s in project.services">
            <article v-for="[agent, start] in states[id(s)]?.tasks">
              {{ s.name }} · {{ agent }} · {{ Math.round((Date.now() - start) / 1000) }} 秒
            </article>
          </div>
          <button
            v-if="!selected.manual && selected.dir !== '@web'"
            :disabled="now?.edits || now?.rebuilding"
            @click="validate"
          >
            只验证编译
          </button>
          {{ validationLabel[now?.validation] }}
          <h3>故障上下文</h3>
          <small>发送当前服务最近错误前后、同项目多个服务的日志，沿用模型与脱敏设置。</small
          ><button class="primary" @click="context">发送上下文并诊断</button>
          <h3>诊断历史</h3>
          <small>本次会话最多保留 20 条，退出后清空。</small
          ><button
            v-for="r in reportHistory.filter((x) => x.id === id(selected))"
            @click="
              emit('close');
              drawer = r
            "
          >
            {{ new Date(r.time).toLocaleString() }} · {{ r.source }}</button
          ><button v-if="reportHistory.length" @click="clearReports">清空全部历史</button>
          <h3>本次会话 MCP 审计</h3>
          <button @click="refresh">刷新记录</button>
          <article v-for="a in audit.filter((a) => a.project === project.root || a.project === project.name)">
            {{ a.time }} · {{ a.name }} · {{ a.target }} {{ a.error || '已执行' }}
          </article></template
        >
        <template v-if="page === '个性化'"
          ><h3>服务标记</h3>
          <label>备注<input v-model="tag.note" maxlength="120" /></label
          ><label>侧栏标签色<input type="color" v-model="tag.color" /></label>
          <div class="bar">
            <button
              class="primary"
              @click="
                tags[id(selected)] = { ...tag };
                note = '已保存'
              "
            >
              保存标记</button
            ><button
              @click="
                delete tags[id(selected)];
                tag = { note: '', color: '#159879' }
              "
            >
              清除
            </button>
          </div>
          <label>显示技术栈图标<input type="checkbox" v-model="layout.icons" /></label>
          <h3>工作台快捷键</h3>
          <small>点击输入框并按下包含修饰键的字母组合。退格清除，重复组合不会生效。</small
          ><label v-for="(v, k) in keys"
            >{{ k }}<input readonly :value="v" @keydown.prevent.stop="assign($event, String(k))" /></label
          ><button @click="layout.width = layout.height = 0">重置布局</button></template
        >
        <p v-if="note">{{ note }}</p>
      </div>
    </section>
  </div>
</template>
<style>
.overlay.ops {
  display: flex;
  justify-content: flex-end;
  align-items: stretch;
  z-index: 9;
}
.ops > section {
  background: var(--surface);
  color: var(--ink);
  width: min(590px, 95vw);
  box-shadow: -8px 0 36px #071a3722;
  display: flex;
  flex-direction: column;
  padding: 24px;
  gap: 16px;
}
.ops h2 {
  margin: 4px 0;
}
.ops nav {
  border-bottom: 1px solid var(--line);
  padding-bottom: 10px;
  flex-wrap: wrap;
}
.ops nav .chosen {
  color: var(--accent-text);
  background: var(--tint);
}
.ops-body {
  overflow: auto;
  min-height: 0;
  line-height: 1.65;
  font-size: 14px;
  padding-right: 8px;
  overflow-wrap: anywhere;
}
.ops article,
.ops form {
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 15px;
  margin: 12px 0;
}
.ops small {
  display: block;
  color: var(--mut);
  margin: 6px 0;
}
.ops .proc {
  min-height: 36px;
  gap: 12px;
  border-bottom: 1px solid var(--line);
  font-variant-numeric: tabular-nums;
}
.ops label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin: 10px 0;
  gap: 12px;
}
.ops input,
.ops select {
  max-width: 55%;
  min-width: 0;
}
.ops summary {
  cursor: pointer;
  color: var(--accent-text);
}
.ops h3 {
  margin: 18px 0 8px;
}
.ops .bar {
  flex-wrap: wrap;
}
</style>
