<script setup lang="ts">
import {computed,ref,watch} from 'vue'
import {studio} from './studio'
import type {Profile,BasicProject} from './runtime'
const props=defineProps<{config:Profile;project:BasicProject}>()
const emit=defineEmits<{jdk:[home:string];busy:[value:boolean]}>()
const found=ref<any>(),secret=ref(''),name=ref(''),msg=ref(''),file=ref(''),imported=ref<Record<string,string>>({})
let generation=0
const busy=ref(false)
watch([()=>props.config.mode,file],()=>{
 generation++
 imported.value={}
 msg.value=secret.value=name.value=''
},{flush:'sync'})
const sensitive=(n:string)=>/secret|password|token|key|auth|cookie|pass|credential/i.test(n)
const vars=(s:string)=>Object.fromEntries((s||'').split('\n').filter(l=>l.includes('=')).map(l=>[l.slice(0,l.indexOf('=')),l.slice(l.indexOf('=')+1)]))
const preview=computed(()=>{const old=vars(props.project.profileConfig?.env[props.project.profileConfig.mode]||'');const next=vars(props.config.env[props.config.mode]);return [...new Set([...Object.keys(old),...Object.keys(next)])].filter(k=>old[k]!==next[k]).map(k=>((k in old)?k in next?'变更 ':'移除 ':'新增 ')+k).join('、')})
const references=computed(()=>Object.entries(vars(props.config.env[props.config.mode])).filter(([k,v])=>v==='$'+'{secret:'+k+'}').map(([k])=>k))
async function handle(action:string,key=''){
 if(busy.value)return
 busy.value=true;emit('busy',true)
 const request=generation,root=props.project.root,profile=props.config.mode;msg.value=''
 try{
 if(action==='tools'){found.value=await studio('tools',{root});return}
 if(action==='read'){
   imported.value={}
   const data=await studio('dotenv',{root,mode:file.value})
   if(request===generation)imported.value=data
   return
 }
 const next=vars(props.config.env[profile]);
 const put=async(k:string,v?:string)=>{if(!/^[A-Za-z_][A-Za-z_0-9]*$/.test(k))throw Error('变量名无效');await studio('secure',{root,profile,key:k,value:v});if(v===undefined)delete next[k];else next[k]='$'+'{secret:'+k+'}'}
 if(action==='store'){await put(name.value.trim(),secret.value);secret.value=name.value=''}
 if(action==='delete')await put(key)
 if(action==='apply'){for(const [k,v] of Object.entries(imported.value)){if(sensitive(k))await put(k,v);else next[k]=v}imported.value={}}
 props.config.env[profile]=Object.entries(next).map(([k,v])=>k+'='+v).join('\n');msg.value='凭据操作立即生效，变量引用请点下方保存项目环境。'
 }catch(e){if(request===generation)msg.value=String(e)}finally{busy.value=false;emit('busy',false)}
}
</script>
<template>
<details class="studio-block"><summary>检测工具链与项目版本</summary><button type="button" @click="handle('tools')">扫描本机安装目录</button><template v-if="found"><small>Java {{found.java||'未指定'}} · Node {{found.node||'未指定'}} · {{found.wrappers.join(' / ')||'无 Wrapper'}} · Volta {{found.volta||'—'}}</small><div v-for="k in (['jdk','node','maven'] as const)" :key="k" class="bar"><b>{{k}}</b><select style="flex:1" @change="k==='jdk'?emit('jdk',($event.target as HTMLSelectElement).value):config[k]=($event.target as HTMLSelectElement).value"><option value="">{{found.paths[k].length}} 个候选目录</option><option v-for="v in found.paths[k]" :key="v">{{v}}</option></select></div></template></details>
<details v-if="config.mode" class="studio-block"><summary>导入 .env 与安全变量</summary>
<fieldset :disabled="busy" style="border:0;padding:0;margin:0;min-width:0">
<div class="bar"><select v-model="file"><option value="">.env</option><option v-for="m in ['local','dev','test']" :key="m" :value="m">.env.{{m}}</option></select><button type="button" @click="handle('read')">预览变量</button></div>
<template v-if="Object.keys(imported).length"><small>将覆盖同名变量，点击名称可排除。敏感字段按名称识别。</small><div class="bar"><button type="button" v-for="(_,k) in imported" :key="k" @click="delete imported[k]">{{k}} · {{sensitive(String(k))?'凭据库':'明文'}} ×</button></div><button type="button" @click="handle('apply')">合并所列变量</button></template>
<div class="bar"><input v-model="name" placeholder="安全变量名"/><input type="password" v-model="secret" autocomplete="new-password" placeholder="新值"/><button type="button" :disabled="!name||!secret" @click="handle('store')">写入凭据库</button></div>
<div class="bar" v-for="id in references" :key="id">{{id}}<button type="button" @click="handle('delete',id)">删除凭据</button></div>
</fieldset><small>可引用其他变量，如 APP_DIR=$&#123;HOME&#125;/app。安全变量按项目和环境隔离。</small></details>
<small v-if="preview">下次启动的变量差异　{{preview}}</small><small v-if="msg">{{msg}}</small>
</template>
