<script setup lang="ts">
import {ref, watch} from 'vue'
import {invoke} from '@tauri-apps/api/core'
const shortcut=defineModel<string>({required:true})
const recording=ref(false),pending=ref(false),error=ref(''),message=ref('')
const candidate=ref('')
const mac=navigator.platform.includes('Mac')
function start(event: MouseEvent){
  // WKWebView can leave keyboard focus on the page after a button click.
  const button = event.currentTarget as HTMLButtonElement
  button.focus({preventScroll:true})
  error.value=message.value=candidate.value=''
  recording.value=true
}
function cancel(){
  recording.value=false
  error.value=''
}
watch(recording, (active, _, cleanup) => {
  if(!active)return
  window.addEventListener('keydown',capture,true)
  window.addEventListener('blur',cancel)
  cleanup(() => {
    window.removeEventListener('keydown',capture,true)
    window.removeEventListener('blur',cancel)
  })
}, {flush:'sync'})
function capture(e:KeyboardEvent){
  if(!recording.value)return
  if(e.key==='Tab'){cancel();return}
  e.stopPropagation();e.preventDefault()
  if(e.repeat)return
  if(e.key==='Escape'){cancel();return}
  if(['Control','Shift','Alt','Meta'].includes(e.key))return
  const mods=[e.ctrlKey?'Ctrl':'', e.altKey?(mac?'Option':'Alt'):'',e.shiftKey?'Shift':'',e.metaKey?(mac?'Cmd':'Super'):''].filter(Boolean)
  if(!mods.length||! /^(Key[A-Z]|Digit\d|Space|F(?:[1-9]|1\d|2[0-4])|Arrow(Up|Down|Left|Right)|Home|End|PageUp|PageDown|Enter|Backspace|Delete|Insert|Backquote|Minus|Equal|Comma|Period|Slash|Backslash|BracketLeft|BracketRight|Semicolon|Quote)$/.test(e.code)){
    error.value='请同时按下修饰键和一个字母、数字、空格或功能键'
    return
  }
  error.value=''
  candidate.value=[...mods,e.code.replace(/^(Key|Digit)/,'')].join(' + ')
  recording.value=false
}
async function save(keys:string){
  pending.value=true;recording.value=false;message.value=error.value=''
  try{
    shortcut.value=await invoke<string>('set_shortcut',{keys})
    candidate.value='';message.value='已生效，下次打开时继续使用'
  }catch(e){error.value=String(e)}finally{pending.value=false}
}
</script>
<template>
 <section class="hotkey-editor">
  <div class="pref-row">
   <div><b>全局快捷键</b><small>在任意应用中呼出或收起迷你启动窗</small></div>
   <kbd>{{shortcut||'未注册'}}</kbd>
  </div>
  <div class="bar">
   <button class="record-key" :class="{recording}" :disabled="pending" @click="start" @blur="recording && cancel()">{{recording?'请按下组合键，Esc 取消':candidate.replace('Super','Win')||'录入快捷键'}}</button>
   <button v-if="candidate" class="primary" :disabled="pending" @click="save(candidate)">保存快捷键</button>
   <button class="end" :disabled="pending" @click="save('')">恢复默认</button>
  </div>
  <small v-if="error" class="error" role="alert">{{error}}</small><small v-else-if="message" role="status">{{message}}</small>
 </section>
</template>
<style scoped>
.hotkey-editor{border-bottom:1px solid var(--line);padding-bottom:16px}
.hotkey-editor .pref-row{border:0}
.record-key{min-width:205px;border:1px dashed var(--line);color:var(--accent-text);background:var(--soft);justify-content:center}
.record-key.recording{border-color:var(--green);background:var(--tint)}
.hotkey-editor>small{display:block;margin-top:9px}
</style>
