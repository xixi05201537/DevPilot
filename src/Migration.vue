<script setup lang="ts">
import { ref,computed } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { defaults,utility,type BasicProject } from './runtime'
import { workbench } from './workbench'
import { theme,palette } from './theme'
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
   const projects=portable?undefined:clone(props.projects).map(p=>{if(p.profileConfig)p.profileConfig.env=defaults().env;for(const s of p.services)if(s.manual)s.manual.mcp=false;return p})
   const file=await utility('save',{...args,data:{format:'devpilot-1',portable,theme:theme.value,palette:theme.value==='custom'?palette.value:undefined,workbench,portableStars,projects}})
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
    <div v-if="confirm"><b>{{confirm.title}}</b><p>{{confirm.detail}}</p><div class="bar"><button class="end" @click="confirm=undefined">取消</button><button class="primary confirm-remove" @click="emit('restore',preview)">确认操作</button></div></div>
    <fieldset v-else :disabled="busy">
      <div class="bar"><input v-model="directory" placeholder="本地备份目录或已同步的共享文件夹"/><button @click="choose()">选择目录</button></div>
      <h4>本地备份</h4><small>DevPilot-backup.json 包含项目路径、组合、手动命令及 JVM 参数，可能含敏感信息。排除环境变量、MCP 授权和令牌。导出会覆盖同名备份。</small>
      <div class="bar"><button @click="transfer(false,true)">导出配置</button><button @click="transfer(false,false)">导入配置</button></div>
      <h4>跨设备同步</h4><small>在两台电脑选择同一个云盘同步目录。发布或拉取主题、工作台偏好及同名项目的收藏。不会共享路径、启动命令或凭据。</small>
      <div class="bar"><button @click="transfer(true,true)">发布偏好</button><button @click="transfer(true,false)">拉取偏好</button></div>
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
