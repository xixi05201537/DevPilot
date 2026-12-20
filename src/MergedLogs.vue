<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted, nextTick,watch } from 'vue'
import LogDisplay from './LogDisplay.vue'
import LogMessage from './LogMessage'
import { display, logStyle, zoomWheel, escapePattern } from './logDisplay'
import { invoke } from '@tauri-apps/api/core'
import {diagnose,readLogSelection} from './logDiagnosis'
import { workbench } from './workbench'
import {studio,stored} from './studio'
import type { Source } from './groups'
const props = defineProps<{ sources:Source[]; title:string;standalone?:boolean;history?:boolean }>()
const emit = defineEmits<{close:[]}>()
type Line = { seq:number; time:string; kind:string; text:string; archive_key?:string }
const colors=['#7ddac3','#9ac4ff','#f7bf7a','#c7a2ff','#ffacb1','#a8dd90']
const names = new Map(props.sources.map((s,i)=>[s.id,{...s,color:colors[i%colors.length]}]))
const lines = ref<[string,Line][]>([])
const active = ref(''), keyword = ref(''), issue=ref('')
const paused=ref(false), errors=ref(false), follow=ref(true), wrap=ref(localStorage.getItem('logWrap')!=='off')
const output=ref<HTMLElement>()
const regex=ref(false), matchIndex=ref(-1)
const pattern=computed(()=>{
  if(!keyword.value)return null
  try{return new RegExp(regex.value?keyword.value:escapePattern(keyword.value),'gi')}catch{return null}
})
const historyMode=ref(!!props.history),day=ref(new Date(Date.now()-new Date().getTimezoneOffset()*60000).toISOString().slice(0,10)),archiveKey=ref(''),context=ref(3),archived=ref<[string,Line][]>([])
const muted=ref<string[]>([]),bookmarks=stored<[string,Line][]>('logPins',[]),pinned=ref(false),status=ref(''),reading=ref(false)
const sameLine=(id:string,l:Line)=>bookmarks.value.findIndex(([key,row])=>key===id && (l.archive_key ? row.archive_key===l.archive_key : !row.archive_key && row.time===l.time && row.seq===l.seq))
let queryId=0
watch([day, archiveKey, context],()=>{
 queryId++
 reading.value=false
 archived.value=[]
 status.value=''
})
async function togglePin([id,line]:[string,Line]){
 const n=sameLine(id,line)
 if(n>=0){bookmarks.value.splice(n,1);return}
 try{
  const text=await studio<string>('safe',{text:line.text})
  if(sameLine(id,line)<0)bookmarks.value=[[id,{...line,text}] as [string,Line],...bookmarks.value].slice(0,40)
 }catch(e){status.value=String(e)}
}
function analyze(){
 if(!output.value)return
 try{
  const {lines,source}=readLogSelection(output.value)
  const ids=new Set(lines.map(row=>row.id))
  if(ids.size!==1)throw Error('请选择同一个服务的日志，或先筛选日志来源')
  const id=lines[0].id
  if(!names.has(id))throw Error('找不到日志来源')
  status.value=''
  window.getSelection()?.removeAllRanges()
  diagnose(id,names.get(id)!.title,source,lines)
 }catch(e){status.value=String(e)}
}
function mute(){const id=active.value;if(!id)return;muted.value=muted.value.includes(id)?muted.value.filter(k=>k!==id):[...muted.value,id]}
async function readHistory(){
 const request=++queryId
 reading.value=true;status.value='';archived.value=[]
 try{
 const ids=[...names.keys()].map(id=>{const n=id.lastIndexOf('|');const root=id.slice(0,n),dir=id.slice(n+1);const p=JSON.parse(localStorage.projects||'[]').find((p:any)=>p.root===root);return [root,dir,p?.services.find((s:any)=>s.dir===dir)?.name||'']})
 const rows=await invoke<[string,Line][]>('history',{ids,day:day.value,keyword:archiveKey.value,context:Math.min(10,Math.max(0, Math.trunc(Number(context.value)||0)))})
 if(request!==queryId)return
 archived.value=rows
 await bottom()
 }catch(e){if(request===queryId)status.value=String(e)}finally{if(request===queryId)reading.value=false}}
async function exportRows(safe:boolean){try{const text=shown.value.map(([id,l])=>l.time+' '+names.get(id)?.title+' ['+l.kind+'] '+l.text).join('\n');if(safe){await navigator.clipboard.writeText(await studio('safe',{text}));status.value='已复制最近 80 行脱敏摘要'}else{const root=await invoke('choose_folder');if(root)status.value=await studio('export',{root,text})}}catch(e){status.value=String(e)}}
const shown=computed(()=>{
  const test=pattern.value
  return (pinned.value?bookmarks.value.filter(([id])=>names.has(id)):historyMode.value?archived.value:lines.value).slice(-workbench.visibleLines).filter(([id,l])=>{
    if(active.value&&id!==active.value||errors.value&&l.kind!=='err'&&!/\bERROR\b/i.test(l.text))return false
    if (!test) return !keyword.value
    test.lastIndex=0
    return test.test(l.text)||(!regex.value&&names.get(id)?.title.toLowerCase().includes(keyword.value.toLowerCase()))
  })
})
watch(display, bottom)
watch([keyword,regex,active,errors,pinned,historyMode,archived],()=>matchIndex.value=-1)
async function jump(step:number){
 const n=shown.value.length;if(!n)return
 follow.value=false;matchIndex.value=matchIndex.value<0?(step>0?0:n-1):(matchIndex.value+step+n)%n
 await nextTick();output.value?.querySelector('.found')?.scrollIntoView({block:'center'})
}
function selecting(){const s=window.getSelection();return !!s && !s.isCollapsed && output.value?.contains(s.anchorNode)}
let after=0, timer=0, alive=true
async function bottom() {
  await nextTick()
  if (follow.value && output.value && !selecting()) output.value.scrollTop=output.value.scrollHeight
}
let clearing=0
function clearView(){
 matchIndex.value=-1
 if(historyMode.value){queryId++;reading.value=false;archived.value=[]}
 else{clearing++;lines.value=[]}
}
async function poll() {
  const version=clearing
  try {
    if (paused.value || selecting() || (document.hidden && workbench.background)) return
    const fresh=await invoke<[string,Line][]>('merged_logs',{ids:[...names.keys()],after})
    issue.value=''
    if (!alive || paused.value || selecting() || !fresh.length) return
    if(version!==clearing){after=fresh.at(-1)![1].seq;return}
    const next=lines.value.slice()
    for(const pair of fresh) {
      const [id,line]=pair
      after=line.seq
      if(muted.value.includes(id))continue
      if(line.kind==='progress' && next.at(-1)?.[0]===id && next.at(-1)?.[1].kind==='progress') next.pop()
      next.push(pair)
      after=line.seq
    }
    lines.value=next.slice(-1200)
    if(!historyMode.value&&!pinned.value)await bottom()
  } catch(e) {issue.value=String(e)}
  finally { if(alive) timer=window.setTimeout(poll,workbench.interval) }
}
onMounted(()=>{poll();if(historyMode.value)readHistory()})
onUnmounted(()=>{alive=false;clearTimeout(timer)})
</script>
<template>
  <div class="overlay merged-layer" :class="{standalone}" @click.self="emit('close')">
    <section class="console merged" role="dialog" aria-label="聚合日志">
      <div class="bar">
        <Icon n="Terminal"/><b>{{sources.length===1?'日志搜索':'聚合日志'}}</b><span :title="title">{{title}}</span>
        <button :class="{on:historyMode}" @click="pinned=false;historyMode=!historyMode;if(historyMode)readHistory()">{{historyMode?'回到实时':'历史日志'}}</button>
        <button :class="{on:pinned}" @click="pinned=!pinned">书签</button>
        <button v-if="active&&!historyMode" @click="mute">{{muted.includes(active)?'恢复此源':'暂停此源'}}</button>
        <button v-if="!standalone" class="ai-trigger" aria-label="AI 诊断" title="诊断选区或当前单一来源的筛选结果" @mousedown.prevent @click="analyze"><Icon n="Sparkles"/>AI 诊断</button>
        <button @click="exportRows(true)">安全复制</button><button @click="exportRows(false)" title="导出当前筛选结果，包含原始数据">导出</button>
        <button v-if="!standalone" class="end" title="关闭聚合日志" @click="emit('close')"><Icon n="X"/></button>
      </div>
      <div v-if="historyMode&&!pinned" class="bar disk-query"><input type="date" v-model="day"/><input v-model="archiveKey" placeholder="磁盘关键词 · 留空查全天" @keydown.enter="readHistory"/>上下文<input type="number" min="0" max="10" v-model.number="context" style="width:64px"/><button @click="readHistory" :disabled="reading">{{reading?'搜索中…':'搜索历史'}}</button></div>
      <div v-if="status" class="bar" @click="status=''">{{status}}</div>
      <div class="bar merged-tools">
        <select v-model="active" aria-label="日志来源" @change="bottom"><option value="">全部服务 ({{sources.length}})</option><option v-for="s in sources" :key="s.id" :value="s.id">{{s.title}}</option></select>
        <label class="search"><Icon n="Search"/><input v-model="keyword" placeholder="搜索服务或日志" @keydown.enter="jump($event.shiftKey?-1:1)" @input="bottom"/></label>
        <button title="正则表达式" :class="{on:regex}" @click="regex=!regex">.*</button><small>{{keyword&&!pattern?'正则无效':(matchIndex+1)+' / '+shown.length}}</small>
        <button title="上一条" @click="jump(-1)"><Icon n="ChevronUp"/></button><button title="下一条" @click="jump(1)"><Icon n="ChevronDown"/></button>
        <button class="end" :class="{on:errors}" @click="errors=!errors;bottom()">仅错误</button>
        <LogDisplay/>
        <button :class="{on:wrap}" @click="wrap=!wrap;bottom()" title="自动换行"><Icon n="WrapText"/></button>
        <button :class="{on:paused}" @click="paused=!paused" title="暂停或继续"><Icon :n="paused?'Play':'Pause'"/>{{paused?'继续':'暂停'}}</button>
        <button :class="{on:follow}" @click="follow=true;bottom()" title="跟随末尾"><Icon n="ArrowDownToLine"/></button>
        <button v-if="!pinned" title="清空视图" @click="clearView"><Icon n="Trash2"/></button>
      </div>
      <div class="output" ref="output" :style="logStyle" :class="{nowrap:!wrap}" @wheel="e=>{if(!zoomWheel(e)&&e.deltaY<0)follow=false}">
        <p v-if="issue || !shown.length">{{issue || (reading&&historyMode&&!pinned?'正在读取历史日志…':paused?'已暂停显示':historyMode||pinned||lines.length?'没有匹配的日志':'等待服务输出…')}}</p>
        <div class="line" :data-service="id" v-for="([id,l],idx) in shown" :key="id+'|'+(l.archive_key||l.seq)+'|'+l.time" :class="[l.kind,{found:idx===matchIndex}]">
          <time class="pin-time" :title="l.time+' · 点击添加或删除书签'" @click="togglePin([id,l])">{{sameLine(id,l)>=0?'★':'☆'}}{{display.time?' '+l.time:''}}</time><strong v-if="sources.length>1" :title="names.get(id)?.title+' · '+id" :style="{color:names.get(id)?.color}">{{names.get(id)?.title}}</strong>
          <b v-if="display.channel">{{l.kind==='system'?'SYS':l.kind==='progress'?'进度':l.kind.toUpperCase()}}</b>
          <LogMessage :text="l.text" :wrap="wrap" :pattern="pattern || undefined"/>
        </div>
      </div>
    </section>
  </div>
</template>
<style>
.pin-time{cursor:pointer;white-space:nowrap}.disk-query input{background:#172439;color:#fff}.merged>.bar:first-child>span{max-width:25%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.merged>.bar button{white-space:nowrap}
.merged { width:96vw; height:92vh; box-shadow:0 18px 64px #00102855; }
.merged .merged-tools { border-top:1px solid #35465b; padding-bottom:5px; gap:8px; }
.merged .merged-tools select { max-width:29%; background:#142033; color:#dfe9f5; border:1px solid #40536b; padding:6px; font-size:13px; }
.merged .line strong { font-weight:500; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.merged .line b { margin:0; }
.merged .found {background:#294962;}
.merged .line mark {color:#102036;background:#ffdc87;border-radius:2px;}
.standalone .merged {width:100vw;height:100vh;border-radius:0;}
.merged .bar small {white-space:nowrap;color:#adc3d8;}
@media(max-width:980px){.merged .merged-tools {gap:3px;padding-inline:8px}.merged .merged-tools button{padding:0 5px}.merged .merged-tools select{max-width:20%}}
</style>
