<script setup lang="ts">
import {ref,watch,nextTick} from 'vue'
import {drawer,cancelReport,diagnose,reports} from './logDiagnosis'
const emit=defineEmits<{configure:[id:string]}>()
const question=ref('')
function followup(){const d=drawer.value;if(!d||!question.value.trim())return;reports[d.id]=d;diagnose(d.id,d.title,'追问',d.sample.split('\n').map(text=>({text,kind:'out'})),false,question.value);question.value=''}
const panel=ref<HTMLDialogElement>(),copyLabel=ref('复制结果')
watch(drawer,async value=>{
 copyLabel.value='复制结果'
 await nextTick()
 if(value)panel.value?.showModal()
 else panel.value?.close()
})
async function copy(){
 if(!drawer.value?.answer)return
 try{await navigator.clipboard.writeText(drawer.value.answer);copyLabel.value='已复制'}catch{copyLabel.value='请手动复制'}
}
</script>
<template>
 <dialog ref="panel" aria-label="AI 诊断" class="ai-drawer" @cancel.prevent="drawer=undefined" @keydown.esc.stop.prevent="drawer=undefined" @click.self="drawer=undefined">
  <section v-if="drawer">
   <div class="bar"><i class="spark"><Icon n="Sparkles"/></i><h2>AI 诊断</h2><button class="end" @click="emit('configure',drawer.id);drawer=undefined"><Icon n="Settings2"/>AI 模型</button><button title="关闭诊断" @click="drawer=undefined"><Icon n="X"/></button></div>
   <b>{{drawer.title}}</b>
   <small>{{drawer.source}} <template v-if="drawer.model"> · {{drawer.model}}</template></small>
   <details v-if="drawer.sample"><summary>查看脱敏日志</summary><pre>{{drawer.sample}}</pre></details>
   <div class="bar result"><b>分析结果</b><button class="end" v-if="drawer.pending" @click="cancelReport(drawer)">取消分析</button><button class="end" v-else-if="drawer.answer" @click="copy"><Icon n="Copy"/>{{copyLabel}}</button></div>
   <p class="error" v-if="drawer.error">{{drawer.error}}</p>
   <div role="status" v-if="drawer.pending"><progress/> 正在分析日志…</div>
   <div v-else class="answer">{{drawer.answer}}</div>
   <form v-if="drawer.answer" @submit.prevent="followup"><small>追问将发送当前脱敏日志、上次分析和问题</small><div class="bar"><input style="flex:1" v-model="question" maxlength="600" placeholder="继续追问"/><button class="primary" :disabled="!question.trim()">发送</button></div></form>
  </section>
 </dialog>
</template>
<style scoped>
.ai-drawer{margin:0 0 0 auto;border:0;background:var(--surface);color:var(--ink);width:min(490px,95vw);height:100vh;max-height:100vh;padding:0;box-shadow:-12px 0 40px #07122329}
.ai-drawer[open]{animation:slide .18s ease-out}
@keyframes slide{from{transform:translateX(35px);opacity:.3}}
.ai-drawer::backdrop{background:#07152655}
section{padding:24px;min-height:100%;overflow-wrap:anywhere}
section>.bar:first-child{margin-bottom:24px}.spark{padding:8px;display:flex;border-radius:10px;background:var(--tint);color:var(--accent-text)}
small{display:block;margin:8px 0 16px}details{padding:12px 16px;background:var(--soft);border-radius:10px}summary{cursor:pointer}
pre,.answer{white-space:pre-wrap;overflow-wrap:anywhere;line-height:1.8}pre{font-size:12px;max-height:32vh;overflow:auto}
.result{border-top:1px solid var(--line);margin:22px 0 10px;padding-top:14px}progress{width:66px;accent-color:var(--green);vertical-align:middle}
</style>
