export type LogRow = { seq: number; time: string; text: string; kind: string }
export type Pair = [string, LogRow]
export function trace(text: string) {
  return (
    /(?:trace[_-]?id|request[_-]?id|x-request-id)["']?\s*[:=]\s*["']?([\w.-]{4,128})/i.exec(text)?.[1] ||
    /\[([\da-f]{16,32})\]/i.exec(text)?.[1]
  )
}
export function duration(text: string) {
  const m = /(?:duration|elapsed|cost|took|耗时|time|latency)["']?\s*[:=]?\s*([\d.]+)\s*(ms|s|毫秒|秒)/i.exec(
    text,
  )
  return m ? Number(m[1]) * (/^(s|秒)$/i.test(m[2]) ? 1000 : 1) : 0
}
export function source(text: string) {
  return /([\w$.-]+\.(?:java|kt|go|ts|js|vue|py|php|rs)):(\d+)/.exec(text)?.slice(1)
}
export function sql(text: string) {
  if (!/\b(select|update|insert|delete|Preparing:)\b/i.test(text)) return text
  return text.replace(
    /'(?:''|[^'])*'|"(?:""|[^"])*"|\s+(FROM|WHERE|LEFT JOIN|RIGHT JOIN|INNER JOIN|JOIN|GROUP BY|ORDER BY|HAVING|VALUES|LIMIT|SET|AND|OR)\s+/gi,
    (v, k) => (k ? '\n  ' + k.toUpperCase() + ' ' : v),
  )
}
export function fold(rows: Pair[], compact: boolean) {
  const out: { id: string; l: LogRow; n: number; stack: string[]; trace?: string; ms: number }[] = []
  for (const [id, l] of rows) {
    const prev = out.at(-1)
    if (compact && prev?.id === id) {
      if (/^\s*(?:at [\w.$/]+\(|\.\.\. \d+ more|Suppressed:)/.test(l.text)) {
        prev.stack.push(l.text)
        continue
      }
      if (prev.l.text === l.text && prev.l.kind === l.kind) {
        prev.n++
        continue
      }
      if (/Parameters:/.test(l.text) && /Preparing:/.test(prev.l.text)) {
        prev.stack.push(l.text)
        continue
      }
    }
    out.push({ id, l, n: 1, stack: [], trace: trace(l.text), ms: duration(l.text) })
  }
  return out
}
