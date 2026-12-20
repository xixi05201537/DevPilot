import { computed, reactive, watch } from 'vue'

const key = 'logDisplay'
const defaults = {
  size: 14, spacing: 1.65, time: true, channel: true, compact: false,
  highlight: true, json: false, keywords: '',
}

function read(raw: string | null) {
  const result = { ...defaults }
  try {
    const data = JSON.parse(raw || '{}')
    for (const field of ['time', 'channel', 'compact', 'highlight', 'json'] as const) {
      if (typeof data?.[field] === 'boolean') result[field] = data[field]
    }
    if (Number.isInteger(data?.size)) result.size = clamp(data.size)
    if ([1.35, 1.65, 2].includes(data?.spacing)) result.spacing = data.spacing
    if (typeof data?.keywords === 'string') result.keywords = data.keywords.slice(0, 160)
  } catch { /* Ignore invalid preferences from an older installation. */ }
  return result
}

function clamp(size: number) { return Math.min(26, Math.max(11, size)) }
export const display = reactive(read(localStorage.getItem(key)))
let syncing = false
watch(display, () => {
  if (!syncing) localStorage.setItem(key, JSON.stringify(display))
}, { flush: 'sync' })
window.addEventListener('storage', e => {
  if (e.key !== key) return
  syncing = true
  Object.assign(display, read(e.newValue))
  syncing = false
})
export function resetDisplay() { Object.assign(display, defaults) }
export function zoom(step: number) { display.size = clamp(display.size + step) }
export function zoomWheel(e: WheelEvent) {
  if (!e.ctrlKey && !e.metaKey) return false
  e.preventDefault()
  if (e.deltaY) zoom(-Math.sign(e.deltaY))
  return true
}
export const logStyle = computed(() => ({
  '--log-size': display.size + 'px', '--log-spacing': display.spacing,
}))

export function escapePattern(text: string) {
  return text.replace(/[.*+?^$()|[\]{}\\]/g, '\\$&')
}
export const highlights = computed(() => {
  if (!display.highlight) return null
  const words = display.keywords.split(/[,，]/).map(s => s.trim()).filter(Boolean)
    .sort((a, b) => b.length - a.length).map(escapePattern)
  const rules = [
    words.length ? '(?<custom>' + words.join('|') + ')' : '',
    /(?<failure>\b(?:ERROR|FATAL|SEVERE|FAILED|FAILURE|[\w$]*Exception|[\w$]*Error)\b|Caused by:|失败|异常)/.source,
    /(?<warning>\bWARN(?:ING)?\b|警告)/.source,
    /(?<success>\b(?:STARTED|SUCCESS(?:FUL(?:LY)?)?|READY)\b|启动成功)/.source,
    /(?<info>\bINFO\b)/.source,
    /(?<url>https?:\/\/[^\s<>"']+)/.source,
  ]
  return new RegExp(rules.filter(Boolean).join('|'), 'gi')
})

// Change only whitespace outside strings. Re-serializing would round Java long IDs,
// discard duplicate keys and alter escaped characters.
export function prettyJson(text: string) {
  if (text.length > 16384 || !/[}\]]\s*$/.test(text)) return text
  // Spring lines may include a thread name such as [main] before the payload.
  let start = -1
  for (let i = 0; i < 6; i++) {
    const index = text.slice(start + 1).search(/[\[{]/)
    if (index < 0) return text
    start += index + 1
    try { JSON.parse(text.slice(start)); break } catch {
      if (text[start] === '{' || i === 5) return text
    }
  }
  const body = text.slice(start)
  let depth = 0, result = text.slice(0, start), previous = ''
  for (const [token] of body.matchAll(/"(?:\\.|[^"\\])*"|[^\s{}[\],:"]+|\S/g)) {
    const closing = token === '}' || token === ']'
    if (closing) depth--
    const opened = previous === '{' || previous === '['
    if (previous === ',' || (opened !== closing)) result += '\n' + '  '.repeat(depth)
    if (token === '{' || token === '[') depth++
    result += token === ':' ? ': ' : token
    if (depth > 32 || result.length > 65536) return text
    previous = token
  }
  return result
}
