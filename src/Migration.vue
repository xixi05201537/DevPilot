<script setup lang="ts">
import { ref,computed } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { defaults,utility,type BasicProject } from './runtime'
import { workbench } from './workbench'
import { theme,palette } from './theme'
import {stored,plans,templates} from './studio'
const log=stored<string[]>('syncHistory',[]),baseline=stored<Record<string,string>>('syncRevision',{})
const accept=ref({theme:true,workbench:true,stars:true}),conflict=ref('')
function record(name:string){log.value=[new Date().toLocaleString()+' · '+name,...log.value].slice(0,20)}
function apply(){const d={...preview.value};if(d.portable){if(!accept.value.theme)delete d.theme;if(!accept.value.workbench)delete d.workbench;if(!accept.value.stars)d.portableStars=entries.value.filter(e=>props.stars.includes(e.id)).map(e=>[e.p.name,e.s.name]);baseline.value[directory.value]=preview.value.revision||''}
 record(d.portable?'拉取偏好':'导入配置');emit('restore',d)}
const props=defineProps<{projects:BasicProject[];stars:string[]}>()
const emit=defineEmits<{restore:[data:any]}>()
const directory=ref(localStorage.getItem('syncPath')||'')
const busy=ref(false),error=ref(''),message=ref(''),preview=ref<any>(),confirm=ref<{title:string;detail:string}>()
const entries=computed(()=>props.projects.flatMap(p=>p.services.map(s=>{const id=p.root+'|'+s.dir;return {id,p,s}})))
const clone=<T,>(o:T):T=>JSON.parse(JSON.stringify(o))
async function perform(fn:()=>Promise<void>){if(busy.value)return;busy.value=true;error.value=message.value='';try{await fn()}catch(e){error.value=String(e)}finally{busy.value=false}}

function choose(){perform(async()=>{const result=await invoke<string|null>('choose_folder');if(result){directory.value=result;localStorage.syncPath=result}})}
function transfer(portable:boolean,write:boolean){
 perform(async()=>{
  if(!directory.value)throw Error('请先选择本地或共享目录')
  const args={root:directory.value,portable}
  if(write){
   const portableStars=entries.value.filter(e=>props.stars.includes(e.id)).map(e=>[e.p.name,e.s.name])
   const projects=portable?undefined:clone(props.projects).map(p=>{
    Reflect.deleteProperty(p,'permissions')
    if(p.profileConfig)p.profileConfig.env=defaults().env
    for(const s of p.services){Reflect.deleteProperty(s,'runtime');if(s.manual)s.manual.mcp=false}
    return p
   })
   const snapshots=portable?undefined:clone(plans.value).map(p=>{
    for(const e of p.env){delete e.permissions;delete e.ai}
    return p
   })
   const revision=crypto.randomUUID()
   if(portable){const remote=await utility<any>('peek',args);if(remote&&remote.revision!==baseline.value[directory.value]&&conflict.value!==JSON.stringify(remote)){conflict.value=JSON.stringify(remote);throw Error('共享目录有其他版本，请先拉取合并，或再次点击发布确认覆盖') }}
   const file=await utility('save',{...args,data:{revision,plans:snapshots,templates:portable?undefined:templates.value,format:'devpilot-1',portable,theme:theme.value,palette:theme.value==='custom'?palette.value:undefined,workbench,portableStars,projects}})
   if(portable)baseline.value[directory.value]=revision;conflict.value='';record(portable?'发布偏好':'导出配置')
   message.value='已写入 '+file
  }else{
   const data=await utility<any>('load',args)
   if(data==null||data.format!=='devpilot-1'||data.portable!==portable||!Array.isArray(data.portableStars)||(portable?data.projects!==undefined:!Array.isArray(data.projects)))throw Error('配置文件格式错误')
   preview.value=data
   confirm.value={title:portable?'应用共享的主题、工作台偏好与收藏？':'导入 '+data.projects.length+' 个项目？',detail:portable?'不改变启动命令和授权。':'仅添加未导入的目录。备份可能含可执行命令，请仅导入可信文件。'}
  }
 })
}
</script>
<template>
  <section class="migration">
    <p v-if="error" class="error">{{error}}</p><small v-if="message" class="summary">{{message}}</small>
    <div v-if="confirm"><b>{{confirm.title}}</b><p>{{confirm.detail}}</p><section v-if="preview.portable" class="studio-block"><small>勾选要覆盖的部分，未选项保留本机值。</small><label><input type="checkbox" v-model="accept.theme"/>主题 {{theme}} → {{preview.theme}}</label><label><input type="checkbox" v-model="accept.workbench"/>工作台 · 刷新 {{workbench.interval}} → {{preview.workbench?.interval}} ms · 行数 {{workbench.visibleLines}} → {{preview.workbench?.visibleLines}}</label><label><input type="checkbox" v-model="accept.stars"/>收藏 {{stars.length}} → {{preview.portableStars.length}}</label></section><div class="bar"><button class="end" @click="confirm=undefined">取消</button><button class="primary confirm-remove" @click="apply">确认操作</button></div></div>
    <fieldset v-else :disabled="busy">
      <div class="bar"><input v-model="directory" placeholder="本地备份目录或已同步的共享文件夹"/><button @click="choose()">选择目录</button></div>
      <h4>本地备份</h4><small>DevPilot-backup.json 包含项目路径、组合、手动命令及 JVM 参数，可能含敏感信息。排除环境变量、MCP 授权和令牌。导出会覆盖同名备份。</small>
      <div class="bar"><button @click="transfer(false,true)">导出配置</button><button @click="transfer(false,false)">导入配置</button></div>
      <h4>跨设备同步</h4><small>在两台电脑选择同一个云盘同步目录。发布或拉取主题、工作台偏好及同名项目的收藏。不会共享路径、启动命令或凭据。</small>
      <div class="bar"><button @click="transfer(true,true)">发布偏好</button><button @click="transfer(true,false)">拉取偏好</button></div>
      <details v-if="log.length"><summary>迁移记录</summary><small v-for="item in log" :key="item">{{item}}</small></details>
    </fieldset>
  </section>
</template>
<style scoped>
.migration fieldset {border:0;padding:0;margin:0;min-width:0}
.migration h4 {margin:18px 0 6px}
.migration small {display:block;line-height:1.7;overflow-wrap:anywhere;margin-bottom:10px}
.migration .bar input {margin:0;flex:1}
.migration fieldset button {border:1px solid var(--line);color:var(--accent-text)}
</style>
