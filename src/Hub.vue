<script setup lang="ts">
import {computed,ref,watch} from 'vue'
import {utility,type BasicProject,type Stats} from './runtime'
import {formatCpu,labels} from './status'
const props=defineProps<{states:Record<string,Stats>;projects:BasicProject[];tab:string;stars:string[];recent:string[];trend:number[][]}>()
const emit=defineEmits<{close:[];tabChange:[id:string];open:[id:string];star:[id:string]}>()
const tabs={overview:'资源总览',favorites:'收藏与最近',ports:'端口中心'}
const tab=ref(props.tab),busy=ref(false),error=ref(''),message=ref(''),query=ref('')
const entries=computed(()=>props.projects.flatMap(p=>p.services.map(s=>{const id=p.root+'|'+s.dir;return {id,p,s,state:props.states[id]}})))
const live=computed(()=>entries.value.filter(e=>e.state?.pid))
const sum=(key:'cpu'|'memory')=>live.value.reduce((n,e)=>n+(e.state[key]||0),0)
const rows=ref<any[]>([]),confirm=ref<any>()
function owner(r:any){const managed=entries.value.find(e=>e.state?.pid===r.pid);if(managed)return '托管 · '+managed.p.name+' / '+managed.s.name;const port=Number(r.address.split(':').at(-1));const names=entries.value.filter(e=>e.s.port===port).map(e=>e.s.name);return names.length?'外部进程或子进程 · 配置占用风险 '+names.join('、'):'外部进程'}
const items=computed(()=>rows.value.filter(row=>JSON.stringify(row).toLowerCase().includes(query.value.toLowerCase())))
const favoriteLists=computed(()=>[props.stars,props.recent].map(ids=>ids.flatMap(id=>entries.value.filter(e=>e.id===id))))
async function perform(fn:()=>Promise<void>){if(busy.value)return;busy.value=true;error.value=message.value='';try{await fn()}catch(e){error.value=String(e)}finally{busy.value=false}}
async function refresh(){
 const page=tab.value
 if(page!=='ports')return
 await perform(async()=>{
  const result=await utility<any[]>(page);if(tab.value===page)rows.value=result
 })
}
watch(tab,()=>{rows.value=[];confirm.value=undefined;error.value=message.value=query.value='';refresh()},{immediate:true})
async function execute(){
 const c=confirm.value;confirm.value=undefined
 await perform(async()=>{await utility(c.type,c.args)})
 if(!error.value)await refresh()
}
const points=(index:number)=>{const values=props.trend.map(t=>t[index]);const max=Math.max(1,...values);return values.map((v,i)=>[500-(values.length-i-1)*8,76-v/max*68].join(',')).join(' ')}
</script>
<template>
<main class="hub" @keydown.esc="confirm=undefined">
  <header><Icon n="Activity"/><b>资源中心</b>
   <button class="end" title="返回工作台" @click="emit('close')"><Icon n="ArrowLeft"/>工作台</button>
  </header>
  <div class="hub-grid">
   <nav><button v-for="(name,id) in tabs" :key="id" :aria-pressed="tab===id" @click="tab=id;$emit('tabChange',id)">{{name}}</button></nav>
   <section class="hub-body">
    <div class="bar"><h3>{{tabs[tab as keyof typeof tabs]}}</h3><button class="end" v-if="tab==='ports'" @click="refresh" :disabled="busy"><Icon n="RefreshCw"/>{{busy?'读取中':'刷新'}}</button></div>
    <p class="error" v-if="error">{{error}}</p><small v-if="message" class="summary">{{message}}</small>
    <div v-if="confirm" class="confirmation"><b>{{confirm.title}}</b><p>{{confirm.detail}}</p><div class="bar"><button class="end" @click="confirm=undefined">取消</button><button class="primary confirm-remove" @click="execute">确认操作</button></div></div>
    <template v-else-if="tab==='overview'">
      <div class="stats-row"><div><small>托管进程</small><strong>{{live.length}}</strong></div><div><small>CPU 合计</small><strong>{{formatCpu(sum('cpu'))}}</strong></div><div><small>内存合计</small><strong>{{sum('memory')}} MB</strong></div></div>
      <div class="history-panel"><small>最近 60 次采样　<span class="cpu-color">● CPU</span>　<span class="ram-color">● 内存</span>　分别按峰值缩放</small><svg viewBox="0 0 500 80" preserveAspectRatio="none"><polyline v-for="n in [0,1]" :key="n" :points="points(n)" fill="none" stroke-width="2" :stroke="n?'#829bf4':'#16b392'"/></svg></div>
      <button v-for="e in live" :key="e.id" class="hub-line" @click="emit('open',e.id)"><i class="dot" :class="e.state.phase"/><b>{{e.p.name}} / {{e.s.name}}</b><small class="end">{{e.state.health}}　{{formatCpu(e.state.cpu)}}　{{e.state.memory??'—'}} MB</small></button>
      <small v-if="!live.length">启动服务后可查看进程用量和趋势。</small>
    </template>
    <template v-else-if="tab==='favorites'">
     <div v-for="(list,i) in favoriteLists" :key="i"><h4>{{i?'最近使用':'置顶收藏'}}</h4>
      <small v-if="!list.length">{{i?'使用服务后会显示在这里。':'点击工作台上的星标添加收藏。'}}</small>
      <div class="hub-line bar" v-for="e in list" :key="e.id"><button :title="stars.includes(e.id)?'取消收藏':'收藏置顶'" @click="emit('star',e.id)">{{stars.includes(e.id)?'★':'☆'}}</button><button @click="emit('open',e.id)">{{e.p.name}} / {{e.s.name}}</button><small class="end">{{labels[e.state?.phase||'stopped']}}</small></div>
     </div>
    </template>
    <template v-else-if="tab==='ports'">
      <input v-model="query" placeholder="筛选本机监听端口、PID 或进程名"/>
      <small v-if="!items.length&&!busy&&!error">暂无匹配项</small>
      <template v-if="tab==='ports'"><div v-for="r in items" :key="r.address+'|'+r.pid" class="bar hub-line"><div><b>{{r.address}}</b><small>{{r.name}} · PID {{r.pid}} · {{owner(r)}}</small></div><button class="end" :disabled="r.pid<=4" @click="confirm={type:'terminate',args:r,title:'结束 '+r.name+'（PID '+r.pid+'）？',detail:r.address+' · 可能丢失未保存的数据。'}">结束进程</button></div></template>
    </template>
   </section>
  </div>
</main>
</template>
<style>
.hub header select {max-width:48%;padding:7px 12px}
.hub-grid {display:flex;flex-direction:column;min-height:0;flex:1}
.hub nav {display:flex;flex-wrap:wrap;border-bottom:1px solid var(--line);padding:10px clamp(12px,2vw,28px);gap:4px}
.hub nav button {height:35px;padding:0 clamp(8px,1.05vw,16px);font-size:14px;color:var(--mut)}
.hub nav [aria-pressed=true] {background:var(--tint);color:var(--accent-text);font-weight:600}
.hub-body {overflow:auto;flex:1;padding:20px clamp(18px,2.4vw,36px) 30px;scrollbar-gutter:stable}
.hub-body>* {max-width:1080px}
.hub label {display:block;min-width:0;flex:1;font-size:14px}
.hub input,.hub textarea {color:var(--ink);width:100%;margin-top:7px}
.hub form {max-width:780px}
.hub-body .ai-form {max-width:850px}
.hub .history-panel svg {height:clamp(120px,20vh,210px);width:100%}
.hub h3,.hub h4 {margin:8px 0;}
.hub-body>*,.hub form>*,.hub-body .confirmation>* {margin:0 0 15px;}
.hub-body small {display:block;line-height:1.65;overflow-wrap:anywhere;}
.hub-body .hub-line {border-bottom:1px solid var(--line);padding:10px 4px;margin:0;width:100%;text-align:left;justify-content:flex-start;overflow-wrap:anywhere;}
.hub-body button:not(.primary) {color:var(--accent-text);}
.hub-body button.hub-line {color:var(--ink);}
.hub .check-option {display:flex;gap:9px;align-items:center;}
.hub .check-option input {width:17px;height:17px;margin:0;}
.hub .tool-home b {min-width:62px;}
.hub .tool-home input,.hub-body>.bar input {margin:0;}
.hub-body pre {white-space:pre-wrap;overflow-wrap:anywhere;line-height:1.75;}
.stats-row {display:grid;grid-template-columns:repeat(3,1fr);gap:12px;}
.stats-row div,.history-panel,.confirmation {padding:15px;background:var(--soft);border-radius:10px;}
.stats-row strong {display:block;margin-top:7px;font-size:22px;}
.history-panel svg {width:100%;margin-top:8px;}
.cpu-color {color:#0f9f83}.ram-color {color:#6988ed}
</style>
