// Share relative identities and numeric settings only. Never spread imported data onto a project.
type Rule = { dir: string; port: number | null; heap: number | null }
type Combo = { name: string; members: string[]; depends: Record<string, string[]> }
export type Team = { version: 1; services: Rule[]; groups: Combo[] }
const relative = (v: unknown): v is string =>
  typeof v === 'string' &&
  v.length > 0 &&
  v.length < 512 &&
  !/[\x00-\x1f:|]/.test(v) &&
  !v.startsWith('/') &&
  !v.includes('\\') &&
  !v.split('/').some((x) => x === '..' || x === '__proto__' || x === 'constructor' || x === 'prototype')
const normalize = (d: string) => d.replaceAll('\\', '/')
const validName = (v: unknown): v is string =>
  typeof v === 'string' && /^[\p{L}\p{N} ._()（）-]{1,80}$/u.test(v) && v.trim() !== ''
export function teamExport(p: any): Team {
  const services: Rule[] = p.services
    .filter((s: any) => !s.manual && relative(normalize(s.dir)))
    .map((s: any) => ({ dir: normalize(s.dir), port: s.port || null, heap: s.heap || null }))
  const dirs = new Set(services.map((x) => x.dir))
  const local = (key: string) => normalize(key.startsWith(p.root + '|') ? key.slice(p.root.length + 1) : key)
  const groups: Combo[] = []
  for (const g of p.custom || []) {
    const members = g.members.map(local)
    if (!validName(g.name) || !members.length || !members.every((d: string) => dirs.has(d))) continue
    groups.push({
      name: g.name,
      members,
      depends: Object.fromEntries(
        g.members.map((key: string) => [
          local(key),
          (g.depends?.[key] || []).map(local).filter((d: string) => members.includes(d)),
        ]),
      ),
    })
  }
  return { version: 1, services, groups }
}
export function teamPreview(p: any, data: Team) {
  if (
    data?.version !== 1 ||
    !Array.isArray(data.services) ||
    !Array.isArray(data.groups) ||
    data.groups.length > 100 ||
    data.services.length > 1000
  )
    throw Error('无效的团队配置或版本')
  const map = new Map<string, string>(
    p.services.filter((s: any) => !s.manual).map((s: any) => [normalize(s.dir), s.dir]),
  )
  const rules: Rule[] = [],
    groups: Combo[] = [],
    seen = new Set<string>()
  const names = new Set(
    [...p.groups, ...(p.custom || []), ...Object.values(p.groupOverrides || {})].map((g: any) => g?.name),
  )
  for (const r of data.services) {
    const valid = (n: number | null, max: number) => n === null || (Number.isInteger(n) && n > 0 && n <= max)
    if (!relative(r?.dir) || seen.has(r.dir) || !valid(r.port, 65535) || !valid(r.heap, 65536))
      throw Error('重复服务或无效的目录、端口、堆大小')
    seen.add(r.dir)
    const dir = map.get(r.dir)
    if (dir) rules.push({ dir, port: r.port, heap: r.heap })
  }
  const id = (d: string) => p.root + '|' + map.get(d)
  for (const g of data.groups) {
    if (
      !validName(g?.name) ||
      !Array.isArray(g.members) ||
      !g.members.length ||
      g.members.length > 500 ||
      new Set(g.members).size !== g.members.length ||
      !g.members.every(relative)
    )
      throw Error('无效的组合名称或成员')
    if (names.has(g.name) || g.members.some((d) => !map.has(d))) continue
    const depends: Record<string, string[]> = {}
    for (const d of g.members) {
      const list = Object.hasOwn(g.depends || {}, d) ? g.depends[d] : []
      if (!Array.isArray(list) || list.some((dep) => !g.members.includes(dep))) throw Error('无效的组合依赖')
      depends[id(d)] = [...new Set(list.map(id))]
    }
    const members = g.members.map(id),
      pending = new Set(members)
    while (pending.size) {
      const size = pending.size
      for (const key of pending) if (!depends[key].some((x) => pending.has(x))) pending.delete(key)
      if (size === pending.size) throw Error('存在循环依赖')
    }
    groups.push({ name: g.name, members, depends })
    names.add(g.name)
  }
  return { rules, groups, skipped: data.services.length + data.groups.length - rules.length - groups.length }
}
export function envDifference(env: Record<string, string>) {
  const modes = ['local', 'dev', 'test'].map(
    (m) =>
      new Map(
        (env[m] || '')
          .split(/\r?\n/)
          .filter((x) => x.includes('='))
          .map((x) => [x.slice(0, x.indexOf('=')).trim(), x.slice(x.indexOf('=') + 1)]),
      ),
  )
  const keys = [...new Set(modes.flatMap((v) => [...v.keys()]))].sort()
  return keys.map((key) => {
    const values = modes.map((v) => v.get(key))
    return {
      key,
      same: new Set(values).size === 1,
      labels: values.map((v) =>
        v === undefined ? '未设置' : v === '' ? '空值' : '值 ' + String.fromCharCode(65 + values.indexOf(v)),
      ),
    }
  })
}
