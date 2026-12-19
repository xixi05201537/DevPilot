<script setup lang="ts">
import {computed,ref,watch,onUnmounted} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {defaults,policy,utility,type BasicProject,type BasicService,type Stats} from './runtime'
import {labels} from './status'
import {workbench} from './workbench'
import {theme,palette} from './theme'
const props=defineProps<{project?:BasicProject;service?:BasicService;states:Record<string,Stats>;projects:BasicProject[];lines:string;tab:string;stars:string[];recent:string[];trend:number[][];report:string}>()
const emit=defineEmits<{close:[];save:[];open:[id:string];star:[id:string];restore:[data:any];analyze:[]}>()
const tabs={overview:'资源总览',favorites:'收藏与最近',runtime:'运行环境',policy:'服务策略',ports:'端口中心',containers:'Docker',jvm:'JVM 监控',ai:'故障诊断',backup:'配置迁移'}
const tab=ref(props.tab),busy=ref(false),error=ref(''),message=ref(''),query=ref('')
const entries=computed(()=>props.projects.flatMap(p=>p.services.map(s=>{const id=p.root+'|'+s.dir;return {id,p,s,state:props.states[id]}})))
const selected=computed(()=>entries.value.find(e=>e.p===props.project&&e.s===props.service))
const java=computed(()=>!props.service?.manual && props.service?.dir!=='@web')
const live=computed(()=>entries.value.filter(e=>e.state?.pid))
const sum=(key:'cpu'|'memory')=>live.value.reduce((n,e)=>n+(e.state[key]||0),0)
const clone=<T,>(o:T):T=>JSON.parse(JSON.stringify(o))
const settings=ref(clone(props.project?.profileConfig||defaults())),jdk=ref(props.project?.jdk||''),rule=ref(clone(props.service?.policy||policy(props.service?.port)))
const metrics=ref<Record<string,number>>({}),rows=ref<any[]>([]),confirm=ref<any>(),preview=ref<any>()
const directory=ref(localStorage.getItem('syncPath')||'')
const model=ref(localStorage.getItem('localModel')||'qwen2.5:7b'),automatic=ref(localStorage.autoAI==='true')
const items=computed(()=>rows.value.filter(row=>JSON.stringify(row).toLowerCase().includes(query.value.toLowerCase())))
const favoriteLists=computed(()=>[props.stars,props.recent].map(ids=>ids.flatMap(id=>entries.value.filter(e=>e.id===id))))
async function perform(fn:()=>Promise<void>){if(busy.value)return;busy.value=true;error.value=message.value='';try{await fn()}catch(e){error.value=String(e)}finally{busy.value=false}}
async function refresh(){
 const page=tab.value
 if(!['ports','containers','jvm'].includes(page))return
 await perform(async()=>{
  if(page==='jvm'){
   if(!java.value||!selected.value?.state?.pid||selected.value.state.phase==='building'){metrics.value={};throw Error('请先运行 Java 服务。')}
   metrics.value=await utility('jvm',{pid:selected.value.state.pid,root:props.project?.jdk});return
  }
  const result=await utility<any[]>(page);if(tab.value===page)rows.value=result
 })
}
watch(tab,()=>{rows.value=[];confirm.value=undefined;error.value=message.value=query.value='';refresh()},{immediate:true})
const interval=window.setInterval(()=>{if(tab.value==='jvm'&&!document.hidden)refresh()},5000)
onUnmounted(()=>clearInterval(interval))
async function choose(key:string){await perform(async()=>{const dir=await invoke<string|null>('choose_folder');if(!dir)return;if(key==='jdk')jdk.value=dir;else if(key==='sync'){directory.value=dir;localStorage.syncPath=dir}else settings.value[key as 'node'|'maven']=dir})}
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
 if(c.type==='import'){emit('restore',preview.value);return}
 await perform(async()=>{await utility(c.type,c.args)})
 if(!error.value)await refresh()
}
const points=(index:number)=>{const values=props.trend.map(t=>t[index]);const max=Math.max(1,...values);return values.map((v,i)=>[500-(values.length-i-1)*8,76-v/max*68].join(',')).join(' ')}
function transfer(portable:boolean,write:boolean){
 perform(async()=>{
  if(!directory.value)throw Error('请先选择本地或共享目录')
  const args={root:directory.value,portable}
  if(write){
   const portableStars=entries.value.filter(e=>props.stars.includes(e.id)).map(e=>[e.p.name,e.s.name])
   const projects=portable?undefined:clone(props.projects).map(p=>{if(p.profileConfig)p.profileConfig.env=defaults().env;for(const s of p.services)if(s.manual)s.manual.mcp=false;return p})
   const file=await utility('save',{...args,data:{format:'devpilot-1',portable,theme:theme.value,palette:theme.value==='custom'?palette.value:undefined,workbench,portableStars,projects}})
   message.value='已写入 '+file
  }else{
   const data=await utility<any>('load',args)
   if(data==null||data.format!=='devpilot-1'||data.portable!==portable||!Array.isArray(data.portableStars)||(portable?data.projects!==undefined:!Array.isArray(data.projects)))throw Error('配置文件格式错误')
   preview.value=data
   confirm.value={type:'import',title:portable?'应用共享的主题、工作台偏好与收藏？':'导入 '+data.projects.length+' 个项目？',detail:portable?'不改变启动命令和授权。':'仅添加未导入的目录。备份可能含可执行命令，请仅导入可信文件。'}
  }
 })
}
function saveAI(){localStorage.localModel=model.value.trim();localStorage.autoAI=String(automatic.value);message.value='已保存本机分析设置。'}
</script>
<template>
<div class="overlay" @click.self="emit('close')" @keydown.esc.stop="confirm?confirm=undefined:emit('close')">
 <div class="modal hub">
  <div class="bar"><h2>开发工具</h2><small>{{project?.name}}　{{service?.name}}</small><button class="end" title="关闭工具" @click="emit('close')"><Icon n="X"/></button></div>
  <div class="hub-grid">
   <nav><button v-for="(name,id) in tabs" :key="id" :aria-pressed="tab===id" :disabled="busy" @click="tab=id">{{name}}</button></nav>
   <section class="hub-body">
    <div class="bar"><h3>{{tabs[tab as keyof typeof tabs]}}</h3><button class="end" v-if="['ports','containers','jvm'].includes(tab)" @click="refresh" :disabled="busy"><Icon n="RefreshCw"/>{{busy?'读取中':'刷新'}}</button></div>
    <p class="error" v-if="error">{{error}}</p><small v-if="message" class="summary">{{message}}</small>
    <div v-if="confirm" class="confirmation"><b>{{confirm.title}}</b><p>{{confirm.detail}}</p><div class="bar"><button class="end" @click="confirm=undefined">取消</button><button class="primary confirm-remove" @click="execute">确认操作</button></div></div>
    <template v-else-if="tab==='overview'">
      <div class="stats-row"><div><small>托管进程</small><strong>{{live.length}}</strong></div><div><small>CPU 合计</small><strong>{{sum('cpu').toFixed(1)}}%</strong></div><div><small>内存合计</small><strong>{{sum('memory')}} MB</strong></div></div>
      <div class="history-panel"><small>最近 60 次采样　<span class="cpu-color">● CPU</span>　<span class="ram-color">● 内存</span>　分别按峰值缩放</small><svg viewBox="0 0 500 80"><polyline v-for="n in [0,1]" :key="n" :points="points(n)" fill="none" stroke-width="2" :stroke="n?'#829bf4':'#16b392'"/></svg></div>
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
    <template v-else-if="tab==='ports'||tab==='containers'">
      <input v-model="query" :placeholder="tab==='ports'?'筛选本机监听端口、PID 或进程名':'筛选容器、镜像或端口'"/>
      <small v-if="!items.length&&!busy&&!error">暂无匹配项</small>
      <template v-if="tab==='ports'"><div v-for="r in items" :key="r.address+'|'+r.pid" class="bar hub-line"><div><b>{{r.address}}</b><small>{{r.name}} · PID {{r.pid}}</small></div><button class="end" :disabled="r.pid<=4" @click="confirm={type:'terminate',args:r,title:'结束 '+r.name+'（PID '+r.pid+'）？',detail:r.address+' · 可能丢失未保存的数据。'}">结束进程</button></div></template>
      <template v-else><div v-for="r in items" :key="r.ID" class="bar hub-line"><div><b>{{r.Names}}</b><small>{{r.Image}} · {{r.Status}}</small><small>{{r.Ports}}</small></div><div class="bar end"><button v-for="action in (r.State==='running'?['stop','restart']:['start'])" :key="action" @click="confirm={type:'docker',title:'操作容器 '+r.Names+'？',detail:action+' · '+r.Image,args:{action,id:r.ID}}">{{action==='start'?'启动':action==='stop'?'停止':'重启'}}</button></div></div></template>
    </template>
    <template v-else-if="tab==='jvm'"><small>当前服务 · 每 5 秒使用 JDK 的 jstat 和 jcmd 采样</small><div class="stats-row" v-if="metrics.heap!=null"><div v-for="(name,key) in {heap:'堆内存 MB',threads:'线程数',young:'Young GC',full:'Full GC',seconds:'GC 总秒数'}" :key="key"><small>{{name}}</small><strong>{{metrics[key]}}</strong></div></div></template>
    <template v-else-if="tab==='ai'">
      <div class="summary">{{selected?.state?.hint || '当前没有识别到常见故障。可使用 MCP 的 analyze_logs 工具交给 AI 分析。'}}</div>
      <label>本机 Ollama 模型<input v-model="model"/></label>
      <label class="check-option"><input type="checkbox" v-model="automatic"/>启动失败时自动分析</label>
      <small>将最近 80 行经基础脱敏的日志交给本机 127.0.0.1:11434。需提前安装并启动本机模型。日志仍可能含业务数据。</small>
      <div class="bar"><button class="end" @click="saveAI">保存偏好</button><button class="primary" :disabled="!lines||!model.trim()" @click="saveAI();emit('analyze')">分析当前日志</button></div><pre v-if="report">{{report}}</pre>
    </template>
    <template v-else-if="tab==='backup'">
      <div class="bar"><input v-model="directory" placeholder="本地备份目录或已同步的共享文件夹"/><button @click="choose('sync')">选择目录</button></div>
      <h4>本地备份</h4><small>DevPilot-backup.json 包含项目路径、组合、手动命令及 JVM 参数，可能含敏感信息。排除环境变量、MCP 授权和令牌。导出会覆盖同名备份。</small>
      <div class="bar"><button @click="transfer(false,true)">导出配置</button><button @click="transfer(false,false)">导入配置</button></div>
      <h4>跨设备同步</h4><small>在两台电脑选择同一个云盘同步目录。发布或拉取主题、工作台偏好及同名项目的收藏。不会共享路径、启动命令或凭据。</small>
      <div class="bar"><button @click="transfer(true,true)">发布偏好</button><button @click="transfer(true,false)">拉取偏好</button></div>
    </template>
    <small v-else>请先在工作台选择服务。</small>
   </section>
  </div>
 </div>
</div>
</template>
<style>
.modal.hub {width:min(930px,94vw);height:min(695px,92vh);gap:18px;padding:22px 26px;}
.hub-grid {display:grid;grid-template-columns:158px minmax(0,1fr);min-height:0;flex:1;border-top:1px solid var(--line);padding-top:18px;}
.hub nav {padding-right:16px;border-right:1px solid var(--line);overflow:auto;}
.hub nav button {width:100%;justify-content:flex-start;margin-bottom:4px;padding-left:16px;height:40px;}
.hub nav [aria-pressed=true] {background:var(--tint);color:var(--accent-text);font-weight:600;}
.hub-body {overflow:auto;padding:0 10px 12px 24px;scrollbar-gutter:stable;}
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
