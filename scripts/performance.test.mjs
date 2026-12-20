import assert from 'node:assert/strict'
import { scrape, ranked, sqlLogs } from '../src/performance.ts'
const before = scrape(
  [
    'http_server_requests_seconds_count{status="200",method="GET",uri="/shop/{id}",} 100',
    'http_server_requests_seconds_sum{status="200",method="GET",uri="/shop/{id}",} 10',
  ],
  1000,
)
const current = scrape(
  [
    'http_server_requests_seconds_count{method="GET",uri="/shop/{id}",status="200"} 104',
    'http_server_requests_seconds_sum{method="GET",uri="/shop/{id}",status="200"} 11',
    'http_server_requests_seconds_count{method="GET",uri="/shop/{id}",status="503"} 1',
    'http_server_requests_seconds_sum{method="GET",uri="/shop/{id}",status="503"} 2',
    'http_server_requests_seconds_max{method="GET",uri="/shop/{id}",status="503"} 2',
    'http_server_requests_seconds_count{method="GET",uri="/actuator/prometheus",status="200"} 7',
    'http_server_requests_seconds_sum{method="GET",uri="/actuator/prometheus",status="200"} 1',
    'hikaricp_connections_active{pool="master"} 9',
    'hikaricp_connections_max{pool="master"} 10',
    'hikaricp_connections_pending{pool="master"} 2',
    'jdbc_connections_idle{name="read"} 2',
    'jdbc_connections_max{name="read"} NaN',
    'jvm_buffer_memory_used_bytes{id="direct"} 1048576',
    'mybatis_mapper_seconds_count{mapper="User.find"} 2',
    'mybatis_mapper_seconds_sum{mapper="User.find"} 0.22',
  ],
  6000,
)
assert.deepEqual(ranked(current.http, before.http), [
  { name: 'GET /shop/{id}', count: 5, total: 3000, client: 0, server: 1, max: 2000 },
])
assert.deepEqual(ranked(before.http, current.http), [])
assert.equal(current.pools[0].pending, 2)
assert.equal(current.pools[1].max, undefined)
assert.equal(current.direct, 1)
assert.equal(ranked(current.sql)[0].total, 220)
const rows = sqlLogs(
  [
    'slow sql 9999 ms. SELECT previous',
    'slow sql 312 millis. SELECT * FROM test WHERE v=1',
    "WARN slow sql 850 ms. SELECT * FROM account WHERE id=42 AND email='private' [42]",
    'Time：80 ms - ID：a.b.C Execute SQL：SELECT foo',
    '42|32|statement|connection 0|jdbc:mysql|SELECT foo WHERE id=?|SELECT foo WHERE id=666',
    'SELECT foo WHERE id=333 {executed in 12 msec}',
    'SELECT no_duration',
    'cost 22ms GET /users',
  ].map((text, seq) => ({ text, seq })),
  0,
)
assert.equal(rows.length, 4)
assert.equal(rows[0].total, 850)
assert.equal(rows.find((x) => x.count === 2).total, 44)
assert.doesNotMatch(JSON.stringify(rows), /private|666|333|previous/)
