<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { labels } from './status'

const value = defineModel<string>({ required: true })
const props = defineProps<{ counts: Record<string, number> }>()
const choices: Record<string,string> = { '': '全部状态', live: '有进程', idle: '未启动', ...labels }
const keys = Object.keys(choices)
const open = ref(false)
const box = ref<HTMLElement>()
const trigger = ref<HTMLButtonElement>()
const current = computed(() => choices[value.value])
function focus(index: number) {
  nextTick(() => box.value?.querySelectorAll<HTMLButtonElement>('[role=menuitemradio]')[(index + keys.length) % keys.length]?.focus())
}
function toggle() {
  open.value = !open.value
  if (open.value) focus(keys.indexOf(value.value))
}
function close() {
  open.value = false
  trigger.value?.focus()
}
function outside(e:Event) {
  if (!box.value?.contains(e.target as Node)) open.value = false
}
function navigate(e: KeyboardEvent) {
  const step = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0
  if(!step) return
  e.preventDefault()
  if(!open.value) return toggle()
  const key=(e.target as HTMLElement).dataset.value ?? value.value
  focus(keys.indexOf(key) + step)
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
  <div ref="box" class="status-filter" @keydown.esc.stop="close" @keydown="navigate">
    <button class="filter-button" ref="trigger" aria-label="按服务状态筛选" aria-haspopup="menu" :aria-expanded="open" :class="{applied:value}" @click="toggle">
      <Icon n="ListFilter"/><span>{{ current }}</span><small class="end">{{ counts[value] || 0 }} / {{ counts[''] || 0 }}</small><Icon :n="open ? 'ChevronUp' : 'ChevronDown'"/>
    </button>
    <div v-if="open" role="menu" class="filter-list" aria-label="服务状态">
      <button v-for="(name,k) in choices" :key="k" :data-value="k" role="menuitemradio" :aria-checked="value===k" tabindex="-1" @click="value=String(k);close()">
        <Icon v-if="k===''" n="Layers"/><i v-else class="dot" :class="k"/>
        <span>{{ name }}</span><Icon v-if="value===k" n="Check"/><small>{{ counts[k] || 0 }}</small>
      </button>
    </div>
  </div>
</template>
<style>
.status-filter {position: relative; flex: none; --menu-bg:var(--surface); --menu-hover:var(--soft); --menu-active:var(--tint); --menu-text:var(--accent-text); --menu-edge:var(--line);}
aside .status-filter { margin:0 0 8px; --menu-bg:var(--side-panel); --menu-hover:var(--side-hover); --menu-active:var(--side-selected); --menu-text:var(--side-accent); --menu-edge:var(--side-edge);}
.status-filter .filter-button { width:100%; height:36px; padding:0 10px; gap:9px; border:1px solid var(--menu-edge); font-size:13px; border-radius:9px; color:inherit; }
.status-filter .filter-button:is(:hover,[aria-expanded=true],.applied) {background:var(--menu-hover);color:var(--menu-text);border-color:color-mix(in srgb,var(--menu-text) 50%,transparent);}
.status-filter small {font-size:12px; font-variant-numeric:tabular-nums;}
.status-filter .filter-list {position:absolute; right:0; top:calc(100% + 6px); width:max(100%,188px); max-height: min(440px,calc(100vh - 263px)); overflow:auto; scrollbar-width:thin; background:var(--menu-bg); border:1px solid var(--menu-edge); padding:5px; border-radius:12px; box-shadow:0 14px 32px #05132933,0 3px 9px #0513291a; z-index:3; }
.status-filter .filter-list button {width:100%; height:33px; min-height:31px; box-shadow:none; display:flex; justify-content:flex-start; gap:10px; padding:0 10px; border:none; font-size:13px; color:inherit;}
.filter-list .dot {margin:0 3px;}
.filter-list i.icon svg {width:14px;height:14px;}
.filter-list small {margin-left:auto;}
.filter-list button[data-value='starting'] {margin-top:9px; position:relative;}
.filter-list button[data-value='starting']::before {content:'';position:absolute;top:-5px;left:9px;right:9px;height:1px;background:var(--menu-edge);}
.status-filter .filter-list button:is(:hover,:focus-visible){outline:none;background:var(--menu-hover);}
.status-filter .filter-list button[aria-checked=true] {background:var(--menu-active);color:var(--menu-text);font-weight:600;}
.filter-list button[aria-checked=true] small {color:inherit;}
.filter-list .live {background:#529aec;border-color:#529aec;}
.filter-list .idle {border-style:dashed;}
.filter-list .building {background:#aa87f8;border-color:#aa87f8;}
.hero .status-filter {width:185px;}
</style>
