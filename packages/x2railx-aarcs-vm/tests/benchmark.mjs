// SPDX-License-Identifier: AGPL-3.0-only
import { spawnSync } from 'node:child_process'
import assert from 'node:assert/strict'
for (const [n, resources] of [
  [100, 3],
  [500, 10],
  [2000, 20],
  [10000, 50],
]) {
  const points = Array.from({ length: n }, (_, id) => ({
    id: id + 1,
    sta: 1,
    pos: [(id % 100) * 20, Math.floor(id / 100) * 20],
    staStyleChain: ['res:' + ((id % resources) + 1)],
  }))
  const staStyles = Array.from({ length: resources }, (_, i) => ({
    id: i + 1,
    code: "register('staStyle',{params:[{name:'r',type:'number',default:5,min:1,max:9}],drawPoint(p,c,f,o){c.beginPath();c.arc(...p.pos,o.r,0,7);c.fill()}})",
  }))
  const input = JSON.stringify({ config: {}, lines: [], points, staStyles })
  const start = performance.now()
  const r = spawnSync(process.execPath, ['dist/cli.mjs'], {
    input,
    encoding: 'utf8',
    maxBuffer: 16777216,
    timeout: 45000,
    env: { ...process.env, AARCS_METRICS: '1' },
  })
  assert.equal(r.status, 0, r.stderr.slice(-500))
  const out = JSON.parse(r.stdout)
  assert.equal(out.bindings.length, n)
  assert.equal(out.metrics.sourceControls, n)
  assert.equal(out.styles.length, resources)
  assert.equal(out.metrics.skipped, 0)
  console.log(
    JSON.stringify({
      n,
      resources,
      ms: Math.round(performance.now() - start),
      styles: out.styles.length,
      peakKiB: Number(r.stderr),
      ...out.metrics,
      approximate: out.diagnostics.reduce((count, d) => count + (d.code === 'PROBE' ? d.count : 0), 0),
    }),
  )
}
