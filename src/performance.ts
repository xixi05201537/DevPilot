type Timer = { name: string; status: string; count?: number; sum?: number; max?: number }
export type Pool = {
  name: string
  active?: number
  idle?: number
  max?: number
  pending?: number
  timeouts?: number
  acquire?: number
  samples?: number
}
export type Timing = {
  name: string
  count: number
  total: number
  max?: number
  client: number
  server: number
}
const poolFields: Record<string, Exclude<keyof Pool, 'name'>> = {
  hikaricp_connections_active: 'active',
  hikaricp_connections_idle: 'idle',
  hikaricp_connections_max: 'max',
  hikaricp_connections_pending: 'pending',
  hikaricp_connections_timeout_total: 'timeouts',
  hikaricp_connections_acquire_seconds_count: 'samples',
  hikaricp_connections_acquire_seconds_sum: 'acquire',
  jdbc_connections_active: 'active',
  jdbc_connections_idle: 'idle',
  jdbc_connections_max: 'max',
  druid_active_count: 'active',
  druid_pooling_count: 'idle',
  druid_max_active: 'max',
  druid_wait_thread_count: 'pending',
}

// Keep every label in the series identity. Compute deltas before merging status codes or tags.
export function scrape(lines: string[], time: number) {
  const http = new Map<string, Timer>(),
    sql = new Map<string, Timer>(),
    pools = new Map<string, Pool>()
  let direct: number | undefined
  for (const line of lines) {
    const match = /^([\w:]+)(?:\{(.*)\})?\s+(\S+)/.exec(line)
    if (!match) continue
    const [, key, raw = '', value] = match,
      n = Number(value)
    if (!Number.isFinite(n) || n < 0) continue
    const labels = Object.fromEntries(
      Array.from(raw.matchAll(/(\w+)="((?:[^"\\]|\\.)*)"/g), (m) => [
        m[1],
        m[2].replace(/\\(["\\])/g, '$1'),
      ]).sort(([a], [b]) => a.localeCompare(b)),
    )
    if (key === 'jvm_buffer_memory_used_bytes' && labels.id === 'direct') direct = n / 1048576
    if (Object.hasOwn(poolFields, key)) {
      const source = key.split('_')[0]
      const name =
        ({ hikaricp: 'HikariCP', jdbc: 'JDBC', druid: 'Druid' } as Record<string, string>)[source] +
        ' / ' +
        (labels.pool || labels.name || labels.datasource || '默认')
      const pool: Pool = pools.get(name) ?? { name }
      pool[poolFields[key]] = n
      pools.set(name, pool)
      continue
    }
    const metric =
      /^(http_server_requests|jdbc_query|mybatis_mapper|sql_execution)_seconds_(count|sum|max)$/.exec(key)
    if (!metric) continue
    const web = metric[1] === 'http_server_requests'
    const route = (labels.uri || labels.route || '未知路径').split('?')[0]
    if (web && /(?:^|\/)actuator(?:\/|$)/.test(route)) continue
    const name = web
      ? (labels.method || 'HTTP') + ' ' + route
      : sqlName(labels.mapper || labels.statement || labels.query || labels.sql || labels.name || metric[1])
    const series = metric[1] + JSON.stringify(labels),
      map = web ? http : sql
    const timer: Timer = map.get(series) ?? { name, status: labels.status || '' }
    timer[metric[2] as 'count' | 'sum' | 'max'] = n
    map.set(series, timer)
  }
  return { time, http, sql, pools: [...pools.values()], direct }
}
export type Scrape = ReturnType<typeof scrape>
function accumulate(
  map: Map<string, Timing>,
  name: string,
  count: number,
  total: number,
  max?: number,
  status = '',
) {
  const row: Timing = map.get(name) ?? { name, count: 0, total: 0, client: 0, server: 0 }
  row.count += count
  row.total += total
  if (max != null) row.max = Math.max(row.max ?? 0, max)
  if (status.startsWith('4')) row.client += count
  if (status.startsWith('5')) row.server += count
  map.set(name, row)
}
export function ranked(map: Map<string, Timer>, base?: Map<string, Timer>) {
  const rows = new Map<string, Timing>()
  for (const [id, v] of map) {
    const prev = base?.get(id)
    if (v.count == null || v.sum == null || (prev && (prev.count == null || prev.sum == null))) continue
    const count = v.count - (prev?.count ?? 0),
      seconds = v.sum - (prev?.sum ?? 0)
    if (count <= 0 || seconds < 0) continue
    accumulate(rows, v.name, count, seconds * 1000, v.max == null ? undefined : v.max * 1000, v.status)
  }
  return slowest(rows)
}
function slowest(rows: Map<string, Timing>) {
  return [...rows.values()].sort((a, b) => b.total / b.count - a.total / a.count || b.count - a.count)
}

// Logs are already in the service view. Never forward SQL or its bind values to a server.
function sqlName(input: string) {
  return input
    .replace(
      /'(?:''|\\.|[^'\\])*'|"(?:""|\\.|[^"\\])*"|\/\*.*?\*\/|--.*$|\b(?:0x[\da-f]+|\d+(?:\.\d+)?)\b/gi,
      '?',
    )
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 320)
}
export function sqlLogs(lines: { text: string; seq: number }[], start: number) {
  const rows = new Map<string, Timing>()
  for (const line of lines) {
    if (line.seq <= start || line.text.length > 16384) continue
    const text = line.text
    // Druid, MyBatis-Plus, P6Spy (use the prepared statement when available), log4jdbc.
    const p6 = /\|(\d+(?:\.\d+)?)\|(?:statement|batch)\|[^|]*\|[^|]*\|([^|]*)\|(.*)$/i.exec(text)
    const prefix =
      /(?:slow sql|execute time|cost time|sql time|sql耗时|耗时|\btime(?=[:：]))\s*[:：=]?\s*(\d+(?:\.\d+)?)\s*(?:ms|millis|毫秒)\s*[.,;:：]?\s*(?:.{0,150}?sql\s*[:：=]\s*)?((?:select|update|insert|delete|with|replace|call)\b.*)/i.exec(
        text,
      )
    const suffix =
      !prefix && !p6 && /(?:executed in|耗时|cost|took)/i.test(text)
        ? /\b((?:select|update|insert|delete|with|replace|call)\b.*?)\s*\{?(?:executed in|耗时|cost|took)\s*[:：=]?\s*(\d+(?:\.\d+)?)\s*(?:ms|msec|毫秒)/i.exec(
            text,
          )
        : null
    const ms = Number(p6?.[1] ?? prefix?.[1] ?? suffix?.[2])
    if (!Number.isFinite(ms)) continue
    const sql = p6 ? p6[2].trim() || p6[3] : prefix?.[2] || suffix?.[1] || ''
    const name = sqlName(sql.split(/\s+\[|;\s*$/)[0])
    if (name) accumulate(rows, name, 1, ms, ms)
  }
  return slowest(rows)
}
