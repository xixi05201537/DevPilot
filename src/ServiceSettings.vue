<script setup lang="ts">
import {ref,computed,onMounted} from 'vue'
import {defaults as alertDefaults} from './health'
import Environment from './Environment.vue'
import {invoke} from '@tauri-apps/api/core'
import {defaults,policy,utility,type BasicProject,type BasicService} from './runtime'
const props=defineProps<{project:BasicProject;service:BasicService;tab:string;embedded?:boolean}>()
const emit=defineEmits<{save:[]}>()
const tab=computed(()=>props.tab),busy=ref(false),error=ref(''),message=ref('')
const envBusy=ref(false)
const java=computed(()=>!props.service?.manual && props.service?.dir!=='@web')
const alertSettings = ref<HTMLDetailsElement>()
const metricsMode = ref<HTMLSelectElement>()
function reveal(section: 'alerts' | 'auth') {
  if (section === 'alerts' && alertSettings.value) {
    alertSettings.value.open = true
    alertSettings.value.scrollIntoView({ block: 'start' })
  } else if (section === 'auth') {
    metricsMode.value?.scrollIntoView({ block: 'center' })
  }
}
defineExpose({ reveal })
// Keep credentials outside the policy, including drafts, backups and templates.
const tokenInput=ref<HTMLInputElement>()
type AuthMode='none'|'bearer'|'raw'
const authMode=ref<AuthMode>('none'),savedMode=ref<AuthMode>('none')
const authLoading=ref(false),authError=ref('')
const authScope=()=>({root:props.project.root,dir:props.service.dir})
onMounted(async()=>{
 if(tab.value!=='policy'||!java.value)return
 authLoading.value=true
 try{authMode.value=savedMode.value=await utility<AuthMode>('metrics_auth_status',authScope())}
 catch(e){authError.value=String(e)}
 finally{authLoading.value=false}
})
async function saveAuth(){
 const token=tokenInput.value?.value.trim()
 const mode=authMode.value
 if(mode===savedMode.value&&!token)return
 authError.value=''
 try{
  savedMode.value=mode==='none'
   ?await utility<AuthMode>('metrics_auth_clear',authScope())
   :await utility<AuthMode>('metrics_auth_save',{...authScope(),mode,...(token?{token}:{})})
  if(tokenInput.value)tokenInput.value.value=''
 }catch(e){
  authError.value=String(e)
  reveal('auth')
  throw new Error('指标认证未保存，请检查令牌和系统凭据库。')
 }
}
const clone=<T,>(o:T):T=>JSON.parse(JSON.stringify(o))
const settings=ref(clone(props.project?.profileConfig||defaults())),jdk=ref(props.project?.jdk||''),rule=ref(clone(props.service?.policy||policy(props.service?.port)))
const alerts=ref({...alertDefaults,...rule.value.alerts})
const alertFields=[['memory','进程内存 (MB)',1048576],['cpu','CPU (%)',65535],['heap','堆使用率 (%)',100],['threads','JVM 线程数',1000000],['full','Full GC 次数 / 分钟',10000],['gc','GC 耗时占比 (%)',100],['growth','老年代低点增长 / 5 分钟 (MB)',1048576]] as const
async function perform(fn:()=>Promise<void>){if(busy.value)return;busy.value=true;error.value=message.value='';try{await fn()}catch(e){error.value=String(e)}finally{busy.value=false}}
async function choose(key:string){await perform(async()=>{const dir=await invoke<string|null>('choose_folder');if(!dir)return;if(key==='jdk')jdk.value=dir;else settings.value[key as 'node'|'maven']=dir})}
async function save(){
 if(envBusy.value||busy.value)return
 await perform(async()=>{
  if(tab.value==='runtime' && props.project){
   for(const text of Object.values(settings.value.env))if(text.split(/\r?\n/).some(l=>l.trim()&&!/^[a-zA-Z_][a-zA-Z_0-9]*=/.test(l))){error.value='每行填写一个 NAME=value';return}
   props.project.profileConfig=clone(settings.value);props.project.jdk=jdk.value.trim()
  }else if(tab.value==='policy' && props.service){
   if(java.value)await saveAuth()
   props.service.policy=clone({...rule.value,alerts:alerts.value})
  }
  emit('save')
  message.value=tab.value==='policy'?(java.value?'监控设置下次采集生效。':'')+'异常提示阈值已更新，其他策略下次启动生效。':'已保存，下次启动生效。'
 })
}

</script>
<template>
    <div v-if="embedded" class="bar policy-toolbar">
      <b>服务策略</b>
      <small v-if="error" role="alert" class="error">{{ error }}</small>
      <small v-else-if="message" role="status">{{ message }}</small>
      <button class="end primary" form="service-policy-form" :disabled="busy">保存服务策略</button>
    </div>
    <template v-else>
      <p class="error" v-if="error">{{error}}</p><small v-if="message" class="summary">{{message}}</small>
    </template>
    <form v-if="tab==='runtime' && project" @submit.prevent="save">
      <div class="bar"><b>当前环境</b><select class="end" v-model="settings.mode" :disabled="envBusy" aria-label="项目环境"><option value="">继承服务配置</option><option v-for="key in ['local','dev','test']" :key="key">{{key}}</option></select></div>
      <label v-if="settings.mode">环境变量 · 每行 NAME=value<textarea :disabled="envBusy" v-model="settings.env[settings.mode]" rows="3" placeholder="APP_MODE=local"/></label>
      <small>同时覆盖 Java 的 Spring Profile。普通变量以明文保存在本机。密钥请在下方使用安全变量。</small>
      <div v-for="key in (['jdk','node','maven'] as const)" class="bar tool-home" :key="key"><b>{{key==='jdk'?'JDK':key==='node'?'Node.js':'Maven'}}</b><input v-if="key==='jdk'" v-model="jdk" placeholder="安装根目录，留空自动查找"/><input v-else v-model="settings[key]" placeholder="安装根目录，留空自动查找"/><button type="button" @click="choose(key)"><Icon n="Folder"/>选择</button></div>
      <Environment @busy="envBusy=$event" :config="settings" :project="project" @jdk="jdk=$event"/>
      <label class="check-option"><input type="checkbox" v-model="settings.smart"/>智能编译 Java 项目</label>
      <label class="check-option"><input type="checkbox" v-model="settings.offline"/>离线构建 · 需要提前缓存依赖</label>
      <button class="end primary" :disabled="envBusy||busy">保存项目环境</button>
    </form>
    <form v-else-if="tab==='policy' && service" id="service-policy-form" class="policy-form" @submit.prevent="save" @input="message=''">
      <div class="policy-group">
        <div class="bar"><b>健康检查</b><select class="end" aria-label="健康检查" v-model="rule.health"><option value="">自动识别</option><option value="tcp">TCP</option><option value="http">HTTP</option><option value="actuator">Spring Actuator</option></select></div>
        <div v-if="rule.health" class="bar"><label>本机端口<input type="number" min="1" max="65535" required v-model.number="rule.port"/></label><label v-if="rule.health==='http'">请求路径<input required pattern="/.*" v-model="rule.path"/></label></div>
        <small v-if="rule.health">每 5 秒检查一次本机端口。此配置优先于关键词和自动识别，检查通过后才会放行组合依赖。</small>
        <small v-else-if="service.manual">优先使用启动配置中的成功关键词。留空时自动识别启动日志，发现监听端口后核对进程归属并测试本机 TCP 连接。</small>
        <small v-else>根据应用的启动或编译完成日志判断就绪。<template v-if="java">普通 Java 主类还支持自动识别日志中的监听端口。</template></small>
        <div class="bar"><label>异常重启次数 · 0 关闭<input type="number" min="0" max="10" required v-model.number="rule.retries"/></label><label>重启间隔（秒）<input type="number" min="1" max="300" required v-model.number="rule.delay"/></label></div>
        <label class="check-option"><input type="checkbox" v-model="rule.notify"/>服务异常退出时发送桌面通知</label>
      </div>
      <div v-if="java" class="policy-group">
        <label>Java 调试端口 · 0 关闭<input required type="number" min="0" max="65535" v-model.number="rule.debug"/></label>
        <small>仅监听 127.0.0.1。启动后可在 VS Code 中使用 Java Attach 连接。</small>
        <label>监控端口 · 留空自动识别 Actuator<input type="number" min="1" max="65535" v-model.number="rule.metricsPort" placeholder="/actuator/prometheus"/></label>
        <div class="metrics-auth">
          <div class="bar">
            <label for="metrics-mode">指标接口认证</label>
            <small v-if="authLoading">正在检查凭据…</small>
            <small v-else-if="savedMode!=='none' && authMode!=='none'">已配置令牌</small>
            <select id="metrics-mode" ref="metricsMode" v-model="authMode" :disabled="busy||authLoading" @change="authError=''">
              <option value="none">无认证</option>
              <option value="bearer">Bearer Token</option>
              <option value="raw">原始 Token</option>
            </select>
          </div>
          <template v-if="authMode!=='none'">
            <input id="metrics-token" ref="tokenInput" type="password" aria-label="指标令牌" autocomplete="new-password" autocapitalize="none" :spellcheck="false"
              :disabled="busy||authLoading" :required="savedMode==='none'" :placeholder="savedMode==='none'?'粘贴指标令牌':'留空沿用已有令牌，输入新值可替换'"/>
            <small>{{authMode==='raw'?'Authorization 请求头直接发送令牌，不加 Bearer 前缀。':'Authorization 请求头会自动添加 Bearer 前缀。'}}</small>
            <small>令牌保存在本机系统凭据库，仅用于当前服务的 /actuator/prometheus，不随配置导出。</small>
          </template>
          <div v-else-if="savedMode!=='none'" class="bar">
            <small>保存后将清除本机已存令牌，恢复匿名访问。</small>
            <button type="button" class="end" :disabled="busy" @click="authMode=savedMode">撤销清除</button>
          </div>
          <small v-if="authError" role="alert" class="error">{{authError}}</small>
        </div>
      </div>
      <div class="policy-group">
        <label>优雅关闭 · 本机 POST 路径（选填）<input v-model.trim="rule.graceful" placeholder="例如 /actuator/shutdown" /></label>
        <label v-if="rule.graceful">等待毫秒数（200–5000）<input type="number" min="200" max="5000" v-model.number="rule.grace_ms" placeholder="2000"/></label>
        <small>仅对属于该服务的本机 IPv4 监听端口发起请求。超时后结束进程树。</small>
      </div>
      <details ref="alertSettings" class="health-settings"><summary>资源异常提示</summary>
        <small>仅对当前服务生效。填 0 关闭该项。内存、CPU 和线程持续超限 10 秒后提示，GC 按最近 60 秒采样差值判断。不会自动重启。</small>
        <label v-for="[k,title,max] of alertFields.slice(0,java?alertFields.length:2)" :key="k">{{title}}<input type="number" min="0" :max="max" required :data-alert="k" v-model.number="alerts[k]"/></label>
        <button type="button" @click="alerts={...alertDefaults}; message=''">恢复默认阈值</button>
      </details>
      <button v-if="!embedded" class="end primary" :disabled="busy">保存服务策略</button>
    </form>

</template>
