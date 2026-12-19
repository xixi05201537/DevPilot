<script setup lang="ts">
import {computed,ref,watch} from 'vue'
import JvmMetrics from './JvmMetrics.vue'
import Diagnostics from './Diagnostics.vue'
import {invoke} from '@tauri-apps/api/core'
import {defaults,policy,utility,type BasicProject,type BasicService,type Stats} from './runtime'
import {labels} from './status'
const props=defineProps<{project?:BasicProject;service?:BasicService;states:Record<string,Stats>;projects:BasicProject[];hasLogs:boolean;tab:string;stars:string[];recent:string[];trend:number[][];report:string}>()
const emit=defineEmits<{close:[];tabChange:[id:string];select:[id:string];save:[];open:[id:string];star:[id:string];analyze:[]}>()
const tabs={overview:'资源总览',favorites:'收藏与最近',runtime:'运行环境',policy:'服务策略',ports:'端口中心',jvm:'JVM 监控',ai:'故障诊断'}
const tab=ref(props.tab),busy=ref(false),error=ref(''),message=ref(''),query=ref('')
const entries=computed(()=>props.projects.flatMap(p=>p.services.map(s=>{const id=p.root+'|'+s.dir;return {id,p,s,state:props.states[id]}})))
const selected=computed(()=>entries.value.find(e=>e.p===props.project&&e.s===props.service))
const java=computed(()=>!props.service?.manual && props.service?.dir!=='@web')
const live=computed(()=>entries.value.filter(e=>e.state?.pid))
const sum=(key:'cpu'|'memory')=>live.value.reduce((n,e)=>n+(e.state[key]||0),0)
const clone=<T,>(o:T):T=>JSON.parse(JSON.stringify(o))
const settings=ref(clone(props.project?.profileConfig||defaults())),jdk=ref(props.project?.jdk||''),rule=ref(clone(props.service?.policy||policy(props.service?.port)))
const rows=ref<any[]>([]),confirm=ref<any>()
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
async function choose(key:string){await perform(async()=>{const dir=await invoke<string|null>('choose_folder');if(!dir)return;if(key==='jdk')jdk.value=dir;else settings.value[key as 'node'|'maven']=dir})}
function save(){
 error.value=''
 if(tab.value==='runtime' && props.project){
  for(const text of Object.values(settings.value.env))if(text.split(/\r?\n/).some(l=>l.trim()&&!/^[a-zA-Z_][a-zA-Z_0-9]*=/.test(l))){error.value='每行填写一个 NAME=value';return}
  props.project.profileConfig=clone(settings.value);props.project.jdk=jdk.value.trim()
 }else if(tab.value==='policy' && props.service){props.service.policy=clone(rule.value)}
 emit('save');message.value='已保存，下次启动生效。'
}
async function execute(){
 const c=confirm.value;confirm.value=undefined
 await perform(async()=>{await utility(c.type,c.args)})
 if(!error.value)await refresh()
}
const points=(index:number)=>{const values=props.trend.map(t=>t[index]);const max=Math.max(1,...values);return values.map((v,i)=>[500-(values.length-i-1)*8,76-v/max*68].join(',')).join(' ')}
</script>
<template>
<main class="hub" @keydown.esc="confirm=undefined">
  <header><Icon n="Activity"/><b>开发工具</b>
   <select v-if="entries.length" class="end" aria-label="工具目标服务" :value="selected?.id" @change="emit('select',($event.target as HTMLSelectElement).value)">
    <optgroup v-for="p in projects" :key="p.root" :label="p.name"><option v-for="s in p.services" :key="s.dir" :value="p.root+'|'+s.dir">{{p.name}} / {{s.name}}</option></optgroup>
   </select>
   <button title="返回工作台" @click="emit('close')"><Icon n="ArrowLeft"/>工作台</button>
  </header>
  <div class="hub-grid">
   <nav><button v-for="(name,id) in tabs" :key="id" :aria-pressed="tab===id" :disabled="busy" @click="tab=id;$emit('tabChange',id)">{{name}}</button></nav>
   <section class="hub-body">
    <div class="bar"><h3>{{tabs[tab as keyof typeof tabs]}}</h3><button class="end" v-if="tab==='ports'" @click="refresh" :disabled="busy"><Icon n="RefreshCw"/>{{busy?'读取中':'刷新'}}</button></div>
    <p class="error" v-if="error">{{error}}</p><small v-if="message" class="summary">{{message}}</small>
    <div v-if="confirm" class="confirmation"><b>{{confirm.title}}</b><p>{{confirm.detail}}</p><div class="bar"><button class="end" @click="confirm=undefined">取消</button><button class="primary confirm-remove" @click="execute">确认操作</button></div></div>
    <template v-else-if="tab==='overview'">
      <div class="stats-row"><div><small>托管进程</small><strong>{{live.length}}</strong></div><div><small>CPU 合计</small><strong>{{sum('cpu').toFixed(1)}}%</strong></div><div><small>内存合计</small><strong>{{sum('memory')}} MB</strong></div></div>
      <div class="history-panel"><small>最近 60 次采样　<span class="cpu-color">● CPU</span>　<span class="ram-color">● 内存</span>　分别按峰值缩放</small><svg viewBox="0 0 500 80" preserveAspectRatio="none"><polyline v-for="n in [0,1]" :key="n" :points="points(n)" fill="none" stroke-width="2" :stroke="n?'#829bf4':'#16b392'"/></svg></div>
      <button v-for="e in live" :key="e.id" class="hub-line" @click="emit('open',e.id)"><i class="dot" :class="e.state.phase"/><b>{{e.p.name}} / {{e.s.name}}</b><small class="end">{{e.state.health}}　{{e.state.cpu??'—'}} %　{{e.state.memory??'—'}} MB</small></button>
      <small v-if="!live.length">启动服务后可查看进程用量和趋势。</small>
    </template>
    <template v-else-if="tab==='favorites'">
     <div v-for="(list,i) in favoriteLists" :key="i"><h4>{{i?'最近使用':'置顶收藏'}}</h4>
      <small v-if="!list.length">{{i?'使用服务后会显示在这里。':'点击工作台上的星标添加收藏。'}}</small>
      <div class="hub-line bar" v-for="e in list" :key="e.id"><button :title="stars.includes(e.id)?'取消收藏':'收藏置顶'" @click="emit('star',e.id)">{{stars.includes(e.id)?'★':'☆'}}</button><button @click="emit('open',e.id)">{{e.p.name}} / {{e.s.name}}</button><small class="end">{{labels[e.state?.phase||'stopped']}}</small></div>
     </div>
    </template>
    <form v-else-if="tab==='runtime' && project" @submit.prevent="save">
      <div class="bar"><b>当前环境</b><select class="end" v-model="settings.mode" aria-label="项目环境"><option value="">继承服务配置</option><option v-for="key in ['local','dev','test']" :key="key">{{key}}</option></select></div>
      <label v-if="settings.mode">环境变量 · 每行 NAME=value<textarea v-model="settings.env[settings.mode]" rows="3" placeholder="APP_MODE=local"/></label>
      <small>同时覆盖 Java 的 Spring Profile。变量以明文保存在本机，请勿填写密钥。</small>
      <div v-for="key in (['jdk','node','maven'] as const)" class="bar tool-home" :key="key"><b>{{key==='jdk'?'JDK':key==='node'?'Node.js':'Maven'}}</b><input v-if="key==='jdk'" v-model="jdk" placeholder="安装根目录，留空自动查找"/><input v-else v-model="settings[key]" placeholder="安装根目录，留空自动查找"/><button type="button" @click="choose(key)"><Icon n="Folder"/>选择</button></div>
      <label class="check-option"><input type="checkbox" v-model="settings.smart"/>智能编译 Java 项目</label>
      <button class="end primary">保存项目环境</button>
    </form>
    <form v-else-if="tab==='policy' && service" @submit.prevent="save">
      <div class="bar"><b>健康检查</b><select class="end" v-model="rule.health"><option value="">关闭 · 依据日志判断</option><option value="tcp">TCP</option><option value="http">HTTP</option><option value="actuator">Spring Actuator</option></select></div>
      <div v-if="rule.health" class="bar"><label>本机端口<input type="number" min="1" max="65535" required v-model.number="rule.port"/></label><label v-if="rule.health==='http'">请求路径<input required pattern="/.*" v-model="rule.path"/></label></div>
      <small>启用后每 5 秒检查一次本机端口，检查通过后才会放行组合依赖。</small>
      <div class="bar"><label>异常重启次数 · 0 关闭<input type="number" min="0" max="10" required v-model.number="rule.retries"/></label><label>重启间隔（秒）<input type="number" min="1" max="300" required v-model.number="rule.delay"/></label></div>
      <label class="check-option"><input type="checkbox" v-model="rule.notify"/>服务异常退出时发送桌面通知</label>
      <label v-if="java">Java 调试端口 · 0 关闭<input required type="number" min="0" max="65535" v-model.number="rule.debug"/></label>
      <small v-if="java">仅监听 127.0.0.1。启动后可在 VS Code 中使用 Java Attach 连接。</small>
      <button class="end primary">保存服务策略</button>
    </form>
    <template v-else-if="tab==='ports'">
      <input v-model="query" placeholder="筛选本机监听端口、PID 或进程名"/>
      <small v-if="!items.length&&!busy&&!error">暂无匹配项</small>
      <template v-if="tab==='ports'"><div v-for="r in items" :key="r.address+'|'+r.pid" class="bar hub-line"><div><b>{{r.address}}</b><small>{{r.name}} · PID {{r.pid}}</small></div><button class="end" :disabled="r.pid<=4" @click="confirm={type:'terminate',args:r,title:'结束 '+r.name+'（PID '+r.pid+'）？',detail:r.address+' · 可能丢失未保存的数据。'}">结束进程</button></div></template>
    </template>
    <JvmMetrics v-else-if="tab==='jvm'" :pid="java && selected?.state?.phase!=='building' ? selected?.state?.pid : null" :jdk="project?.jdk"/>
    <Diagnostics v-else-if="tab==='ai'" :hint="selected?.state?.hint" :report="report" :has-logs="hasLogs" @analyze="emit('analyze')"/>
    <small v-else>请先在工作台选择服务。</small>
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
