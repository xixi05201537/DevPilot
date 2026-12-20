<script setup lang="ts">
import { nextTick, onUnmounted, ref } from 'vue'
import { display, resetDisplay, zoom } from './logDisplay'

const trigger = ref<HTMLButtonElement>()
const panel = ref<HTMLElement>()
const open = ref(false)
const spacing = ['紧凑', '标准', '宽松']
function place() {
  if (!trigger.value || !panel.value) return
  const rect = trigger.value.getBoundingClientRect()
  const box = panel.value
  const below = rect.bottom + 8
  const above = rect.top - box.offsetHeight - 8
  const fitsBelow = below + box.offsetHeight <= innerHeight - 8
  const side = !fitsBelow && above < 8 && rect.left > box.offsetWidth + 16
  const top = side ? rect.top - box.offsetHeight / 2 : fitsBelow ? below : above
  box.style.top = Math.max(8, Math.min(top, innerHeight - box.offsetHeight - 8)) + 'px'
  box.style.right = Math.max(8, innerWidth - (side ? rect.left - 8 : rect.right)) + 'px'
}
function outside(e: Event) {
  const target = e.target as Node
  if (!trigger.value?.contains(target) && !panel.value?.contains(target)) close()
}
function escape(e: KeyboardEvent) {
  if (e.key !== 'Escape') return
  e.preventDefault()
  close()
  trigger.value?.focus()
}
function close() {
  open.value = false
  document.removeEventListener('pointerdown', outside)
  document.removeEventListener('focusin', outside)
  document.removeEventListener('keydown', escape)
  window.removeEventListener('resize', place)
}
async function toggle() {
  if (open.value) return close()
  open.value = true
  document.addEventListener('pointerdown', outside)
  document.addEventListener('focusin', outside)
  document.addEventListener('keydown', escape)
  window.addEventListener('resize', place)
  await nextTick()
  place()
  panel.value?.focus({ preventScroll: true })
}
onUnmounted(close)
</script>
<template>
  <button ref="trigger" title="日志显示设置" aria-label="日志显示设置" aria-haspopup="dialog" :aria-expanded="open" :class="{on:open}" class="log-display" @click="toggle">Aa</button>
  <Teleport to="body">
    <section v-if="open" ref="panel" tabindex="-1" class="display-panel" role="dialog" aria-label="日志显示设置">
      <div class="display-head"><b>日志显示</b><button @click="resetDisplay">恢复默认</button><button title="关闭显示设置" @click="close"><Icon n="X"/></button></div>
      <div class="display-row">
        字号
        <div class="choice">
          <button title="减小字号" :disabled="display.size<=11" @click="zoom(-1)">−</button>
          <output>{{display.size}} px</output>
          <button title="增大字号" :disabled="display.size>=26" @click="zoom(1)">+</button>
        </div>
      </div>
      <div class="display-row">行距<div class="choice">
        <button v-for="(n,i) in [1.35,1.65,2]" :key="n" :aria-pressed="display.spacing===n" @click="display.spacing=n">{{spacing[i]}}</button>
      </div></div>
      <div class="display-grid">
        <label><input type="checkbox" v-model="display.time"/>时间戳</label>
        <label><input type="checkbox" v-model="display.channel"/>输出标签</label>
        <label><input type="checkbox" v-model="display.highlight"/>重点高亮</label>
        <label><input type="checkbox" v-model="display.json"/>格式化 JSON</label>
      </div>
      <label class="custom-label">高亮关键词<input v-model="display.keywords" :disabled="!display.highlight" maxlength="160" placeholder="多个词用逗号隔开，如 超时, Redis"/></label>
      <p>Ctrl / ⌘ + 滚轮缩放日志。关闭换行或在高级搜索中筛选时，JSON 保持原文。</p>
    </section>
  </Teleport>
</template>
<style scoped>
.console button.log-display {font:600 16px 'Segoe UI',sans-serif;letter-spacing:-.4px;min-width:33px}
.display-panel {position:fixed;z-index:1100;outline:none;width:min(302px,95vw);max-height:calc(100vh - 16px);overflow:auto;background:#1c2b3f;color:#edf4ff;box-shadow:0 10px 40px #0005;border:1px solid #40536a;border-radius:12px;padding:12px 16px 14px;font-size:13px}
.display-head,.display-row,.choice,.display-grid label {display:flex;align-items:center}
.display-head {border-bottom:1px solid #37485e;padding-bottom:8px}
.display-head b {font-size:15px;margin-right:auto}
.display-panel button {min-height:29px}
.display-panel button:hover {background:#31475f}
.display-head button {color:#b4c8e1;padding:0 6px}
.display-row {justify-content:space-between;margin:12px 0}
.choice {background:#111d2d;border-radius:7px;padding:2px;justify-content:space-between;width:158px}
.choice button {flex:1;padding:0 5px;color:#b6cbe0;border-radius:5px}
.choice button[aria-pressed=true] {background:#284e50;color:#85f5d9;font-weight:600}
.choice output {text-align:center;width:60px;font-weight:600}
.choice button[title] {font-size:18px}
.display-grid {display:grid;grid-template-columns:1fr 1fr;gap:12px 4px;border-block:1px solid #37485e;padding:14px 0;margin-bottom:12px}
.display-grid label {gap:8px;cursor:pointer}
.display-grid input {margin:0;accent-color:#65e4c1}
.custom-label input {display:block;width:100%;margin-top:7px;padding:8px 9px;border-color:#40536a;background:#111d2d}
.custom-label input::placeholder {color:#8ea5c0}
.custom-label input:disabled {opacity:.55}
.display-panel p {margin-top:10px;color:#a8bed6;font-size:12px;line-height:1.55}
</style>
