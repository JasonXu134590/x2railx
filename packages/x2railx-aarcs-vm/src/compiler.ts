// SPDX-License-Identifier: AGPL-3.0-only
import { ProbeBudget } from './expressions'
import { close, props, param, probes, ProbeCache } from './probes'
import { Motifs, type Motif } from './motifs'
import { hex, num, shapes } from './shapes'
import type { Obj, ParamDecl, Session } from './runtime'
import type { Unit } from './scene'

export type Sample = {
  u: Unit
  layers: Obj[]
  params: Obj
  input: Obj
  noLeader: boolean
  noStaName?: boolean
  resource: Obj
  pattern?: Motif
  session?: Session
  declarations: ParamDecl[]
}
const rounded = (v: number) => Math.round(v * 1000) / 1000
const labels: Obj = {
  width: '宽度',
  height: '高度',
  strokeWidth: '描边宽度',
  x: '水平偏移',
  y: '垂直偏移',
  rotation: '旋转角度',
  fill: '填充颜色',
  stroke: '描边颜色',
  fontSize: '编号字号',
  radius: '圆角',
}
const typeLabels: Obj = {
  ellipse: '圆站',
  roundedRect: '矩形站',
  diamond: '菱形站',
  svg: '图形站',
  lineCode: '编号站',
  stationNumber: '编号站',
  stationCode: '编号站',
}
function body(style: Obj): Obj {
  return { schema: 2, context: true, clusterFallback: true, ...style }
}
function doubleStroke(l: Obj[]) {
  if (l.length !== 2) return false
  const [a, b] = l
  return (
    a.shape === b.shape &&
    ((a.shape === 'ellipse' && a.width === a.height && b.width === b.height) ||
      (a.radiusMode === 'pill' &&
        b.radiusMode === 'pill' &&
        close(a.width - a.height, b.width - b.height))) &&
    !a.strokeWidth &&
    !b.strokeWidth &&
    b.height > a.height &&
    a.x === 0 &&
    b.x === 0 &&
    a.y === 0 &&
    b.y === 0 &&
    a.fillIndex == null &&
    b.fillIndex == null &&
    a.rotation === b.rotation &&
    a.opacity === undefined &&
    b.opacity === undefined
  )
}
function axis(s: Sample) {
  const t = s.u.points[0].relatedLines[0]?.tangent
  const v = t?.next || t?.prev
  return v ? (Math.atan2(v[1], v[0]) * 180) / Math.PI : 0
}
const delta = (n: number) => rounded(((((n + 90) % 180) + 180) % 180) - 90)
function isCluster(s: Sample) {
  return s.u.kind === 'cluster' && s.u.points.length > 1
}
function spans(s: Sample) {
  if (!isCluster(s)) return false
  const a = s.u.points[0],
    b = s.u.points[1]
  const l = s.layers[0]
  const dx = b.pos[0] - a.pos[0],
    dy = b.pos[1] - a.pos[1]
  if (s.u.points.length > 2) {
    const xs = s.u.points.map((p) => p.pos[0]),
      ys = s.u.points.map((p) => p.pos[1])
    const w = Math.max(...xs) - Math.min(...xs),
      h = Math.max(...ys) - Math.min(...ys)
    return Math.min(w, h) < 0.001 && close(Math.max(w, h), l.width - l.height)
  }
  return (
    close(Math.hypot(dx, dy), l.width - l.height) &&
    close(delta((Math.atan2(dy, dx) * 180) / Math.PI - l.rotation), 0)
  )
}

// Collapse two coincident round-capped strokes to an editable rim. The two
// nested fills retain the exact outer diameter, even for a zero-length stroke.
function rim(s: Sample) {
  const [a, b] = s.layers
  const pill = a.shape === 'roundedRect',
    stretch = spans(s)
  const params = [
    param('diameter', '外径', b.height, 0.5, 200),
    param('rim', '边框厚度', num((b.height - a.height) / 2), 0, 50),
  ]
  if (pill) {
    params.push(
      param('run', stretch ? '额外长度' : '中心线长度', stretch ? 0 : num(b.width - b.height), 0, 500),
      param('turn', '旋转偏移', stretch ? 0 : delta(b.rotation - axis(s)), -180, 180),
    )
  }
  const layers = [a, b].map((l, i) => {
    const key = i ? 'borderTint' : 'centerTint'
    if (!l.fillMode) params.push(param(key, i ? '外圈颜色' : '填充颜色', l.fill))
    const h = i ? 'diameter' : 'max(0.1, diameter - 2 * rim)'
    return {
      id: key + 'Layer',
      shape: l.shape,
      strokeWidth: 0,
      fill: l.fillMode ? '#000000' : '=' + key,
      fillMode: l.fillMode || 'custom',
      height: '=' + h,
      width: '=' + h + (pill ? (stretch ? ' + cluster.span + run' : ' + run') : ''),
      ...(pill
        ? { radiusMode: 'pill', rotation: stretch ? '=cluster.axis + turn' : '=lineAngle + turn' }
        : {}),
    }
  })
  return body({
    name: s.resource.name + ' · ' + (stretch ? '站簇' : pill ? '胶囊站' : '圆站'),
    params,
    layers,
    ...(stretch ? { clusterOrigin: ['=cluster.mid.x', '=cluster.mid.y'] } : {}),
  })
}

// Detect repeated blocks by geometry and source line references, never by RGB.
function tick(s: Sample) {
  const [l] = s.layers
  if (
    s.u.kind !== 'point' ||
    s.layers.length !== 1 ||
    l.shape !== 'roundedRect' ||
    l.radiusMode ||
    !l.fillMode ||
    l.strokeWidth ||
    l.radius ||
    !close(Math.hypot(l.x, l.y) * 2, l.width)
  )
    return
  const angle = num((Math.atan2(l.y, l.x) * 180) / Math.PI)
  if (!close(delta(angle - l.rotation), 0)) return
  const turn = rounded(((angle - axis(s) + 540) % 360) - 180)
  const params = [
    param('tickLength', '刻度长度', l.width, 0.1, 250),
    param('tickWidth', '刻度宽度', l.height, 0.1, 100),
    param('turn', '相对线路角度', turn, -180, 180),
    param('shift', '起点偏移', 0, -200, 200),
  ]
  return body({
    name: s.resource.name + ' · 刻度',
    params,
    layers: [
      {
        ...l,
        id: 'tick',
        fill: '#000000',
        rotation: '=lineAngle + turn',
        width: '=tickLength',
        height: '=tickWidth',
        x: '=cos(lineAngle + turn) * (tickLength / 2 + shift)',
        y: '=sin(lineAngle + turn) * (tickLength / 2 + shift)',
      },
    ],
  })
}

function stacked(s: Sample) {
  const ls = s.layers,
    n = s.u.points.flatMap((p) => p.relatedLines).length
  if (n < 2 || n > 32 || ls.length % n || !ls.some((l) => l.codePathId != null)) return
  const stride = ls.length / n
  const lines = s.u.points.flatMap((p) => p.relatedLines)
  const first = ls.slice(0, stride),
    dy = ls[stride].y - first[0].y
  if (!dy) return
  const order: number[] = []
  for (let i = 0; i < n; i++) {
    const part = ls.slice(i * stride, (i + 1) * stride)
    const ix = lines.findIndex((l) => l.id === part.find((l) => l.codePathId != null)?.codePathId)
    if (ix < 0 || order.includes(ix)) return
    order.push(ix)
    for (let j = 0; j < stride; j++) {
      const a = part[j],
        b = first[j]
      if (
        !close(a.y, b.y + dy * i) ||
        a.shape !== b.shape ||
        a.x !== b.x ||
        a.height !== b.height ||
        a.rotation !== b.rotation ||
        a.svg ||
        a.strokeWidth !== b.strokeWidth ||
        a.radius !== b.radius ||
        a.fontSize !== b.fontSize ||
        (!a.codePathId && a.width !== b.width) ||
        (a.codePathId != null && a.codePathId !== lines[ix].id)
      )
        return
      for (const k of ['fill', 'stroke']) {
        if (
          a[k + 'Index'] != null
            ? a[k + 'Index'] !== ix || b[k + 'Index'] == null
            : a[k] !== b[k] || b[k + 'Index'] != null
        )
          return
      }
    }
  }
  const rev = order[0] !== 0
  if (!order.every((v, i) => v === (rev ? n - 1 - i : i))) return
  const params = [
    param('stepY', '编号间距', Math.abs(dy), 1, 300),
    param('zoomPct', '站标缩放 (%)', 100, 20, 250),
  ]
  const layers = first.map((l, i) => {
    const v: Obj = { ...l, id: 'part' + i, repeat: { over: 'lines', count: 32 } }
    v.y =
      '=(' +
      num(l.y + (dy * (n - 1)) / 2) +
      ' + (i - (count-1)/2) * stepY * ' +
      Math.sign(dy) * (rev ? -1 : 1) +
      ') * zoomPct / 100'
    for (const k of ['width', 'height', 'x', 'fontSize', 'strokeWidth'])
      if (v[k]) v[k] = '=' + v[k] + ' * zoomPct / 100'
    if (v.codePathId != null) v.codePathId = '=item.id'
    for (const k of ['fill', 'stroke'])
      if (v[k + 'Index'] != null) {
        v[k] = '=item.color'
        delete v[k + 'Index']
      }
    return v
  })
  return body({ name: s.resource.name + ' · 多线编号', params, layers })
}

// Probe only actual circular clusters with a single, unambiguous center.
// Verify proportional growth and any minimum-size plateau before making it live.
function fitCircle(s: Sample, budget: ProbeBudget) {
  const [l] = s.layers
  if (
    !isCluster(s) ||
    s.u.points.length > 12 ||
    s.layers.length !== 1 ||
    l.shape !== 'ellipse' ||
    l.x ||
    l.y ||
    l.width !== l.height ||
    s.declarations.length ||
    l.fillIndex != null ||
    l.strokeIndex != null
  )
    return
  const [ox, oy] = s.u.origin
  const radius = Math.max(...s.u.points.map((p) => Math.hypot(p.pos[0] - ox, p.pos[1] - oy)))
  if (
    radius < 0.1 ||
    !s.u.points.some((p) =>
      s.u.points.some((q) => close(Math.hypot(p.pos[0] - q.pos[0], p.pos[1] - q.pos[1]), 2 * radius)),
    )
  )
    return
  try {
    const probe = (factor: number) => {
      if (!s.session || !budget.take(1)) throw Error()
      const move = ([x, y]: number[]) => [ox + (x - ox) * factor, oy + (y - oy) * factor]
      const pts = s.u.points.map((p) => ({ ...p, pos: move(p.pos) }))
      const bbox = s.u.info.bbox.map(
        (v: number, i: number) => (v - (i % 2 ? oy : ox)) * factor + (i % 2 ? oy : ox),
      )
      const info = { ...s.u.info, pts, bbox, outline: s.u.info.outline.map(move) }
      const d = s.session.run({ ...s.input, info })
      const { layers } = shapes(d, s.u, s.input.frame.palette)
      if (
        layers.length !== 1 ||
        layers[0].shape !== 'ellipse' ||
        layers[0].x ||
        layers[0].y ||
        layers[0].width !== layers[0].height
      )
        throw Error()
      return layers[0]
    }
    const floor = probe(0.05),
      checks = [0.25, 0.75, 1.3, 1.8]
    const samples = checks.map(probe)
    if (
      !samples.every(
        (v, i) =>
          close(v.width, Math.max(l.width * checks[i], floor.width)) &&
          close(v.strokeWidth, Math.max(l.strokeWidth * checks[i], floor.strokeWidth)),
      )
    )
      return
    const params = [
      param('circleScale', '包围圆缩放 (%)', 100, 10, 300),
      param('minimum', '最小直径', floor.width, 0.1, 200),
      param('outlineW', '相对描边宽度', l.strokeWidth, 0, 50),
    ]
    const diameter =
      'min(1000,max(minimum,cluster.radius * ' + num(l.width / radius) + ') * circleScale / 100)'
    const layer: Obj = {
      ...l,
      id: 'circle',
      width: '=' + diameter,
      height: '=' + diameter,
      strokeWidth: '=min(100,outlineW * ' + diameter + ' / ' + l.width + ')',
    }
    for (const k of ['fill', 'stroke'])
      if (hex(l[k]) && !l[k + 'Mode']) {
        params.push(param(k + 'Color', labels[k], l[k]))
        layer[k] = '=' + k + 'Color'
      }
    return body({
      name: s.resource.name + ' · 环形站簇',
      params,
      layers: [layer],
      clusterOrigin: ['=cluster.circle.x', '=cluster.circle.y'],
    })
  } catch {
    return
  }
}

function template(s: Sample, budget: ProbeBudget, cache?: ProbeCache) {
  const params: Obj[] = [],
    layers = s.layers.map((l, i): Obj => ({ ...l, id: 'part' + i }))
  const uncertain = probes(s, params, layers, budget, cache)
  const stretch = spans(s)
  const put = (k: string, label: string, value: any, lo = 0, hi = 500) => {
    params.push(param(k, label, value, lo, hi))
    return '=' + k
  }
  for (const [i, l] of layers.entries()) {
    const prefix = layers.length === 1 ? '' : i + 1 + ' · '
    for (const k of ['fill', 'stroke']) {
      if (l[k + 'Mode'] === 'line') l[k] = '#000000'
      const ix = l[k + 'Index']
      delete l[k + 'Index']
      if (ix != null && ix < 32) {
        l.repeat = { over: 'lines', count: 32 }
        l.opacity = '=i == ' + ix + ' ? ' + (l.opacity ?? 1) + ' : 0'
        l[k] = '=item.color'
        if (l.codePathId != null) l.codePathId = '=item.id'
      }
    }
    if (l.codePathId != null && s.u.points.length === 1 && s.u.points[0].relatedLines.length === 1)
      delete l.codePathId
    if (i >= 5) continue
    const eq = l.width === l.height
    const isStretchPill =
      stretch && l.shape === 'roundedRect' && l.radiusMode === 'pill' && l.x === 0 && l.y === 0
    for (const k of props) {
      const v = l[k]
      if (
        v == null ||
        (typeof v === 'string' && v.startsWith('=')) ||
        params.length >= 22 ||
        l[k + 'Mode'] === 'line'
      )
        continue
      if (typeof v === 'number') {
        if ((!v && !['rotation', 'x', 'y'].includes(k)) || (k === 'rotation' && eq && l.shape === 'ellipse'))
          continue
        if (k === 'height' && eq && typeof l.width === 'string') {
          l.height = l.width
          continue
        }
        if (isStretchPill && k === 'width' && typeof l.height === 'number') {
          put(k + i, prefix + '额外长度', 0, 0, 500)
          l[k] = '=cluster.span + ' + l.height + ' + ' + k + i
        } else if (isStretchPill && k === 'rotation') {
          put(k + i, prefix + '旋转偏移', 0, -180, 180)
          l[k] = '=cluster.axis + ' + k + i
        } else if (
          k === 'rotation' &&
          l.x === 0 &&
          l.y === 0 &&
          s.u.kind === 'point' &&
          close(delta(v - axis(s)), 0)
        ) {
          put(k + i, prefix + '旋转偏移', 0, -180, 180)
          l[k] = '=lineAngle + ' + k + i
        } else
          l[k] = put(
            k + i,
            prefix + (eq && k === 'width' ? '大小' : labels[k]),
            v,
            ['x', 'y', 'rotation'].includes(k) ? -360 : 0,
            k === 'fontSize' ? 256 : k === 'strokeWidth' ? 100 : 500,
          )
      } else if (hex(v)) l[k] = put(k + i, prefix + labels[k], v)
    }
  }
  const name = s.resource.name + ' · ' + (isCluster(s) ? '站簇' : typeLabels[layers[0]?.shape] || '站标')
  return {
    style: body({
      name,
      params,
      layers,
      ...(stretch ? { clusterOrigin: ['=cluster.mid.x', '=cluster.mid.y'] } : {}),
    }),
    uncertain,
  }
}

// Compare structure before literal values. Beyond the normal editing controls
// (including later layers) promote only the fields that actually vary.
// Earlier stations inherit the first observation, so this is a single pass.
const overridable = new Set([...props, 'opacity', 'codePathId'])
function structure(layers: Obj[]) {
  return layers.map((layer) =>
    Object.fromEntries(
      Object.entries(layer).map(([k, v]) => [
        k,
        overridable.has(k) && (typeof v === 'number' || hex(v)) ? typeof v : v,
      ]),
    ),
  )
}
// Preflight before mutating any shared layers. Split the template when the
// differing literals would exhaust the advanced parameter slots.
function canShare(shared: Obj, incoming: Obj) {
  let count = shared.params.length
  for (const [i, layer] of incoming.layers.entries()) {
    const original = shared.layers[i]
    for (const [k, v] of Object.entries(layer)) {
      if (!overridable.has(k) || v === original[k] || !(typeof v === 'number' || hex(v))) continue
      if (original[k] !== '=part' + i + '_' + k && ++count > 48) return false
    }
  }
  return true
}
function overrides(shared: Obj, incoming: Obj, params: Obj) {
  const byKey = new Map<string, Obj>(shared.params.map((p: Obj) => [p.key, p]))
  for (const [i, layer] of incoming.layers.entries()) {
    const original = shared.layers[i]
    for (const k of Object.keys(layer)) {
      const v = layer[k]
      if (!overridable.has(k) || v === original[k] || !(typeof v === 'number' || hex(v))) continue
      const key = 'part' + i + '_' + k
      let def = byKey.get(key)
      if (original[k] !== '=' + key) {
        const low = ['x', 'y', 'rotation'].includes(k) ? -1000 : 0
        const hi = k === 'codePathId' ? Number.MAX_SAFE_INTEGER : k === 'opacity' ? 1 : 1000
        const label = i + 1 + ' · ' + (labels[k] ?? (k === 'opacity' ? '不透明度' : '线路 ID'))
        def = { ...param(key, label, original[k], low, hi), advanced: true }
        shared.params.push(def)
        byKey.set(key, def)
        original[k] = '=' + key
      }
      if (!def || v !== def.default) params[key] = v
    }
  }
}
export class Compiler {
  observations = new Map<Obj, { resource: Obj; count: number }>()
  styles: Obj[] = []
  bindings: Obj[] = []
  uncertain = 0
  private motifs = new Motifs()
  private probeCache = new ProbeCache()
  private signatures = new Map<string, number>()
  private nameCounts = new Map<string, number>()
  private exact = new Map<string, { style: number; params: Obj }>()
  readonly budget = new ProbeBudget()
  onApproximation?: (s: Sample, keys: string[]) => void
  add(s: Sample) {
    const cluster = isCluster(s)
    const label = s.input.label
    if (s.pattern && this.styles.length < 512) {
      const base = template({ ...s, layers: s.layers.slice(s.pattern.n) }, this.budget).style
      const shared = this.motifs.bind(this.styles, s.resource, s.pattern, base)
      if (shared) {
        for (const p of s.u.points) this.bindings.push({ id: p.id, ...shared, cluster, noLeader: s.noLeader })
        return
      }
    }
    const reusable = !s.declarations.length && !cluster
    const token = !reusable
      ? ''
      : JSON.stringify([
          s.resource.id,
          s.u.kind,
          cluster,
          s.layers,
          s.params,
          rounded(axis(s)),
          spans(s),
          s.u.points[0].relatedLines.length,
        ])
    // Equality of a single rendering cannot establish equal parameter behavior.
    let bound = reusable ? this.exact.get(token) : undefined
    if (!bound) {
      let style: Obj | undefined
      if (s.layers[0].opacity === 0 && s.layers.length === 1) {
        style = body({
          name: s.resource.name + ' · 隐藏站标',
          layers: [{ ...s.layers[0], id: 'hidden' }],
          params: [],
        })
      } else if (!s.declarations.length) {
        if (doubleStroke(s.layers)) style = rim(s)
        else style = tick(s) ?? stacked(s) ?? fitCircle(s, this.budget)
      }
      if (!style) {
        const t = template(s, this.budget, this.probeCache)
        const hasSourceControl = t.style.params.some((p: Obj) => /^source\d+$/.test(p.key))
        if (!hasSourceControl && s.declarations.length) {
          const structured = doubleStroke(s.layers)
            ? rim(s)
            : (tick(s) ?? stacked(s) ?? fitCircle(s, this.budget))
          style = structured ?? t.style
        } else {
          style = t.style
        }
        this.uncertain += t.uncertain.length
        if (t.uncertain.length) this.onApproximation?.(s, t.uncertain)
      }
      if (cluster && !style.clusterOrigin) style.clusterOrigin = ['=cluster.center.x', '=cluster.center.y']
      if (s.u.kind === 'cluster' && !cluster) style.name = s.resource.name + ' · 换乘连接端点'
      let signature = JSON.stringify([
        s.resource.id,
        cluster,
        style.clusterOrigin,
        structure(style.layers),
        style.params.map(({ default: v, ...p }: Obj) => p),
      ])
      let index = this.signatures.get(signature)
      if (index !== undefined && !canShare(this.styles[index], style)) {
        signature += JSON.stringify(style.layers)
        index = this.signatures.get(signature)
      }
      if (index === undefined) {
        index = this.styles.length
        if (index >= 512) throw Error('样式数量超限')
        this.signatures.set(signature, index)
        const baseName = style!.name.split(' #')[0]
        const n = this.nameCounts.get(baseName) || 0
        this.nameCounts.set(baseName, n + 1)
        if (n) style.name += ' #' + (n + 1)
        this.styles.push(style)
      }
      const params: Obj = {}
      for (const [i, p] of style.params.entries())
        if (p.default !== this.styles[index].params[i].default) params[p.key] = p.default
      if (style !== this.styles[index]) overrides(this.styles[index], style, params)
      bound = { style: index, params }
      if (reusable && this.exact.size >= 4096) this.exact.delete(this.exact.keys().next().value!)
      if (reusable) this.exact.set(token, bound)
    }
    for (const p of s.u.points) {
      const binding = {
        id: p.id,
        ...bound,
        cluster,
        noLeader: s.noLeader,
        ...(s.noStaName ? { noStaName: true } : {}),
        ...(label?.id === p.id ? { label } : {}),
      }
      this.bindings.push(binding)
      if (s.u.kind === 'point' && !s.declarations.length && p.relatedLines.every((l: Obj) => l.type === 0)) {
        this.observations.set(binding, { resource: s.resource, count: p.relatedLines.length })
      }
    }
  }
}
