<script setup lang="ts">
import {ref,computed,onMounted} from 'vue'
import {plans,templates} from './studio'
import {labels} from './status'
const props=defineProps<{catalog:Map<string,any>;states:Record<string,any>;mode:string}>()
const emit=defineEmits<{close:[];command:[id:string,op:string];launch:[plan:any,op:string];template:[value:any]}>()
const q=ref(''),idx=ref(0),input=ref<HTMLInputElement>()
const commands=computed(()=>[...props.catalog.values()].flatMap(i=>['打开','启动','重启','停止','历史日志'].map(op=>({...i,op}))).filter(i=>q.value.toLowerCase().split(' ').every(k=>(i.op+' '+i.title+' '+(i.s.port||'')).toLowerCase().includes(k))))
function move(step:number){const n=commands.value.length;if(!n)return;idx.value=(idx.value+step+n)%n;document.getElementById('cmd'+idx.value)?.scrollIntoView({block:'nearest'})}
function go(i:any){if(i)emit('command',i.id,i.op)}
onMounted(()=>input.value?.focus())
</script>
<template><div class="overlay" @click.self="emit('close')" @keydown.esc.stop="emit('close')"><div class="modal launcher">
<div class="bar"><h2>{{mode==='plans'?'工作区方案':'命令面板'}}</h2><button class="end" @click="emit('close')"><Icon n="X"/></button></div>
<template v-if="mode==='plans'"><small>在「批量管理 → 启动组合」保存工作区。恢复时沿用当前密钥和授权，已运行服务保持原环境。</small>
<p v-if="!plans.length">暂无工作区方案</p>
<section v-for="(p,i) in plans" :key="p.name"><div class="bar"><b>{{p.name}}</b><button class="end" @click="emit('launch',p,'view')">仅恢复布局</button><button class="primary" @click="emit('launch',p,'start')">恢复并启动</button><button @click="plans.splice(i,1)">移除</button></div><small>{{p.ids.map((id:string)=>catalog.get(id)?.title||'成员缺失').join('、')}}</small><small>{{p.env.map((item:any)=>item.name+' · '+(item.mode||'继承')).join('　')}}</small></section>
<b>项目模板</b><slot/><small>在工作台保存项目模板，再选择其他项目套用。手动命令需要核对后单独授权。</small>
<div class="bar" v-for="(t,i) in templates" :key="t.name">{{t.name}} · {{t.commands.length}} 个命令<button class="end" @click="emit('template',t)">应用到当前项目</button><button @click="templates.splice(i,1)">移除</button></div>
</template>
<template v-else><input ref="input" placeholder="输入操作、服务名或端口，如 启动 gateway" v-model="q" @input="idx=0" @keydown.down.prevent="move(1)" @keydown.up.prevent="move(-1)" @keydown.enter="!$event.isComposing && !$event.repeat && $event.keyCode!==229 && go(commands[idx])"/>
<div class="cmd-list"><button v-for="(i,n) in commands" :key="i.id+i.op" :id="'cmd'+n" :class="{picked:n===idx}" @click="go(i)"><b>{{i.op}}</b>{{i.title}}<small class="end">{{labels[states[i.id]?.phase||'stopped']}}</small></button></div></template></div></div></template>
<style scoped>.launcher{width:min(740px,90vw);gap:16px}.launcher section{border:1px solid var(--line);padding:14px;border-radius:10px}.launcher small{display:block;margin-top:6px;line-height:1.6}.cmd-list{overflow:auto;max-height:55vh}.cmd-list button{width:100%;padding:12px}.picked{background:var(--tint);color:var(--accent-text)}</style>
