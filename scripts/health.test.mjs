import assert from 'node:assert/strict'
import { Detector, defaults } from '../src/health.ts'
const d = new Detector()
const keys = () => d.list.map((a) => a.key).sort()
const sample = { full: 85, young: 1000, seconds: 48, threads: 350, heap: 96, maxHeap: 100 }
for (const t of [0, 2000, 4000, 6000, 8000]) d.process(t, 2400, 200, defaults)
assert.deepEqual(keys(), [])
d.process(10000, 2400, 0, defaults)
assert.deepEqual(keys(), ['memory'])
d.process(12000, 20, 0, defaults)
d.jvm(0, sample, defaults)
assert.deepEqual(keys(), [])
d.jvm(15000, { ...sample, full: 88, seconds: 51 }, defaults)
assert.deepEqual(keys(), ['full', 'gc', 'heap', 'threads'])
const recovered = { ...sample, heap: 40, threads: 55, full: 88, seconds: 51 }
d.jvm(30000, recovered, defaults)
assert.deepEqual(keys(), ['full'])
d.jvm(60000, recovered, defaults)
d.jvm(75000, recovered, defaults)
assert.deepEqual(keys(), [])
d.jvm(90000, { ...recovered, full: 0, seconds: 0 }, defaults)
assert.deepEqual(keys(), [])
for (const t of [100000, 115000])
  d.jvm(t, { ...sample, maxHeap: null, full: null, seconds: null }, { ...defaults, threads: 0 })
assert.deepEqual(keys(), [])
d.resetJvm()
for (const t of [120000, 135000]) d.jvm(t, sample, defaults)
assert.deepEqual(keys(), ['heap', 'threads'])
d.resetJvm()
assert.deepEqual(keys(), [])
console.log('PASS sustained alerts, recovery, GC deltas, counter reset and unavailable JVM readings')
const pressure = new Detector()
const rising = (i, old = 520 + 15 * Math.floor(i / 4)) => ({
  ...sample,
  threads: 12,
  maxHeap: 1000,
  heap: old + 40,
  old,
  young: i,
})
for (let i = 0; i < 20; i++) pressure.jvm(i * 15000, rising(i), defaults)
assert.deepEqual(pressure.list, [])
pressure.jvm(300000, rising(20), defaults)
assert.equal(pressure.list[0].key, 'growth')
pressure.jvm(315000, rising(21, 350), defaults)
assert.deepEqual(pressure.list, [])
pressure.jvm(400000, rising(22), defaults)
assert.equal(pressure.trend.length, 1)
for (const option of ['no-gc', 'recover', 'off', 'unavailable']) {
  const test = new Detector()
  for (let i = 0; i < 40; i++) {
    const value = rising(i)
    if (option === 'no-gc') value.young = 2
    if (option === 'recover' && i % 4 === 0) value.old = 440
    if (option === 'unavailable') value.old = null
    test.jvm(i * 15000, value, option === 'off' ? { ...defaults, growth: 0 } : defaults)
    assert.deepEqual(test.list, [], option)
  }
}
