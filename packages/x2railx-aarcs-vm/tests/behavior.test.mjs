// SPDX-License-Identifier: AGPL-3.0-only
import test from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
export function convert(body, reverse = false, params = [], n = 3, extra = {}) {
  const points = Array.from({ length: n }, (_, i) => ({ id: i + 1, sta: 1, pos: [100 * i, 0] }))
  const lines = [{ id: 20, pts: points.map((p) => p.id), width: 1, type: 0, color: '#123456' }]
  const code = "register('staStyle',{params:" + JSON.stringify(params) + ',drawPoint(p,c,f,o){' + body + '}})'
  const input = {
    config: { staStyleChain: ['res:9'] },
    staStyles: [{ id: 9, code }],
    points: reverse ? points.reverse() : points,
    lines,
    ...extra,
  }
  const r = spawnSync(process.execPath, ['dist/cli.mjs'], {
    input: JSON.stringify(input),
    encoding: 'utf8',
    timeout: 10000,
  })
  assert.equal(r.status, 0, r.stderr.slice(-500))
  return JSON.parse(r.stdout)
}
const radius = { name: 'r', type: 'number', default: 4, min: 1, max: 9 }
const circle = (r) => 'c.beginPath();c.arc(...p.pos,' + r + ',0,7);c.fill()'
test('equal circles may have different editing behavior', () => {
  for (const rev of [false, true]) {
    const out = convert(circle('p.id===1?o.r:4'), rev, [radius])
    for (const b of out.bindings)
      assert.equal(
        out.styles[b.style].params.some((p) => p.key === 'source0'),
        b.id === 1,
      )
    assert.equal(out.bindings.length, 3)
  }
})
test('bad points do not disable a resource', () => {
  for (const rev of [false, true]) {
    const out = convert("if(p.id<=8)throw Error('data');" + circle(5), rev, [], 12)
    assert.deepEqual(
      out.bindings.map((b) => b.id).sort((a, b) => a - b),
      [9, 10, 11, 12],
    )
    assert.equal(out.diagnostics.find((d) => d.code === 'SCRIPT_DRAW').count, 8)
  }
})
test('quadratic radius and coupled parameters survive independent edits', () => {
  for (const expr of ['o.r*o.r', 'o.r*o.s', 'o.r+o.s']) {
    const out = convert(
      circle(expr),
      false,
      expr.includes('o.s') ? [radius, { ...radius, name: 's', default: 3 }] : [radius],
    )
    const st = out.styles[0],
      w = st.layers[0].width
    assert.match(w, /source0/)
    if (expr.includes('o.s')) assert.match(w, /source1/)
    // Only evaluate the numeric grammar emitted by this controlled test fixture.
    assert.match(w.slice(1).replace(/source[01]/g, ''), /^[0-9.+* ()-]+$/)
    const width = Function('source0', 'source1', 'return ' + w.slice(1))
    for (const [r, s] of [
      [4, 3],
      [1.3, 5.2],
      [8.5, 7.5],
    ])
      assert.ok(
        Math.abs(width(r, s) - 2 * (expr === 'o.r*o.r' ? r * r : expr === 'o.r*o.s' ? r * s : r + s)) < 0.002,
      )
  }
})
test('dashes and offsets survive as numeric SVG masks', () => {
  const out = convert(
    'c.setLineDash([2,4]);c.lineDashOffset=1;c.beginPath();c.moveTo(...p.pos);c.lineTo(p.pos[0]+20,0);c.stroke()',
  )
  assert.match(out.styles[0].layers[0].svg, /stroke-dasharray=.*stroke-dashoffset=/)
})
test('gradient and clipping fallbacks are visible in diagnostics', () => {
  const out = convert(
    "const g=c.createLinearGradient(0,0,10,0);g.addColorStop(0,'red');g.addColorStop(1,'blue');c.fillStyle=g;c.clip();" +
      circle(5),
  )
  assert.equal(out.bindings.length, 3)
  assert.deepEqual(out.diagnostics.find((d) => d.code === 'APPROXIMATE').pointIds, [1, 2, 3])
})
test('only unanimously colored straight connections change the global paint', () => {
  const run = (color) =>
    convert('', false, [], 3, {
      pointLinks: [
        { type: 0, pts: [1, 2] },
        { type: 0, pts: [2, 3] },
      ],
      staStyles: [
        {
          id: 9,
          code:
            "register('staStyle',{drawLink(l,{body:c}){c.strokeStyle=" +
            color +
            ';c.beginPath();c.moveTo(...l.pts[0]);c.lineTo(...l.pts[1]);c.stroke()}})',
        },
      ],
    })
  assert.equal(run("'red'").interchangeColor, '#FF0000')
  assert.equal(run("l.endIds[0]===1?'red':'blue'").interchangeColor, undefined)
})
test('speculative draws cannot affect subsequent base recordings', () => {
  const out = convert('if(o.r!==4)globalThis.probed=true;' + circle('globalThis.probed?7:o.r'), false, [
    radius,
  ])
  assert.equal(out.bindings.length, 3)
  assert.equal(out.styles.length, 1)
  assert.equal(out.styles[0].params.find((p) => p.key === 'width0').default, 8)
})
test('linear gradients, even-odd fills and rectangular clipping survive without tint', () => {
  const out = convert(
    "const g=c.createLinearGradient(...p.pos,p.pos[0]+10,0);g.addColorStop(0,'red');g.addColorStop(1,'blue');c.fillStyle=g;c.beginPath();c.rect(...p.pos,5,5);c.clip();c.beginPath();c.rect(...p.pos,10,10);c.fill('evenodd')",
  )
  const l = out.styles[0].layers[0]
  assert.equal(l.fill, 'none')
  for (const token of ['linearGradient', '#FF0000', '#0000FF', 'clipPath', 'evenodd'])
    assert.ok(l.svg.includes(token), token)
})
test('connected clusters respect priority and dotted links block propagation', () => {
  for (const type of [0, 1, 2, 3]) {
    const lines = [
      {
        id: 11,
        pts: [1, 2],
        staStyleChain: ['res:9'],
        staStylePriority: 5,
        staStyleChainSpread: { 'res:9': 'link' },
      },
      {
        id: 12,
        pts: [3],
        staStyleChain: ['res:10'],
        staStylePriority: 9,
        staStyleChainSpread: { 'res:10': 'link' },
      },
    ]
    const staStyles = [9, 10].map((id) => ({
      id,
      name: 'S' + id,
      code: "register('staStyle',{drawPoint(p,c){" + circle(id) + '}})',
    }))
    const out = convert('', false, [], 3, {
      lines,
      staStyles,
      clusters: [[1, 2]],
      pointLinks: [{ type, pts: [2, 3] }],
    })
    const one = out.bindings.find((b) => b.id === 1 && !b.cluster)
    assert.ok(out.styles[one.style].name.startsWith(type < 2 ? 'S10' : 'S9'))
  }
})
test('cluster slots defer independently and respect explicit empty slots', () => {
  const out = convert('', false, [], 3, {
    clusters: [[1, 2]],
    config: { staStyleChain: ['res:9', 'res:10'] },
    staStyles: [
      {
        id: 9,
        code: "register('staStyle',{drawCluster(p,c){c.body.fillRect(45,0,10,10);c.top.drawNothing()}})",
      },
      {
        id: 10,
        code: "register('staStyle',{drawCluster(p,c){c.carpet.fillRect(40,0,20,20);c.body.fillRect(42,0,16,16);c.top.fillRect(48,0,4,4)}})",
      },
    ],
  })
  const st = out.styles[out.bindings.find((b) => b.cluster).style]
  assert.equal(st.layers.length, 2)
  assert.deepEqual(
    st.layers.map((l) => st.params.find((p) => '=' + p.key === l.width).default),
    [10, 20],
  )
})
test('minimum radius is retained on both sides of the threshold', () => {
  const out = convert(circle('Math.max(o.r,4)'), false, [radius])
  assert.match(out.styles[0].layers[0].width, /^=max\(8,2 \* source0/)
})
test('radial color stops are preserved', () => {
  const out = convert(
    "const g=c.createRadialGradient(...p.pos,0,...p.pos,5);g.addColorStop(0,'red');g.addColorStop(1,'blue');c.fillStyle=g;" +
      circle(5),
  )
  assert.match(out.styles[0].layers[0].svg, /radialGradient.*#FF0000.*#0000FF/)
})
test('many differing later layers split into templates instead of losing overrides', () => {
  const out = convert('for(let i=0;i<60;i++){c.fillRect(...p.pos,p.id===1?5:10,8)}')
  assert.equal(out.bindings.length, 3)
  assert.equal(out.styles.length, 2)
  assert.equal(out.styles[out.bindings[1].style].layers.at(-1).width, 10)
})
test('unsupported image effects are reported for their original points', () => {
  const out = convert('if(p.id===2)c.drawImage({},0,0);' + circle(5))
  assert.equal(out.bindings.length, 3)
  assert.deepEqual(out.diagnostics.find((d) => d.code === 'IMAGE').pointIds, [2])
})
