import assert from 'node:assert/strict'
import { formatCpu } from '../src/status.ts'

assert.equal(formatCpu(4.3999999999999995), '4.4%')
assert.equal(formatCpu(4.3999999999999995, ''), '4.4')
assert.equal(formatCpu(0.1 + 0.2), '0.3%')
assert.equal(formatCpu(0), '0%')
assert.equal(formatCpu(125.56), '125.6%')
for (const missing of [null, undefined, NaN, Infinity]) assert.equal(formatCpu(missing), '—')
