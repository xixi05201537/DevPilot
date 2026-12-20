import { strict as assert } from 'node:assert'
import { fold, trace, duration, source, sql } from '../src/logTools.ts'
assert.equal(trace('{"traceId":"abcdef01"}'), 'abcdef01')
assert.equal(duration('cost: 2.25s'), 2250)
assert.deepEqual(source('at o.Order(Order.java:78)'), ['Order.java', '78'])
assert.ok(sql("select 'x from t' from foo where x=1").includes("'x from t'"))
const rows = ['failure', '  at foo(Bar.java:33)', 'next', 'next'].map((text, seq) => ['a', { text, seq }])
assert.equal(fold(rows, true)[0].stack.length, 1)
assert.equal(fold(rows, true)[1].n, 2)
assert.equal(fold(rows, false).length, 4)
console.log('log checks passed')
