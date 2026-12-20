<script setup lang="ts">
import type { Alert } from './health'
defineProps<{ alerts: Alert[]; java: boolean }>()
const emit = defineEmits(['monitor', 'settings', 'process'])
</script>
<template>
  <details class="health-tip" :class="{ critical: alerts[0].critical }">
    <summary>
      <Icon n="TriangleAlert" /><b>{{ alerts[0].title }}</b
      ><span>{{ alerts[0].detail }}</span
      ><strong v-if="alerts.length > 1">另有 {{ alerts.length - 1 }} 项</strong><Icon n="ChevronDown" />
    </summary>
    <div class="diagnosis">
      <div v-for="a in alerts" :key="a.key">
        <b>{{ a.title }} · {{ a.detail }}</b>
        <p>{{ a.hint }}</p>
      </div>
      <div class="bar">
        <button v-if="java" @click="emit('monitor')">JVM 监控</button
        ><button @click="emit('process')">查看进程树</button
        ><button @click="emit('settings')">调整阈值</button>
      </div>
    </div>
  </details>
</template>
<style scoped>
.health-tip {
  flex: none;
  color: #864709;
  background: #fff6df;
  border: 1px solid #f6db9e;
  border-radius: 9px;
  font-size: 13px;
  margin-bottom: 8px;
  line-height: 1.5;
  font-variant-numeric: tabular-nums;
}
.health-tip.critical {
  color: #a33022;
  background: #fff0eb;
  border-color: #f6c8ba;
}
summary {
  display: flex;
  cursor: pointer;
  align-items: center;
  gap: 9px;
  padding: 7px 11px;
  list-style: none;
}
summary::-webkit-details-marker {
  display: none;
}
summary span {
  flex: 1;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
summary b,
summary strong {
  white-space: nowrap;
}
details[open] summary > :last-child {
  transform: rotate(180deg);
}
.diagnosis {
  padding: 5px 14px 10px;
  max-height: 22vh;
  overflow: auto;
  user-select: text;
}
.diagnosis p {
  margin: 2px 0 9px;
}
.diagnosis button {
  color: inherit;
  background: #ffffff99;
  min-height: 27px;
  font-size: 12px;
}
</style>
