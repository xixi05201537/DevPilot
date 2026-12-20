<script setup lang="ts">
import {ref,watch} from 'vue'
import {automatic,current,latest,versions,checking,updating,checkUpdates,installUpdate,notice,percent} from './updates'
import {studio} from './studio'
const file=ref(''),expected=ref(''),busy=ref(false),message=ref(''),confirm=ref('')
watch(latest,()=>{confirm.value=''})
watch([file,expected],()=>{message.value=''},{flush:'sync'})
async function verify(){busy.value=true;message.value='';try{
 const source=file.value, digest=expected.value
 const hash=await studio('verify',{file:source.trim().replace(/^"|"$/g,'')})
 if(file.value!==source||expected.value!==digest)return
 message.value=hash===expected.value.trim().toLowerCase()?'校验一致，可退出应用后运行安装包':'校验不一致，请勿安装 · 实际值 '+hash
}catch(e){message.value=String(e)}finally{busy.value=false}}
async function copy(a:any){try{await navigator.clipboard.writeText(a.browser_download_url);expected.value=(a.digest||'').replace(/^sha256:/,'');message.value='链接已复制'}catch{message.value='复制失败，请检查剪贴板权限'}}
</script>
<template>
<section class="studio-block updates">
 <div class="bar"><b>DevPilot {{current}}</b><button class="end" :disabled="checking||updating" @click="confirm='';checkUpdates()">{{checking?'正在检查…':'检查 GitHub 更新'}}</button></div>
 <label><input type="checkbox" v-model="automatic" @change="automatic&&checkUpdates()"/>启动时及每 6 小时检查更新</label>
 <p role="status">{{notice}}</p>
 <progress v-if="updating" :value="percent" max="100"/>
 <template v-if="latest?.newer">
  <p v-if="latest.notes" class="notes">{{latest.notes}}</p>
  <template v-if="latest.digest&&latest.size&&!updating">
   <div class="bar" v-if="confirm!==latest.version"><small>自动校验 SHA-256 · {{(latest.size/1048576).toFixed(1)}} MB</small><button class="primary end" :disabled="checking" @click="confirm=latest.version">下载并更新</button></div>
   <div v-else><p>请先停止托管服务。校验成功后将替换当前版本并重启 DevPilot。</p><div class="bar"><button class="end" @click="confirm=''">取消</button><button class="primary" @click="confirm='';installUpdate()">确认更新并重启</button></div></div>
  </template>
  <small v-else-if="!updating">缺少适用的安装包或校验信息，请手动下载。</small>
 </template>
 <details><summary>手动下载与文件校验</summary>
 <div v-for="v in versions" :key="v.version" class="bar assets"><b>{{v.version}}</b><button v-for="a in v.assets" :key="a.name" @click="copy(a)">复制 {{a.name}} 链接</button></div>
 <input v-model="file" placeholder="下载文件完整路径"/><input v-model="expected" placeholder="可信来源提供的 SHA-256"/><div class="bar"><button :disabled="busy||!file||!expected" @click="verify()">校验安装包</button></div><small>{{message}}</small></details></section></template>
<style scoped>
.updates p,.updates details{margin:14px 0}.updates summary{cursor:pointer}.assets{flex-wrap:wrap;margin-block:12px}.updates .notes{white-space:pre-wrap;overflow-wrap:anywhere;background:var(--soft);line-height:1.7;padding:12px;max-height:160px;overflow:auto;border-radius:8px}progress{width:100%;accent-color:var(--green)}
</style>
