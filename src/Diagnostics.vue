<script setup lang="ts">
import {computed, onMounted, ref} from 'vue'
import {diagnostics, readEndpoint, autoAnalysis, type Endpoint} from './diagnostics'
import {scopeKey,policyFor,usage,daily} from './studio'
const props=defineProps<{root:string}>()
const storage=localStorage
const scope=ref(scopeKey(props.root)),rule=policyFor(props.root)
const defaults=():Endpoint=>({protocol:'chat',baseUrl:'https://api.openai.com/v1',model:'',automatic:false})
const config=ref(defaults()), key=ref(''), saved=ref<Endpoint|null>(null)
const pending=ref('get'), error=ref(''), info=ref(''), confirmClear=ref(false)
const base=computed(()=>config.value.baseUrl.trim().replace(/\/+$/,''))
const reuse=computed(()=>saved.value?.baseUrl===base.value)
const ready=computed(()=>!!(base.value && config.value.model.trim() && (reuse.value||key.value.trim())))
const path=computed(()=>({chat:'/chat/completions',responses:'/responses',anthropic:'/messages'})[config.value.protocol])
const target=computed(()=>{
  try {
    const url=new URL(base.value)
    if(url.username||url.password||url.search||url.hash||!['http:','https:'].includes(url.protocol))return ''
    return base.value.endsWith(path.value)?base.value:base.value+(url.pathname==='/'?'/v1':'')+path.value
  }catch{return ''}
})
function changeProtocol(){
  const official=['https://api.openai.com/v1','https://api.anthropic.com/v1']
  if(official.includes(base.value))config.value.baseUrl=official[config.value.protocol==='anthropic'?1:0]
}
function setSaved(value:Endpoint|null){
  saved.value=value
  config.value=value?{...value}:defaults()
  if(scope.value)rule.auto=!!value?.automatic
  else autoAnalysis.value=!!value?.automatic
  key.value=''
}
async function submit(op:'get'|'save'|'test'|'clear'){
  pending.value=op
  info.value=error.value=''
  confirmClear.value=false
  try{
    if(op==='get')setSaved(await readEndpoint(scope.value))
    else if(op==='clear'){
      await diagnostics('clear',{scope:scope.value});setSaved(null);info.value='已清除模型配置和密钥'
    }else{
      const args={...config.value,key:key.value,scope:scope.value}
      if(op==='test'){
        await diagnostics('test',args);info.value='连接成功，模型已返回文本。测试未发送日志。'
      }else{
        setSaved(await diagnostics<Endpoint>('save',args))
        info.value='已保存至系统凭据库'
      }
    }
  }catch(e){error.value=String(e)}finally{pending.value=''}
}
onMounted(()=>submit('get'))
</script>
<template>
  <div class="summary">在运行日志中选中文字，点「AI 诊断」即可分析。未选择时使用当前筛选结果。</div>
  <fieldset class="ai-form" :disabled="!!pending" @input="info=error='';confirmClear=false">
    <details v-if="root" class="wide studio-block"><summary>项目诊断策略 · {{scope?'独立模型':'全局模型'}} · 今日 {{usage[daily(root)]||0}} 次</summary>
     <div class="bar"><select v-model="scope" @change="storage.setItem('model:'+root,String(!!scope));submit('get')"><option value="">使用全局模型</option><option :value="root">当前项目单独配置</option></select></div>
     <div class="bar"><label>日志行数<input type="number" min="1" max="80" v-model.number="rule.limit"/></label><label>每天最多请求<input type="number" min="0" v-model.number="rule.calls"/></label></div>
     <div class="bar"><label class="check-option"><input type="checkbox" v-model="rule.errors"/>仅发送错误行</label><label class="check-option"><input type="checkbox" v-model="rule.block"/>禁止发送日志</label></div>
    </details>
    <label>接口协议<select v-model="config.protocol" aria-label="接口协议" @change="changeProtocol">
      <option value="chat">OpenAI Chat Completions</option><option value="responses">OpenAI Responses</option><option value="anthropic">Anthropic Messages</option>
    </select></label>
    <label>模型名<input v-model="config.model" aria-label="模型名" placeholder="填写服务商提供的模型 ID" /></label>
    <label class="wide">Base URL<input v-model="config.baseUrl" aria-label="Base URL" spellcheck="false" placeholder="https://api.example.com/v1" /></label>
    <small class="wide endpoint">{{target?'请求地址 · '+target:'请填写 HTTPS 地址，可包含版本路径或完整接口路径'}}</small>
    <label class="wide">API Key<input v-model="key" type="password" autocomplete="new-password" aria-label="API Key" :placeholder="reuse?'已保存 · 留空沿用现有密钥':'输入 API Key，保存在系统凭据库'"/></label>
    <label class="wide check-option"><input type="checkbox" v-model="config.automatic"/>{{scope?'当前项目':'使用全局模型的项目'}}启动失败时自动分析</label>
    <small class="wide">分析最多发送 80 行日志，基础脱敏后仍可能含业务数据。测试连接仅发送短消息，可能产生费用。</small>
    <div class="wide bar" v-if="!confirmClear">
      <button v-if="saved||error" @click="confirmClear=true">清除配置</button>
      <button class="end" @click="submit('test')" :disabled="!ready">{{pending==='test'?'测试中…':'测试连接'}}</button>
      <button class="primary" @click="submit('save')" :disabled="!ready">保存配置</button>
    </div>
    <div class="wide bar" v-else>清除已保存的配置和 API Key？<button class="end" @click="confirmClear=false">取消</button><button @click="submit('clear')">确认清除</button></div>
  </fieldset>
  <small v-if="info" class="summary" role="status">{{info}}</small>
  <p v-if="error" class="error" role="alert">{{error}}</p>
</template>
<style scoped>
.ai-form{margin:0;padding:0;border:0;display:grid;grid-template-columns:1fr 1fr;gap:13px 16px;min-width:0}
.ai-form .wide{grid-column:1/-1}
.ai-form label{min-width:0;margin:0}
.ai-form input:not([type=checkbox]),.ai-form select{display:block;width:100%;margin:6px 0 0;height:37px}
.ai-form .endpoint{margin-top:-9px;font-family:monospace}
</style>
