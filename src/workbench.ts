import { reactive, watch } from 'vue'

export const workbench = reactive({
  interval: 450,
  visibleLines: 1200,
  compact: false,
  background: true,
  ...JSON.parse(localStorage.getItem('workbench') || '{}'),
} as { interval: number; visibleLines: number; compact: boolean; background: boolean })
watch(workbench, value => localStorage.setItem('workbench', JSON.stringify(value)))
