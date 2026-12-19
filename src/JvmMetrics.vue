<script setup lang="ts">
import { ref, watch, onUnmounted } from 'vue'
import { utility } from './runtime'
const props = defineProps<{pid?:number|null; jdk?:string}>()
const metrics = ref<Record<string,number>>({})
const error = ref(''), loading = ref(false), sampled = ref('')
let generation = 0
async function refresh() {
  const pid = props.pid
  if (!pid || loading.value) return
  const request = generation
  loading.value = true
  try {
    const result = await utility<Record<string,number>>('jvm',{pid,root:props.jdk})
    if (request !== generation) return
    metrics.value = result
    error.value = ''
    sampled.value = new Date().toLocaleTimeString('zh-CN',{hour12:false})
  } catch (e) {
    if (request === generation) error.value = String(e)
  } finally {
    if (request === generation) loading.value = false
  }
}
watch(()=>props.pid,()=>{
  generation++
  metrics.value = {}
  error.value = sampled.value = ''
  loading.value = false
  refresh()
},{immediate:true})
const timer = window.setInterval(()=>{if(!document.hidden) refresh()},5000)
onUnmounted(()=>{generation++;clearInterval(timer)})
</script>
<template>
  <div class="bar jvm-bar">
    <small v-if="!pid">请先运行 Java 服务。</small>
    <small v-else>PID {{pid}} · 每 5 秒采样<span v-if="sampled"> · 上次更新 {{sampled}}</span><span v-else-if="loading"> · 正在读取指标…</span></small>
    <button v-if="pid" class="end" :aria-busy="loading" @click="refresh"><Icon n="RefreshCw"/>刷新</button>
  </div>
  <p v-if="error" class="error">{{error}}</p>
  <div class="stats-row" v-if="metrics.heap!=null">
    <div v-for="(name,key) in {heap:'堆内存 MB',threads:'线程数',young:'Young GC',full:'Full GC',seconds:'GC 总秒数'}" :key="key"><small>{{name}}</small><strong>{{metrics[key]}}</strong></div>
  </div>
</template>
<style scoped>
.jvm-bar,.stats-row {font-variant-numeric:tabular-nums}
</style>
