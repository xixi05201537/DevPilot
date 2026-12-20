<script setup lang="ts">
import { ref, computed } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { layout, tags, keys, assign } from './desktopPrefs';
import ProjectEnvironment from './ProjectEnvironment.vue';
import { limits, loadLimits, estimate } from './operations';
import { drawer, reportHistory, clearReports, diagnose } from './logDiagnosis';
import { labels } from './status';
import { studio } from './studio';
import { launchService } from './runtime';
const props = defineProps<{
  tab: string;
  project: any;
  selected: any;
  states: Record<string, any>;
  changed: any[];
  timings: any[];
}>();
const emit = defineEmits(['close', 'restart', 'save', 'restore-services']);
const validationLabel: Record<string, string> = {
  checking: '验证中',
  passed: '验证成功',
  failed: '验证失败',
};
const audit = ref<any[]>([]);
async function refresh() {
  try {
    audit.value = await studio('audit');
  } catch (e) {
    note.value = String(e);
  }
}
async function validate() {
  const p = props.project;
  try {
    await invoke('control', {
      op: 'validate',
      spec: { root: p.root, jdk: p.jdk, args: [], service: launchService(p, props.selected) },
    });
    note.value = '验证已提交，请查看运行日志';
  } catch (e) {
    note.value = String(e);
  }
}
async function context() {
  const ids = props.project.services.map(id);
  const logs = await invoke<any[]>('merged_logs', { ids, after: 0 });
  const target = id(props.selected);
  let idx = logs.length - 1;
  while (
    idx >= 0 &&
    (logs[idx][0] !== target || !(logs[idx][1].kind === 'err' || /error|exception/i.test(logs[idx][1].text)))
  )
    idx--;
  if (idx < 0) {
    note.value = '当前服务尚未发现错误';
    return;
  }
  const rows = logs
    .slice(Math.max(0, idx - 25), idx + 12)
    .map(([key, l]: any) => ({ ...l, text: '[' + key.split('|')[1] + '] ' + l.text }));
  emit('close');
  diagnose(target, props.selected.name, '同项目异常上下文', rows);
}
const page = ref(props.tab === '进程树' ? '运行检查' : props.tab),
  result = ref<{ name: string; key: string; issues: string[]; affected: string[] }[]>([]),
  busy = ref(false),
  note = ref('');
const id = (s: any) => props.project.root + '|' + s.dir;
const now = computed(() => props.states[id(props.selected)]);
const tag = ref(
  tags.value[id(props.selected)] ? { ...tags.value[id(props.selected)] } : { note: '', color: '#159879' },
);
const yesterday = new Date();
yesterday.setDate(yesterday.getDate() - 1);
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
]);
const history = computed(() => props.timings.filter((t) => t.id === id(props.selected)).slice(0, 10));
const budget = computed(() =>
  estimate(
    props.states,
    props.project.services.filter((s: any) => !props.states[id(s)]?.pid),
  ),
);
const body = ref<HTMLElement>();
const whole = ref(false);
const phase = computed(() => now.value?.phase || 'stopped');
const issues = computed(() => result.value.filter((r) => r.issues.length));
const affected = computed(() => result.value.filter((r) => r.affected.length));
const hasOccupiedPort = computed(() => issues.value.some((r) => r.issues.some((x) => x.includes('端口'))));
const yesterdayNames = computed(() =>
  props.project.services
    .filter((s: any) => yesterdayIds.value.includes(id(s)))
    .map((s: any) => s.name)
    .join('、'),
);
const tabs = ['运行检查', '变更', '调度', 'AI 协作', '环境', '个性化'];
const checkError = ref(''),
  branchDiff = ref(false);
const summary = computed(() => {
  const count = whole.value ? '已检查 ' + result.value.length + ' 个服务，' : '';
  if (!issues.value.length) return count + '未发现常见问题';
  return whole.value
    ? count + issues.value.length + ' 个服务需核对'
    : issues.value[0].issues.length + ' 项需核对';
});
const scope = computed(() =>
  props.selected.manual
    ? '检查启动命令和端口'
    : props.selected.dir === '@web'
      ? '检查 Node.js、启动脚本、依赖和端口'
      : '检查 Java 环境、构建工具和端口',
);
const editing = computed(() => props.project.services.filter((s: any) => props.states[id(s)]?.tasks?.length));
const reports = computed(() => reportHistory.value.filter((x) => x.id === id(props.selected)));
const seconds = (ms: number) => (ms / 1000).toFixed(1) + ' 秒';
const memory = (mb: number) => (mb >= 1024 ? (mb / 1024).toFixed(1) + ' GB' : mb + ' MB');
function go(name: string) {
  page.value = name;
  note.value = '';
  if (body.value) body.value.scrollTop = 0;
  if (name === 'AI 协作') refresh();
}
async function check(all = false, changes?: string[]) {
  if (busy.value) return;
  go('运行检查');
  branchDiff.value = !!changes;
  checkError.value = '';
  whole.value = all;
  result.value = [];
  busy.value = true;
  note.value = '';
  try {
    const p = props.project,
      items = all ? p.services : [props.selected];
    const report = await invoke<any[]>('preflight', {
      changes,
      specs: items.map((s: any) => ({ root: p.root, jdk: p.jdk, args: [], service: launchService(p, s) })),
    });
    result.value = report.map((v, i) => ({ ...v, name: items[i].name, key: id(items[i]) }));
    if (changes && page.value === '运行检查') go('变更');
  } catch (e) {
    checkError.value = String(e);
  } finally {
    busy.value = false;
  }
}
async function apply() {
  try {
    await loadLimits();
    note.value = '调度设置已生效';
  } catch (e) {
    note.value = String(e);
  }
}
</script>
<template>
  <div class="overlay ops" @click.self="emit('close')">
    <section role="dialog" aria-label="项目运行检查">
      <header class="bar service-heading">
        <div>
          <small>{{ project.name }}</small>
          <h2>{{ selected.name }}</h2>
        </div>
        <span class="bar phase-label"><i class="dot" :class="phase" />{{ labels[phase] || phase }}</span>
        <button class="end" title="关闭检查" aria-label="关闭检查" @click="emit('close')">
          <Icon n="X" />
        </button>
      </header>
      <nav class="bar" aria-label="服务工具">
        <button
          v-for="t in tabs"
          :key="t"
          :class="{ chosen: page === t }"
          :aria-pressed="page === t"
          @click="go(t)"
        >
          {{ t }}<span v-if="t === '变更' && changed.length"> · {{ changed.length }}</span>
        </button>
      </nav>
      <div class="ops-body" ref="body">
        <ProjectEnvironment
          v-if="page === '环境'"
          :project="project"
          :states="states"
          @save="emit('save')"
          @restore-services="emit('restore-services', $event)"
          @check-branch="check(true, $event)"
        />
        <template v-if="page === '运行检查'">
          <div class="bar check-actions">
            <button class="primary" :disabled="busy" @click="check()">
              <Icon n="ScanLine" />检查启动环境
            </button>
            <button :disabled="busy" @click="check(true)">检查整个项目</button>
          </div>
          <small class="check-explain">{{ scope }}，不会启动服务。</small>
          <div role="status" class="check-feedback" v-if="busy || result.length || checkError">
            <span v-if="busy">正在检查{{ whole ? '整个项目' : '当前服务' }}…</span>
            <span v-else-if="checkError">{{ checkError }}</span>
            <template v-else>
              <b class="bar" :class="{ attention: issues.length }"
                ><Icon :n="issues.length ? 'TriangleAlert' : 'Check'" />{{ summary }}</b
              >
              <article v-for="r in issues" :key="r.key">
                <b v-if="whole">{{ r.name }}</b>
                <div v-for="x in r.issues">{{ x }}</div>
              </article>
              <small v-if="hasOccupiedPort">运行中的服务也会占用端口。</small>
            </template>
          </div>
          <section v-if="now?.processes?.length" class="ops-processes">
            <h3>进程树</h3>
            <div v-for="p in now.processes" class="bar proc" :key="p.pid">
              <b>{{ p.name }}</b
              ><small :title="'父进程 ' + p.parent">PID {{ p.pid }}</small
              ><span class="end">CPU {{ p.cpu.toFixed(1) }}%　{{ memory(p.memory) }}</span>
            </div>
          </section>
          <section v-if="history.length" class="ops-history">
            <h3>{{ history.length === 1 ? '上次启动' : '最近启动' }}</h3>
            <div class="bar proc" v-for="(t, i) in history" :key="t.time">
              <span>{{ new Date(t.time).toLocaleString() }}</span>
              <meter
                v-if="history.length > 1"
                min="0"
                :max="Math.max(...history.map((h) => h.ms))"
                :value="t.ms"
              />
              <b class="end">{{ seconds(t.ms) }}</b>
              <small v-if="history[i + 1] && t.ms > history[i + 1].ms * 1.3">变慢</small>
            </div>
          </section>
          <section v-if="yesterdayIds.length" class="bar restore-yesterday">
            <span>{{ yesterdayNames }}</span
            ><button class="end" @click="emit('restore-services', yesterdayIds)">启动昨天的服务</button>
          </section>
        </template>
        <template v-if="page === '变更'">
          <template v-if="changed.length">
            <h3>待重启服务 · {{ changed.length }}</h3>
            <article v-for="s in changed" :key="s.dir">
              <b>{{ s.name }}</b>
              <div v-for="f in states[id(s)].changes">{{ f }}</div>
              <small v-if="states[id(s)].edits">编辑锁生效中</small>
            </article>
            <button
              class="primary"
              :disabled="changed.some((s) => states[id(s)].edits || states[id(s)].rebuilding)"
              @click="emit('restart')"
            >
              确认编译并重启变更服务
            </button>
          </template>
          <small v-else>当前没有需要重新编译的运行中服务。</small>
          <template v-if="affected.length">
            <h3>
              {{ branchDiff ? '分支差异' : '相关 Git 变更' }} · {{ whole ? project.name : selected.name }}
            </h3>
            <div v-for="r in affected" :key="r.key">
              <b v-if="whole">{{ r.name }}</b>
              <div v-for="f in r.affected">{{ f }}</div>
            </div>
          </template>
          <small v-else-if="branchDiff">未匹配到受影响的服务。</small>
        </template>
        <form v-if="page === '调度'" @submit.prevent="apply">
          <h3>全局调度</h3>
          <small v-if="budget.used || budget.additional"
            >已用 {{ memory(budget.used) }} · 启动其余服务预计增加 {{ memory(budget.additional) }}</small
          ><small v-if="budget.over">预计超出预算，将限制并发。</small>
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
          ><h3 v-if="editing.length">编辑任务 · 客户端自报</h3>
          <div v-for="s in editing" :key="s.dir">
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
          <h3>AI 诊断</h3>
          <small>将最近错误及同项目相邻日志脱敏后发送给模型。</small
          ><button class="primary" @click="context">发送上下文并诊断</button>
          <h3 v-if="reports.length">本次诊断记录</h3>
          <button
            v-for="r in reports"
            @click="
              emit('close');
              drawer = r;
            "
          >
            {{ new Date(r.time).toLocaleString() }} · {{ r.source }}</button
          ><button v-if="reports.length" @click="clearReports">清空全部历史</button>
          <div class="bar">
            <h3>本次 MCP 操作</h3>
            <button class="end" @click="refresh">刷新</button>
          </div>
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
                note = '已保存';
              "
            >
              保存标记</button
            ><button
              @click="
                delete tags[id(selected)];
                tag = { note: '', color: '#159879' };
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
        <p v-if="note && page !== '运行检查'">{{ note }}</p>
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
}
.ops .service-heading {
  flex-wrap: nowrap;
  padding: 24px 24px 16px;
  gap: 12px;
}
.ops nav {
  padding: 0 24px 11px;
  border-bottom: 1px solid var(--line);
  gap: 6px;
}
.ops nav button {
  padding: 0 11px;
}
.ops nav button.chosen {
  background: var(--tint);
  color: var(--accent-text);
  font-weight: 600;
}
.ops .check-explain {
  margin: 8px 0 15px;
}
.ops .restore-yesterday {
  margin-top: 18px;
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
.ops .restore-yesterday span {
  flex: 1;
  min-width: 130px;
}
.ops .ops-history meter {
  flex: 1;
  max-width: 175px;
  accent-color: var(--green);
}
.ops-body {
  padding: 20px 24px;
  overflow: auto;
  min-height: 0;
  line-height: 1.65;
  font-size: 14px;
  overflow-wrap: anywhere;
}

.service-heading > div {
  min-width: 0;
}
.ops .service-heading small,
.ops .service-heading h2 {
  margin: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ops .service-heading h2 {
  font-size: 22px;
  line-height: 1.4;
  margin-top: 2px;
}
.phase-label {
  white-space: nowrap;
  color: var(--mut);
  font-size: 13px;
  flex-shrink: 0;
}
.ops .check-actions {
  gap: 10px;
}
.check-actions button:not(.primary) {
  color: var(--mut);
}
.check-feedback {
  padding: 12px 14px;
  border-radius: 9px;
  background: var(--soft);
  margin-bottom: 16px;
  color: var(--ink);
}
.check-feedback > b {
  color: var(--accent-text);
  font-weight: 600;
}
.check-feedback > b.attention {
  color: #b66a0b;
}
.ops .check-feedback article {
  margin: 6px 0 0;
  border: 0;
  padding: 0;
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
