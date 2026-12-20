import { stored } from './studio'
export const layout = stored('workLayout', { width: 0, height: 0, icons: true })
export const tags = stored<Record<string, { note: string; color: string }>>('serviceTags', {})
export const keys = stored<Record<string, string>>('serviceKeys', {
  启动: 'Alt+S',
  停止: 'Alt+X',
  重启: 'Alt+R',
  清空日志: 'Alt+L',
  日志分析: 'Alt+G',
})
export function shortcutKey(e: KeyboardEvent) {
  return [
    e.metaKey && 'Meta',
    e.ctrlKey && 'Ctrl',
    e.altKey && 'Alt',
    e.shiftKey && 'Shift',
    e.code.replace(/^Key/, ''),
  ]
    .filter(Boolean)
    .join('+')
}
export function assign(e: KeyboardEvent, name: string) {
  if (e.key === 'Backspace') {
    keys.value[name] = ''
    return
  }
  if (!(e.ctrlKey || e.altKey || e.metaKey) || !/^Key[A-Z]$/.test(e.code)) return
  const value = shortcutKey(e)
  if (!Object.values(keys.value).includes(value) && value !== 'Ctrl+K' && value !== 'Meta+K')
    keys.value[name] = value
}
export function resize(e: PointerEvent, width: boolean) {
  const move = (p: PointerEvent) => {
    if (width) layout.value.width = Math.round(Math.max(190, Math.min(innerWidth * 0.38, p.clientX)))
    else layout.value.height = Math.max(74, Math.min(innerHeight * 0.35, p.clientY - top))
  }
  const top = document.querySelector('.metrics')?.getBoundingClientRect().top || 0
  const end = () => {
    window.removeEventListener('pointermove', move)
    window.removeEventListener('pointerup', end)
    window.removeEventListener('pointercancel', end)
  }
  window.addEventListener('pointermove', move)
  window.addEventListener('pointerup', end)
  window.addEventListener('pointercancel', end)
}
