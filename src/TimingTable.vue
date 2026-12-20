<script setup lang="ts">
import { computed } from 'vue'
import type { Timing } from './performance'
const props = defineProps<{ rows: Timing[]; web?: boolean; qps?: number; logs?: boolean }>()
const sum = (key: keyof Pick<Timing, 'count' | 'total' | 'client' | 'server'>) =>
  props.rows.reduce((n, r) => n + r[key], 0)
const count = computed(() => sum('count'))
const ms = (n?: number) => (n == null ? '—' : n.toLocaleString('zh-CN', { maximumFractionDigits: 2 }))
</script>
<template>
  <div class="summary-line">
    <span v-if="web"
      >QPS <b>{{ qps?.toFixed(2) ?? '—' }}</b></span
    >
    <span
      >{{ web ? '请求' : '执行' }} <b>{{ count }}</b> 次</span
    >
    <span
      >平均 <b>{{ count ? ms(sum('total') / count) : '—' }}</b> ms</span
    >
    <template v-if="web"
      ><span
        >4xx <b>{{ sum('client') }}</b></span
      ><span
        >5xx <b>{{ sum('server') }}</b></span
      ></template
    >
    <span v-else
      >总耗时 <b>{{ ms(sum('total')) }}</b> ms</span
    >
  </div>
  <table v-if="rows.length" class="timings">
    <thead>
      <tr>
        <th>{{ web ? '慢接口排行' : 'SQL 耗时排行' }} · 前 50</th>
        <th>次数</th>
        <th>平均 ms ↓</th>
        <th>{{ logs ? '最慢' : '近期峰值' }} ms</th>
        <th v-if="web">4xx / 5xx</th>
        <th v-else>总计 ms</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="r in rows.slice(0, 50)" :key="r.name">
        <td>
          <code>{{ r.name }}</code>
        </td>
        <td>{{ r.count }}</td>
        <td>
          <b>{{ ms(r.total / r.count) }}</b
          ><i :style="{ width: (r.total / r.count / (rows[0].total / rows[0].count || 1)) * 100 + '%' }" />
        </td>
        <td>{{ ms(r.max) }}</td>
        <td>{{ web ? r.client + ' / ' + r.server : ms(r.total) }}</td>
      </tr>
    </tbody>
  </table>
  <p v-else>此区间没有新增记录。</p>
</template>
<style scoped>
.summary-line {
  display: flex;
  align-items: baseline;
  gap: 20px;
  flex-wrap: wrap;
  margin: 12px 0;
  color: var(--mut);
  font-size: 13px;
}
.summary-line b {
  font-size: 18px;
  font-weight: 600;
  color: var(--ink);
}
.timings :is(th, td) {
  text-align: right;
  padding: 6px 10px;
  height: 36px;
  font-size: 13px;
}
.timings :is(th, td):first-child {
  text-align: left;
  white-space: normal;
  overflow-wrap: anywhere;
  width: 53%;
}
.timings code {
  user-select: text;
  font:
    13px/1.5 Consolas,
    monospace;
}
.timings tr:hover {
  background: var(--soft);
}
.timings i {
  display: block;
  height: 3px;
  background: var(--accent-text);
  border-radius: 2px;
  margin: 3px 0 0 auto;
}
</style>
