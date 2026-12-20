import { defineComponent, h, type VNode } from 'vue'
import { display, highlights, prettyJson } from './logDisplay'

// Search the unmodified message. A match takes priority over semantic colors.
function renderMessage(text: string, pattern?: RegExp | null) {
  const colors = highlights.value
  if (!colors && !pattern) return text
  const nodes: (VNode | string)[] = []
  function color(part: string) {
    let pos = 0
    if (colors && nodes.length < 300) {
      for (const match of part.matchAll(colors)) {
        if (match.index! > pos) nodes.push(part.slice(pos, match.index))
        const kind = Object.keys(match.groups!).find(key => match.groups![key])
        nodes.push(h('em', { class: 'log-' + kind }, match[0]))
        pos = match.index! + match[0].length
        if (nodes.length >= 300) break
      }
    }
    if (pos < part.length) nodes.push(part.slice(pos))
  }
  let offset = 0
  if (pattern) {
    pattern.lastIndex = 0
    for (const match of text.matchAll(pattern)) {
      if (!match[0]) continue
      color(text.slice(offset, match.index))
      nodes.push(h('mark', match[0]))
      offset = match.index! + match[0].length
      if (nodes.length >= 300) break
    }
  }
  color(text.slice(offset))
  return nodes
}

export default defineComponent({
  props: { text: { type: String, required: true }, pattern: RegExp, wrap: Boolean },
  setup(props) {
    return () => {
      const raw = props.text
      const text = display.json && props.wrap && !props.pattern ? prettyJson(raw) : raw
      return h('span', { 'data-raw': text === raw ? undefined : raw }, renderMessage(text, props.pattern))
    }
  },
})
