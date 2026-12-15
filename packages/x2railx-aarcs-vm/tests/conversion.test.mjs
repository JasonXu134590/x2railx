// SPDX-License-Identifier: AGPL-3.0-only
import test from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'

const dot = `register('staStyle',{drawPoint(p,c){
  c.beginPath(); c.arc(...p.pos,6,0,2*Math.PI);c.fillStyle=p.relatedLines[0].color.ref;c.fill()
}})`
function input(code = dot) {
  return {
    config: { staStyleChain: ['res:9'] },
    staStyles: [{ id: 9, name: 'Testing', code }],
    points: [1, 2, 3].map((id, i) => ({ id, sta: 1, pos: [100 * i, 0], name: 'A' + id })),
    lines: [{ id: 5, pts: [1, 2, 3], width: 1, type: 0, color: '#FEFE01', nameShort: 'A' }],
  }
}
function convert(source) {
  const r = spawnSync(process.execPath, ['dist/cli.mjs'], {
    input: JSON.stringify(source),
    encoding: 'utf8',
    timeout: 12000,
    maxBuffer: 16000000,
  })
  assert.equal(r.status, 0, r.stderr.slice(-500))
  return JSON.parse(r.stdout)
}
test('same native geometry shares one resource and keeps route color live', () => {
  const s = input()
  s.points.push({ id: 4, sta: 1, pos: [100, 500] })
  s.lines.push({ id: 7, pts: [4], width: 1, color: '#112233' })
  const p = convert(s)
  assert.equal(p.bindings.length, 4)
  assert.equal(p.styles.length, 1)
  assert.equal(p.styles[0].layers[0].fillMode, 'line')
  assert.equal(p.styles[0].schema, 2)
  assert(!JSON.stringify(p).includes('drawPoint'))
})
test('defer, owner priority, unit parameters and numeric differential', () => {
  const s = input()
  s.staStyles.push({
    id: 10,
    code: `register('staStyle',{params:[{name:'r',label:'Radius',type:'number',default:4,min:1,max:9}],
    drawPoint(p,c,f,o){if(p.id===2)return 'default';c.beginPath();c.arc(...p.pos,o.r,0,7);c.fill()}})`,
  })
  s.lines[0].staStyleChain = ['res:10']
  s.points[2].staStyleParams = { 'res:10': { r: 7 } }
  const p = convert(s)
  assert.equal(p.bindings.length, 3)
  const a = p.bindings[0]
  assert.notEqual(a.style, p.bindings[1].style)
  assert.equal(p.bindings[2].params.source0, 7)
  assert.equal(p.styles[a.style].params[0].label, 'Radius')
  assert.match(p.styles[a.style].layers[0].width, /2 \* source0/)
})
test('cluster axes remain dynamic after separation and rotation', () => {
  const s = input(
    dot.replace(
      "register('staStyle',{",
      `register('staStyle',{drawCluster(p,l){
    const c=l.core;c.lineCap='round';for(const w of [15,11]){
      c.beginPath();c.moveTo(...p.pts[0].pos);c.lineTo(...p.pts[1].pos);c.lineWidth=w;c.stroke()
    }},`,
    ),
  )
  s.clusters = [[1, 2]]
  const p = convert(s),
    cluster = p.bindings.filter((b) => b.cluster)
  assert.equal(cluster.length, 2)
  const l = p.styles[cluster[0].style].layers[0]
  assert.match(l.width, /cluster.span/)
  assert.match(l.rotation, /cluster.axis/)
  assert.equal(p.bindings.filter((b) => !b.cluster).length, 3)
})
test('timeout or unsupported script only affects its own units', () => {
  const s = input()
  s.staStyles.push({ id: 10, code: `register('staStyle',{drawPoint(){while(true){}}})` })
  s.points[0].staStyleChain = ['res:10']
  const p = convert(s)
  assert.equal(p.bindings.length, 3)
  assert(p.notes.some((n) => n.includes('异常')))
})
test('guest cannot see host primitives, arbitrary paint strings are rejected', () => {
  const s = input(`register('staStyle',{drawPoint(p,c){
    if(typeof process!=='undefined'||typeof fetch!=='undefined'||typeof document!=='undefined')throw Error()
    c.fillStyle=p.id===2?"url(bad)":'#ABC';c.fillRect(...p.pos,10,10)
  }})`)
  const p = convert(s)
  assert.deepEqual(
    p.bindings.map((b) => b.id),
    [1, 3],
  )
  assert(!JSON.stringify(p).includes('url('))
})
const lab = '../../../Examples/aarc/staStyleLab/styles/'
test(
  'external lab styles produce editable layers on an unrelated network',
  { skip: !existsSync(lab) },
  () => {
    for (const name of [
      'demo-diamond',
      'style-beijing',
      'style-name-tick',
      'style-line-code-capsule',
      'style-hub-name-box',
    ]) {
      const s = input(JSON.parse(readFileSync(lab + name + '.json')).code)
      s.lines.push({ id: 6, nameShort: 'B', type: 0, width: 1, pts: [2, 3], color: '#09B' })
      s.points[1].staNumberPerLine = { 5: '01', 6: '02' }
      const p = convert(s)
      assert(p.styles.length > 0, name)
      if (name === 'style-line-code-capsule')
        assert(
          p.styles.some((st) =>
            st.layers.some((l) => l.shape === 'stationNumber' && l.codePathId === '=item.id'),
          ),
        )
      if (name === 'style-beijing') assert(p.styles.some((st) => st.params.some((v) => v.type === 'bool')))
    }
  },
)

test('translated and scaled curve masks share a style across hundreds of colors', () => {
  const s = input(`register('staStyle',{drawPoint(p,c){
    const [x,y]=p.pos, r=4+(p.id%17)
    c.beginPath();c.moveTo(x,y);c.quadraticCurveTo(x+r,y-r,x+2*r,y)
    c.lineTo(x+r,y+r);c.closePath();c.fillStyle=p.relatedLines[0].color.ref;c.fill()
  }})`)
  s.points = Array.from({ length: 640 }, (_, i) => ({ id: i + 1, pos: [i * 12.34, i * 0.75], sta: 1 }))
  s.lines = s.points.map(({ id }) => ({
    id: 1000 + id,
    pts: [id],
    color: '#' + (0x224400 + id).toString(16),
  }))
  const p = convert(s)
  assert.equal(p.bindings.length, 640)
  assert.equal(p.styles.length, 1)
  const l = p.styles[0].layers[0]
  assert.equal(l.shape, 'svg')
  assert.equal(l.fillMode, 'line')
  assert(!l.svg.includes('224401'))
  assert.equal(p.bindings[1].params.width0, 12)
})
test('layer values after the common controls become sparse overrides', () => {
  const s = input(`register('staStyle',{drawPoint(p,c){
    for(let i=0;i<10;i++){
      c.fillStyle=i||p.id===1?'#abcdef':'#117722'
      c.fillRect(p.pos[0]+i,p.pos[1]+i,12,i?10:p.id+5)
    }
  }})`)
  const p = convert(s)
  assert.equal(p.styles.length, 1)
  assert.equal(p.bindings[1].params.part9_fill, '#117722')
  assert.equal(p.bindings[2].params.part9_height, 8)
  assert.equal(p.styles[0].layers[9].fill, '=part9_fill')
})
test('arbitrary repeated triangles use live line colors across different line counts', () => {
  const s = input(`register('staStyle',{drawPoint(p,c){
    const n=p.relatedLines.length
    p.relatedLines.forEach((l,i)=>{
      const theta=i*2*Math.PI/n
      c.beginPath()
      for(const [j,[a,b]] of [[4,0],[7,1],[6,3]].entries()){
        const x=p.pos[0]+a*Math.cos(theta)-b*Math.sin(theta)
        const y=p.pos[1]+a*Math.sin(theta)+b*Math.cos(theta)
        if(j)c.lineTo(x,y);else c.moveTo(x,y)
      }
      c.closePath();c.fillStyle=l.color.ref;c.fill()
    })
  }})`)
  s.lines.push({ id: 6, pts: [1, 2, 3], color: '#007766' }, { id: 7, pts: [2], color: '#3344FF' })
  const p = convert(s)
  assert.equal(p.styles.length, 1)
  assert.equal(p.styles[0].layers.length, 2)
  for (const l of p.styles[0].layers) {
    assert.equal(l.fill, '=item.color')
    assert.equal(l.repeat.over, 'lines')
    assert.match(l.when, /passengerLineCount/)
  }
})
test('different curve control points do not get merged by matching bounding boxes', () => {
  const p = convert(
    input(`register('staStyle',{drawPoint(p,c){
    c.beginPath();c.moveTo(...p.pos);c.bezierCurveTo(p.pos[0]+p.id,5,p.pos[0]+5,6,p.pos[0]+10,0);c.closePath();c.fill()
  }})`),
  )
  assert.equal(p.styles.length, 3)
})
