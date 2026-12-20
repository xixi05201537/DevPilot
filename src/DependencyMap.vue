<script setup lang="ts">
import {computed} from 'vue'
import {labels} from './status'
const props=defineProps<{items:{id:string;phase:string;title:string}[];depends?:Record<string,string[]>}>()
const stages=computed(()=>{
 const layers:typeof props.items[]=[];let remaining=[...props.items]
 while(remaining.length){const now=remaining.filter(m=>!(props.depends?.[m.id]||[]).some(id=>remaining.some(x=>x.id===id)))
 if(!now.length){layers.push(remaining);break}
 layers.push(now);remaining=remaining.filter(i=>!now.includes(i))}
 return layers
})
function blockers(id:string){return (props.depends?.[id]||[]).map(k=>props.items.find(i=>i.id===k)).map(x=>x?x.title+' · '+labels[x.phase]:'缺失成员').join('、')}
</script>
<template><div class="flow"><section v-for="(stage,i) in stages" :key="i"><small>{{i?'→ ':''}}阶段 {{i+1}}</small><div v-for="m in stage" :key="m.id"><b><i class="dot" :class="m.phase"/> {{m.title}}</b><small>{{labels[m.phase]}}</small><small v-if="blockers(m.id)">依赖 {{blockers(m.id)}}</small></div></section></div></template>
<style scoped>.flow{display:flex;overflow:auto;gap:14px;margin-top:12px}.flow section{flex:1;min-width:170px}.flow section div{border:1px solid var(--line);padding:12px;border-radius:9px;margin:7px 0;background:var(--soft);overflow-wrap:anywhere}.flow small{display:block;margin-top:6px;line-height:1.5}.flow i{display:inline-block}</style>
