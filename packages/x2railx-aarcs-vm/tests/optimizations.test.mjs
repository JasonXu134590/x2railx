// SPDX-License-Identifier: AGPL-3.0-only
import test from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { dirname, join } from 'node:path'

const cli = join(dirname(fileURLToPath(import.meta.url)), '../dist/cli.mjs')

function runVm(input) {
  const res = spawnSync(process.execPath, [cli], {
    input: JSON.stringify(input),
    encoding: 'utf8',
    timeout: 20000,
  })
  assert.equal(res.status, 0, `VM exited with ${res.status}: ${res.stderr}`)
  return JSON.parse(res.stdout)
}

function project(code, extra = {}) {
  return {
    points: [
      { id: 1, pos: [100, 100], dir: 0, sta: 1, name: 'Test', staStyleChain: ['res:1'], ...extra.point },
      { id: 2, pos: [200, 100], dir: 0, sta: 0 },
    ],
    lines: [{ id: 10, pts: [1, 2], color: '#2563eb', type: 0, width: 1, nameShort: 'L1' }],
    config: { bgColor: '#ffffff' },
    lineGroups: [],
    pointLinks: [],
    cvsSize: [2000, 2000],
    staStyles: [{ id: 1, name: 'OptStyle', code }],
    clusters: [],
    ...extra.root,
  }
}

test('CSS font string parsing and textAlign anchor adjustment work accurately', () => {
  const code = `
    register('staStyle', {
      drawPoint(p, c) {
        c.fillStyle = '#111111';
        c.font = 'bold 18px sans-serif';
        c.textAlign = 'left';
        c.textBaseline = 'middle';
        c.fillText('L1', p.pos[0], p.pos[1]);
      }
    });
  `
  const out = runVm(project(code))
  assert.equal(out.styles.length, 1)
  const st = out.styles[0]
  const layer = st.layers[0]
  assert.equal(layer.shape, 'lineCode')
  const fontSize = st.params.find((p) => '=' + p.key === layer.fontSize)?.default ?? layer.fontSize
  const x = st.params.find((p) => '=' + p.key === layer.x)?.default ?? layer.x
  assert.equal(fontSize, 18)
  assert.ok(x > 0, `expected left-aligned text center x > 0, got ${x}`)
})

test('gradient color stops resolve $colorRef line colors', () => {
  const code = `
    register('staStyle', {
      drawPoint(p, c) {
        const g = c.createLinearGradient(p.pos[0] - 10, p.pos[1], p.pos[0] + 10, p.pos[1]);
        g.addColorStop(0, p.relatedLines[0].color.ref);
        g.addColorStop(1, '#ffffff');
        c.fillStyle = g;
        c.beginPath();
        c.arc(p.pos[0], p.pos[1], 10, 0, Math.PI * 2);
        c.fill();
      }
    });
  `
  const out = runVm(project(code))
  assert.equal(out.styles.length, 1)
  assert.match(out.styles[0].layers[0].svg, /linearGradient.*#2563EB.*#FFFFFF/)
})

test('rotated roundRect preserves rounded corners via bezier curves', () => {
  const code = `
    register('staStyle', {
      drawPoint(p, c) {
        c.save();
        c.translate(p.pos[0], p.pos[1]);
        c.rotate(Math.PI / 6);
        c.fillStyle = '#00aa55';
        c.beginPath();
        c.roundRect(-12, -8, 24, 16, 4);
        c.fill();
        c.restore();
      }
    });
  `
  const out = runVm(project(code))
  assert.equal(out.styles.length, 1)
  const l = out.styles[0].layers[0]
  assert.equal(l.shape, 'svg')
  assert.match(l.svg, /C[0-9.-]+/, 'expected cubic bezier corners in rotated roundRect SVG')
})

test('multiple default-false boolean switches independently reveal extra layers', () => {
  const code = `
    register('staStyle', {
      params: [
        { name: 'ring', label: '外环', type: 'boolean', default: false },
        { name: 'dot', label: '中心点', type: 'boolean', default: false }
      ],
      drawPoint(p, c, _f, o) {
        c.fillStyle = '#ffffff';
        c.beginPath(); c.arc(p.pos[0], p.pos[1], 10, 0, Math.PI * 2); c.fill();
        if (o.ring) {
          c.strokeStyle = '#ff0000'; c.lineWidth = 2;
          c.beginPath(); c.arc(p.pos[0], p.pos[1], 14, 0, Math.PI * 2); c.stroke();
        }
        if (o.dot) {
          c.fillStyle = '#0000ff';
          c.beginPath(); c.arc(p.pos[0], p.pos[1], 3, 0, Math.PI * 2); c.fill();
        }
      }
    });
  `
  const out = runVm(project(code))
  assert.equal(out.styles.length, 1)
  const st = out.styles[0]
  assert.ok(st.params.some((p) => p.label === '外环' && p.type === 'bool'))
  assert.ok(st.params.some((p) => p.label === '中心点' && p.type === 'bool'))
  assert.equal(st.layers.filter((l) => l.when).length, 2)
})

test('enum parameter switching layer shapes compiles into guarded choice branches', () => {
  const code = `
    register('staStyle', {
      params: [{
        name: 'kind',
        label: '形状',
        type: 'enum',
        default: 'circle',
        options: [
          { value: 'circle', label: '圆' },
          { value: 'rect', label: '方' }
        ]
      }],
      drawPoint(p, c, _f, o) {
        c.fillStyle = '#224466';
        if (o.kind === 'circle') {
          c.beginPath(); c.arc(p.pos[0], p.pos[1], 8, 0, Math.PI * 2); c.fill();
        } else {
          c.fillRect(p.pos[0] - 8, p.pos[1] - 6, 16, 12);
        }
      }
    });
  `
  const out = runVm(project(code))
  assert.equal(out.styles.length, 1)
  const st = out.styles[0]
  assert.ok(st.params.some((p) => p.type === 'choice' && p.default === 'circle'))
  assert.ok(st.layers.some((l) => l.shape === 'ellipse' && l.when === "source0 == 'circle'"))
  assert.ok(st.layers.some((l) => l.shape === 'roundedRect' && l.when === "source0 == 'rect'"))
  assert.equal(
    out.diagnostics.filter((d) => d.code === 'PROBE').length,
    0,
  )
})

test('double-sided clamp and trigonometric polar offset expressions are fitted', () => {
  const clampCode = `
    register('staStyle', {
      params: [{ name: 'r', type: 'number', default: 5, min: 1, max: 9 }],
      drawPoint(p, c, _f, o) {
        const r = Math.min(7, Math.max(3, o.r));
        c.beginPath(); c.arc(p.pos[0], p.pos[1], r, 0, Math.PI * 2); c.fill();
      }
    });
  `
  const clampOut = runVm(project(clampCode))
  assert.match(clampOut.styles[0].layers[0].width, /^=clamp\(2 \* source0 \+ 0,6,14\)$/)

  const trigCode = `
    register('staStyle', {
      params: [{ name: 'deg', type: 'number', default: 30, min: 0, max: 360 }],
      drawPoint(p, c, _f, o) {
        const rad = o.deg * Math.PI / 180;
        c.beginPath();
        c.arc(p.pos[0] + 20 * Math.cos(rad), p.pos[1] + 20 * Math.sin(rad), 5, 0, Math.PI * 2);
        c.fill();
      }
    });
  `
  const trigOut = runVm(project(trigCode))
  assert.match(trigOut.styles[0].layers[0].x, /cos\(source0\)/)
  assert.match(trigOut.styles[0].layers[0].y, /sin\(source0\)/)
})

test('rotated non-square rectangle becomes native roundedRect instead of SVG', () => {
  const code = `
    register('staStyle', {
      drawPoint(p, c) {
        c.save();
        c.translate(p.pos[0], p.pos[1]);
        c.rotate(Math.PI / 6);
        c.fillStyle = '#334455';
        c.fillRect(-15, -6, 30, 12);
        c.restore();
      }
    });
  `
  const out = runVm(project(code))
  const l = out.styles[0].layers[0]
  assert.equal(l.shape, 'roundedRect')
  assert.equal(l.svg, undefined)
})

test('large cluster beyond 1000px succeeds within cluster extent budget', () => {
  const code = `
    register('staStyle', {
      drawPoint(p, c) {
        c.fillStyle = '#333333';
        c.beginPath(); c.arc(p.pos[0], p.pos[1], 6, 0, Math.PI * 2); c.fill();
      },
      drawCluster(cl, layers) {
        const c = layers.core;
        c.strokeStyle = '#333333';
        c.lineCap = 'round';
        c.lineWidth = 20;
        c.beginPath();
        c.moveTo(...cl.pts[0].pos);
        c.lineTo(...cl.pts[1].pos);
        c.stroke();
      }
    });
  `
  const out = runVm(
    project(code, {
      root: {
        points: [
          { id: 1, pos: [100, 100], dir: 0, sta: 1, staStyleChain: ['res:1'] },
          { id: 2, pos: [1600, 100], dir: 0, sta: 1, staStyleChain: ['res:1'] },
        ],
        clusters: [[1, 2]],
      },
    }),
  )
  assert.ok(out.bindings.some((b) => b.cluster))
  assert.equal(out.metrics.skipped, 0)
})

test('non-contiguous line counts and SVG layers merge into auto-switch style', () => {
  const code = `
    register('staStyle', {
      drawPoint(p, c) {
        c.fillStyle = '#223344';
        if (p.relatedLines.length === 1) {
          c.beginPath(); c.arc(p.pos[0], p.pos[1], 6, 0, Math.PI * 2); c.fill();
        } else {
          c.beginPath();
          c.moveTo(p.pos[0], p.pos[1] - 10);
          c.lineTo(p.pos[0] + 10, p.pos[1] + 8);
          c.lineTo(p.pos[0] - 10, p.pos[1] + 8);
          c.closePath();
          c.fill();
        }
      }
    });
  `
  const out = runVm(
    project(code, {
      root: {
        points: [
          { id: 1, pos: [0, 0], dir: 0, sta: 1, staStyleChain: ['res:1'] },
          { id: 2, pos: [100, 0], dir: 0, sta: 1, staStyleChain: ['res:1'] },
        ],
        lines: [
          { id: 10, pts: [1, 2], color: '#ff0000', type: 0, width: 1 },
          { id: 11, pts: [2], color: '#00ff00', type: 0, width: 1 },
          { id: 12, pts: [2], color: '#0000ff', type: 0, width: 1 },
        ],
      },
    }),
  )
  assert.equal(out.styles.length, 1)
  const st = out.styles[0]
  assert.ok(st.params.some((p) => p.key === 'appearance' && p.default === 'auto'))
  assert.ok(st.layers.some((l) => l.when.includes('passengerLineCount <= 1')))
  assert.ok(st.layers.some((l) => l.when.includes('passengerLineCount >= 2')))
})

test('meta.noStaName is preserved on bindings and probe cache cuts multi-param probes', () => {
  const code = `
    register('staStyle', {
      params: [
        { name: 'w', type: 'number', default: 12, min: 4, max: 30 },
        { name: 'h', type: 'number', default: 8, min: 4, max: 30 },
        { name: 'c', type: 'color', default: '#112233' }
      ],
      meta() { return { noStaName: true, noLeader: true }; },
      drawPoint(p, c, _f, o) {
        c.fillStyle = o.c;
        c.fillRect(p.pos[0] - o.w / 2, p.pos[1] - o.h / 2, o.w, o.h);
      }
    });
  `
  const points = Array.from({ length: 20 }, (_, i) => ({
    id: i + 1,
    pos: [i * 40, 0],
    dir: 0,
    sta: 1,
    staStyleChain: ['res:1'],
  }))
  const out = runVm(project(code, { root: { points, lines: [] } }))
  assert.equal(out.styles.length, 1)
  assert.equal(out.bindings.length, 20)
  assert.ok(out.bindings.every((b) => b.noStaName === true && b.noLeader === true))
  // First station: 4 + 4 + 2 = 10 probes; remaining 19 stations: 1 verify probe each = 29 probes total.
  assert.ok(out.metrics.probes <= 35, `expected <= 35 probes with cache, got ${out.metrics.probes}`)
})
