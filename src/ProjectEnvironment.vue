<script setup lang="ts">
import { computed, ref, onMounted } from 'vue'
import { utility, defaults } from './runtime'
import { stored } from './studio'
import { teamPreview, teamExport, envDifference, type Team } from './team'
import { branchChanges, heads } from './operations'
import { effectiveImports } from './groups'
const props = defineProps<{ project: any; states: Record<string, any> }>()
const emit = defineEmits(['save', 'restore-services', 'check-branch'])
const p = props.project,
  root = p.root
const note = ref(''),
  busy = ref(false),
  listeners = ref<any[]>([]),
  filter = ref(''),
  checked = ref(false)
const change = computed(() => branchChanges[root])
const buildFiles = computed(() =>
  change.value?.files.filter((f) =>
    /(pom\.xml|\.gradle(\.kts)?|application[^/]*\.(properties|ya?ml)|package.*json|\.lock|\.env.*|go\.(mod|sum)|requirements.*txt|pyproject.toml)$/i.test(
      f,
    ),
  ),
)
const endpoints = stored<Record<string, Record<string, number>>>('localEndpoints', {})
const ports = ref({ ...{ Redis: 6379, MySQL: 3306, Nacos: 8848 }, ...endpoints.value[root] }),
  checks = ref<any[]>([])
const id = (s: any) => root + '|' + s.dir
const external = computed(() => {
  const managed = new Set(
    Object.values(props.states).flatMap((v) => [v.pid, ...(v.processes || []).map((c: any) => c.pid)]),
  )
  return listeners.value
    .filter((x) => !managed.has(x.pid))
    .map((x) => ({
      ...x,
      service: p.services.find((s: any) => s.port === Number(x.address.split(':').at(-1)))?.name,
    }))
    .filter((x) =>
      [x.service, x.name, x.address, x.pid]
        .join(' ')
        .toLowerCase()
        .includes(filter.value.trim().toLowerCase()),
    )
    .sort((a, b) => Number(!!b.service) - Number(!!a.service))
})
const diff = computed(() => envDifference(p.profileConfig?.env || {}))
const preview = ref<ReturnType<typeof teamPreview>>()
async function run(op: string) {
  if (busy.value) return
  busy.value = true
  note.value = ''
  try {
    if (op === 'ports') {
      listeners.value = await utility('ports')
      checked.value = true
    }
    if (op === 'check') {
      checks.value = []
      checks.value = await utility('local_check', { ports: Object.values(ports.value) })
      endpoints.value[root] = { ...ports.value }
    }
    if (op === 'save') {
      const config = teamExport(p)
      teamPreview(p, config)
      await utility('team_save', { root, config })
      note.value = '已在项目根目录新建 .devpilot.json'
    }
    if (op === 'load') {
      preview.value = undefined
      preview.value = teamPreview(p, await utility<Team>('team_load', { root }))
    }
  } catch (e) {
    note.value = String(e)
  } finally {
    busy.value = false
  }
}
function apply() {
  if (!preview.value) return
  for (const rule of preview.value.rules) {
    const s = p.services.find((s: any) => s.dir === rule.dir)
    if (s) {
      s.heap = rule.heap
      s.port = rule.port
    }
  }
  ;(p.custom ??= []).push(...preview.value.groups)
  preview.value = undefined
  emit('save')
  note.value = '团队设置已应用，下次启动生效'
}
type Snapshot = { time: number; root: string; branch: string; mode: string; groups: string[]; ids: string[] }
const snapshots = stored<Snapshot[]>('environmentSnapshots', []),
  confirm = ref<Snapshot>()
const local = computed(() => snapshots.value.filter((t) => t.root === root))
function snapshot() {
  snapshots.value = [
    {
      root,
      time: Date.now(),
      branch: heads[root]?.branch || '',
      mode: p.profileConfig?.mode || '',
      groups: [...effectiveImports(p), ...(p.custom || [])].map((g) => g.name),
      ids: p.services.map(id).filter((key: string) => props.states[key]?.phase === 'running'),
    },
    ...snapshots.value,
  ].slice(0, 50)
}
function restore(t: Snapshot) {
  p.profileConfig ??= defaults()
  p.profileConfig.mode = t.mode
  emit('save')
  confirm.value = undefined
  if (t.ids.length) emit('restore-services', t.ids)
  else note.value = '已恢复环境选择'
}
onMounted(() => run('ports'))
</script>
<template>
  <p role="status" v-if="note" class="environment-note">{{ note }}</p>
  <article v-if="change">
    <b>{{ change.before }} → {{ change.after }}</b>
    <p>分支切换涉及 {{ change.files.length }} 个文件（最多 2000），请核对依赖和配置。</p>
    <div v-for="f in buildFiles">{{ f }}</div>
    <button @click="emit('check-branch', change.files)">查看可能受影响的服务</button
    ><button @click="delete branchChanges[root]">知道了</button>
  </article>
  <h3>开发环境快照</h3>
  <small
    >{{ heads[root]?.branch || '未识别分支' }} ·
    {{ p.profileConfig?.mode || '继承环境' }}　记录当前分支、环境名、组合名称和运行中的服务。</small
  >
  <button @click="snapshot">保存快照</button>
  <details v-for="t in local" :key="t.time">
    <summary>
      {{ new Date(t.time).toLocaleString() }}　{{ t.branch }} · {{ t.mode || '继承环境' }} ·
      {{ t.ids.length }} 个服务
    </summary>
    <p>组合记录　{{ t.groups.join('、') || '无' }}</p>
    <p>
      服务　{{
        t.ids.map((k) => p.services.find((s: any) => id(s) === k)?.name || '已移除').join('、') || '无'
      }}
    </p>
    <button @click="confirm = t">恢复…</button
    ><button @click="snapshots = snapshots.filter((x) => x.time !== t.time)">移除快照</button>
    <div v-if="confirm === t">
      <b v-if="t.branch !== heads[root]?.branch">当前分支与快照不同。</b
      >仅切换环境并启动缺少的服务，跳过已移除项，不切分支、不改组合、不重启已有进程。<button
        @click="restore(t)"
      >
        确认恢复
      </button>
    </div>
  </details>
  <h3>环境差异</h3>
  <small>同一行字母相同代表值一致。仅比较已配置变量，不显示原值。</small>
  <table v-if="diff.length" class="env-diff">
    <thead>
      <tr>
        <th>变量</th>
        <th>local</th>
        <th>dev</th>
        <th>test</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="r in diff">
        <td>{{ r.key }}{{ r.same ? '' : ' *' }}</td>
        <td v-for="v in r.labels">{{ v }}</td>
      </tr>
    </tbody>
  </table>
  <small v-else>尚未配置项目环境变量</small>
  <h3>本地中间件</h3>
  <small>只检查 127.0.0.1 的 TCP 连接，不验证账号或业务健康。</small
  ><label v-for="(port, k, i) in ports"
    >{{ k }}<input type="number" min="1" max="65535" v-model.number="ports[k]" /><span
      v-if="checks[i]?.port === port"
      >{{ checks[i].ok ? '可连接 · ' + checks[i].ms + ' ms' : '未连接' }}</span
    ></label
  ><button :disabled="busy" @click="run('check')">检查连接</button>
  <h3>外部监听进程 · 只读</h3>
  <div class="bar">
    <input placeholder="进程名 / 端口 / PID" v-model="filter" /><button
      :disabled="busy"
      @click="run('ports')"
    >
      刷新
    </button>
  </div>
  <small>排除已采样的托管进程。端口相同仅作提示，不能证明服务身份。</small
  ><small v-if="checked">{{ external.length }} 条记录</small>
  <div class="external-list">
    <div class="bar proc" v-for="x in external">
      <b>{{ x.name }}</b
      ><small>{{ x.pid }}</small
      ><span class="end">{{ x.address }}</span
      ><b v-if="x.service">与 {{ x.service }} 同端口</b>
    </div>
  </div>
  <h3>团队配置 · .devpilot.json</h3>
  <small
    >仅共享自动识别的相对服务标识、端口、堆大小和本项目自定义组合依赖。排除命令、路径配置、环境变量和跨项目组合。新建文件不会覆盖旧文件。</small
  >
  <div class="bar">
    <button :disabled="busy" @click="run('save')">在项目目录新建配置</button
    ><button :disabled="busy" @click="run('load')">预览导入</button>
  </div>
  <article v-if="preview">
    <b>将更新 {{ preview.rules.length }} 个服务，新增 {{ preview.groups.length }} 个组合</b
    ><small>跳过 {{ preview.skipped }} 个无法匹配或同名的项</small>
    <div v-for="r in preview.rules">
      {{ r.dir }} · 端口 {{ r.port ?? '默认' }} · 堆 {{ r.heap ?? '默认' }}
    </div>
    <div v-for="g in preview.groups">
      {{ g.name }} · {{ g.members.map((k) => k.slice(root.length + 1)).join('、') }}
    </div>
    <button class="primary" @click="apply">确认应用</button><button @click="preview = undefined">取消</button>
  </article>
</template>
<style scoped>
.external-list {
  max-height: 185px;
  overflow: auto;
}
.env-diff {
  width: 100%;
  table-layout: fixed;
}
.env-diff th,
.env-diff td {
  text-align: left;
  padding: 6px;
  white-space: normal;
  overflow-wrap: anywhere;
}
.env-diff th:first-child {
  width: 43%;
}
.environment-note {
  position: sticky;
  top: 0;
  background: var(--tint);
  color: var(--accent-text);
  padding: 8px;
  z-index: 1;
}
</style>
