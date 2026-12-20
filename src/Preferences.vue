<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { theme, themes, chooseTheme, channels, palette, setColor, resetPalette } from './theme'
import { effectiveImports, type GroupData } from './groups'
import { launchService,type BasicProject } from './runtime'
import { workbench } from './workbench'
import {grants,studio} from './studio'
import Diagnostics from './Diagnostics.vue'
import ServiceSettings from './ServiceSettings.vue'
import Updates from './Updates.vue'
import {monitorUpdates,latest,updating} from './updates'
import Migration from './Migration.vue'
import ShortcutEditor from './ShortcutEditor.vue'
const emit=defineEmits<{restore:[data:any];navigate:[show:boolean];select:[id:string];save:[]}>()
const props = defineProps<{ stars:string[]; projects: (GroupData & BasicProject)[]; current:string; activeId:string;visible:boolean;inactive:boolean }>()
type LogSettings = { enabled: boolean; directory: string; projects: Record<string,string>; maxMb: number; retentionDays:number; projectMaxMb: Record<string,number | ''> }
const logs = ref<LogSettings>()
const logProject = ref('')
const tabs = {desktop:'桌面',work:'工作台',appearance:'外观',logs:'日志存储',runtime:'运行环境',policy:'服务策略',ai:'AI 模型',mcp:'MCP',migration:'配置迁移',update:'更新'}
const sections=[
 {title:'通用',items:['desktop','work','appearance','logs']},
 {title:'项目与服务',items:['runtime','policy']},
 {title:'AI 与集成',items:['ai','mcp']},
 {title:'系统',items:['migration','update']},
] as const
const owner=computed(()=>props.projects.find(p=>p.root===props.current))
const service=computed(()=>owner.value?.services.find(s=>props.current+'|'+s.dir===props.activeId))
function selectProject(root:string){
 const first=props.projects.find(p=>p.root===root)?.services[0]
 if(first)emit('select',root+'|'+first.dir)
}
const tab = ref<keyof typeof tabs>('desktop')
function switchTab(next: keyof typeof tabs) {
  if (tab.value === next) return
  tab.value = next
  problem.value = message.value = ''
  if (next === 'logs') loadSettings()
}
const saving = ref(false)
async function loadSettings() {
  logs.value = undefined
  problem.value = message.value = ''
  logProject.value = props.current || props.projects[0]?.root || ''
  try { logs.value = {retentionDays:30,projectMaxMb:{}, ...await invoke<Partial<LogSettings>>('log_settings', {settings:null})} as LogSettings }
  catch(e) { problem.value = String(e) }
}
async function choose(project: boolean) {
  try {
    const path = await invoke<string | null>('choose_folder')
    if (!path || !logs.value) return
    if (project) logs.value.projects[logProject.value] = path
    else logs.value.directory = path
    message.value = ''
  } catch(e) { problem.value = String(e) }
}
async function saveLogs() {
  if (!logs.value || saving.value) return
  saving.value = true
  problem.value = message.value = ''
  const settings = { ...logs.value, projectMaxMb:Object.fromEntries(Object.entries(logs.value.projectMaxMb).filter(([,v]) => v !== '')), directory:logs.value.directory.trim(), projects: Object.fromEntries(Object.entries(logs.value.projects).filter(([,v]) => v.trim()).map(([k,v]) => [k,v.trim()])) }
  try {
    logs.value = await invoke<LogSettings>('log_settings',{settings})
    message.value = logs.value.enabled ? '已保存，后续日志将使用新设置。' : '已停止写入磁盘，原日志文件保留。'
  } catch(e) { problem.value = String(e) }
  finally { saving.value = false }
}
const shortcut = ref(''),
  startup = ref(false),
  busy = ref(false),
  problem = ref(''),
  message = ref('')
const enabled = ref(false),
  key = ref(''),
  wanted = ref(localStorage.getItem('mcpEnabled') === 'true')
const allowed = ref<string[]>(JSON.parse(localStorage.getItem('mcpProjects') || '[]'))
const audit=ref<any[]>([])
async function readAudit(){audit.value=await studio('audit')}
const categories={files:'目录',logs:'读日志',control:'启停与编辑锁',edit:'编辑组合',confirm:'写操作需确认'}
function permit(root:string,k:string,enabled:boolean){grants.value[root]={...grants.value[root],[k]:enabled};sync()}
const approved = computed(() => props.projects.filter((p) => allowed.value.includes(p.root)))
const endpoint = 'http://127.0.0.1:38471/mcp'
function open(next:keyof typeof tabs='desktop'){
  problem.value=message.value=''
  if(next==='logs'&&tab.value==='logs')loadSettings()
  switchTab(next)
  emit('navigate',true)
}
const action = (action: string) => invoke('window_action', { action })
async function changeBoot(e: Event) {
  const el = e.target as HTMLInputElement
  try {
    startup.value = await invoke('autostart', { enabled: el.checked })
    message.value = startup.value ? '登录后将启动 DevPilot 并驻留托盘' : '已关闭登录时启动'
  } catch (e) {
    problem.value = String(e)
  }
  el.checked = startup.value
}
let queue = Promise.resolve()
function sync(reset = false) {
  queue = queue.then(async () => {
    busy.value = true
    problem.value = ''
    message.value = ''
    try {
      key.value = await invoke<string>('configure_mcp', {
        enabled: wanted.value,
        projects: approved.value.map(({groupOverrides, ...p}) => ({...p, permissions:grants.value[p.root]||{}, services:p.services.map(s=>launchService(p,s)),groups:effectiveImports({...p, groupOverrides})})),
        reset,
      })
      enabled.value = !!key.value
      localStorage.setItem('mcpEnabled', String(enabled.value))
      localStorage.setItem('mcpProjects', JSON.stringify(allowed.value))
      if (reset) message.value = '已更换令牌，请更新 AI 客户端的授权信息'
    } catch (e) {
      problem.value = String(e)
      enabled.value = false
      wanted.value = false
      key.value = ''
    } finally {
      busy.value = false
    }
  })
}
function toggle() {
  wanted.value = !enabled.value
  sync()
}
async function copy(value: string, what: string) {
  try {
    await navigator.clipboard.writeText(value)
    message.value = what + '已复制'
  } catch {
    problem.value = '无法写入剪贴板，请检查系统权限'
  }
}
onMounted(async () => {
  monitorUpdates()
  shortcut.value = await invoke<string>('shortcut').catch(() => '')
  startup.value = await invoke<boolean>('autostart').catch(() => false)
  if (wanted.value) sync()
})
watch(
  () => props.projects,
  (items) => {
    const roots = new Set(items.map(p => p.root))
    const kept = allowed.value.filter(root => roots.has(root))
    if (kept.length !== allowed.value.length) {
      allowed.value = kept
      localStorage.setItem('mcpProjects', JSON.stringify(kept))
    }
    if (wanted.value || enabled.value) sync()
  },
  { deep: true },
)
defineExpose({ open, synced:()=>queue, allowed:()=>enabled.value?approved.value.map(p=>p.root):[] })
</script>
<template>
  <Teleport defer to="#settings-links"><div class="settings-section">
    <button v-if="latest?.newer" class="new-release" @click="open('update')"><Icon n="ArrowDownToLine"/>{{updating?'正在更新':'发现新版本'}} {{latest.version}}</button>
    <button title="迷你启动窗" @click="action('toggle')">
      <Icon n="PanelsTopLeft" />快速启动<small class="end" :title="shortcut">{{ shortcut.replaceAll(' ', '') }}</small>
    </button>
    <button title="设置" :class="{active:visible}" @click="open()">
      <Icon n="Settings2" />设置<i
        class="dot end"
        :class="problem ? 'failed' : enabled ? 'running' : ''"
      />
    </button>
  </div></Teleport>
  <main v-if="visible" :inert="inactive" class="preferences hub">
    <header><Icon n="Settings2"/><b>设置</b><Icon n="ChevronRight"/>{{tabs[tab]}}
      <button title="关闭设置" class="end" @click="emit('navigate',false)"><Icon n="ArrowLeft"/>返回</button>
    </header>
    <div class="settings-grid">
      <nav aria-label="设置分类">
        <section v-for="group in sections" :key="group.title"><small>{{group.title}}</small>
          <button v-for="id in group.items" :key="id" :aria-pressed="tab===id" @click="switchTab(id)">{{tabs[id]}}</button>
        </section>
      </nav>
      <section class="hub-body" :key="tab">
        <div class="bar"><h2>{{tabs[tab]}}</h2>
          <select v-if="tab==='policy' && owner" class="end" aria-label="选择服务" :value="activeId" @change="emit('select',($event.target as HTMLSelectElement).value)">
            <optgroup v-for="p in projects" :key="p.root" :label="p.name"><option v-for="s in p.services" :key="s.dir" :value="p.root+'|'+s.dir">{{p.name}} / {{s.name}}</option></optgroup>
          </select>
          <select v-if="(tab==='runtime'||tab==='ai')&&owner" class="end" aria-label="选择项目" :value="current" @change="selectProject(($event.target as HTMLSelectElement).value)">
            <option v-for="p in projects" :key="p.root" :value="p.root">{{p.name}}</option>
          </select>
        </div>
        <Diagnostics v-if="tab==='ai'" :key="current" :root="current"/>
        <template v-else-if="tab==='runtime'||tab==='policy'">
          <ServiceSettings v-if="owner&&service" :key="activeId" :project="owner" :service="service" :tab="tab" @save="emit('save')"/>
          <small v-else>请先通过左侧项目栏的加号导入项目。</small>
        </template>
        <template v-else-if="tab==='appearance'">
          <b>界面主题</b>
          <div class="theme-options">
            <button v-for="(name,id) in themes" :key="id" :data-preview="id" :aria-pressed="theme === id" @click="chooseTheme(id)">
              <span class="theme-sample" aria-hidden="true"><i></i><i></i></span>
              <span class="bar">{{ name }}<Icon v-if="theme===id" class="end" n="Check" /></span>
            </button>
          </div>
          <div class="palette-editor">
            <div class="bar">
              <button class="choose-custom" :aria-pressed="theme==='custom'" @click="chooseTheme('custom')">自定义配色<Icon n="Check" v-if="theme==='custom'" /></button>
              <button class="end" @click="resetPalette">恢复默认配色</button>
            </div>
            <div class="palette-fields">
              <label v-for="(title,id) in channels" :key="id">
                <input type="color" :aria-label="title" :value="palette[id]" @input="setColor(id,($event.target as HTMLInputElement).value)" />
                <span>{{ title }}<small>{{ palette[id].toUpperCase() }}</small></span>
              </label>
            </div>
          </div>
          <small>点击色块即可自定义。配色自动保存，同步到工作台和迷你启动窗。</small>
        </template>
        <template v-else-if="tab==='work'">
          <div class="pref-row">
            <div><b>刷新间隔</b><small>同时运行多个服务时，可降低界面刷新频率。</small></div>
            <select aria-label="刷新间隔" v-model.number="workbench.interval"><option :value="450">0.45 秒</option><option :value="1000">1 秒</option><option :value="2000">2 秒</option><option :value="5000">5 秒</option></select>
          </div>
          <div class="pref-row">
            <div><b>日志显示行数</b><small>只影响界面最近显示的行数，磁盘日志仍完整写入。</small></div>
            <select aria-label="日志显示行数" v-model.number="workbench.visibleLines"><option v-for="n in [200,500,800,1200]" :key="n" :value="n">{{n}} 行</option></select>
          </div>
          <div class="pref-row">
            <div><b>后台节能</b><small>主窗口隐藏时暂停界面轮询，保留服务和日志采集。</small></div>
            <input type="checkbox" aria-label="后台节能" v-model="workbench.background" />
          </div>
          <div class="pref-row">
            <div><b>紧凑列表</b><small>减小侧栏和批量管理行距，显示更多服务。</small></div>
            <input type="checkbox" aria-label="紧凑列表" v-model="workbench.compact" />
          </div>
          <small>以上设置即时生效，并自动保存在本机。</small>
        </template>
        <template v-else-if="tab==='logs'">
          <form class="log-settings" v-if="logs" @submit.prevent="saveLogs" @input="message = ''">
            <div class="pref-row">
              <div><b>保存运行日志到磁盘</b><small>按项目、服务和本地日期分目录，超过大小上限自动分卷。</small></div>
              <input type="checkbox" aria-label="保存运行日志到磁盘" v-model="logs.enabled" />
            </div>
            <template v-if="logs.enabled">
              <label>全局日志目录</label>
              <div class="bar"><input aria-label="全局日志目录" v-model="logs.directory" required /><button type="button" @click="choose(false)"><Icon n="Folder" />选择目录</button></div>
              <div class="bar size-rule"><b>单个文件上限</b><input aria-label="单个文件上限" v-model.number="logs.maxMb" min="1" max="10240" type="number" required />MB<b class="end">保留天数</b><input aria-label="保留天数" v-model.number="logs.retentionDays" min="0" max="36500" type="number" required />天</div>
              <small>{{ logs.retentionDays===0 ? '已关闭自动清理。' : '含今天，启动时、保存设置后及每天自动清理过期分卷。填 0 永久保留。' }}</small>
              <div v-if="projects.length" class="project-log">
                <div class="bar"><b>项目单独设置</b><select aria-label="日志项目" v-model="logProject" :title="logProject"><option v-for="p in projects" :key="p.root" :value="p.root">{{ p.name }}</option></select>
                <button type="button" class="end" :disabled="!logs.projects[logProject] && !logs.projectMaxMb[logProject]" @click="delete logs.projects[logProject]; delete logs.projectMaxMb[logProject]; message = ''">恢复全局</button></div>
                <div class="bar"><input aria-label="项目日志目录" v-model="logs.projects[logProject]" placeholder="留空使用全局日志目录" /><button type="button" @click="choose(true)"><Icon n="Folder" />选择目录</button></div>
                <div class="bar size-rule"><b>项目分卷大小</b><small>留空使用全局上限</small><input aria-label="项目分卷大小" v-model.number="logs.projectMaxMb[logProject]" :placeholder="String(logs.maxMb)" min="1" max="10240" type="number" />MB</div>
              </div>
              <small>示例　项目 / 服务 / {{ new Date().toLocaleDateString('sv-SE') }} / 001.log</small>
              <small>日志以明文保存。缩短保留天数会删除已过期的日志。</small>
            </template>
            <div class="bar actions"><button class="primary end" :disabled="saving">保存日志设置</button></div>
          </form>
        </template>
        <Updates v-else-if="tab==='update'"/>
        <Migration v-else-if="tab==='migration'" :projects="projects" :stars="stars" @restore="emit('restore',$event);emit('navigate',false)" />
        <template v-else-if="tab==='desktop'">
        <ShortcutEditor v-model="shortcut" />
        <div class="pref-row">
          <div><b>登录时启动 DevPilot</b><small>后台驻留托盘，不自动启动业务服务</small></div>
          <input aria-label="登录时启动" type="checkbox" :checked="startup" @change="changeBoot" />
        </div>
        <div class="bar actions">
          <small>最小化或关闭窗口后，服务继续运行。</small
          ><button class="end" @click="action('quit')">退出并停止服务</button>
        </div>
        </template>
        <template v-else-if="tab==='mcp'">
        <div class="pref-row">
          <div><b>本机 MCP 服务</b><small>仅监听 127.0.0.1，使用 Streamable HTTP</small></div>
          <input
            aria-label="启用 MCP"
            type="checkbox"
            :checked="enabled"
            :disabled="busy"
            @change="toggle"
          />
        </div>
        <template v-if="enabled">
          <div class="connection">
            <div class="bar">
              <code>{{ endpoint }}</code
              ><button class="end" @click="copy(endpoint, '地址')">复制地址</button>
            </div>
            <div class="bar">
              <span>Authorization · Bearer</span
              ><button class="end" @click="copy(key, '令牌')">复制令牌</button
              ><button @click="copy('Bearer ' + key, '请求头值')">复制请求头值</button
              ><button :disabled="busy" @click="sync(true)">重置</button>
            </div>
          </div>
          <b>允许 AI 操作的项目 · {{ approved.length }}</b>
          <small
            >持有令牌的客户端可列目录、启停服务和读取日志。请只勾选可信项目，日志可能包含业务数据。</small
          >
          <div v-if="projects.length" class="permissions">
            <label v-for="p in projects" :key="p.root"
              ><input
                type="checkbox"
                v-model="allowed"
                :value="p.root"
                :disabled="busy"
                @change="sync()"
              /><b>{{ p.name }}</b
              ><small>{{ p.root }}</small></label
            >
          </div>
          <small v-else>请先在工作台导入项目。</small>
          <details class="studio-block" v-for="p in approved" :key="p.root"><summary>{{p.name}} · 工具权限</summary><div class="bar"><label v-for="(label,k) in categories" :key="k"><input type="checkbox" :checked="grants[p.root]?.[k]??(k!=='confirm')" @change="permit(p.root,k,($event.target as HTMLInputElement).checked)"/>{{label}}</label></div></details>
        </template>
        <small class="sub" v-else
          >开启后，为 AI 单独勾选项目。在 Cindy 或其他 MCP 客户端中填写本机地址和授权信息。</small
        >
        </template>
        <details v-if="tab==='mcp'" class="studio-block" @toggle="readAudit"><summary>调用审计 · 本次会话最近 500 条</summary><button @click="readAudit">刷新</button><small v-for="(a,i) in audit" :key="i">{{a.time}} · {{a.name}} · {{a.project}} {{a.target}} · {{a.error||'成功'}}</small></details>
        <p v-if="problem" class="error">{{ problem }}</p>
        <p v-else-if="message" class="summary">{{ message }}</p>
      </section>
    </div>
  </main>
</template>
<style>
.log-settings .bar input { margin: 0; flex: 1; }
.log-settings .bar button:not(.primary) { background: #ecf6f4; color: #116958; }
.log-settings .size-rule { margin: 12px 0 5px; }
.log-settings .project-log .size-rule { margin-bottom:0; }
.log-settings label { margin: 8px 0 !important; }
.log-settings .size-rule input { max-width: 100px; margin-left: auto; }
.log-settings .project-log { border-block: 1px solid var(--line); padding: 10px 0; margin: 9px 0; }
.project-log .bar + .bar { margin-top: 10px; }
.project-log select { flex: 1; }
.log-settings small { display: block; line-height: 1.7; }
.log-settings .actions { margin-top: 14px; }
.settings-section .new-release{color:var(--side-accent);background:var(--side-panel);margin-bottom:4px}
.settings-section {
  padding-bottom:8px;
  border-top: 1px solid #334457;
  padding-top: 9px;
}
.settings-section button[title="迷你启动窗"]{gap:6px;padding-inline:10px 4px}
.settings-section small {
  overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0;
  font-size: 11px;
}
.settings-grid{display:grid;grid-template-columns:clamp(145px,14vw,192px) minmax(0,1fr);flex:1;min-height:0}
.preferences .settings-grid nav{display:block;padding:12px 14px;border-right:1px solid var(--line);border-bottom:0;overflow:auto}
.settings-grid nav small{display:block;margin:14px 10px 6px;font-size:12px}
.settings-grid nav button{width:100%;justify-content:flex-start;margin-bottom:2px}
.preferences .hub-body{padding:26px clamp(20px,3vw,46px)}
.preferences .hub-body>*{max-width:810px}
.preferences .hub-body>.bar:first-child{margin-bottom:24px;min-height:38px}
.preferences select{max-width:62%;padding:7px 10px}
.preferences .studio-block select{min-width:0}
.preferences .theme-options span{color:var(--ink)}
.preferences .hub-body .actions{margin-top:12px}
.preferences .hub-body .theme-options button{color:var(--ink)}
.preferences .hub-body .check-option input{margin:0!important}
.preferences .hub-body .palette-fields label{display:flex}
.preferences input[type=color]{width:34px;margin-top:0}
.preferences .pref-row small{max-width:420px}
.pref-row,
.permissions label {
  display: flex !important;
  align-items: center;
  gap: 12px;
  justify-content: space-between;
}
.pref-row {
  padding: 5px 0 14px;
  border-bottom: 1px solid var(--line);
}
.pref-row small {
  display: block;
  margin-top: 4px;
}
.pref-row kbd {
  padding: 6px 10px;
  border-radius: 6px;
  background: #f3f6f8;
  color: #354964;
}
.preferences input[type='checkbox'] {
  margin: 0 !important;
  height: 18px;
  width: 18px;
  flex: none;
}
.preferences .connection {
  border-radius: 9px;
  padding: 6px 12px;
  background: #eff8f5;
}
.preferences .connection code {
  margin-top: 0;
  font-size: 14px;
}
.preferences .connection button {
  font-size: 13px;
  color: #08715e;
  font-weight: 600;
}
.permissions {
  overflow: auto;
  min-height: 48px;
  max-height: 145px;
}
.permissions label {
  padding: 10px 0;
  justify-content: flex-start;
  cursor: pointer;
}
.permissions small {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
