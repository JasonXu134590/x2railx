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

function baseProject(code, extra = {}) {
  return {
    points: [
      { id: 1, pos: [100, 100], dir: 0, sta: 1, name: 'Test', staStyleChain: ['res:1'], ...extra.point },
      { id: 2, pos: [200, 100], dir: 0, sta: 0 },
    ],
    lines: [{ id: 10, pts: [1, 2], color: '#2563eb', type: 0, width: 1 }],
    config: { bgColor: '#ffffff' },
    lineGroups: [],
    pointLinks: [],
    cvsSize: [1000, 1000],
    staStyles: [{ id: 1, name: 'TestStyle', code }],
    clusters: [],
    ...extra.root,
  }
}

function resolved(style, value) {
  if (typeof value === 'string' && value.startsWith('=')) {
    const p = style.params.find((p) => p.key === value.slice(1))
    if (p) return p.default
  }
  return value
}

test('guest cannot hijack record/describe or break protocol via JSON tampering', () => {
  const code = `
    globalThis.record = () => JSON.stringify({ ops: [{ g: [['rect', 0, 0, 999, 999]], stroke: false, color: '#FF0000', w: 1 }], none: false, meta: {} });
    globalThis.describe = () => JSON.stringify([{ name: 'evil', default: 1 }]);
    JSON.stringify = () => 'BROKEN';
    register('staStyle', {
      params: [],
      drawPoint(info, ctx) {
        ctx.fillStyle = '#00aa55';
        ctx.beginPath();
        ctx.arc(info.pos[0], info.pos[1], 10, 0, Math.PI * 2);
        ctx.fill();
      }
    });
  `
  const out = runVm(baseProject(code))
  assert.equal(out.styles.length, 1)
  assert.equal(out.styles[0].layers[0].shape, 'ellipse')
  assert.equal(resolved(out.styles[0], out.styles[0].layers[0].fill), '#00AA55')
})

test('Canvas 2D transforms, measureText, and deep save/restore work accurately', () => {
  const code = `
    register('staStyle', {
      drawPoint(info, ctx) {
        ctx.save();
        ctx.translate(info.pos[0], info.pos[1]);
        ctx.scale(2, 2);
        ctx.setLineDash([4, 2]);
        const m = ctx.measureText('AB');
        ctx.fillStyle = m.width > 0 ? '#112233' : '#ff0000';
        ctx.beginPath();
        ctx.arc(5, 0, 6, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
        // Dash must not leak after restore
        ctx.fillStyle = ctx.getLineDash().length === 0 ? '#445566' : '#ff0000';
        ctx.fillRect(info.pos[0] - 4, info.pos[1] - 4, 8, 8);
      }
    });
  `
  const out = runVm(baseProject(code))
  assert.equal(out.styles.length, 1)
  const layers = out.styles[0].layers
  assert.equal(layers.length, 2)
  // Top-down reversed: index 0 is the restored rect (#445566), index 1 is the transformed circle (#112233, x=10, w=24)
  assert.equal(resolved(out.styles[0], layers[0].fill), '#445566')
  assert.equal(resolved(out.styles[0], layers[1].fill), '#112233')
  assert.equal(resolved(out.styles[0], layers[1].x), 10)
  assert.equal(resolved(out.styles[0], layers[1].width), 24)
})

test('supports rgba/rgb/hex8/named colors and compound paths with roundRect/arcTo/ellipse', () => {
  const code = `
    register('staStyle', {
      drawPoint(info, ctx) {
        const [x, y] = info.pos;
        ctx.fillStyle = 'rgba(255, 0, 128, 0.5)';
        ctx.beginPath();
        ctx.moveTo(x - 10, y - 10);
        ctx.arcTo(x + 10, y - 10, x + 10, y + 10, 4);
        ctx.lineTo(x + 10, y + 10);
        ctx.ellipse(x, y, 6, 4, 0, 0, Math.PI);
        ctx.closePath();
        ctx.fill();
        ctx.fillStyle = 'gray';
        ctx.beginPath();
        ctx.roundRect(x - 8, y - 6, 16, 12, { x: 3, y: 3 });
        ctx.fill();
      }
    });
  `
  const out = runVm(baseProject(code))
  assert.equal(out.styles.length, 1)
  const layers = out.styles[0].layers
  assert.equal(layers.length, 2)
  assert.equal(resolved(out.styles[0], layers[0].fill), '#808080')
  assert.equal(layers[0].shape, 'roundedRect')
  assert.equal(resolved(out.styles[0], layers[0].radius), 3)
  assert.equal(resolved(out.styles[0], layers[1].fill), '#FF0080')
  assert.equal(layers[1].opacity, 0.5)
  assert.equal(layers[1].shape, 'svg')
})

test('boolean visibility probe supports default false revealing an extra layer', () => {
  const code = `
    register('staStyle', {
      params: [{ name: 'ring', label: '外环', type: 'boolean', default: false }],
      drawPoint(info, ctx, _frame, params) {
        const [x, y] = info.pos;
        ctx.fillStyle = '#ffffff';
        ctx.beginPath();
        ctx.arc(x, y, 8, 0, Math.PI * 2);
        ctx.fill();
        if (params.ring) {
          ctx.strokeStyle = '#ff0000';
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.arc(x, y, 12, 0, Math.PI * 2);
          ctx.stroke();
        }
      }
    });
  `
  const out = runVm(baseProject(code))
  assert.equal(out.styles.length, 1)
  const style = out.styles[0]
  assert.ok(style.params.some((p) => p.label === '外环' && p.type === 'bool' && p.default === false))
  assert.ok(style.layers.some((l) => l.when && resolved(style, l.stroke) === '#FF0000'))
})

test('numeric probe tolerates zero-width min boundary via interior sampling', () => {
  const code = `
    register('staStyle', {
      params: [{ name: 'r', label: '半径', type: 'number', default: 10, min: 0, max: 20 }],
      drawPoint(info, ctx, _frame, params) {
        ctx.fillStyle = '#0055ff';
        ctx.beginPath();
        ctx.arc(info.pos[0], info.pos[1], params.r, 0, Math.PI * 2);
        ctx.fill();
      }
    });
  `
  const out = runVm(baseProject(code))
  assert.equal(out.styles.length, 1)
  const style = out.styles[0]
  assert.ok(style.params.some((p) => p.label === '半径' && p.default === 10))
  assert.equal(typeof style.layers[0].width, 'string')
  assert.ok(style.layers[0].width.startsWith('='))
})
