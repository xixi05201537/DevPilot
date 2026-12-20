import assert from 'node:assert/strict'
import { teamExport, teamPreview, envDifference } from '../src/team.ts'
const root = 'D:/Apps/myapp',
  a = root + '|api',
  b = root + '|backend/admin'
const p = {
  root,
  profileConfig: { env: { local: 'TOKEN=private' } },
  groups: [],
  custom: [
    { name: '业务', members: [a, b], depends: { [b]: [a] } },
    { name: 'cross', members: [a, 'D:/Other|web'] },
  ],
  services: [
    { dir: 'api', port: 8080, args: 'private' },
    { dir: 'backend/admin', heap: 768 },
    { dir: 'custom', manual: { command: 'private' } },
  ],
}
const data = teamExport(p),
  raw = JSON.stringify(data)
assert.doesNotMatch(raw, /private|D:|cross|custom/)
const dest = { ...p, root: '/var/dev', custom: [] }
const preview = teamPreview(dest, data)
assert.equal(preview.rules.length, 2)
assert.deepEqual(preview.groups[0].depends['/var/dev|backend/admin'], ['/var/dev|api'])
assert.equal(teamPreview(p, data).groups.length, 0)
assert.throws(() => teamPreview(dest, { ...data, version: 2 }))
assert.throws(() => teamPreview(dest, { ...data, services: [{ dir: '../test', port: null, heap: null }] }))
assert.throws(() => teamPreview(dest, { ...data, services: [{ dir: 'api', port: 65536, heap: null }] }))
assert.throws(() =>
  teamPreview(dest, { ...data, groups: [{ name: 'bad', members: ['api'], depends: { api: ['api'] } }] }),
)
const diff = envDifference({
  dev: 'TOKEN=private\nHOST=foo=bar',
  test: 'TOKEN=private',
  local: 'TOKEN=other',
})
assert.deepEqual(diff[1].labels, ['值 A', '值 B', '值 B'])
assert.doesNotMatch(JSON.stringify(diff), /private|other|foo/)
console.log(
  'PASS team config portability, validation, dependency remapping and masked environment comparison',
)
