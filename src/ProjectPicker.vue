<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'

type Project = { name:string; root:string; services:unknown[] }
const props = defineProps<{ projects:Project[]; current:Project }>()
const emit = defineEmits<{select:[root:string]}>()
const opened = ref(false)
const query = ref('')
const box = ref<HTMLElement>()
const trigger = ref<HTMLButtonElement>()
const input = ref<HTMLInputElement>()
const entries = computed(() => {
  const q = query.value.toLowerCase().trim()
  return props.projects.filter(p => [p.name,p.root].some(s => s.toLowerCase().includes(q)))
})
function close() {
  opened.value = false
  trigger.value?.focus()
}
function toggle() {
  if (opened.value) return close()
  query.value = ''
  opened.value = true
  nextTick(() => input.value?.focus())
}
function select(p: Project) {
  close()
  if (p.root !== props.current.root) emit('select', p.root)
}
function navigate(e: KeyboardEvent) {
  if (e.isComposing || !['ArrowUp','ArrowDown'].includes(e.key)) return
  e.preventDefault()
  if (!opened.value) return toggle()
  const rows = [...box.value!.querySelectorAll<HTMLButtonElement>('.project-option')]
  if (!rows.length) return
  const i = rows.indexOf(e.target as HTMLButtonElement)
  const n = e.key==='ArrowDown' ? i+1 : i<0 ? rows.length-1 : i-1
  if (n<0 || n>=rows.length) input.value?.focus()
  else rows[n].focus()
}
function outside(e:Event) {
  if (!box.value?.contains(e.target as Node)) opened.value=false
}
onMounted(() => {
  document.addEventListener('pointerdown',outside,true)
  document.addEventListener('focusin',outside,true)
})
onUnmounted(() => {
  document.removeEventListener('pointerdown',outside,true)
  document.removeEventListener('focusin',outside,true)
})
</script>
<template>
  <div ref="box" class="project-picker" @keydown.esc.stop="close" @keydown="navigate">
    <button class="pick-project" ref="trigger" :title="current.root" aria-label="切换批量管理项目" :aria-expanded="opened" @click="toggle">
      <Icon n="Box" /><b>{{ current.name }}</b><Icon :n="opened ? 'ChevronUp' : 'ChevronDown'" />
    </button>
    <div v-if="opened" class="picker-panel">
      <label class="search"><Icon n="Search"/><input ref="input" v-model="query" placeholder="搜索项目名称或目录" @keydown.enter.prevent="!$event.isComposing && entries.length && select(entries[0])" /></label>
      <div class="picker-results">
        <button v-for="p in entries" :key="p.root" class="project-option" :aria-pressed="p.root===current.root" :title="p.root" @click="select(p)">
          <span><b>{{ p.name }}</b><small>{{ p.root }}</small></span>
          <small class="end">{{ p.services.length }} 个服务</small><Icon v-if="p.root===current.root" n="Check" />
        </button>
        <small v-if="!entries.length" class="no-project">没有匹配的项目</small>
      </div>
    </div>
  </div>
</template>
<style>
.project-picker { position:relative; min-width:0; }
.pick-project { max-width:min(28vw,360px); background:var(--soft); border:1px solid var(--line); color:var(--accent-text); }
.pick-project:hover,.pick-project[aria-expanded=true] { border-color:var(--accent-text); }
.picker-panel { position:absolute; z-index:4; left:0; top:calc(100% + 6px); background:var(--surface); width:380px; border:1px solid var(--line); padding:9px; border-radius:12px; box-shadow:0 12px 30px #10233628; }
.picker-panel .search { width:100%; margin-bottom:7px; color:var(--ink); }
.picker-results { max-height:50vh; overflow:auto; scrollbar-width:thin; }
.project-option { width:100%; justify-content:flex-start; text-align:left; padding:10px; }
.project-option span { min-width:0; display:grid; gap:4px; }
.project-option small { overflow:hidden; text-overflow:ellipsis; font-size:12px; }
.project-option .end { flex:none; }
.project-option[aria-pressed=true] { background:var(--tint); color:var(--accent-text); }
.project-option:focus-visible { outline-offset:-2px; }
.no-project { display:block; padding:12px; }
</style>
