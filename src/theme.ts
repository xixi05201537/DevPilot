import { ref, watchEffect } from 'vue'

export const themes = {
  default: '默认深蓝', cloud: '云白', mist: '雾蓝',
  sage: '护眼绿', sakura: '樱花粉', midnight: '深夜',
}
type Theme = keyof typeof themes | 'custom'
const key = 'devpilot-theme'
const paletteKey = 'devpilot-palette'
const defaults = { side: '#2c2947', surface: '#faf9ff', accent: '#7252bb' }
export const channels = { side: '侧栏背景', surface: '工作区背景', accent: '强调色' }
export const theme = ref<Theme>('default')
export const palette = ref({ ...defaults })
const validColor = (value: string) => /^#[0-9a-f]{6}$/i.test(value)
function readSettings() {
  const value = localStorage.getItem(key)
  theme.value = value && (value === 'custom' || Object.hasOwn(themes, value)) ? value as Theme : 'default'
  try {
    const colors = JSON.parse(localStorage.getItem(paletteKey) || '{}')
    const {side, surface, accent} = colors
    if ([side, surface, accent].every(validColor)) {
      palette.value = {side, surface, accent}
      return
    }
  } catch { /* Fall back to the initial palette for malformed settings. */ }
  palette.value = { ...defaults }
}
export function chooseTheme(value: Theme) {
  localStorage.setItem(key, value)
  theme.value = value
}
export function setColor(channel: keyof typeof defaults, value: string) {
  if (!validColor(value)) return
  palette.value[channel] = value
  localStorage.setItem(paletteKey, JSON.stringify(palette.value))
  chooseTheme('custom')
}
export function resetPalette() {
  palette.value = { ...defaults }
  localStorage.removeItem(paletteKey)
}
// Use relative luminance to pick a legible foreground independently for each surface.
function luminance(hex: string) {
  const [r,g,b] = [1,3,5].map(i => {
    const n = parseInt(hex.slice(i,i+2),16) / 255
    return n <= 0.04045 ? n / 12.92 : ((n+0.055)/1.055)**2.4
  })
  return 0.2126*r + 0.7152*g + 0.0722*b
}
function ink(hex: string) {
  return luminance(hex) > 0.179 ? '#090f18' : '#ffffff'
}
readSettings()
watchEffect(() => {
  const el = document.documentElement
  el.dataset.theme = theme.value
  const {side, surface, accent} = palette.value
  el.dataset.customDark = String(theme.value==='custom' && ink(surface)==='#ffffff')
  el.dataset.customSideDark = String(theme.value==='custom' && ink(side)==='#ffffff')
  for (const [k,v] of Object.entries({side, surface, accent})) {
    el.style.setProperty('--custom-'+k, v)
    el.style.setProperty('--custom-'+k+'-ink', ink(v))
  }
})
window.addEventListener('storage', e => {
  if (e.key === key || e.key === paletteKey || !e.key) readSettings()
})
