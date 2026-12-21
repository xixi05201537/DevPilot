const cpuNumber = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 1, useGrouping: false })

export function formatCpu(value: number | null | undefined, unit = '%') {
  return value != null && Number.isFinite(value) ? cpuNumber.format(value) + unit : '—'
}

export const labels: Record<string, string> = {
  retrying:'等待重启',
  waiting: '等待依赖',
  starting: '正在启动',
  active: '进程已启动',
  running: '运行中',
  unconfirmed: '待确认',
  stopped: '已停止',
  building: '编译中',
  installing: '安装中',
  failed: '已失败',
}

export function phaseHint(phase: string) {
  if (phase === 'retrying') return '异常退出，等待自动重启。点击停止可取消。'
  if (phase === 'waiting') return '正在等待上游服务就绪，可点击停止取消'
  if (phase === 'active') return '进程仍在运行，尚未确认就绪。可设置成功关键词或健康检查。'
  if (phase === 'starting') return '正在等待本次启动的就绪信号'
  if (phase === 'unconfirmed') return '暂时无法确认服务就绪，请检查启动日志和端口。仍在继续检测。'
  if (phase === 'running') return '本次启动已通过就绪检查'
  return labels[phase]
}

export function summary(phases: string[]) {
  const ready = phases.filter((p) => p === 'running').length
  const pending = phases.filter((p) => p === 'starting' || p === 'waiting' || p === 'retrying').length
  const phase = ['failed', 'unconfirmed', 'retrying','waiting', 'starting', 'building', 'installing', 'active', 'running']
    .find((p) => phases.includes(p)) || 'stopped'
  return { ready, pending, phase }
}
