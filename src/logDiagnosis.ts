import { ref, reactive } from 'vue'
import { diagnostics, readEndpoint } from './diagnostics'
import { policyFor, scopeKey, usage, daily, studio } from './studio'

type Row = { text: string; kind: string }
type Report = {
  id: string
  title: string
  source: string
  model: string
  sample: string
  error: string
  answer: string
  pending: boolean
  cancelled: boolean
}
export const drawer = ref<Report>()
export const reportHistory = ref<(Report & { time: number })[]>([])
export function clearReports() {
  reportHistory.value = []
  localStorage.removeItem('reportHistory')
}
export const reports = reactive<Record<string, Report>>({})

// Intersect the actual DOM range with each message, including partially selected
// first/last lines and nested search highlights. Never add hidden or sibling text.
export function readLogSelection(output: HTMLElement) {
  const selection = window.getSelection()
  const range = selection?.rangeCount && !selection.isCollapsed ? selection.getRangeAt(0) : null
  if (range && (!output.contains(range.startContainer) || !output.contains(range.endContainer))) {
    throw Error('请在同一个日志区域内选中文字')
  }
  const lines = []
  for (const span of output.querySelectorAll<HTMLElement>('.line > span')) {
    if (range && !range.intersectsNode(span)) continue
    let text = span.dataset.raw ?? span.textContent ?? ''
    if (range) {
      const part = document.createRange()
      part.selectNodeContents(span)
      if (span.contains(range.startContainer)) part.setStart(range.startContainer, range.startOffset)
      if (span.contains(range.endContainer)) part.setEnd(range.endContainer, range.endOffset)
      text = part.toString()
    }
    const row = span.parentElement!
    if (text.trim())
      lines.push({ text, kind: row.classList.contains('err') ? 'err' : 'out', id: row.dataset.service || '' })
  }
  if (!lines.length) throw Error(range ? '选区内没有日志正文，请重新选择' : '当前筛选没有可分析的日志')
  return { lines, source: range ? '选中日志' : '当前筛选' }
}
export async function diagnose(
  id: string,
  title: string,
  source: string,
  rows: Row[],
  automatic = false,
  question = '',
) {
  const previous = reports[id]
  if (previous?.pending) {
    if (!automatic) drawer.value = previous
    return
  }
  const report = reactive<Report>({
    id,
    title,
    source,
    model: '',
    sample: '',
    error: '',
    answer: '',
    pending: true,
    cancelled: false,
  })
  reports[id] = report
  if (!automatic) drawer.value = report
  try {
    const root = id.slice(0, id.lastIndexOf('|')),
      rule = policyFor(root),
      day = daily(root),
      scope = scopeKey(root)
    if (rule.block) throw Error('该项目已禁止发送日志')
    if (
      !Number.isInteger(rule.limit) ||
      rule.limit < 1 ||
      rule.limit > 80 ||
      !Number.isInteger(rule.calls) ||
      rule.calls < 0
    )
      throw Error('请在 AI 模型中检查行数及请求上限')
    const allowed = rows.filter((l) => !rule.errors || l.kind === 'err' || /error|exception/i.test(l.text))
    const lines = allowed.slice(-rule.limit)
    if (!lines.length) throw Error('项目设置了仅发送错误行，当前范围内没有匹配日志')
    report.source += ' · ' + (allowed.length > lines.length ? '最近 ' : '') + lines.length + ' 行'
    const config = await readEndpoint(scope)
    if (!config) throw Error('请先在 AI 模型中保存连接配置')
    report.model = config.model
    report.sample = await studio<string>('safe', { text: lines.map((l) => l.text).join('\n') })
    if (report.cancelled) throw Error('分析已取消')
    if (rule.block || scope !== scopeKey(root)) throw Error('项目策略已变更，请重新选择日志')
    if ((usage.value[day] || 0) >= rule.calls) throw Error('今日项目请求次数已达上限')
    usage.value[day] = (usage.value[day] || 0) + 1
    const text = question
      ? await studio<string>('safe', {
          text: report.sample.slice(-4200) + '\n上次分析 ' + (previous?.answer || '').slice(0, 2200),
        })
      : report.sample
    report.answer = await diagnostics<string>('analyze', { id, text, automatic, scope, question })
    if (!report.cancelled) {
      reportHistory.value = [
        {
          ...report,
          answer: report.answer.slice(0, 12000),
          sample: report.sample.slice(-6000),
          pending: false,
          time: Date.now(),
        },
        ...reportHistory.value,
      ].slice(0, 20)
    }
  } catch (e) {
    report.error = String(e)
  } finally {
    report.pending = false
  }
}
export async function cancelReport(report: Report) {
  report.cancelled = true
  try {
    await diagnostics('cancel', { id: report.id })
  } catch (e) {
    report.error = String(e)
  }
}
