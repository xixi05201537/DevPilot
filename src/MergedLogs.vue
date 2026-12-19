<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted, nextTick,watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { workbench } from './workbench'
import type { Source } from './groups'
const props = defineProps<{ sources:Source[]; title:string;standalone?:boolean }>()
const emit = defineEmits<{close:[]}>()
type Line = { seq:number; time:string; kind:string; text:string }
const colors=['#7ddac3','#9ac4ff','#f7bf7a','#c7a2ff','#ffacb1','#a8dd90']
const names = new Map(props.sources.map((s,i)=>[s.id,{...s,color:colors[i%colors.length]}]))
const lines = ref<[string,Line][]>([])
const active = ref(''), keyword = ref(''), issue=ref('')
const paused=ref(false), errors=ref(false), follow=ref(true), wrap=ref(localStorage.getItem('logWrap')!=='off')
const output=ref<HTMLElement>()
const regex=ref(false), matchIndex=ref(-1)
const pattern=computed(()=>{
  if(!keyword.value)return null
  try{return new RegExp(regex.value?keyword.value:keyword.value.replace(/[.*+?^${}()|[\]\\]/g,'\\$&'),'gi')}catch{return null}
})
const shown=computed(()=>{
  const test=pattern.value
  return lines.value.slice(-workbench.visibleLines).filter(([id,l])=>{
    if(active.value&&id!==active.value||errors.value&&l.kind!=='err'&&!/\bERROR\b/i.test(l.text))return false
    if (!test) return !keyword.value
    test.lastIndex=0
    return test.test(l.text)||(!regex.value&&names.get(id)?.title.toLowerCase().includes(keyword.value.toLowerCase()))
  })
})
function chunks(text:string){
 const test=pattern.value
 if(!test)return [text]
 test.lastIndex=0
 const result:string[]=[];let offset=0
 for(const m of text.matchAll(test)){
  if(!m[0])continue
  result.push(text.slice(offset,m.index),m[0]);offset=m.index!+m[0].length
  if(result.length>=300)break
 }
 result.push(text.slice(offset));return result
}
watch([keyword,regex,active,errors],()=>matchIndex.value=-1)
async function jump(step:number){
 const n=shown.value.length;if(!n)return
 follow.value=false;matchIndex.value=matchIndex.value<0?(step>0?0:n-1):(matchIndex.value+step+n)%n
 await nextTick();output.value?.querySelector('.found')?.scrollIntoView({block:'center'})
}
let after=0, timer=0, alive=true
async function bottom() {
  await nextTick()
  if (follow.value && output.value) output.value.scrollTop=output.value.scrollHeight
}
async function poll() {
  try {
    if (paused.value || (document.hidden && workbench.background)) return
    const fresh=await invoke<[string,Line][]>('merged_logs',{ids:[...names.keys()],after})
    issue.value=''
    if (!alive || paused.value || !fresh.length) return
    const next=lines.value.slice()
    for(const pair of fresh) {
      const [id,line]=pair
      if(line.kind==='progress' && next.at(-1)?.[0]===id && next.at(-1)?.[1].kind==='progress') next.pop()
      next.push(pair)
      after=line.seq
    }
    lines.value=next.slice(-1200)
    await bottom()
  } catch(e) {issue.value=String(e)}
  finally { if(alive) timer=window.setTimeout(poll,workbench.interval) }
}
onMounted(poll)
onUnmounted(()=>{alive=false;clearTimeout(timer)})
</script>
<template>
  <div class="overlay merged-layer" :class="{standalone}" @click.self="emit('close')">
    <section class="console merged" role="dialog" aria-label="聚合日志">
      <div class="bar">
        <Icon n="Terminal"/><b>{{sources.length===1?'日志搜索':'聚合日志'}}</b><span :title="title">{{title}}</span>
        <button v-if="!standalone" class="end" title="关闭聚合日志" @click="emit('close')"><Icon n="X"/></button>
      </div>
      <div class="bar merged-tools">
        <select v-model="active" aria-label="日志来源" @change="bottom"><option value="">全部服务 ({{sources.length}})</option><option v-for="s in sources" :key="s.id" :value="s.id">{{s.title}}</option></select>
        <label class="search"><Icon n="Search"/><input v-model="keyword" placeholder="搜索服务或日志" @keydown.enter="jump($event.shiftKey?-1:1)" @input="bottom"/></label>
        <button title="正则表达式" :class="{on:regex}" @click="regex=!regex">.*</button><small>{{keyword&&!pattern?'正则无效':(matchIndex+1)+' / '+shown.length}}</small>
        <button title="上一条" @click="jump(-1)"><Icon n="ChevronUp"/></button><button title="下一条" @click="jump(1)"><Icon n="ChevronDown"/></button>
        <button class="end" :class="{on:errors}" @click="errors=!errors;bottom()">仅错误</button>
        <button :class="{on:wrap}" @click="wrap=!wrap;bottom()" title="自动换行"><Icon n="WrapText"/></button>
        <button :class="{on:paused}" @click="paused=!paused" title="暂停或继续"><Icon :n="paused?'Play':'Pause'"/>{{paused?'继续':'暂停'}}</button>
        <button :class="{on:follow}" @click="follow=true;bottom()" title="跟随末尾"><Icon n="ArrowDownToLine"/></button>
        <button title="清空视图" @click="lines=[]"><Icon n="Trash2"/></button>
      </div>
      <div class="output" ref="output" :class="{nowrap:!wrap}" @wheel="e=>{if(e.deltaY<0)follow=false}">
        <p v-if="issue || !shown.length">{{issue || (paused?'已暂停显示':lines.length?'没有匹配的日志':'等待服务输出…')}}</p>
        <div class="line" v-for="([id,l],idx) in shown" :key="l.seq" :class="[l.kind,{found:idx===matchIndex}]">
          <time>{{l.time}}</time><strong :title="names.get(id)?.title+' · '+id" :style="{color:names.get(id)?.color}">{{names.get(id)?.title}}</strong>
          <b>{{l.kind==='system'?'SYS':l.kind==='progress'?'进度':l.kind.toUpperCase()}}</b><span><template v-for="(part,i) in chunks(l.text)" :key="i"><mark v-if="i%2">{{part}}</mark><template v-else>{{part}}</template></template></span>
        </div>
      </div>
    </section>
  </div>
</template>
<style>
.merged { width:96vw; height:92vh; box-shadow:0 18px 64px #00102855; }
.merged .merged-tools { border-top:1px solid #35465b; padding-bottom:5px; gap:8px; }
.merged .merged-tools select { max-width:29%; background:#142033; color:#dfe9f5; border:1px solid #40536b; padding:6px; font-size:13px; }
.merged .line { grid-template-columns:102px minmax(130px,18vw) 45px minmax(0,1fr); gap:10px; }
.merged .output.nowrap .line {grid-template-columns:102px 18vw 45px max-content;}
.merged .line strong { font-weight:500; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.merged .line b { margin:0; }
.merged .found {background:#294962;}
.merged .line mark {color:#102036;background:#ffdc87;border-radius:2px;}
.standalone .merged {width:100vw;height:100vh;border-radius:0;}
.merged .bar small {white-space:nowrap;color:#adc3d8;}
@media(max-width:980px){.merged .merged-tools {gap:3px;padding-inline:8px}.merged .merged-tools button{padding:0 5px}.merged .merged-tools select{max-width:20%}}
</style>
