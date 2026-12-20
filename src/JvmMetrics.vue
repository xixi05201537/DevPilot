<script setup lang="ts">
import { computed } from 'vue'
import type { Health } from './useHealth'
const props = defineProps<{ state?: Health }>()
const emit = defineEmits(['refresh', 'inspect'])
const metrics = computed(() => props.state?.metrics)
const time = (ms: number) => new Date(ms).toLocaleTimeString('zh-CN', { hour12: false })
</script>
<template>
  <div class="bar jvm-bar">
    <small v-if="!state">Java 服务就绪后开始采样。</small>
    <template v-else
      ><small
        >PID {{ state.pid }} · 约每 5 秒采样 <span v-if="state.time">· 上次成功 {{ time(state.time) }}</span
        ><span v-else-if="state.loading">· 正在读取…</span></small
      >
      <button class="end" :aria-busy="state.loading" @click="emit('refresh')">
        <Icon n="RefreshCw" />刷新
      </button>
      <button :disabled="state.inspecting" @click="emit('inspect')">
        {{ state.inspecting ? '检查中…' : '检查线程' }}
      </button></template
    >
  </div>
  <p v-if="state?.error" class="error">采样失败，已暂停 JVM 告警。{{ state.error }}</p>
  <div v-if="metrics" class="stats-row">
    <div>
      <small>堆已用 / 上限 MB</small
      ><strong
        >{{ metrics.heap == null ? '—' : Math.round(metrics.heap) }} / {{ metrics.maxHeap ?? '—' }}</strong
      >
    </div>
    <div
      v-for="(name, key) in { threads: '线程数', young: 'Young GC', full: 'Full GC', seconds: 'GC 总秒数' }"
      :key="key"
    >
      <small>{{ name }}</small
      ><strong>{{ key === 'seconds' ? (metrics.seconds?.toFixed(2) ?? '—') : (metrics[key] ?? '—') }}</strong>
    </div>
  </div>
  <small v-if="metrics">缺失指标以 — 显示，不参与判定。GC 为进程累计数据，提示按近期增量判断。</small>
  <p v-if="state?.inspectionError" class="error">{{ state.inspectionError }}</p>
  <p v-if="state?.inspection" class="thread-result">
    {{ time(state.inspection.time) }} 线程快照 · {{ state.inspection.blocked }} 个线程阻塞 ·
    {{ state.inspection.deadlock ? '检测到死锁' : '本次未发现死锁' }}<br /><small
      >阻塞可能来自短时锁竞争。可再次检查，确认是否持续。</small
    >
  </p>
</template>
<style scoped>
.jvm-bar,
.stats-row {
  font-variant-numeric: tabular-nums;
}
.jvm-bar {
  flex-wrap: wrap;
}
.thread-result {
  font-size: 14px;
  line-height: 1.7;
}
</style>
