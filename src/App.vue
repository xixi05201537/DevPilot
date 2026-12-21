<script setup lang="ts">
import { ref, computed, watch, onMounted, nextTick } from 'vue'
import { layout,keys,tags,resize,shortcutKey } from './desktopPrefs'
import LogLab from './LogLab.vue'
import Operations from './Operations.vue'
import { heads,branchChanges,estimate,loadLimits, recordRuns, timings } from './operations'
import MergedLogs from './MergedLogs.vue'
import LogDisplay from './LogDisplay.vue'
import LogMessage from './LogMessage'
import { display, logStyle, zoomWheel } from './logDisplay'
import { utility,launchService,defaults,type Profile,type Policy,type Stats } from './runtime'
import { chooseTheme,themes,setColor,channels } from './theme'
import Hub from './Hub.vue'
import HealthTip from './HealthTip.vue'
import {useHealth} from './useHealth'
import JvmMetrics from './JvmMetrics.vue'
import ServiceSettings from './ServiceSettings.vue'
import {studio,plans,templates,policyFor,scopeKey} from './studio'
import LaunchPanel from './LaunchPanel.vue'
import DependencyMap from './DependencyMap.vue'
import DiagnosisDrawer from './DiagnosisDrawer.vue'
import {drawer,diagnose,reports,readLogSelection} from './logDiagnosis'
import { readEndpoint,autoAnalysis } from './diagnostics'
import Preferences from './Preferences.vue'
import ProjectPicker from './ProjectPicker.vue'
import { importedGroups, effectiveImports, memberIds, qualify, runGroup, cyclic, type Source, type GroupData } from './groups'
import StatusFilter from './StatusFilter.vue'
import ServiceIcon from './ServiceIcon.vue'
import { formatCpu, labels, phaseHint, summary } from './status'
import { sortable, reorder } from './sort'
import { workbench } from './workbench'
import { listen } from '@tauri-apps/api/event'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'

const jdkHint = navigator.platform.includes('Mac') ? '留空自动查找 JDK' : '留空使用系统 PATH 中的 java'

type Service = {
  optionalChosen?: boolean
  module_dir?: string
  policy?:Policy
  dir: string
  name: string
  module: string
  kind: string
  class: string
  port: number | null
  extra: number | null
  ports?: Record<string, number>
  profile: string
  heap: number | null
  jar: string | null
  args?: string
  manual?: { command: string; ready: string; mcp: boolean }
}
type Project = GroupData & {
  excludedDirs?: string[]
  profileConfig?:Profile
  root: string
  name: string
  jdk: string
  services: Service[]
  sorted?: boolean
}
type Status = Stats & {
  launch_seq?:number
  startup_ms?:number;last_failure?:string;
  edits?:number; changed?:boolean; rebuilding?:boolean; build_error?:string;
  phase: string
  pid: number | null
  seconds: number
  memory: number | null
  cpu: number | null
}
type Line = { seq: number; time: string; kind: string; text: string }
const load = (key: string) => localStorage.getItem(key) || ''
const hub=ref('')
const servicePanel = ref<'logs' | 'policy' | 'monitor'>('logs')
const jvm = computed(() => servicePanel.value === 'monitor')
const showingPolicy = computed(() => servicePanel.value === 'policy')
const policyForm = ref<InstanceType<typeof ServiceSettings>>()
async function showPolicySection(section: 'alerts' | 'auth') {
  servicePanel.value = 'policy'
  await nextTick()
  policyForm.value?.reveal(section)
}
const previousPage=ref('')
function settingsPage(show:boolean){
 if(show){if(hub.value!=='settings')previousPage.value=hub.value;hub.value='settings';max.value=false}
 else hub.value=previousPage.value
}
const prefs=ref<InstanceType<typeof Preferences>>()
const stars=ref<string[]>(JSON.parse(load('stars')||'[]'))
const recent=ref<string[]>(JSON.parse(load('recent')||'[]'))
const trend=ref<number[][]>([])

const git=ref('')
function star(id:string){stars.value=stars.value.includes(id)?stars.value.filter(x=>x!==id):[id,...stars.value];localStorage.stars=JSON.stringify(stars.value)}
function remember(id:string){if(!id)return;recent.value=[id,...recent.value.filter(x=>x!==id)].slice(0,24);localStorage.recent=JSON.stringify(recent.value)}
const projects = ref<Project[]>(JSON.parse(load('projects') || '[]'))
function defaultOrder(p: Project) {
  if (p.name !== 'sa-server' || p.sorted) return
  const rank = (s: Service) => s.name === 'sa-gateway' ? 0 : s.name === 'sa-admin' ? 1 : 2
  p.services.sort((a,b) => rank(a) - rank(b))
  p.sorted = true
}
projects.value.forEach(defaultOrder)
if (projects.value.length) localStorage.setItem('projects', JSON.stringify(projects.value))
const root = ref(projects.value.find(p=>p.root===load('root'))?.root || projects.value[0]?.root || '')
const project = computed(() => projects.value.find((p) => p.root === root.value))
const list = computed(() => project.value?.services || [])
const imported = computed(() => project.value ? importedGroups(project.value) : [])
const removedGroups = computed(() => imported.value.filter(g => !g.group))
const groups = computed(() => [
  ...imported.value.flatMap(({key,group,original}) => group ? [{key,group,original, index:-1}] : []),
  ...(project.value?.custom || []).map((group,index) => ({key:'',group,original:null,index})),
])
const current = ref(load('current')),
  selected = computed(() => list.value.find((s) => s.dir === current.value) || list.value[0])
const batchTab = ref<'services' | 'groups'>('services'),
  batch = ref(false),
  checked = ref<string[]>([])
const expanded = ref<string[]>(JSON.parse(load('expandedProjects') || JSON.stringify([root.value])))
const hidden = ref<Record<string,string[]>>(JSON.parse(load('collapsedModules') || '{}'))
watch(expanded, value => localStorage.setItem('expandedProjects', JSON.stringify(value)), {deep:true})
watch(hidden, value => localStorage.setItem('collapsedModules', JSON.stringify(value)), {deep:true})
function toggleProject(id: string) {
  expanded.value = expanded.value.includes(id) ? expanded.value.filter(x => x !== id) : [...expanded.value,id]
}
const search = ref(''),
  filter = ref(''),
  logFilter = ref(''),
  errorsOnly = ref(false),
  paused = ref(false),
  max = ref(false),
  follow = ref(true)
const pending = ref(false),
  running = ref(false),
  drag = ref(false),
  problem = ref(''),
  notice = ref(''),
  modal = ref(''),
  path = ref(''),
  preview = ref<Project>()
const config = ref<Service>(),
  javaHome = ref(''),
  groupName = ref('')
const logs = ref<Line[]>([]),
  output = ref<HTMLElement>(),
  states = ref<Record<string, Status>>({})
const history = ref<{ memory: number[]; cpu: number[] }>({ memory: [], cpu: [] })
const key = (s: Service) => root.value + '|' + s.dir
const activeId = computed(() => (selected.value ? key(selected.value) : ''))
const state = (s: Service): Status =>
  states.value[key(s)] || { phase: 'stopped', pid: null, seconds: 0, memory: null, cpu: null }
const isBusy = (st?: {pid?:number|null;phase:string}) => !!st && (!!st.pid || ['waiting','retrying','building','installing','starting','running','active','unconfirmed'].includes(st.phase))
const live = (s: Service) => isBusy(state(s))
const label = (s: Service) => {
  const st = state(s)
  if(st.queued)return '排队中'
  return st.phase === 'starting' && st.detected_port ? '正在检测服务' : labels[st.phase]
}
function sourceNote(st?:Status){
  if(st?.edits)return 'MCP 已登记 '+st.edits+' 个编辑任务，启动和重启已锁定'
  if(st?.rebuilding)return '正在编译新版本，原服务继续运行'
  if(st?.build_error)return st.build_error
  if(st?.changed)return '检测到源码或构建配置变化，等待确认重启'
  return ''
}
async function unlockEdits(){
 const id=activeId.value
 if(pending.value||!id)return
 pending.value=true
 try{await invoke('unlock_edits',{id});dialog();await poll();notify('已解除编辑锁，服务未重启')}
 catch(e){problem.value=String(e)}finally{pending.value=false}
}
const serviceState = (p: Project,s:Service) => states.value[p.root + '|' + s.dir]
const treePhase = (p: Project,s:Service) => serviceState(p,s)?.phase || 'stopped'
const searched = computed(() => {
  const q=search.value.trim().toLowerCase()
  return new Map(projects.value.map(p => [p.root, p.services.filter(s => {
    return !q || [p.name,s.name,s.module,s.class,s.port,s.extra,s.manual?.command,...Object.entries(s.ports || {}).flat()].join(' ').toLowerCase().includes(q)
  })]))
})
const visible = computed(() => new Map(projects.value.map(p=>[p.root,(searched.value.get(p.root)||[]).filter(s=>{
  const st=serviceState(p,s)
  return !filter.value || (filter.value==='idle' ? !isBusy(st) : filter.value==='live' ? !!st?.pid : treePhase(p,s)===filter.value)
})])))
function filterCounts(items:Project[]) {
  const counts:Record<string,number>={'':0}
  for(const p of items) for(const s of searched.value.get(p.root) || []) {
    const st=serviceState(p,s)
    const filters=['',treePhase(p,s)]
    if (st?.pid) filters.push('live')
    if (!isBusy(st)) filters.push('idle')
    for(const k of filters) counts[k]=(counts[k]||0)+1
  }
  return counts
}
const allCounts=computed(()=>filterCounts(projects.value))
const projectCounts=computed(()=>filterCounts(project.value ? [project.value] : []))
const flat = ref(load('serviceView') === 'flat')
const wrap = ref(load('logWrap') !== 'off')
const viewMenu = ref(false)
function view(mode: boolean) {
  flat.value = mode
  localStorage.setItem('serviceView', mode ? 'flat' : 'folders')
  viewMenu.value = false
}
async function toggleWrap() {
  wrap.value = !wrap.value
  localStorage.setItem('logWrap', wrap.value ? 'on' : 'off')
  await nextTick()
  if (output.value) output.value.scrollLeft = 0
  if (follow.value && !selectingLogs()) await bottom()
}
const tree = computed(() => projects.value.map(p => {
  const entries=[...(visible.value.get(p.root) || [])].sort((a,b)=>Number(stars.value.includes(p.root+'|'+b.dir))-Number(stars.value.includes(p.root+'|'+a.dir)))
  const groups=new Map<string,Service[]>()
  for(const s of entries){const g=flat.value ? '' : s.module; if(!groups.has(g)) groups.set(g,[]);groups.get(g)!.push(s)}
  return {p, entries, branches:Array.from(groups.entries())}
}))
// Both views consume the same branch order. Folding a branch never hides its rows in batch mode.
const shown = computed(() => tree.value.find(x => x.p.root === root.value)?.branches.flatMap(([,items]) => items) || [])
const chosen = computed(() => list.value.filter((s) => checked.value.includes(s.dir)))
const catalog = computed(()=>new Map(projects.value.flatMap(p=>p.services.map(s=>{
  const id=p.root+'|'+s.dir
  return [id,{p,s,id,title:p.name+' / '+s.name}] as const
}))))
const {entries:health,refresh:refreshJvm,inspect:inspectThreads}=useHealth(catalog,states,activeId,jvm)
const merged = ref<{title:string;sources:Source[];history?:boolean}>()
const approval=ref<any>()
async function answerMcp(accept:boolean){if(!approval.value)return;const {request}=approval.value;approval.value=null;await invoke('group_reply',{request,error:accept?'':'用户拒绝操作'})}
const tabsBar=ref<HTMLElement>()
watch([activeId,tabsBar],()=>tabsBar.value?.querySelector('.current')?.scrollIntoView({block:'nearest',inline:'nearest'}),{flush:'post'})
const tabs=ref<string[]>([])
watch(activeId,(id)=>{if(id&&!tabs.value.includes(id))tabs.value=[...tabs.value,id].slice(-12)},{immediate:true})
const openTabs=computed(()=>tabs.value.flatMap(id=>catalog.value.has(id)?[catalog.value.get(id)!]:[]))
function closeTab(id:string){tabs.value=tabs.value.filter(k=>k!==id);if(id===activeId.value&&openTabs.value.length)openById(openTabs.value.at(-1)!.id)}
function trayOp(op:string){if(selected.value&&!modal.value&&!drawer.value&&!running.value)act(op,[selected.value])}
function menuOp(op:string){const item=projectMenu.value;if(!item?.s)return;projectMenu.value=undefined;const {p,s}=item;open(s,p);if(op==='config')configure(s);else if(op==='folder')quick('folder');else if(op==='copy')navigator.clipboard.writeText(s.manual?.command|| (s.dir==='@web'?s.kind+' run '+s.class:s.class)).then(()=>notify('已复制启动入口')).catch(()=>notify('无法访问剪贴板'));else if(op==='label')ops.value='个性化';else act(op,[s])}
const ops=ref(''),lab=ref(false)
const changedServices=computed(()=>list.value.filter(s=>state(s).changed && live(s)))
const realPort=(s:Service,p=project.value)=> (p&&serviceState(p,s)?.detected_port)||s.port
const launcher=ref(''),planName=ref(''),templateName=ref(''),removalInfo=ref('')
const aggregate=ref(true),launchChoice=ref('start')
function savePlan(g:typeof groupRows.value[number]){
 const name=planName.value.trim()||g.name
 const ids=g.items.map(i=>i.id)
 const env=projects.value.filter(p=>g.items.some(i=>i.p.root===p.root)).map(p=>({name:p.name,root:p.root,jdk:p.jdk,mode:p.profileConfig?.mode||'',node:p.profileConfig?.node||'',maven:p.profileConfig?.maven||''}))
 const data={name,ids,env,group:g.entry.group,current:ids.includes(activeId.value)?activeId.value:ids[0],flat:flat.value,wrap:wrap.value,search:search.value,filter:filter.value,log:logFilter.value,errors:errorsOnly.value,expanded:expanded.value,aggregate:aggregate.value,layout:awaitLayout()}
 plans.value=[JSON.parse(JSON.stringify(data)),...plans.value.filter(p=>p.name!==name)];notify('工作区已保存 · '+name);planName.value=''
}
function awaitLayout(){return {width:window.innerWidth,height:window.innerHeight}}
async function launchPlan(p:any,op:string){
 const items=p.ids.map((id:string)=>catalog.value.get(id));if(items.some((i:any)=>!i))return notify('工作区含已移除的服务，请重新保存')
 launcher.value='';openById(p.current);await nextTick();view(p.flat);wrap.value=p.wrap;filter.value=p.filter;search.value=p.search;logFilter.value=p.log;errorsOnly.value=p.errors;expanded.value=[...p.expanded];localStorage.logWrap=p.wrap?'on':'off'
 if(p.layout)invoke('resize_main',p.layout).catch(()=>{})
 if(op==='start'){
 for(const e of p.env){const owner=projects.value.find(v=>v.root===e.root);if(owner){owner.profileConfig??=defaults();Object.assign(owner.profileConfig,{mode:e.mode,node:e.node,maven:e.maven});owner.jdk=e.jdk}}
 persist();try{await runGroup(p.group,'start',items);await poll()}catch(e){notify(String(e))}}
 if(p.aggregate)merged.value={title:p.name,sources:items}
}
function saveTemplate(){const p=project.value;if(!p)return;const name=templateName.value.trim()||p.name
 const commands=p.services.filter(s=>s.manual).map(s=>({name:s.name,command:s.manual!.command,ready:s.manual!.ready}));const rules=p.services.filter(s=>!s.manual).map(s=>({name:s.name,kind:s.kind,profile:s.profile,heap:s.heap,policy:s.policy}))
 templates.value=[{name,commands,rules},...templates.value.filter(t=>t.name!==name)];notify('模板已保存');templateName.value=''}
function applyTemplate(t:any){const p=project.value;if(!p)return notify('请选择项目');for(const s of p.services){const rule=t.rules.find((r:any)=>r.name===s.name&&r.kind===s.kind);if(rule&&!s.manual)Object.assign(s,JSON.parse(JSON.stringify(rule)),{args:s.args??''})}
 for(const c of t.commands){if(p.services.some(s=>s.name===c.name))continue;p.services.push({dir:'@manual/'+crypto.randomUUID(),name:c.name,kind:'Shell',class:'',module:'模板',profile:'',heap:null,port:null,extra:null,jar:null,manual:{command:c.command,ready:c.ready,mcp:false}})}persist();launcher.value='';notify('已应用同名服务规则和缺少的手动命令，请核对配置')}
function command(id:string,op:string){launcher.value='';openById(id);const i=catalog.value.get(id);if(!i)return;if(op==='历史日志'){merged.value={title:i.title,sources:[i],history:true};return}const action=({'启动':'start','重启':'restart','停止':'stop'} as Record<string,string>)[op];if(action)act(action,[i.s])}
function mergeSelection() {
  merged.value={title:project.value!.name,sources:chosen.value.map(s=>({id:key(s),title:project.value!.name+' / '+s.name}))}
}
const groupRows = computed(() => groups.value.map(entry => {
  const ids = memberIds(entry.group,root.value)
  const items = ids.flatMap(id=>{
    const member=catalog.value.get(id)
    if (!member) return []
    const {p,s}=member
    const alias=entry.group.aliases?.[id]
    const st=states.value[id]
    return [{...member,title:p.name+' / '+(alias||s.name),phase:st?.phase||'stopped',busy:isBusy(st)}]
  })
  return { entry, name:entry.group.name, items, custom:!entry.key, missing:ids.length-items.length,
    cross:items.some(i=>i.p.root!==root.value),
    ready:items.filter(i=>i.phase==='running').length }
}))
async function controlGroup(g:(typeof groupRows.value)[number],op:string) {
  if(running.value || (op!=='stop' && g.missing)) return
  running.value=true
  try {
    if(op==='failed'){
      const failures=g.items.filter(i=>i.phase==='failed');const keys=failures.map(i=>i.id);const deps=g.entry.group.depends||{}
      if(failures.some(i=>deps[i.id]?.some(k=>!keys.includes(k)&&states.value[k]?.phase!=='running')))throw Error('请先恢复未就绪的上游')
      await runGroup({...g.entry.group,members:keys,depends:Object.fromEntries(keys.map(k=>[k,(deps[k]||[]).filter(d=>keys.includes(d))]))},'restart',failures)
    }else await runGroup(g.entry.group,op,g.items)
    if(op!=='stop')g.items.forEach(i=>remember(i.id))
    await poll()
  } catch(e) {notify(String(e))}
  finally {running.value=false}
}
const groupSearch = ref('')
const matchedGroups = computed(() => {
  const query = groupSearch.value.trim().toLowerCase()
  return groupRows.value.filter(g => [g.name,...g.items.map(i => i.title+' '+i.s.name)].some(t => t.toLowerCase().includes(query)))
})
const status = computed(() => (selected.value ? state(selected.value) : undefined))
const details = computed(() => {
  const s=selected.value
  if(!s) return []
  const rows: [string,string | number][] = [
    [s.manual || s.dir === '@web' ? '启动命令' : '启动类', s.manual?.command || (s.dir === '@web' ? s.kind + ' run ' + s.class : s.class)],
  ]
  if(status.value?.pid)rows.push(['PID',status.value.pid])
  if(status.value?.detected_port) rows.push(['自动识别端口',status.value.detected_port])
  else if(s.port)rows.push(['HTTP 端口',s.port])
  if(s.extra)rows.push(['XXL-JOB 端口',s.extra])
  for(const [name,port] of Object.entries(s.ports || {})) if(port)rows.push([name + ' 端口',port])
  if(s.manual) rows.push(['就绪判断',s.policy?.health ? s.policy.health.toUpperCase() + ' 健康检查' : s.manual.ready || '自动识别日志与端口'],['工作目录',root.value])
  if(status.value?.startup_ms)rows.push(['上次启动',(status.value.startup_ms/1000).toFixed(1)+' 秒'])
  return rows
})
const info = computed(() =>
  logs.value.slice(-workbench.visibleLines).filter(
    (l) =>
      (!errorsOnly.value || l.kind === 'err' || /\bERROR\b/i.test(l.text)) &&
      l.text.toLowerCase().includes(logFilter.value.toLowerCase()),
  ),
)
const duration = (n: number) =>
  [Math.floor(n / 3600), Math.floor(n / 60) % 60, n % 60]
    .map((t) => String(t).padStart(2, '0'))
    .join(':')
const phase = (s: Service) => state(s).phase
const totals = computed(() => summary(list.value.map(phase)))
const counts = computed(() => {
  const { ready, pending } = totals.value
  return ready + ' / ' + list.value.length + ' 个服务运行中' + (pending ? ' · ' + pending + ' 个正在启动' : '')
})
const stats = computed(() => [
  {
    n: 'Cpu',
    label: 'CPU 占用',
    value: formatCpu(status.value?.cpu, ''),
    unit: Number.isFinite(status.value?.cpu) ? '%' : '',
    color: '#079d83',
    data: history.value.cpu,
  },
  {
    n: 'MemoryStick',
    label: '进程内存',
    value: status.value?.memory ?? '—',
    unit: 'MB',
    color: '#5473d8',
    data: history.value.memory,
  },
  {
    n: 'Timer',
    label: '运行时长',
    value: status.value?.pid ? duration(status.value.seconds) : '—',
    unit: '',
    color: '',
    data: [],
  },
])
function points(nums: number[]) {
  const high = Math.max(1, ...nums)
  return nums.map((n, i) => [1 + 118 * i / Math.max(1, nums.length - 1), 38 - (32 * n) / high].join(',')).join(' ')
}
function conflicts(items: Service[]) {
  const map = new Map<number, string[]>()
  for (const s of items)
    for (const [p, t] of [
      [s.port, 'HTTP'],
      [s.extra, 'XXL-JOB'],
      ...Object.entries(s.ports || {}).map(([k,v]) => [v,k] as const),
    ] as const) {
      if (p) map.set(p, [...(map.get(p) || []), s.name + ' ' + t])
    }
  return [...map]
    .filter(([, names]) => names.length > 1)
    .map(([p, names]) => p + ' · ' + names.join(' / '))
}
let timer = 0
function notify(s: string) {
  notice.value = s
  clearTimeout(timer)
  timer = window.setTimeout(() => (notice.value = ''), 6000)
}
function persist() {
  localStorage.setItem('projects', JSON.stringify(projects.value))
  localStorage.setItem('root', root.value)
  localStorage.setItem('current', current.value)
}
const projectMenu = ref<{ p: Project; s?: Service; left: number; top: number }>()
const menuBox = ref<HTMLDivElement>()
const cancelRemove = ref<HTMLButtonElement>()
function showMenu(p: Project, event: MouseEvent, s?:Service) {
  const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect()
  projectMenu.value = {p, s, left:Math.max(8, bounds.right - 170), top:Math.min(bounds.bottom + 5, innerHeight - (s?320:144))}
  nextTick(() => menuBox.value?.querySelector('button')?.focus())
}
function showBatch(tab: 'services' | 'groups', p?:Project) {
  projectMenu.value = undefined
  if (p && p.root !== root.value) switchProject(p.root)
  max.value = false
  batchTab.value = tab
  hub.value = ''
  batch.value = true
}
function confirmRemoval(p: Project, s?:Service) {
  projectMenu.value = undefined
  dialog('remove')
  removal.value = p
  removalService.value = s
  removalInfo.value='';invoke<any>('log_settings',{settings:null}).then(v=>{if(removal.value===p)removalInfo.value=v.projects[p.root]||v.directory}).catch(()=>{})
  nextTick(() => cancelRemove.value?.focus())
}
const removal = ref<Project>()
const removalService = ref<Service>()
const removalDependencies = computed(() => {
  if (!removal.value || !removalService.value) return []
  const id = removal.value.root + '|' + removalService.value.dir
  const combos = projects.value.flatMap(p => [...effectiveImports(p), ...(p.custom || [])]
    .filter(g => memberIds(g,p.root).includes(id)).map(g => p.name + ' / ' + g.name))
  return [...combos, ...plans.value.filter(plan => plan.ids?.includes(id)).map(plan => '工作区 ' + plan.name)]
})
const busyServices = computed(() => {
  const p = removal.value
  return p?.services.filter(s => {
    if (removalService.value && s.dir !== removalService.value.dir) return false
    const state = serviceState(p, s)
    return isBusy(state) || !!state?.edits
  }) || []
})
function clearShortcuts(keep: (id:string) => boolean) {
  stars.value = stars.value.filter(keep)
  recent.value = recent.value.filter(keep)
  localStorage.stars=JSON.stringify(stars.value)
  localStorage.recent=JSON.stringify(recent.value)
}
async function removeFromList() {
  const p = removal.value
  if (!p || pending.value || running.value) return
  pending.value = true
  problem.value = ''
  try {
    // Recheck the process list in case the mini window or MCP started a service.
    const [latest] = await invoke<[Record<string, Status>, Line[]]>('snapshot', {id:'', after:0})
    states.value = latest
    if (busyServices.value.length || modal.value !== 'remove') return
    const s = removalService.value
    if (s) {
      if (p.services.length <= 1 || !p.services.includes(s)) return
      const id = p.root + '|' + s.dir
      const selectedRemoved = activeId.value === id
      p.services = p.services.filter(item => item.dir !== s.dir)
      if (!s.manual || s.dir.startsWith('@manual/auto-')) {
        p.excludedDirs = [...new Set([...(p.excludedDirs || []), s.dir])]
      }
      if (root.value === p.root) {
        checked.value = checked.value.filter(dir => dir !== s.dir)
        if (selectedRemoved) current.value = p.services[0].dir
      }
      clearShortcuts(key => key !== id)
      persist()
      dialog()
      notify('已从 ' + p.name + ' 移除 ' + s.name + '，文件和日志已保留')
      return
    }
    projects.value = projects.value.filter(item => item.root !== p.root)
    expanded.value = expanded.value.filter(id => id !== p.root)
    clearShortcuts(id => !id.startsWith(p.root+'|'))
    delete hidden.value[p.root]
    if (root.value === p.root) {
      root.value = projects.value[0]?.root || ''
      current.value = list.value[0]?.dir || ''
      batchTab.value = 'services'
      batch.value = false
      checked.value = []
      filter.value = search.value = ''
    }
    persist()
    dialog()
    notify('已从列表移除 ' + p.name + '，项目文件和日志已保留')
  } catch (e) {
    problem.value = String(e)
  } finally {
    pending.value = false
  }
}
function sortProject(e: PointerEvent) {
  sortable(e, 'projects', (a,b,after) => {
    reorder(projects.value, p => p.root, a,b,after)
    persist()
  })
}
function sortService(e: PointerEvent, p: Project, scope: string) {
  sortable(e, p.root + '|' + scope, (a,b,after) => {
    if (flat.value) reorder(p.services, s => s.dir, a, b, after)
    else {
      // Preserve the module's slots so moving its first service can't reorder other folders.
      const members = p.services.filter(s => s.module === scope)
      reorder(members, s => s.dir, a, b, after)
      let index = 0
      p.services = p.services.map(s => s.module === scope ? members[index++] : s)
    }
    p.sorted = true
    persist()
  })
}
async function chooseDirectory(scan: boolean) {
  if (pending.value) return
  let selected: string | null = null
  pending.value = true
  try { selected = await invoke<string | null>('choose_folder') }
  catch(e) { problem.value = String(e) }
  finally { pending.value = false }
  if (selected && scan) await inspect(selected)
  else if (selected) path.value = selected
}
function switchBatchProject(id:string) {
  const tab = batchTab.value
  switchProject(id)
  showBatch(tab)
}
function switchProject(id: string, keepFilter = false) {
  if(!expanded.value.includes(id)) expanded.value.push(id)
  root.value = id
  current.value = list.value[0]?.dir || ''
  batchTab.value = 'services'
  checked.value = []
  batch.value = false
  if(!keepFilter){search.value = '';filter.value = ''}
  persist()
}
function open(s: Service, p?:Project) {
  hub.value=''
  if(p && p.root !== root.value) switchProject(p.root,true)
  current.value = s.dir
  remember(key(s))
  batch.value = false
  max.value = false
  persist()
}
function dialog(name = '') {
  removal.value = undefined
  removalService.value = undefined
  modal.value = name
  problem.value = ''
  preview.value = undefined
  optionalEntries.value = []
  path.value = ''
  editing.value = undefined
  groupName.value = ''
  memberSearch.value = ''
  members.value = []
}
const shellName = /Windows/i.test(navigator.userAgent) ? 'CMD' : 'zsh'
const manual = ref({ dir: '', name: '', command: '', ready: '', mcp: false })
function addManual(s?: Service) {
  const folder = s ? root.value : path.value || preview.value?.root || ''
  dialog('manual')
  path.value = folder
  manual.value = { dir: s?.dir || '', name: s?.name || '', command: s?.manual?.command || '',
    ready: s?.manual?.ready || '', mcp: s?.manual?.mcp || false }
}
async function saveManual(start: boolean) {
  if (pending.value) return
  pending.value = true
  problem.value = ''
  try {
    const folder = await invoke<string>('working_directory', { path: path.value })
    if (modal.value !== 'manual') return
    const { dir, name, command, ready, mcp } = manual.value
    if (!name.trim() || !command.trim()) throw Error('请填写名称和启动命令')
    const old = projects.value.find((p) => p.root === folder)
    if (old?.services.some((s) => s.dir !== dir && s.name === name.trim()))
      throw Error('这个工作目录已有同名服务，请换一个名称')
    const s: Service = {
      dir: dir || '@manual/' + crypto.randomUUID(), name: name.trim(), module: '手动添加',
      kind: '自定义', class: shellName, port: null, extra: null, profile: '', heap: null,
      jar: null, manual: { command: command.trim(), ready: ready.trim(), mcp },
    }
    if (dir) {
      const entry = old?.services.find((item) => item.dir === dir)
      if (!old || !entry?.manual) throw Error('未找到原启动配置')
      if (dir.startsWith('@manual/auto-')) Object.assign(s, { kind: entry.kind, module: entry.module, class: entry.class, port: entry.manual.command === s.manual?.command ? entry.port : null })
      if (old.services.length === 1 && old.name === entry.name) old.name = s.name
      Object.assign(entry, s)
    } else if (old) old.services.push(s)
    else projects.value.unshift({ root: folder, name: s.name, jdk: '', services: [s], groups: [] })
    switchProject(folder)
    hidden.value[folder] = collapsed(folder).filter((g) => g !== s.module)
    open(s)
    dialog()
    if (start) await act('start', [list.value.find(item=>item.dir===s.dir)!])
    else notify(dir ? '配置已保存，下次启动时生效' : '已添加，可点击「启动」运行')
  } catch (e) {
    problem.value = String(e)
  } finally {
    pending.value = false
  }
}
type Candidate = [Service, string]
const optionalEntries = ref<Candidate[]>([])
const scanDiff = computed(() => {
  const found = preview.value
  if (!found) return ''
  const old = projects.value.find(p => p.root === found.root)
  if (!old) return ''
  const changes: string[] = []
  for (const s of found.services) {
    const prior = old.services.find(o => o.dir === s.dir)
    if (!prior) changes.push('新增 ' + s.name)
    else if (prior.class !== s.class || prior.name !== s.name || prior.port !== s.port)
      changes.push('变更 ' + prior.name + ' → ' + s.name + ' · ' + (prior.port ?? '—') + ' → ' + (s.port ?? '—'))
  }
  for (const s of old.services) {
    if (!found.services.some(o => o.dir === s.dir)) changes.push('移除 ' + s.name)
  }
  return changes.join('；') || '服务、入口和主端口未变化'
})
function toggleEntry(service: Service) {
  const p = preview.value
  if (!p || pending.value) return
  const index = p.services.findIndex(s => s.dir === service.dir)
  if (index >= 0) p.services.splice(index, 1)
  else {
    p.services.push({ ...service, optionalChosen: true })
    const old = projects.value.find(o => o.root === p.root)
    if (old) restoreOrder(p, old)
  }
  problem.value = ''
}
function restoreOrder(found: Project, old: Project) {
  const positions = new Map(old.services.map((s,i) => [s.dir,i]))
  found.services.sort((a,b) => (positions.get(a.dir) ?? Infinity) - (positions.get(b.dir) ?? Infinity))
  found.sorted = true
}
async function inspect(p: string) {
  if (pending.value || running.value) return
  dialog('import')
  path.value = p
  pending.value = true
  try {
    const { optional = [], ...found } = await invoke<Project & { optional?: Candidate[] }>('inspect', { path: p })
    const old = projects.value.find((x) => x.root === found.root)
    if (old) {
      if (old.excludedDirs?.length) {
        const excluded = new Set(old.excludedDirs)
        found.excludedDirs = [...excluded]
        found.services = found.services.filter(s => {
          if (!excluded.has(s.dir)) return true
          optional.push([s, '此前已移除，勾选可恢复'])
          return false
        })
      }
      for (const s of old.services.filter((item) => item.manual)) {
        const index = found.services.findIndex((item) => item.dir === s.dir)
        const candidate = optional.find(([item]) => item.dir === s.dir)
        const goSub = s.dir.startsWith('@manual/auto-Go-') && s.dir.slice('@manual/auto-Go-'.length)
        if (index >= 0) found.services[index] = s
        else if (candidate) candidate[0] = s
        else if (goSub && s.name === goSub && s.manual?.command === 'go run "./cmd/' + goSub + '"'
          && !s.manual.ready && !s.manual.mcp && !s.policy)
          optional.push([s, '上次自动识别，本次未找到可构建的 Go 入口'])
        else found.services.push(s)
      }
      for (const [s] of optional) {
        const prev = old.services.find(t => t.dir === s.dir)
        const state = states.value[old.root + '|' + s.dir]
        if (prev?.optionalChosen || (prev && (isBusy(state) || state?.edits || prev.manual && !prev.dir.startsWith('@manual/auto-Go-'))))
          found.services.push(s)
      }
      if (
        old.services.some(
          (s) =>
            (isBusy(states.value[old.root + '|' + s.dir]) || states.value[old.root+'|'+s.dir]?.edits) && !found.services.some((t) => t.dir === s.dir),
        )
      )
        throw Error('请先停止服务并解除相关编辑锁，再重新扫描')
      // Keep unresolved members visible so that a rescan never silently drops a dependency.
      found.custom = old.custom
      found.groupOverrides = old.groupOverrides
      found.profileConfig=old.profileConfig
      found.jdk = old.jdk
      restoreOrder(found, old)
      for (const s of [...found.services, ...optional.map(([entry]) => entry)]) {
        const prev = old.services.find((t) => t.dir === s.dir)
        if (prev?.optionalChosen) s.optionalChosen = true
        if(prev?.policy)s.policy=prev.policy
        if (prev?.args !== undefined)
          Object.assign(s, { args: prev.args, profile: prev.profile, heap: prev.heap })
      }
    }
    defaultOrder(found)
    optionalEntries.value = optional
    preview.value = found
  } catch (e) {
    problem.value = String(e)
  } finally {
    pending.value = false
  }
}
async function accept() {
  const p = preview.value
  if (!p?.services.length || pending.value) return
  const index = projects.value.findIndex(o => o.root === p.root)
  const removed = projects.value[index]?.services.filter(s=>!p.services.some(t=>t.dir===s.dir)) || []
  if (removed.length) {
    pending.value=true
    try {
      const [latest] = await invoke<[Record<string,Status>,Line[]]>('snapshot',{id:'',after:0})
      if (preview.value !== p) return
      if (removed.some(s=>isBusy(latest[p.root+'|'+s.dir]) || latest[p.root+'|'+s.dir]?.edits)) throw Error('请先停止服务并解除相关编辑锁，再重新扫描')
    } catch(e) { problem.value=String(e);return } finally { pending.value=false }
  }
  if (p.excludedDirs) p.excludedDirs = p.excludedDirs.filter(dir => !p.services.some(s => s.dir === dir))
  if (index < 0) projects.value.unshift(p)
  else projects.value.splice(index, 1, p)
  switchProject(p.root)
  dialog()
}
function configure(s: Service) {
  if (s.manual) return addManual(s)
  config.value = { ...s, args: s.args || '' }
  javaHome.value = project.value!.jdk
  dialog('config')
}
function save() {
  if (!config.value || !project.value) return
  Object.assign(selected.value, config.value)
  project.value.jdk = javaHome.value.trim()
  persist()
  dialog()
  notify('已保存，下次启动时生效')
}
type GroupEntry = (typeof groups.value)[number]
const editing = ref<GroupEntry>()
const members = ref<string[]>([])
const memberSearch = ref('')
const groupInput = ref<HTMLInputElement>()
const memberProject = ref('')
const selectedMember = ref('')
const aliases=ref<Record<string,string>>({})
const depends=ref<Record<string,string[]>>({})
const timeouts=ref<Record<string,number>>({})
const memberChoices = computed(() => {
  const query = memberSearch.value.trim().toLowerCase()
  return [...catalog.value.values()].filter(({p,s}) => (!memberProject.value || p.root===memberProject.value) &&
    [p.name,s.name,s.module,s.dir,s.port].join(' ').toLowerCase().includes(query))
})
const memberIssue=computed(()=>{
  if (members.value.some(id=>!catalog.value.has(id))) return '有成员已找不到，请移除或重新导入对应项目。'
  if (cyclic(members.value,depends.value)) return '存在循环依赖，请取消相互等待的关系。'
  if (members.value.some(id=>!Number.isInteger(timeouts.value[id]) || timeouts.value[id]<1 || timeouts.value[id]>3600)) return '等待时间须为 1 到 3600 秒的整数。'
  return ''
})
function toggleMember(id:string) {
  if(members.value.includes(id)) {
    members.value=members.value.filter(k=>k!==id)
    for(const k of members.value) depends.value[k]=depends.value[k].filter(x=>x!==id)
    if(selectedMember.value===id) selectedMember.value=members.value[0]||''
    delete aliases.value[id]; delete timeouts.value[id]; delete depends.value[id]
  } else {
    members.value.push(id)
    depends.value[id]=[]
    timeouts.value[id]=180
    selectedMember.value=id
  }
}
const duplicateName = computed(() => groups.value.some(entry =>
  entry.group !== editing.value?.group && entry.group.name.trim() === groupName.value.trim()))
function editGroup(entry?:GroupEntry, initial:string[] = [], focusId='') {
  dialog('group')
  editing.value = entry
  groupName.value = entry?.group.name || ''
  const g=entry?.group
  members.value = g ? memberIds(g,root.value) : initial.map(id=>qualify(root.value,id))
  memberProject.value=root.value
  selectedMember.value=focusId||members.value[0]||''
  aliases.value={...g?.aliases}
  depends.value=Object.fromEntries(members.value.map(id=>[id,[...(g?.depends?.[id]||[])]]))
  timeouts.value=Object.fromEntries(members.value.map(id=>[id,g?.timeouts?.[id]??180]))
  nextTick(() => groupInput.value?.focus())
}
function saveGroup() {
  const p = project.value!
  const name = groupName.value.trim()
  if (!name || duplicateName.value || !members.value.length || memberIssue.value) return
  const group = {name, members:[...members.value], aliases:{...aliases.value}, depends:{...depends.value}, timeouts:{...timeouts.value}}
  const entry = editing.value
  if (entry?.key) {
    p.groupOverrides ??= {}
    p.groupOverrides[entry.key] = group
  } else if (entry) p.custom!.splice(entry.index,1,group)
  else (p.custom ??= []).push(group)
  groupSearch.value = ''
  persist()
  dialog()
  notify('已保存组合「'+name+'」')
}
function askDeleteGroup() {
  modal.value = 'deleteGroup'
  nextTick(() => cancelRemove.value?.focus())
}
function deleteGroup() {
  const p = project.value!
  const entry = editing.value!
  if (entry.key) {
    p.groupOverrides ??= {}
    p.groupOverrides[entry.key] = null
  } else p.custom!.splice(entry.index,1)
  persist()
  dialog()
  notify('已删除组合「'+entry.group.name+'」，服务状态保持不变')
}
function restoreGroup(key:string) {
  const original = imported.value.find(g => g.key === key)?.original
  if (!original || !project.value?.groupOverrides) return
  if (groups.value.some(g => g.key!==key && g.group.name===original.name)) {
    problem.value = '当前已有同名组合，请先为它改名。'
    return
  }
  delete project.value.groupOverrides[key]
  groupSearch.value = ''
  persist()
  dialog()
  notify('已恢复 VS Code 组合「'+original.name+'」')
}
function toggleAll() {
  const ids = shown.value.map((s) => s.dir)
  checked.value = ids.every((n) => checked.value.includes(n))
    ? checked.value.filter((n) => !ids.includes(n))
    : [...new Set([...checked.value, ...ids])]
}
const collapsed=(id:string) => hidden.value[id] || ['admin','data','api']
function toggle(id:string,g: string) {
  const items=collapsed(id)
  hidden.value[id] = items.includes(g) ? items.filter((x) => x !== g) : [...items, g]
}
const cursor = ref(0)
let reading = false
let logGeneration = 0
function clearLogView(){logGeneration++;logs.value=[]}
function selectingLogs(){const sel=window.getSelection();return sel&&!sel.isCollapsed&&output.value?.contains(sel.anchorNode)}
async function poll() {
  if (reading) return
  reading = true
  const id = activeId.value,
    generation = logGeneration, after = cursor.value
  try {
    const [status, lines] = await invoke<[Record<string, Status>, Line[]]>('snapshot', {
      id: paused.value || batch.value || selectingLogs() ? '' : id,
      after,
    })
    recordRuns(status,states.value)
    observeStates(status)
    states.value = status
    if (id === activeId.value && after === cursor.value && !paused.value && !selectingLogs() && lines.length) {
      cursor.value = lines.at(-1)!.seq
      if(generation!==logGeneration)return
      const next = logs.value.slice()
      for (const l of lines) {
        if (l.kind === 'progress' && next.at(-1)?.kind === 'progress') next.pop()
        next.push(l)
      }
      logs.value = next.slice(-1200)
      if (follow.value) await bottom()
    }
  } catch (e) {
    notify(String(e))
  } finally {
    reading = false
  }
}
async function bottom() {
  await nextTick()
  if (output.value) output.value.scrollTop = output.value.scrollHeight
}
watch([display, max], () => { if (follow.value && !selectingLogs()) bottom() })
watch(activeId, () => {
  servicePanel.value = 'logs'
  cursor.value = 0
  logs.value = []
  paused.value = false
  logFilter.value = ''
  errorsOnly.value = false
  follow.value = true
  max.value = false
  poll()
})
watch(
  () => status.value?.pid,
  () => {
    history.value = { cpu: [], memory: [] }
  },
)
watch(root, () => { groupSearch.value = '' })
watch([batch,hub,servicePanel], () => {
  if (!batch.value && !hub.value && servicePanel.value === 'logs' && follow.value) bottom()
})
async function act(op: string, items: Service[]) {
  if (running.value || !project.value || !items.length) return
  const p = project.value
  if(op!=='stop' && items.some(s=>state(s).edits || state(s).rebuilding))return notify('选中的服务正在编辑或编译，请完成后再操作')
  const active = items.filter((s) => (op === 'stop' ? live(s) : op === 'start' ? !live(s) : true))
  if (!active.length) return notify(op === 'start' ? '已有进程，已跳过重复启动' : '没有可停止的进程')
  if (op !== 'stop' && op !== 'install') {
    const warnings = conflicts(list.value.filter((s) => live(s) || active.includes(s))).filter((x) =>
      active.some((s) => x.includes(' ' + s.name + ' ')),
    )
    if (warnings.length) return notify('端口配置冲突，请分开启动。' + warnings.join('；'))
  }
  if(!['stop','install'].includes(op)&&estimate(states.value,active).over)notify('预计超出内存预算，已降低启动并发')
  running.value = true
  const failures: string[] = []
  try {
    for (const s of active) {
      try {
        if (op!=='stop') remember(p.root+'|'+s.dir)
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
      } catch (e) {
        failures.push(s.name + ' · ' + String(e))
      }
    }
    await poll()
    if (failures.length) notify(failures.join('；'))
  } finally {
    running.value = false
  }
}
async function detach(){try{await invoke('log_window',{id:activeId.value,title:project.value?.name+' / '+selected.value?.name})}catch(e){notify(String(e))}}
function changeProfile(mode:string){
 if(!project.value)return
 project.value.profileConfig??=defaults();project.value.profileConfig.mode=mode;persist();notify('已切换项目环境，下次启动生效')
}
async function quick(op:string){try{await utility(op,{root:root.value,port:selected.value?realPort(selected.value):null})}catch(e){notify(String(e))}}
function changeTarget(id:string){
 const item=catalog.value.get(id)
 if(!item)return
 if(item.p.root!==root.value)switchProject(item.p.root,true)
 current.value=item.s.dir
 persist()
}
function openById(id:string){const item=catalog.value.get(id);if(item){hub.value='';open(item.s,item.p)}}
async function updateGit(){const folder=root.value;if(!folder)return;try{const data=await utility<{branch:string;changed:number;head:string}>('git',{root:folder});const old=heads[folder];heads[folder]=data
 if(old?.branch&&data.branch&&old.branch!==data.branch){
   const files=await utility<string[]>('git_diff',{root:folder,from:old.head,to:data.head}).catch(()=>[])
   if(heads[folder]?.branch===data.branch){branchChanges[folder]={before:old.branch,after:data.branch,files};if(folder===root.value)notify('分支已切换，请在「运行检查 → 环境」核对依赖和配置')}
 }
 if(folder===root.value)git.value=data?.branch?'⑂ '+data.branch+(data.changed?' · '+data.changed+' 项更改':''):''}catch{if(folder===root.value)git.value=''}}
watch(root,()=>{git.value='';updateGit()},{immediate:true})
function analyzeVisible(){
 if(servicePanel.value !== 'logs'){servicePanel.value='logs';nextTick(analyzeVisible);return}
 if(!output.value||!selected.value)return
 try{
  const {lines,source}=readLogSelection(output.value)
  window.getSelection()?.removeAllRanges()
  diagnose(activeId.value,selected.value.name,source,lines)
 }catch(e){notify(String(e))}
}
async function analyzeFailed(id:string){
 try{
  const [,lines]=await invoke<[unknown,Line[]]>('snapshot',{id,after:0})
  const item=catalog.value.get(id)
  if(item&&lines.length)await diagnose(id,item.title,'启动失败',lines,true)
 }catch(e){notify(String(e))}
}
function configureModel(id:string){merged.value=undefined;openById(id);prefs.value?.open('ai')}
function observeStates(data:Record<string,Status>){
 for(const [id,st] of Object.entries(data)){
 const old=states.value[id]
 if(st.started && st.started!==old?.started)remember(id)
 if(st.phase==='failed' && old?.phase!=='failed'){const owner=catalog.value.get(id)?.p.root;if(owner&&!policyFor(owner).block&&(scopeKey(owner)?policyFor(owner).auto:autoAnalysis.value))analyzeFailed(id)}
 }
}
function restore(data:any){
 try{
 const added:Project[]=[]
 for(const p of data.portable?[]:data.projects||[]){
 if(!p.root||!p.name||!Array.isArray(p.services)||!p.services.length||!Array.isArray(p.groups)||p.services.some((s:Service)=>!s.name||!s.dir))throw Error('项目配置无效')
 if(projects.value.some(x=>x.root===p.root)||added.some(x=>x.root===p.root))continue
 delete p.permissions
 if (!Array.isArray(p.excludedDirs)) delete p.excludedDirs
 if(p.profileConfig)p.profileConfig.env=defaults().env
 for(const s of p.services){delete s.runtime;if(s.manual)s.manual.mcp=false}
 added.push(p)
 }
 if(!data.portable){for(const [list,items] of [[plans,data.plans],[templates,data.templates]] as const){if(Array.isArray(items))for(const item of items)if(item?.name&&!list.value.some(p=>p.name===item.name))list.value.push(item)}}
 projects.value.push(...added)
 if(!project.value&&added.length)switchProject(added[0].root)
 if(data.theme==='custom' && data.palette){
  const keys = Object.keys(channels) as (keyof typeof channels)[]
  if(keys.every(k=>typeof data.palette[k]==='string' && /^#[0-9a-f]{6}$/i.test(data.palette[k]))) {
   for(const k of keys)setColor(k,data.palette[k])
  }
 }else if(Object.hasOwn(themes,data.theme))chooseTheme(data.theme)
 const w=data.workbench||{}
 if([450,1000,2000,5000].includes(w.interval))workbench.interval=w.interval
 if([200,500,800,1200].includes(w.visibleLines))workbench.visibleLines=w.visibleLines
 for(const k of ['compact','background'] as const)if(typeof w[k]==='boolean')workbench[k]=w[k]
 if(Array.isArray(data.portableStars))stars.value=[...catalog.value.values()].filter(i=>data.portableStars.some((pair:string[])=>pair?.[0]===i.p.name && pair?.[1]===i.s.name)).map(i=>i.id)
 localStorage.stars=JSON.stringify(stars.value);persist();notify('已应用偏好，新增 '+added.length+' 个项目')
 }catch(e){notify(String(e))}
}
type GroupEdit={request:number;root:string;action:string;group:string;title:string;ids:string[]}
async function mcpEdit(data:GroupEdit){
 let error=''
 try{
 const p=projects.value.find(p=>p.root===data.root),allowed=prefs.value?.allowed()||[]
 if(!p||!allowed.includes(p.root)||modal.value)throw Error('项目未授权或正在编辑，请稍后重试')
 const index=p.custom?.findIndex(g=>g.name===data.group)??-1
 const old=p.custom?.[index]
 if(data.action!=='create_group'&&!old)throw Error('未找到此组合')
 if(data.action!=='delete_group'&&[...effectiveImports(p),...p.custom||[]].some(g=>g.name===data.title && (g!==old||data.action==='create_group')))throw Error('组合名称重复')
 for(const id of [...data.ids,...(old?memberIds(old,p.root):[])]){
  const e=catalog.value.get(id);if(!e||!allowed.includes(e.p.root)||(e.s.manual&&!e.s.manual.mcp))throw Error('成员未授权')
 }
 const ids=data.ids
 const group={name:data.title,members:ids,depends:Object.fromEntries(ids.map(id=>[id,(old?.depends?.[id]||[]).filter(d=>ids.includes(d))])),aliases:Object.fromEntries(ids.map(id=>[id,old?.aliases?.[id]||''])),timeouts:Object.fromEntries(ids.map(id=>[id,old?.timeouts?.[id]||180]))}
 p.custom??=[]
 if(data.action==='delete_group')p.custom.splice(index,1)
 else if(data.action==='edit_group')p.custom.splice(index,1,group)
 else p.custom.push(group)
 persist();await nextTick();await prefs.value?.synced();notify('MCP 已更新组合 · '+data.title)
 }catch(e){error=String(e)}
 await invoke('group_reply',{request:data.request,error})
}
onMounted(() => {
  loadLimits()
  listen<string>('tray-service',({payload})=>trayOp(payload))
  listen<any>('mcp-approval',({payload})=>{
    if(approval.value){invoke('group_reply',{request:payload.request,error:'已有待确认请求'});return}
    approval.value=payload;window.setTimeout(()=>{if(approval.value?.request===payload.request)answerMcp(false)},28500)
  })
  readEndpoint().catch(()=>{autoAnalysis.value=false})
  listen<GroupEdit>('mcp-group-edit',({payload})=>mcpEdit(payload))
  window.addEventListener('focus',updateGit)
  window.setInterval(()=>{if(!document.hidden)updateGit()},20000)
  listen<string>('archive-error', ({payload}) => notify(payload))
  listen<[string, string]>('select-service', ({ payload: [projectRoot, dir] }) => {
    if (!projects.value.some((p) => p.root === projectRoot)) return
    hub.value=''
    switchProject(projectRoot)
    const s = list.value.find((t) => t.dir === dir)
    if (s) open(s)
    dialog()
    poll()
  })
  poll()
  let refresh=0
  const schedule = () => {
    clearInterval(refresh)
    if (document.hidden && workbench.background) return
    poll()
    refresh=window.setInterval(poll,workbench.interval)
  }
  document.addEventListener('visibilitychange',schedule)
  watch(() => [workbench.interval,workbench.background],schedule,{immediate:true})
  setInterval(() => {
    trend.value=[...trend.value.slice(-59),['cpu','memory'].map(k=>Object.values(states.value).reduce((v,st)=>v+(st[k as 'cpu'|'memory']||0),0))]
    for (const k of ['memory', 'cpu'] as const) {
      const n = status.value?.[k]
      if (n != null) history.value[k] = [...history.value[k].slice(-39), n]
    }
  }, 1000)
  window.addEventListener('keydown', (e) => {
    if(drawer.value)return
    if(!e.repeat&&!e.isComposing&&!modal.value&&!hub.value&&!ops.value&&!lab.value&&!merged.value&&!launcher.value&&!batch.value&&!projectMenu.value&&!(e.target instanceof Element && e.target.closest('input,textarea,select,[contenteditable]'))){
      const name=Object.keys(keys.value).find(k=>keys.value[k]===shortcutKey(e));if(name){e.preventDefault();if(name==='清空日志')clearLogView();else if(name==='日志分析')lab.value=true;else trayOp(({启动:'start',重启:'restart',停止:'stop'} as Record<string,string>)[name]);return}
    }
    if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'&&!modal.value&&!document.querySelector('.overlay')){e.preventDefault();launcher.value='command';return}
    if (e.key === 'Escape' && !pending.value) {
      if(e.defaultPrevented)return
      if(lab.value){lab.value=false;return}
      if(ops.value){ops.value='';return}
      if(merged.value) { merged.value=undefined; return }
      projectMenu.value = undefined
      viewMenu.value = false
      dialog()
      max.value = false
    }
  })
  getCurrentWebview()
    .onDragDropEvent(({ payload }) => {
      drag.value = payload.type === 'over' || payload.type === 'enter'
      if (payload.type === 'drop' && payload.paths.length) {
        if (modal.value === 'manual') {
          if (!manual.value.dir && !pending.value) path.value = payload.paths[0]
        } else inspect(payload.paths[0])
      }
    })
    .catch((e) => notify(String(e)))
})
</script>

<template>
  <div class="app" :class="{ busy: running, compact:workbench.compact }" @click="viewMenu = false">
    <Teleport to="body"><div v-if="approval" class="overlay" style="z-index:999"><div class="modal"><h2>允许 MCP 执行本次操作？</h2><b>{{approval.name}}</b><pre style="white-space:pre-wrap;overflow-wrap:anywhere">{{JSON.stringify(approval.args,null,2)}}</pre><small>30 秒内未确认将自动拒绝</small><div class="bar actions"><button @click="answerMcp(false)">拒绝</button><button class="primary end" @click="answerMcp(true)">允许一次</button></div></div></div></Teleport>
    <DiagnosisDrawer @configure="configureModel"/>
    <LaunchPanel v-if="launcher" :mode="launcher" :catalog="catalog" :states="states" @close="launcher=''" @launch="launchPlan" @template="applyTemplate" @command="command"><div v-if="project" class="bar"><input v-model="templateName" :placeholder="project.name"/><button @click="saveTemplate">保存当前项目为模板</button></div></LaunchPanel>
    <aside :style="layout.width?{width:'min('+layout.width+'px,38vw)'}:{}" :inert="!!modal || !!projectMenu || !!merged">
      <header>
        <svg width="34" height="34" viewBox="0 0 36 36">
          <path fill="#39d7ba" d="M2 5h15L32 18 17 31H2l15-13z" />
          <path fill="#249581" d="M22 5h8l5 4-6 3zM2 5l15 13L2 31l7-13z" /></svg
        >DevPilot
      </header>
      <button :class="{ active: !batch && !hub }" @click="batch = false;hub=''">
        <Icon n="PanelsTopLeft" />工作台
      </button>
      <button
        :class="{ active: batch && !hub }"
        @click="showBatch('services')"
      >
        <Icon n="Boxes" />批量管理<span class="end">{{ list.length }}</span>
      </button>
      <button class="tools-entry" :class="{active:!!hub&&hub!=='settings'}" @click="batch=false;max=false;hub='overview'"><Icon n="Activity"/>资源中心</button>
      <div class="caption">
        项目
        <button class="open-plans" title="工作区与模板" @click="launcher='plans'">工作区</button><button class="open-plans" title="命令面板 Ctrl / Cmd + K" @click="launcher='command'"><Icon n="Terminal"/></button>
        <div
          class="view-menu end"
          @click.stop
          @focusout="
            (e) => {
              if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node)) viewMenu = false
            }
          "
        >
          <button
            title="服务显示方式"
            :aria-expanded="viewMenu"
            aria-haspopup="menu"
            @click="viewMenu = !viewMenu"
          >
            <Icon n="Eye" />
          </button>
          <div v-if="viewMenu" class="view-options" role="menu">
            <button role="menuitemradio" :aria-checked="!flat" @click="view(false)">
              <Icon n="Folder" />按目录分组<Icon v-if="!flat" class="end" n="Check" />
            </button>
            <button role="menuitemradio" :aria-checked="flat" @click="view(true)">
              <Icon n="List" />平铺全部服务<Icon v-if="flat" class="end" n="Check" />
            </button>
          </div>
        </div>
        <button title="导入项目" @click="dialog('import')"><Icon n="Plus" /></button>
      </div>
      <StatusFilter v-if="project" v-model="filter" :counts="allCounts" />
      <div class="tree">
        <template v-for="{p,entries,branches} in tree" :key="p.root">
          <div class="project-row">
          <button class="project" data-sort="projects" :data-key="p.root" @pointerdown="sortProject" :title="p.root + ' · 拖动排序'" :aria-expanded="expanded.includes(p.root)" @click="toggleProject(p.root)">
            <Icon n="Box" /><b>{{ p.name }}</b
            ><small class="end">{{ entries.length }}</small
            ><Icon :n="expanded.includes(p.root) ? 'ChevronDown' : 'ChevronRight'" />
          </button>
          <button class="more-project" title="更多操作" :aria-label="p.name + ' 更多操作'" aria-haspopup="true" :aria-expanded="!projectMenu?.s && projectMenu?.p.root===p.root" @click="showMenu(p,$event)"><Icon n="Ellipsis" /></button>
          </div>
          <template v-if="expanded.includes(p.root)">
            <button v-if="!entries.length" class="clear-filter" @click="filter = ''; search = ''">无匹配服务 · 清除筛选</button>
            <div v-for="[g,services] in branches" :key="g">
              <button v-if="!flat" class="folder" @click="toggle(p.root,g)">
                <Icon :n="!collapsed(p.root).includes(g) || search || filter ? 'ChevronDown' : 'ChevronRight'" /><Icon
                  n="Folder"
                />{{ g }}
              </button>
              <template v-if="flat || !collapsed(p.root).includes(g) || search || filter">
                <div v-for="s in services" :key="s.dir" class="service-row" @contextmenu.prevent="showMenu(p,$event,s)">
                <button
                  :data-sort="p.root + '|' + g" :data-key="s.dir" @pointerdown="sortService($event, p, g)"
                  class="service"
                  :class="{ sel: !hub && !batch && p.root===root && selected?.dir === s.dir, flat }"
                  @click="open(s,p)"
                  :title="tags[p.root+'|'+s.dir]?.note||s.name" :style="{boxShadow:tags[p.root+'|'+s.dir]?.color?'inset 3px 0 '+tags[p.root+'|'+s.dir].color:''}"
                >
                  <i class="dot" :class="treePhase(p,s)" :title="labels[treePhase(p,s)]" />
                  <ServiceIcon v-if="layout.icons" :kind="s.kind" :command="s.manual?.command" />
                  <span>{{stars.includes(p.root+'|'+s.dir)?'★ ':''}}{{ s.name }}</span
                  ><i v-if="health[p.root+'|'+s.dir]?.alerts.length" class="health-flag" :title="health[p.root+'|'+s.dir].alerts.map(a=>a.title+' · '+a.detail).join('；')"><Icon n="TriangleAlert"/></i><i v-if="sourceNote(serviceState(p,s))" class="source-flag" :title="sourceNote(serviceState(p,s))">{{serviceState(p,s)?.edits?'锁':serviceState(p,s)?.rebuilding?'编译':serviceState(p,s)?.build_error?'!':'改'}}</i><small class="end">{{ realPort(s,p) || '' }}</small>
                </button>
                <button class="more-service" title="服务操作" :aria-label="s.name+' 服务操作'" aria-haspopup="true"
                  :aria-expanded="projectMenu?.p.root===p.root && projectMenu?.s?.dir===s.dir" @click="showMenu(p,$event,s)">
                  <Icon n="Ellipsis" />
                </button>
                </div>
              </template>
            </div>
          </template>
        </template>
      </div>
      <div id="settings-links"></div>
      <div class="side-size" title="拖动调整侧栏，双击重置" @pointerdown.prevent="resize($event,true)" @dblclick="layout.width=0"></div>
    </aside>
    <Preferences ref="prefs" :visible="hub==='settings'" :current="root" :active-id="activeId" :inactive="!!modal||!!projectMenu||!!merged" :stars="stars" :projects="projects" @select="changeTarget" @save="persist" @restore="restore" @navigate="settingsPage"/>
    <Hub v-if="hub && hub!=='settings'" :inert="!!modal||!!projectMenu||!!merged" :tab="hub" :projects="projects" :states="states" :recent="recent" :stars="stars" :trend="trend" @close="hub=''" @tab-change="hub=$event" @open="openById" @star="star"/>
    <main v-else-if="!hub && project && selected" :inert="!!modal || !!projectMenu || !!merged">
      <header :class="{'service-header':!batch}">
        <template v-if="batch">
          <Icon n="Boxes" /><b>批量管理</b><Icon n="ChevronRight" />
          <ProjectPicker :projects="projects" :current="project" @select="switchBatchProject" />
        </template>
        <template v-else>
          <Icon n="PanelsTopLeft"/><span class="project-title" :title="project.name">{{project.name}}</span><Icon n="ChevronRight"/>
          <div v-if="openTabs.length>1" ref="tabsBar" class="service-tabs">
            <div v-for="t in openTabs" :key="t.id" :class="{current:t.id===activeId}">
              <button @click="openById(t.id)" :title="t.title" :aria-pressed="t.id===activeId"><i class="dot" :class="states[t.id]?.phase"/><span>{{t.s.name}}</span></button>
              <button title="关闭标签，不停止服务" :aria-label="'关闭 '+t.s.name+' 标签'" @click="closeTab(t.id)">×</button>
            </div>
          </div>
          <b v-else>{{selected.name}}</b>
        </template>
        <button v-if="!batch" class="favorite" :class="{pinned:stars.includes(activeId)}" title="收藏并置顶" @click="star(activeId)">{{stars.includes(activeId)?'★':'☆'}}</button>
        <label class="search end"
          ><Icon n="Search" /><input v-if="batch && batchTab==='groups'" placeholder="搜索组合或成员服务" v-model="groupSearch" /><input v-else placeholder="搜索服务、端口或启动类" v-model="search"
        /></label>
        <button title="重新扫描项目" @click="inspect(root)"><Icon n="RefreshCw" /></button>
      </header>
      <div class="page" :class="{'service-page':!batch}">
        <template v-if="!batch">
          <div class="bar quick-tools">
            <select aria-label="切换环境" :value="project.profileConfig?.mode||''" @change="changeProfile(($event.target as HTMLSelectElement).value)"><option value="">继承环境</option><option v-for="m in ['local','dev','test']" :key="m">{{m}}</option></select>
            <button class="ops-trigger" @click="ops='运行检查'" title="启动预检、资源与变更"><Icon n="Activity"/>运行检查{{branchChanges[root]?' •':''}}{{changedServices.length?' · '+changedServices.length:''}}</button>
            <button class="policy-tab" :title="showingPolicy ? '返回运行日志' : '打开当前服务策略'"
              :aria-pressed="showingPolicy" @click="servicePanel = showingPolicy ? 'logs' : 'policy'">
              <Icon :n="showingPolicy ? 'Terminal' : 'Settings2'"/>{{ showingPolicy ? '返回运行日志' : '服务策略' }}
            </button>
            <button v-if="!selected.manual && selected.dir!=='@web'" class="jvm-tab"
              :aria-pressed="jvm" @click="servicePanel = jvm ? 'logs' : 'monitor'">
              <Icon :n="jvm ? 'Terminal' : 'Activity'"/>{{ jvm ? '返回运行日志' : '服务监控' }}
            </button>
            <small v-if="git" class="branch" :title="git">{{git}}</small>
            <button class="end" @click="quick('code')">VS Code</button><button title="打开项目目录" @click="quick('folder')"><Icon n="Folder"/></button>
            <button title="打开终端" @click="quick('terminal')"><Icon n="Terminal"/></button><button title="浏览器打开" :disabled="!realPort(selected)" @click="quick('browser')"><Icon n="Eye"/></button>
          </div>
          <button class="diagnostic" v-if="status?.hint && phase(selected)!=='running'" @click="reports[activeId]?drawer=reports[activeId]:analyzeVisible()">{{status.hint}}</button>
          <div class="bar hero">
            <div class="logo"><Icon n="Box" /></div>
            <div class="name">
              <div class="bar">
                <h1 :title="selected.name">{{ selected.name }}</h1>
                <span class="tag" :class="phase(selected)" :title="[phaseHint(phase(selected)), status?.health].filter(Boolean).join(' · ')" role="status"
                  ><i class="dot" :class="phase(selected)" />{{ label(selected) }}{{status?.health?' · '+status.health:''}}</span
                >
              </div>
              <small
                >{{ selected.kind }}　/　{{
                  selected.manual ? shellName : selected.dir === '@web' ? 'run ' + selected.class : project.profileConfig?.mode || selected.profile || '继承项目环境'
                }}</small
              >
            </div>
            <button v-if="selected.dir !== '@web'" @click="configure(selected)" class="end">
              <Icon n="Settings2" />启动配置
            </button>
            <button
              v-else
              class="end install"
              :disabled="live(selected) || running || !!status?.edits"
              :title="live(selected) ? '请先停止当前服务再安装依赖' : selected.kind + ' install'"
              @click="dialog('install')"
            >
              <Icon n="PackagePlus" />{{ phase(selected) === 'installing' ? '正在安装' : '安装依赖' }}
            </button>
            <button v-if="live(selected)" @click="act('stop', [selected])">
              <Icon n="Square" />{{ phase(selected) === 'installing' ? '取消安装' : '停止' }}
            </button>
            <button
              :disabled="!!status?.edits || status?.rebuilding || ['waiting','building', 'installing'].includes(phase(selected))"
              :class="{ primary: !live(selected) || selected.dir === '@web' || !!selected.manual }"
              @click="act(live(selected) ? 'restart' : 'start', [selected])"
            >
              <Icon :n="live(selected) ? 'RotateCw' : 'Play'" />{{ live(selected) ? '重启' : '启动' }}
            </button>
            <button
              v-if="selected.dir !== '@web' && !selected.manual"
              :disabled="!!status?.edits || status?.rebuilding || ['waiting','building'].includes(phase(selected))"
              :class="{ primary: live(selected) }"
              @click="act('build', [selected])"
              title="先编译并核对源码，成功后再切换服务"
            >
              <Icon n="Hammer" />{{status?.rebuilding?'正在编译':live(selected)?'编译并重启':'编译并启动'}}
            </button>
          </div>
          <HealthTip v-if="health[activeId]?.alerts.length" :key="activeId+'|'+health[activeId].started" :alerts="health[activeId].alerts" :java="!selected.manual && selected.dir!=='@web'" @monitor="servicePanel='monitor'" @process="ops='进程树'" @settings="showPolicySection('alerts')"/>
          <div v-if="sourceNote(status)" class="bar source-note" role="status" :class="{failed:status?.build_error&&!status?.edits}">
            <Icon :n="status?.edits?'Pencil':status?.build_error?'TriangleAlert':status?.rebuilding?'Hammer':'RefreshCw'"/>
            <span :title="sourceNote(status)">{{sourceNote(status)}}</span>
            <button v-if="status?.edits" class="end" @click="dialog('unlock')">解除锁定…</button>
            <button v-else-if="!status?.rebuilding && phase(selected)!=='waiting' && !selected.manual && selected.dir!=='@web'" class="end" @click="act('build',[selected])">{{status?.build_error?'重新编译':'确认编译并重启'}}</button>
          </div>
          <template v-if="!display.compact || servicePanel !== 'logs'">
          <small v-if="status?.last_failure" class="startup-note" :title="status.last_failure">最近失败 · {{status.last_failure}}</small>
          <div class="meta">
            <div v-for="[k,v] in details" :key="k" :data-field="k" :title="k+' · '+v"><small>{{k}}</small><code>{{v}}</code></div>
          </div>
          <div class="metrics" :style="layout.height?{height:'min('+layout.height+'px,35vh)'}:{}">
            <div v-for="stat in stats" :key="stat.n">
              <div class="reading">
                <small class="bar"><Icon :n="stat.n" />{{ stat.label }}</small>
                <strong>{{stat.value}}<em>{{stat.unit}}</em></strong>
              </div>
              <svg v-if="stat.data.length>1 && status?.pid" viewBox="0 0 120 44" class="graph" aria-hidden="true">
                <polyline
                  :points="points(stat.data)"
                  fill="none"
                  :stroke="stat.color"
                  stroke-width="2"
                /></svg>
              <Icon v-else n="Activity"/>
            </div>
          </div>
          <div class="log-size" title="上下拖动调整监控区域，双击重置" @pointerdown.prevent="resize($event,false)" @dblclick="layout.height=0"></div>
          </template>
          <section v-if="showingPolicy" class="service-policy" aria-label="服务策略">
            <ServiceSettings ref="policyForm" :key="activeId" :project="project" :service="selected" tab="policy" embedded @save="persist"/>
          </section>
          <section v-else-if="jvm" class="service-jvm">
            <JvmMetrics :key="[activeId,status?.pid,status?.started].join('|')" :state="health[activeId]" :logs="logs" :start="status?.launch_seq ?? 0"
              :port="selected.policy?.metricsPort || selected.ports?.Actuator || (selected.policy?.health==='actuator' && selected.policy.port) || realPort(selected)"
              @refresh="refreshJvm(activeId)" @inspect="inspectThreads(activeId)" @configure-auth="showPolicySection('auth')"/>
          </section>
          <section v-else class="console" :class="{ max }">
            <div class="bar">
              <button v-if="!max" class="compact-log" :title="display.compact?'展开服务详情':'收起服务详情，扩大日志区'" :aria-expanded="!display.compact" @click="display.compact=!display.compact"><Icon :n="display.compact?'ChevronDown':'ChevronUp'"/></button>
              <button title="日志分析 · 链路、分屏与统计" @click="lab=true"><Icon n="Layers"/></button><b>运行日志</b><span v-if="max">{{ selected.name }}</span>
              <label class="search end"
                ><Icon n="Search" /><input v-model="logFilter" placeholder="筛选日志"
              /></label>
              <button
                title="高级搜索" @click="merged={title:selected.name,sources:[{id:activeId,title:selected.name}]}" >.*</button>
              <button class="ai-trigger" title="AI 诊断 · 发送选中内容，未选中时发送当前筛选日志" aria-label="AI 诊断" @mousedown.prevent @click="analyzeVisible"><Icon n="Sparkles"/>AI 诊断</button>
              <button v-if="reports[activeId]" title="查看上次诊断" @click="drawer=reports[activeId]">{{reports[activeId].pending?'分析中…':'结果'}}</button>
              <button title="独立日志窗口" @click="detach"><Icon n="PanelsTopLeft"/></button>
              <LogDisplay/>
              <button @click="toggleWrap"
                :aria-pressed="wrap"
                :class="{ on: wrap }"
                :title="wrap ? '关闭自动换行，横向滚动' : '开启自动换行'"
              >
                <Icon n="WrapText" />
              </button>
              <button @click="errorsOnly = !errorsOnly" :class="{ on: errorsOnly }">仅错误</button>
              <button
                @click="paused = !paused"
                :class="{ on: paused }"
                :title="paused ? '恢复显示' : '暂停显示'"
              >
                <Icon :n="paused ? 'Play' : 'Pause'" />
              </button>
              <button
                @click="
                  () => {
                    follow = true
                    bottom()
                  }
                "
                :class="{ on: follow }"
                title="跟随末尾"
              >
                <Icon n="ArrowDownToLine" />
              </button>
              <button @click="clearLogView" title="清空视图"><Icon n="Trash2" /></button>
              <button @click="max = !max" title="切换全屏日志">
                <Icon :n="max ? 'Minimize2' : 'Maximize2'" />
              </button>
            </div>
            <div
              ref="output"
              class="output"
              :style="logStyle"
              :class="{ nowrap: !wrap }"
              @wheel="e => { if (!zoomWheel(e) && e.deltaY < 0) follow = false }"
            >
              <p v-if="!info.length">
                {{
                  paused
                    ? '已暂停日志显示'
                    : logs.length
                      ? '没有匹配的日志'
                      : live(selected)
                        ? '等待进程输出…'
                        : '启动服务后，标准输出和错误日志将在这里显示。'
                }}
              </p>
              <div class="line" v-for="l in info" :key="l.seq" :class="l.kind">
                <time v-if="display.time">{{ l.time }}</time><b v-if="display.channel">{{
                  { system: 'SYS', err: 'ERR', info: 'INFO', warn: 'WARN', progress: '进度' }[l.kind] || 'OUT'
                }}</b>
                <LogMessage :text="l.text" :wrap="wrap"/>
              </div>
            </div>
          </section>
        </template>
        <template v-else>
          <div class="bar batch-head">
            <div class="import-modes" aria-label="批量管理视图">
              <button :class="{chosen:batchTab==='services'}" :aria-pressed="batchTab==='services'" @click="batchTab='services'"><Icon n="List" />服务列表 <span>{{ list.length }}</span></button>
              <button :class="{chosen:batchTab==='groups'}" :aria-pressed="batchTab==='groups'" @click="batchTab='groups'"><Icon n="Layers" />启动组合 <span>{{ groups.length }}</span></button>
            </div>
            <StatusFilter v-if="batchTab==='services'" v-model="filter" class="end" :counts="projectCounts" />
            <div v-else class="bar end">
              <button v-if="removedGroups.length" @click="dialog('restoreGroups')">已移除 ({{ removedGroups.length }})</button>
              <button class="primary" @click="editGroup()"><Icon n="Plus" />新建组合</button>
            </div>
          </div>
          <section v-if="batchTab==='groups'" :key="root" class="group-list">
            <div v-if="!matchedGroups.length" class="no-groups">
              <Icon n="Layers" />
              <b>{{ groups.length ? '没有匹配的组合' : '当前项目还没有启动组合' }}</b>
              <button v-if="groups.length" @click="groupSearch=''">清除搜索</button>
              <small v-else>点击「新建组合」，选择需要一起启动的服务。</small>
            </div>
            <article v-for="(g,i) in matchedGroups" :key="i" class="group-card">
              <div class="bar">
                <div class="group-info">
                  <b>{{ g.name }}</b>
                  <small>{{ g.cross ? '跨项目 · ' : '' }}{{ g.custom ? '自定义' : g.entry.group===g.entry.original ? 'VS Code' : 'VS Code · 本地已修改' }}　·　{{ g.ready }} / {{ g.items.length }} 个服务运行中</small>
                </div>
                <div class="bar group-actions end">
                  <button :disabled="!g.items.length" class="merge-group" @click="merged={title:g.name,sources:g.items}"><Icon n="Terminal"/>聚合日志</button>
                  <button class="edit-group" :disabled="running" @click="editGroup(g.entry)"><Icon n="Pencil" />编辑</button>
                  <button :disabled="running || !g.items.some(i=>i.busy)" @click="controlGroup(g,'stop')"><Icon n="Square" />停止</button>
                  <button :disabled="running || !!g.missing || !g.items.length || g.items.some(i => i.phase==='installing')" @click="controlGroup(g,'restart')"><Icon n="RotateCw" />重启</button>
                  <button class="primary" :disabled="running || !!g.missing || g.items.every(i=>i.busy)" @click="controlGroup(g,'start')"><Icon n="Play" />启动组合</button>
                </div>
              </div>
              <details class="group-plan"><summary>启动依赖与工作区 · {{g.ready}} / {{g.items.length}}</summary>
              <DependencyMap :items="g.items" :depends="g.entry.group.depends"/>
              <div class="bar"><select v-model="launchChoice"><option value="start">跳过已运行服务</option><option value="restart">全部重启</option><option value="failed">只重试失败节点</option></select><button :disabled="!!g.missing||running||(launchChoice==='failed'&&!g.items.some(i=>i.phase==='failed'))" @click="controlGroup(g,launchChoice)">执行</button></div>
              <div class="bar"><input v-model="planName" :placeholder="g.name"/><label><input v-model="aggregate" type="checkbox"/> 聚合日志</label><button :disabled="!!g.missing" @click="savePlan(g)">保存工作区</button><button @click="launcher='plans'">恢复工作区</button></div></details>
              <small v-if="g.missing" class="error missing-member">{{g.missing}} 个成员不可用，请编辑组合或重新导入项目。</small>
              <div class="bar group-members">
                <div v-for="i in g.items" :key="i.id" class="member-chip">
                  <button :title="i.title+' · '+labels[i.phase]+' · 查看日志'" @click="open(i.s,i.p)"><i class="dot" :class="i.phase"/><span>{{ g.cross ? i.title : g.entry.group.aliases?.[i.id] || i.s.name }}</span><small v-if="i.phase==='waiting'">等待依赖</small></button>
                  <button class="edit-member" :title="'编辑成员 · '+i.title" @click="editGroup(g.entry,[],i.id)"><Icon n="Pencil"/></button>
                </div>
              </div>
            </article>
          </section>
          <template v-else>
          <div class="bar bulk">
            <b>已选 {{ chosen.length }} 项</b
            ><button v-if="chosen.length" @click="checked = []">清空</button>
            <button class="end" :disabled="!chosen.length" @click="mergeSelection"><Icon n="Terminal"/>聚合日志</button>
            <button :disabled="!chosen.length" @click="editGroup(undefined,checked)">
              <Icon n="Layers" />保存为组合
            </button>
            <button :disabled="!chosen.length" @click="act('stop', chosen)">
              <Icon n="Square" />停止
            </button>
            <button :disabled="!chosen.length" @click="act('restart', chosen)">
              <Icon n="RotateCw" />重启
            </button>
            <button class="primary" :disabled="!chosen.length" @click="act('start', chosen)">
              <Icon n="Play" />启动
            </button>
          </div>
          <div class="table service-table" :key="root">
            <table>
              <colgroup><col class="pick-col"/><col/><col class="module-col"/><col class="state-col"/><col class="port-col"/><col class="cpu-col"/><col class="ram-col"/><col class="action-col"/></colgroup>
              <thead>
                <tr>
                  <th>
                    <input
                      aria-label="全选筛选结果"
                      type="checkbox"
                      :checked="shown.length > 0 && shown.every((s) => checked.includes(s.dir))"
                      @change="toggleAll"
                    />
                  </th>
                  <th>服务名称</th>
                  <th>模块</th>
                  <th>状态</th>
                  <th>端口</th>
                  <th>CPU</th>
                  <th>内存</th>
                  <th>操作</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="s in shown" :key="s.dir" :class="{ picked: checked.includes(s.dir) }">
                  <td>
                    <input type="checkbox" v-model="checked" :value="s.dir" :aria-label="s.name" />
                  </td>
                  <td>
                    <button class="link" :title="sourceNote(state(s)) || s.name" @click="open(s)">{{ s.name }}{{state(s).edits?' · 编辑锁':state(s).rebuilding?' · 编译中':state(s).build_error?' · 编译失败':state(s).changed?' · 已改动':''}}</button>
                  </td>
                  <td :title="s.module">{{ s.module }}</td>
                  <td>
                    <span class="tag" :class="phase(s)" :title="phaseHint(phase(s))"
                      ><i class="dot" :class="phase(s)" />{{ label(s) }}</span
                    >
                  </td>
                  <td>{{ realPort(s) || '—' }}</td>
                  <td>{{ formatCpu(state(s).cpu) }}</td>
                  <td>{{ state(s).memory == null ? '—' : state(s).memory + ' MB' }}</td>
                  <td>
                    <div class="bar">
                      <button
                        @click="act(live(s) ? 'stop' : 'start', [s])"
                        :title="live(s) ? '停止' : '启动'"
                      >
                        <Icon :n="live(s) ? 'Square' : 'Play'" /></button
                      ><button
                        :disabled="!!state(s).edits || state(s).rebuilding || ['waiting','installing','building'].includes(phase(s))"
                        title="重启"
                        @click="act('restart', [s])"
                      >
                        <Icon n="RotateCw" /></button
                      ><button title="查看日志" @click="open(s)"><Icon n="Terminal" /></button>
                    </div>
                  </td>
                </tr>
              </tbody>
            </table>
            <p v-if="!shown.length">没有匹配的服务</p>
          </div>
          </template>
        </template>
        <footer title="仅统计已收到启动完成日志的服务。关闭窗口后驻留托盘，退出程序才会停止服务。">
          <i class="dot" :class="totals.phase" />{{ counts }}<span v-if="list.some(live)">· 退出时停止</span
          ><span class="end" :title="root">{{ root }}</span>
        </footer>
      </div>
    </main>
    <main v-else-if="!hub" class="empty">
      <div>
        <div class="logo"><Icon n="FolderInput" /></div>
        <h1>拖入项目文件夹</h1>
        <p>自动识别 Java、前端、Go、Python、PHP、Rust，也可手动填写命令。</p>
        <button class="primary" @click="dialog('import')"><Icon n="Plus" />导入本地项目</button>
      </div>
    </main>
    <MergedLogs v-if="merged" :history="merged.history" :sources="merged.sources" :title="merged.title" @close="merged=undefined" />
    <LogLab v-if="lab" :active="activeId" :query="logFilter" :sources="[...catalog.values()].map(i=>({id:i.id,name:i.s.name,title:i.title}))" @close="lab=false"/>
    <Operations :key="activeId" v-if="ops && project && selected" :tab="ops" :project="project" :selected="selected" :states="states" :changed="changedServices" :timings="timings" @restore-services="(ids:string[])=>{ops='';act('start',list.filter(s=>ids.includes(key(s))))}" @close="ops=''" @restart="ops='';act('build',changedServices)" @save="persist" />
    <div v-if="projectMenu" class="project-menu-layer" @click.self="projectMenu=undefined" @contextmenu.prevent="projectMenu=undefined">
      <div ref="menuBox" class="project-menu" :style="{left:projectMenu.left+'px', top:projectMenu.top+'px'}">
        <template v-if="projectMenu.s">
          <button v-if="!isBusy(serviceState(projectMenu.p,projectMenu.s))" @click="menuOp('start')"><Icon n="Play"/>启动</button><template v-else><button @click="menuOp('restart')"><Icon n="RotateCw"/>重启</button><button @click="menuOp('stop')"><Icon n="Square"/>停止</button></template>
          <button v-if="projectMenu.s.dir!=='@web'" @click="menuOp('config')"><Icon n="Pencil"/>启动配置</button>
          <button @click="menuOp('copy')"><Icon n="Copy"/>{{projectMenu.s.manual||projectMenu.s.dir==='@web'?'复制启动命令':'复制启动类'}}</button>
          <button @click="menuOp('folder')"><Icon n="Folder"/>项目目录</button>
          <button @click="menuOp('label')"><Icon n="Settings2"/>备注与标签</button>
          <button @click="open(projectMenu.s,projectMenu.p); projectMenu=undefined"><Icon n="Terminal" />查看服务</button>
          <button v-if="projectMenu.p.services.length>1" class="remove-project remove-service" @click="confirmRemoval(projectMenu.p,projectMenu.s)"><Icon n="FolderMinus" />移除此服务…</button>
          <button v-else class="remove-project" @click="confirmRemoval(projectMenu.p)"><Icon n="FolderMinus" />移除整个项目…</button>
        </template>
        <template v-else>
        <button @click="showBatch('services', projectMenu.p)"><Icon n="Boxes" />批量管理</button>
        <button @click="showBatch('groups', projectMenu.p)"><Icon n="Layers" />启动组合</button>
        <button class="remove-project" @click="confirmRemoval(projectMenu.p)"><Icon n="FolderMinus" />从列表移除…</button>
        </template>
      </div>
    </div>
    <div class="overlay" v-if="modal" @click.self="!pending && dialog()">
      <div class="modal" :class="{ wide: preview || modal==='group' }">
        <div class="bar heading">
          <h2>
            {{
              modal === 'unlock' ? '解除当前服务的全部编辑锁？' : modal === 'deleteGroup' ? '删除启动组合？' : modal === 'restoreGroups' ? '恢复已移除的 VS Code 组合' :
              modal === 'remove' ? (removalService ? '移除此服务？' : '从列表移除项目？') : modal === 'manual' ? (manual.dir ? '编辑启动配置' : '添加本地项目') : modal === 'config'
                ? '启动配置 · ' + config?.name
                : modal === 'install'
                  ? '安装项目依赖'
                  : modal === 'group'
                    ? (editing ? '编辑启动组合' : '新建启动组合')
                    : preview
                      ? '导入项目 · ' + preview.name
                      : '导入本地项目'
            }}
          </h2>
          <button class="end" :disabled="pending" @click="dialog()" title="关闭"><Icon n="X" /></button>
        </div>
        <div class="import-modes" v-if="(modal === 'import' && !preview) || (modal === 'manual' && !manual.dir)">
          <button :class="{ chosen: modal === 'import' }" :disabled="pending" @click="modal = 'import'; problem = ''">自动扫描</button>
          <button :class="{ chosen: modal === 'manual' }" :disabled="pending" @click="modal === 'import' && addManual()">手动添加</button>
        </div>
        <form class="manual-form" v-if="modal === 'manual'" @submit.prevent="saveManual(false)">
          <label>项目 / 服务名称<input v-model="manual.name" name="name" required maxlength="80" placeholder="例如 订单服务" /></label>
          <label>工作目录<div class="bar"><input v-model="path" name="folder" :readonly="!!manual.dir" required placeholder="拖入文件夹，或粘贴完整路径" /><button type="button" v-if="!manual.dir" @click="chooseDirectory(false)" :disabled="pending"><Icon n="Folder" />选择目录</button></div></label>
          <label>启动命令 · {{ shellName }}<input v-model="manual.command" name="command" required spellcheck="false" placeholder="例如 java -jar app.jar 或 npm run dev" /></label>
          <label>启动成功关键词（选填）<input v-model="manual.ready" name="ready" placeholder="例如 Server ready，留空自动识别日志与监听端口" /></label>
          <label class="allow-manual"><input type="checkbox" v-model="manual.mcp" />允许 MCP 调用此服务（还需授权项目）</label>
          <small>相同目录的命令会归入同一项目。请使用可信的前台命令，内容以明文保存，请勿填写密码或令牌。</small>
          <p class="error" v-if="problem">{{ problem }}</p>
          <div class="bar actions">
            <button type="button" class="end" @click="dialog()" :disabled="pending">取消</button>
            <button type="submit" :class="{ primary: !!manual.dir }" :disabled="pending">{{ manual.dir ? '保存配置' : '仅保存' }}</button>
            <button v-if="!manual.dir" type="button" class="primary" :disabled="pending || !path.trim() || !manual.name.trim() || !manual.command.trim()" @click="saveManual(true)"><Icon n="Play" />保存并启动</button>
          </div>
        </form>
        <template v-else-if="modal === 'unlock'">
          <p>{{selected?.name}} 有 {{status?.edits||0}} 个登记任务。请确认 AI 已停止编辑。解除锁定后仍需单独确认重启。</p>
          <p v-if="problem" class="error">{{problem}}</p>
          <div class="bar actions"><button class="end" @click="dialog()">取消</button><button :disabled="pending||!status?.edits" class="primary" @click="unlockEdits">确认解除</button></div>
        </template>
        <template v-else-if="modal === 'remove' && removal">
          <template v-if="removalService">
            <div class="remove-target"><b>{{ removal.name }} / {{ removalService.name }}</b><small>{{ removalService.manual?.command || removalService.class }}</small></div>
            <p>只移除该服务在 DevPilot 中的启动配置。其他服务、本地文件和已有日志都会保留。</p>
            <p class="summary" v-if="!removalService.manual || removalService.dir.startsWith('@manual/auto-')">重新扫描时默认跳过此入口。若仍能识别，可在「显示其他可运行入口」中重新勾选。</p>
            <p class="summary" v-else>如需恢复，请使用「手动添加」重新填写启动命令。</p>
            <p class="warn" v-if="removalDependencies.length">以下组合或工作区会缺少该服务，需编辑后才能启动。{{removalDependencies.join('、')}}</p>
            <p v-if="busyServices.length" class="warn">请先停止该服务并解除编辑锁，再移除。</p>
          </template>
          <template v-else>
          <div class="remove-target"><b>{{ removal.name }}</b><small>{{ removal.root }}</small></div>
          <small>日志目录　{{removalInfo||'—'}}<br/>MCP　{{prefs?.allowed().includes(removal.root)?'已授权':'未启用或未授权'}}</small>
          <p>只移除 DevPilot 中的项目、启动配置和组合，并撤销该项目的 MCP 授权。</p>
          <p class="summary">本地项目文件和已有日志都会保留。之后可以重新导入项目。</p>
          <p v-if="busyServices.length" class="warn">请先停止相关服务并解除编辑锁，再移除项目。{{ busyServices.map(s => s.name).join('、') }}</p>
          </template>
          <p v-if="problem" class="error">{{ problem }}</p>
          <div class="bar actions">
            <button ref="cancelRemove" class="end" :disabled="pending" @click="dialog()">取消</button>
            <button class="primary confirm-remove" :disabled="!!busyServices.length || running || pending" @click="removeFromList">{{removalService?'移除此服务':'从列表移除'}}</button>
          </div>
        </template>
        <template v-else-if="modal === 'install' && selected && project">
          <b>{{ project.name }}</b><small>{{ project.root }}</small>
          <code class="install-cmd">{{ selected.kind }} install</code>
          <small
            >安装可能更新锁文件并执行依赖脚本。只对可信项目继续。完成后可以在运行日志查看结果，服务不会自动启动。</small
          >
          <div class="bar actions">
            <button class="end" @click="dialog()">取消</button>
            <button
              class="primary"
              :disabled="live(selected) || running || !!status?.edits"
              @click="
                () => {
                  dialog()
                  paused = false
                  errorsOnly = false
                  logFilter = ''
                  follow = true
                  act('install', [selected])
                }
              "
            >
              确认安装
            </button>
          </div>
        </template>
        <template v-else-if="modal === 'import'">
          <template v-if="preview">
            <small>{{ preview.root }}</small><small v-if="scanDiff" class="scan-diff">{{scanDiff}}</small>
            <div class="summary">
              已选 {{ preview.services.length }} 个服务、{{ effectiveImports(preview).length }} 个可用的 VS Code
              启动组合
            </div>
            <div class="table">
              <table>
                <thead>
                  <tr>
                    <th>服务</th>
                    <th>模块</th>
                    <th>启动入口</th>
                    <th>端口</th>
                    <th>产物</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="s in preview.services" :key="s.dir">
                    <td>{{ s.name }}</td>
                    <td>{{ s.module }}</td>
                    <td :title="s.manual?.command || s.class">{{ s.manual?.command || s.class }}</td>
                    <td>{{ s.port || '—' }}</td>
                    <td>{{ s.manual ? s.kind : s.dir === '@web' ? s.kind : s.kind === 'Maven' ? 'Maven 主类' : s.jar ? 'JAR' : '待编译' }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
            <details v-if="optionalEntries.length" class="optional-entries" :open="!preview.services.length || undefined">
              <summary>显示其他可运行入口（{{ optionalEntries.length }}）</summary>
              <div>
                <label v-for="[s,reason] in optionalEntries" :key="s.dir">
                  <input type="checkbox" :checked="preview.services.some(item => item.dir === s.dir)"
                    :disabled="pending" @change="toggleEntry(s)" />
                  <span>{{ s.name }}<small>{{ s.manual?.command || s.class }}</small></span>
                  <small>{{ reason }}</small>
                </label>
              </div>
            </details>
            <div v-for="warn in conflicts(preview.services)" class="warn" :key="warn">
              潜在端口冲突　{{ warn }}
            </div>
            <label v-if="preview.services.some((s) => !s.manual && s.dir !== '@web')"
              >项目 JDK 目录<input v-model="preview.jdk" :placeholder="jdkHint"
            /></label>
            <div class="bar actions">
              <small v-if="problem" class="error">{{problem}}</small><small v-else-if="!preview.services.length">请至少勾选一个入口。</small>
              <small v-else>导入不会启动服务。请只运行可信项目。</small>
              <button class="primary end" :disabled="pending || !preview.services.length" @click="accept">确认导入</button>
            </div>
          </template>
          <template v-else>
            <button type="button" class="drop" @click="chooseDirectory(true)" :disabled="pending"><Icon n="FolderInput" />点击选择项目目录，或将文件夹拖到这里</button>
            <small>Java · Node.js · Go · Python · PHP · Rust　其他项目可手动添加</small>
            <form @submit.prevent="inspect(path)">
              <label
                >或粘贴文件夹完整路径<input v-model="path" placeholder="项目根目录" required
              /></label>
              <p class="error" v-if="problem">{{ problem }}</p>
              <button class="primary end" :disabled="pending || !path.trim()">
                {{ pending ? '扫描中…' : '扫描项目' }}
              </button>
            </form>
          </template>
        </template>
        <form v-else-if="modal === 'config' && config" @submit.prevent="save">
          <small>{{ config.class }}</small>
          <label>JDK 目录（项目共用）<input v-model="javaHome" :placeholder="jdkHint" /></label>
          <div class="bar">
            <label
              >Spring Profile<input v-model.trim="config.profile" placeholder="继承项目配置" /></label
            ><label
              >最大堆内存（MB）<input
                type="number"
                min="1"
                :value="config.heap"
                @input="config.heap = Number(($event.target as HTMLInputElement).value) || null"
                placeholder="JVM 默认值"
            /></label>
          </div>
          <label
            >附加 JVM 参数（每行一项）<textarea
              rows="4"
              v-model="config.args"
              placeholder="-Duser.timezone=Asia/Shanghai"
            ></textarea>
          </label>
          <small>参数以明文保存在本机，请勿填写密码或令牌。保存后下次启动生效。</small>
          <div class="bar actions"><button class="end primary">保存配置</button></div>
        </form>
        <form v-else-if="modal === 'group'" class="group-form" @submit.prevent="saveGroup">
          <label>组合名称<input ref="groupInput" v-model="groupName" required maxlength="160" placeholder="例如 订单联调" /></label>
          <small v-if="editing?.key">只修改 DevPilot 中的组合，保留原始 VS Code 配置。</small>
          <div class="group-builder">
            <section>
              <div class="bar"><b>添加服务</b><select class="end" v-model="memberProject" aria-label="成员项目"><option value="">全部项目</option><option v-for="p in projects" :key="p.root" :value="p.root" :title="p.root">{{p.name}}</option></select></div>
              <input v-model="memberSearch" aria-label="搜索成员服务" placeholder="搜索项目、服务或端口" @keydown.enter.prevent />
              <div class="member-options">
                <label v-for="i in memberChoices" :key="i.id" :title="i.id" :class="{included:members.includes(i.id)}">
                  <input type="checkbox" :checked="members.includes(i.id)" @change="toggleMember(i.id)"/>
                  <span>{{ i.s.name }}</span><small class="end">{{ i.p.name }}{{ i.s.port ? ' · '+i.s.port : '' }}</small>
                </label>
                <small v-if="!memberChoices.length">没有匹配的服务</small>
              </div>
            </section>
            <section class="member-detail">
              <div class="bar"><b>已选 {{members.length}} 个服务</b><small>点击成员编辑</small></div>
              <div class="member-tabs">
                <button v-for="id in members" type="button" :title="id" :key="id" :aria-pressed="selectedMember===id" @click="selectedMember=id">{{ aliases[id] || catalog.get(id)?.title || id }}</button>
              </div>
              <template v-if="selectedMember">
                <div class="bar member-name"><b :title="selectedMember">{{catalog.get(selectedMember)?.title || selectedMember}}</b><button class="end delete-group remove-member" type="button" @click="toggleMember(selectedMember)"><Icon n="X"/>移除成员</button></div>
                <div class="bar member-fields">
                  <label>组合内别名<input v-model.trim="aliases[selectedMember]" maxlength="36" :placeholder="catalog.get(selectedMember)?.s.name"/></label>
                  <label>等待上限（秒）<input v-model.number="timeouts[selectedMember]" type="number" min="1" max="3600" required /></label>
                </div>
                <b>等待以下服务就绪后启动</b>
                <div class="member-options needs">
                  <label v-for="id in members.filter(x=>x!==selectedMember)" :key="id" :title="id">
                    <input type="checkbox" v-model="depends[selectedMember]" :value="id"/><span>{{aliases[id] || catalog.get(id)?.title || id}}</span>
                  </label>
                  <small v-if="members.length===1">添加其他成员后可设置依赖。</small>
                </div>
                <small>不勾选则直接启动。依赖须显示「运行中」。</small>
              </template>
              <small v-else>从左侧选择服务，可切换多个项目。</small>
            </section>
          </div>
          <p v-if="memberIssue" class="error">{{memberIssue}}</p>
          <p v-else-if="duplicateName" class="error">此项目已有同名组合，请换一个名称。</p>
          <p v-else-if="problem" class="error">{{ problem }}</p>
          <small v-else>{{ members.length ? '保存不会启动或停止任何服务。' : '请至少选择一个服务。' }}</small>
          <div class="bar actions">
            <button type="button" class="delete-group" v-if="editing" @click="askDeleteGroup"><Icon n="Trash2" />删除组合</button>
            <button type="button" v-if="editing?.key && editing.original!==editing.group" @click="restoreGroup(editing.key)">恢复原配置</button>
            <button type="button" class="end" @click="dialog()">取消</button>
            <button class="primary" :disabled="!groupName.trim() || !members.length || duplicateName || !!memberIssue">保存组合</button>
          </div>
        </form>
        <template v-else-if="modal==='deleteGroup' && editing">
          <div class="remove-target"><b>{{ editing.group.name }}</b><small>{{ project?.name }} · {{ editing.group.members.length }} 个服务</small></div>
          <p>只删除 DevPilot 中的组合。服务、进程、日志和项目文件都将保留。</p>
          <small v-if="editing.key">此组合来自 VS Code，之后可在「已移除」中恢复。</small>
          <div class="bar actions">
            <button ref="cancelRemove" class="end" @click="modal='group'">取消</button>
            <button class="primary confirm-remove" @click="deleteGroup">确认删除</button>
          </div>
        </template>
        <template v-else-if="modal==='restoreGroups'">
          <div v-for="g in removedGroups" class="bar restore-group" :key="g.key">
            <b>{{ g.original.name }}</b><button class="end" @click="restoreGroup(g.key)"><Icon n="RotateCw" />恢复</button>
          </div>
          <p v-if="problem" class="error">{{ problem }}</p>
        </template>
      </div>
    </div>
    <div class="overlay dragged" v-if="drag">{{ modal === 'manual' ? '松开以填写工作目录' : '松开以扫描项目目录' }}</div>
    <div class="notice" v-if="notice" @click="notice = ''">{{ notice }}</div>
  </div>
</template>
