// SPDX-License-Identifier: AGPL-3.0-only
import type { Obj, XY, Drawing } from './runtime'
import type { Unit } from './scene'
export function num(v: number) {
  if (!Number.isFinite(v) || Math.abs(v) > 1e6) throw Error('坐标超限')
  return Math.round(v * 10000) / 10000
}
const CSS_COLORS: Record<string, string> = {
  white: '#FFFFFF',
  black: '#000000',
  red: '#FF0000',
  green: '#008000',
  blue: '#0000FF',
  gray: '#808080',
  grey: '#808080',
  silver: '#C0C0C0',
  yellow: '#FFFF00',
  orange: '#FFA500',
  purple: '#800080',
  cyan: '#00FFFF',
  aqua: '#00FFFF',
  magenta: '#FF00FF',
  fuchsia: '#FF00FF',
  navy: '#000080',
  teal: '#008080',
  maroon: '#800000',
  olive: '#808000',
  lime: '#00FF00',
}

function clampByte(n: number) {
  return Math.max(0, Math.min(255, Math.round(n)))
    .toString(16)
    .padStart(2, '0')
    .toUpperCase()
}

export function parseColor(s: unknown): { color: string; alpha: number } | undefined {
  if (typeof s !== 'string') return
  const t = s.trim().toLowerCase()
  if (!t) return
  if (t === 'transparent') return { color: '#000000', alpha: 0 }
  if (t in CSS_COLORS) return { color: CSS_COLORS[t], alpha: 1 }
  if (/^#[0-9a-f]{6}$/.test(t)) return { color: t.toUpperCase(), alpha: 1 }
  if (/^#[0-9a-f]{3}$/.test(t)) return { color: t.replace(/[^#]/g, (c) => c + c).toUpperCase(), alpha: 1 }
  if (/^#[0-9a-f]{8}$/.test(t)) {
    const a = parseInt(t.slice(7, 9), 16) / 255
    return { color: t.slice(0, 7).toUpperCase(), alpha: a }
  }
  if (/^#[0-9a-f]{4}$/.test(t)) {
    const rgb = '#' + t[1] + t[1] + t[2] + t[2] + t[3] + t[3]
    const a = parseInt(t[4] + t[4], 16) / 255
    return { color: rgb.toUpperCase(), alpha: a }
  }
  const m = /^rgba?\(\s*([0-9.]+)\s*,\s*([0-9.]+)\s*,\s*([0-9.]+)(?:\s*,\s*([0-9.]+))?\s*\)$/.exec(t)
  if (m) {
    const r = Number(m[1]),
      g = Number(m[2]),
      b = Number(m[3])
    const a = m[4] !== undefined ? Number(m[4]) : 1
    if ([r, g, b, a].every(Number.isFinite)) {
      return { color: '#' + clampByte(r) + clampByte(g) + clampByte(b), alpha: Math.max(0, Math.min(1, a)) }
    }
  }
}

export function hex(s: unknown) {
  return parseColor(s)?.color
}
export function parseFontSize(font: unknown, fallback = 12): number {
  if (typeof font === 'number' && Number.isFinite(font) && font > 0) return font
  if (typeof font === 'object' && font !== null) {
    const fs = Number((font as Obj).fontSize)
    if (Number.isFinite(fs) && fs > 0) return fs
    if (typeof (font as Obj).font === 'string') return parseFontSize((font as Obj).font, fallback)
  }
  if (typeof font === 'string') {
    const m = /([0-9.]+)\s*px/i.exec(font)
    if (m) {
      const n = Number(m[1])
      if (Number.isFinite(n) && n > 0) return n
    }
    const n = parseFloat(font)
    if (Number.isFinite(n) && n > 0) return n
  }
  return fallback
}
const deg = (r: number) => num((r * 180) / Math.PI)
const halfTurn = (v: number) => num(((((v + 90) % 180) + 180) % 180) - 90)
function pathLayer(
  op: Obj,
  origin: XY,
  color: string,
  resolvePaint: (raw: unknown) => { color: string; alpha: number } | undefined,
  maxExtent: number,
): Obj {
  const [ox, oy] = origin,
    xs: number[] = [],
    ys: number[] = []
  // Keep coordinates unrounded until after translation and scale removal.
  // Every path below is a monochrome mask. Paint belongs to the V2 layer.
  const point = (x: number, y: number) => {
    num(x - ox)
    num(y - oy)
    xs.push(x - ox)
    ys.push(y - oy)
    return '@' + (xs.length - 1) + ';'
  }
  const radii: [number, number][] = []
  let d = ''
  let curX = 0,
    curY = 0,
    hasCur = false
  const pushPoint = (x: number, y: number) => {
    curX = x
    curY = y
    hasCur = true
    return point(x, y)
  }
  const emitArc = (
    x: number,
    y: number,
    rx: number,
    ry: number,
    rot: number,
    s: number,
    e: number,
    ccw: boolean,
  ) => {
    const sweep = ccw ? -1 : 1
    const rawSpan = Math.abs(e - s)
    const span = rawSpan >= Math.PI * 2 - 1e-6 ? Math.PI * 2 : ((e - s) * sweep + Math.PI * 2) % (Math.PI * 2)
    const n = Math.max(1, Math.ceil(span / (Math.PI / 2)))
    const cosR = Math.cos(rot),
      sinR = Math.sin(rot)
    const rotDeg = deg(rot)
    for (let i = 0; i <= n; i++) {
      const t = s + (sweep * span * i) / n
      const lx = rx * Math.cos(t),
        ly = ry * Math.sin(t)
      const px = x + lx * cosR - ly * sinR
      const py = y + lx * sinR + ly * cosR
      d +=
        (i
          ? 'A~' + (radii.push([num(rx), num(ry)]) - 1) + '; ' + rotDeg + ' 0 ' + (ccw ? 0 : 1) + ' '
          : d
            ? 'L'
            : 'M') + pushPoint(px, py)
    }
    // Include tight cardinal extrema that fall strictly inside the arc sweep.
    const stepCheck = Math.max(8, n * 4)
    for (let i = 1; i < stepCheck; i++) {
      const t = s + (sweep * span * i) / stepCheck
      const lx = rx * Math.cos(t),
        ly = ry * Math.sin(t)
      const px = x + lx * cosR - ly * sinR
      const py = y + lx * sinR + ly * cosR
      num(px - ox)
      num(py - oy)
      xs.push(px - ox)
      ys.push(py - oy)
    }
  }
  for (const [m, ...a] of op.g) {
    if (m === 'moveTo' || m === 'lineTo') d += (m === 'moveTo' ? 'M' : 'L') + pushPoint(a[0], a[1])
    else if (m === 'closePath') d += 'Z'
    else if (m === 'quadraticCurveTo' || m === 'bezierCurveTo') {
      d += m === 'quadraticCurveTo' ? 'Q' : 'C'
      for (let i = 0; i < a.length; i += 2) d += pushPoint(a[i], a[i + 1]) + ' '
    } else if (m === 'arc') {
      const [x, y, r, s, e, ccw] = a
      emitArc(x, y, r, r, 0, s, e, !!ccw)
    } else if (m === 'ellipse') {
      const [x, y, rx, ry, rot, s, e, ccw] = a
      emitArc(x, y, rx, ry, rot || 0, s, e, !!ccw)
    } else if (m === 'rect') {
      const [x, y, rw, rh] = a
      d +=
        'M' +
        pushPoint(x, y) +
        'L' +
        pushPoint(x + rw, y) +
        'L' +
        pushPoint(x + rw, y + rh) +
        'L' +
        pushPoint(x, y + rh) +
        'Z'
    } else if (m === 'roundRect') {
      const [x, y, rw, rh, rv] = a
      const rawR = Array.isArray(rv) ? rv[0] : typeof rv === 'object' && rv ? rv.x : rv
      const r = Math.max(0, Math.min(Number(rawR || 0), Math.abs(rw) / 2, Math.abs(rh) / 2))
      if (r < 1e-4) {
        d +=
          'M' +
          pushPoint(x, y) +
          'L' +
          pushPoint(x + rw, y) +
          'L' +
          pushPoint(x + rw, y + rh) +
          'L' +
          pushPoint(x, y + rh) +
          'Z'
      } else {
        d += 'M' + pushPoint(x + r, y) + 'L' + pushPoint(x + rw - r, y)
        emitArc(x + rw - r, y + r, r, r, 0, -Math.PI / 2, 0, false)
        d += 'L' + pushPoint(x + rw, y + rh - r)
        emitArc(x + rw - r, y + rh - r, r, r, 0, 0, Math.PI / 2, false)
        d += 'L' + pushPoint(x + r, y + rh)
        emitArc(x + r, y + rh - r, r, r, 0, Math.PI / 2, Math.PI, false)
        d += 'L' + pushPoint(x, y + r)
        emitArc(x + r, y + r, r, r, 0, Math.PI, Math.PI * 1.5, false)
        d += 'Z'
      }
    } else if (m === 'arcTo') {
      const [x1, y1, x2, y2, r] = a
      if (!hasCur || r <= 1e-6) {
        d += (d ? 'L' : 'M') + pushPoint(x1, y1)
      } else {
        const dx1 = curX - x1,
          dy1 = curY - y1
        const dx2 = x2 - x1,
          dy2 = y2 - y1
        const l1 = Math.hypot(dx1, dy1),
          l2 = Math.hypot(dx2, dy2)
        if (l1 < 1e-6 || l2 < 1e-6) {
          d += 'L' + pushPoint(x1, y1)
        } else {
          const ux1 = dx1 / l1,
            uy1 = dy1 / l1
          const ux2 = dx2 / l2,
            uy2 = dy2 / l2
          const cross = ux1 * uy2 - uy1 * ux2
          if (Math.abs(cross) < 1e-6) {
            d += 'L' + pushPoint(x1, y1)
          } else {
            const dot = Math.max(-1, Math.min(1, ux1 * ux2 + uy1 * uy2))
            const half = Math.acos(dot) / 2
            const dist = r / Math.tan(half)
            const t1x = x1 + ux1 * dist,
              t1y = y1 + uy1 * dist
            const t2x = x1 + ux2 * dist,
              t2y = y1 + uy2 * dist
            const ccw = cross > 0
            const nx = ccw ? uy1 : -uy1,
              ny = ccw ? -ux1 : ux1
            const cx = t1x + nx * r,
              cy = t1y + ny * r
            d += 'L' + pushPoint(t1x, t1y)
            emitArc(cx, cy, r, r, 0, Math.atan2(t1y - cy, t1x - cx), Math.atan2(t2y - cy, t2x - cx), ccw)
          }
        }
      }
    } else throw Error('无法表示的路径')
  }
  const pad = op.stroke ? num(op.w) : 0
  const l = Math.min(...xs) - pad,
    t = Math.min(...ys) - pad
  const w = Math.max(...xs) + pad - l,
    h = Math.max(...ys) + pad - t
  if (w <= 0 || h <= 0 || w > maxExtent || h > maxExtent) throw Error('路径超限')
  const scale = 100 / Math.max(w, h)
  d = d
    .replace(/@(\d+);/g, (_, i) => num((xs[i] - l) * scale) + ' ' + num((ys[i] - t) * scale))
    .replace(/~(\d+);/g, (_, i) => {
      const [rx, ry] = radii[i]
      return num(rx * scale) + ' ' + num(ry * scale)
    })
  if (d.length > 120000) throw Error('路径超限')
  let defs = '',
    clip = ''
  const localX = (x: number) => num((num(x - ox) - l) * scale)
  const localY = (y: number) => num((num(y - oy) - t) * scale)
  if (op.clipBox) {
    const [x, y, right, bottom] = op.clipBox
    defs +=
      "<clipPath id='c'><rect x='" +
      localX(x) +
      "' y='" +
      localY(y) +
      "' width='" +
      num(Math.max(0, right - x) * scale) +
      "' height='" +
      num(Math.max(0, bottom - y) * scale) +
      "'/></clipPath>"
    clip = " clip-path='url(#c)'"
  }
  if (op.gradient) {
    const { line, stops } = op.gradient
    if (!Array.isArray(stops) || stops.length > 64 || !Array.isArray(line) || line.length !== 4)
      throw Error('无效渐变')
    const [x, y, u, v] = line
    const radial = op.gradient.radii
    if (radial) {
      const [fr, r] = radial
      if (fr < 0 || r <= fr) throw Error('无效渐变半径')
      defs +=
        "<radialGradient id='g' gradientUnits='userSpaceOnUse' fx='" +
        localX(x) +
        "' fy='" +
        localY(y) +
        "' fr='" +
        num(fr * scale) +
        "' cx='" +
        localX(u) +
        "' cy='" +
        localY(v) +
        "' r='" +
        num(r * scale) +
        "'>"
    } else
      defs +=
        "<linearGradient id='g' gradientUnits='userSpaceOnUse' x1='" +
        localX(x) +
        "' y1='" +
        localY(y) +
        "' x2='" +
        localX(u) +
        "' y2='" +
        localY(v) +
        "'>"
    for (const [at, raw] of stops.slice().sort((a, b) => a[0] - b[0])) {
      const stop = resolvePaint(raw)
      if (!stop || !/^#[0-9A-F]{6}$/.test(stop.color) || at < 0 || at > 1) throw Error('无效色标')
      defs +=
        "<stop offset='" +
        num(at) +
        "' stop-color='" +
        stop.color +
        "' stop-opacity='" +
        num(stop.alpha) +
        "'/>"
    }
    defs += radial ? '</radialGradient>' : '</linearGradient>'
  }
  const dash =
    op.stroke &&
    Array.isArray(op.dash) &&
    op.dash.length &&
    op.dash.length <= 128 &&
    op.dash.every((v: number) => Number.isFinite(v) && v >= 0) &&
    op.dash.some((v: number) => v > 0)
      ? " stroke-dasharray='" +
        op.dash.map((v: number) => num(v * scale)).join(' ') +
        "' stroke-dashoffset='" +
        num((op.dashOffset ?? 0) * scale) +
        "'"
      : ''
  const paint = op.stroke
    ? "fill='none' stroke='" +
      "#000000' stroke-width='" +
      num(pad * scale) +
      "' stroke-linecap='" +
      (op.cap === 'round' ? 'round' : op.cap === 'square' ? 'square' : 'butt') +
      "' stroke-linejoin='" +
      (op.join === 'round' ? 'round' : op.join === 'bevel' ? 'bevel' : 'miter') +
      "'"
    : "fill='#000000'"
  return {
    shape: 'svg',
    fill: op.gradient ? 'none' : color,
    width: num(w),
    height: num(h),
    x: num(l + w / 2),
    y: num(t + h / 2),
    strokeWidth: 0,
    svg:
      "<svg xmlns='http://www.w3.org/2000/svg' viewBox='" +
      [0, 0, num(w * scale), num(h * scale)].join(' ') +
      "'>" +
      (defs ? '<defs>' + defs + '</defs>' : '') +
      '<path ' +
      (op.gradient ? paint.replace('#000000', 'url(#g)') : paint) +
      dash +
      clip +
      (op.evenodd ? " fill-rule='evenodd'" : '') +
      " d='" +
      d +
      "'/></svg>",
  }
}

export function shapes(d: Drawing, u: Unit, palette: Obj) {
  const [ox, oy] = u.origin
  const maxExtent = u.kind === 'cluster' ? 4000 : 1000
  const lines: Obj[] = [
    ...new Map<number, Obj>(u.points.flatMap((p) => p.relatedLines.map((l: Obj) => [l.id, l]))).values(),
  ]
  const resolvePaint = (raw: unknown) => {
    const ref = raw as Obj
    const ln = ref?.$colorRef === 'line' ? lines.find((l) => l.id === ref.lineId) : undefined
    return parseColor(ln ? ln.color.base : ref?.$colorRef === 'palette' ? palette[ref.key] : raw)
  }
  const result: Obj[] = []
  let partial = !!d.partial
  for (const op of d.ops) {
    if (!Array.isArray(op.g) || !op.g.length) continue
    const [m, a, b, c, e, f, g] = op.g[0]
    const ref = op.color as Obj
    const line = ref?.$colorRef === 'line' ? lines.find((l) => l.id === ref.lineId) : undefined
    const parsedColor = resolvePaint(ref)
    if (!parsedColor || !/^#[A-F0-9]{6}$/.test(parsedColor.color)) throw Error('颜色无效')
    const color = parsedColor.color
    const effectiveAlpha = (op.alpha ?? 1) * (op.gradient ? 1 : parsedColor.alpha)
    if (effectiveAlpha <= 0) continue
    const stroke = !!op.stroke
    const w = num(op.w)
    let layer: Obj
    let solid = !stroke
    // Closed two-vertex outlines appear on collinear clusters. The fill has
    // zero area; their round joins form the two ends of a capsule.
    const segment =
      m === 'moveTo' &&
      op.g[1]?.[0] === 'lineTo' &&
      (op.g.length === 2 || (op.g.length === 3 && op.g[2][0] === 'closePath'))
    if (segment && !stroke) continue
    const single = op.g.length === 1 || (op.g.length === 2 && op.g[1][0] === 'closePath')
    const corners = op.g.filter((v: any[]) => v[0] === 'arc')
    if ((op.gradient || op.clipBox || op.evenodd || (stroke && op.dash?.length)) && m !== 'text') {
      layer = pathLayer(op, u.origin, color, resolvePaint, maxExtent)
    } else if (
      corners.length === 4 &&
      op.g.length >= 8 &&
      op.g.length <= 11 &&
      op.g.every((v: any[]) => ['arc', 'moveTo', 'lineTo', 'closePath'].includes(v[0])) &&
      corners.every(
        (v: any[]) => v[3] === corners[0][3] && Math.abs(Math.abs(v[5] - v[4]) - Math.PI / 2) < 0.001,
      )
    ) {
      const xs = corners.map((v: any[]) => v[1]),
        ys = corners.map((v: any[]) => v[2]),
        r = num(corners[0][3])
      const l = Math.min(...xs),
        t = Math.min(...ys),
        w = Math.max(...xs) - l,
        h = Math.max(...ys) - t
      layer = {
        shape: 'roundedRect',
        x: num(l + w / 2 - ox),
        y: num(t + h / 2 - oy),
        width: num(w + 2 * r),
        height: num(h + 2 * r),
        radius: r,
      }
    } else if (
      single &&
      ((m === 'arc' && Math.abs(f - e) >= 6.28318) ||
        (m === 'ellipse' && Math.abs(op.g[0][7] - g) >= 6.28318))
    ) {
      layer = {
        shape: 'ellipse',
        x: num(a - ox),
        y: num(b - oy),
        width: num(c * 2),
        height: num((m === 'arc' ? c : e) * 2),
        rotation: m === 'arc' ? 0 : deg(f),
      }
    } else if (single && (m === 'roundRect' || m === 'rect')) {
      const rawR = Array.isArray(f) ? f[0] : typeof f === 'object' && f ? f.x : f
      layer = {
        shape: 'roundedRect',
        x: num(a + c / 2 - ox),
        y: num(b + e / 2 - oy),
        width: num(c),
        height: num(e),
        radius: num(Number(rawR || 0)),
      }
      if (layer.radius >= Math.min(c, e) / 2) layer.radiusMode = 'pill'
    } else if (stroke && segment) {
      const [, x, y] = op.g[1],
        length = num(Math.hypot(x - a, y - b))
      const round = op.cap === 'round' || op.g.length === 3
      if (!length && !round) continue
      layer = {
        shape: length ? 'roundedRect' : 'ellipse',
        x: num((a + x) / 2 - ox),
        y: num((b + y) / 2 - oy),
        width: num(length + (round || op.cap === 'square' ? w : 0)),
        height: w,
        rotation: halfTurn(deg(Math.atan2(y - b, x - a))),
        ...(round && length ? { radiusMode: 'pill' } : {}),
      }
      solid = true
    } else if (m === 'text') {
      const text = String(a)
      const matches = lines.filter((l) =>
        [l.nameShort, l.staNumber, (l.nameShort || '') + (l.staNumber || '')].includes(text),
      )
      const code = matches.find((l) => l === line) || matches[0]
      if (!code) {
        if (!u.points.some((p) => p.name === text || p.nameS === text)) partial = true
        continue
      }
      const fontSize = num(parseFontSize(op.font, 12))
      const textWidth = num(fontSize * Math.max(2, text.length))
      const textHeight = num(fontSize * 1.4)
      let ax = b - ox
      let ay = c - oy
      if (op.align === 'left' || op.align === 'start') ax += textWidth / 2
      else if (op.align === 'right' || op.align === 'end') ax -= textWidth / 2
      if (op.baseline === 'top' || op.baseline === 'hanging') ay += fontSize * 0.5
      else if (op.baseline === 'bottom' || op.baseline === 'ideographic' || op.baseline === 'alphabetic')
        ay -= fontSize * 0.35
      layer = {
        shape:
          code.nameShort === text ? 'lineCode' : code.staNumber === text ? 'stationNumber' : 'stationCode',
        x: num(ax),
        y: num(ay),
        fontSize,
        width: textWidth,
        height: textHeight,
        codePathId: code.id,
      }
      const fontObj = typeof op.font === 'object' && op.font !== null ? op.font : undefined
      if (typeof fontObj?.font === 'string' && /^[\w ,-]{1,100}$/.test(fontObj.font))
        layer.font = fontObj.font
    } else if (
      m === 'moveTo' &&
      op.g.length === 5 &&
      op.g[4][0] === 'closePath' &&
      op.g.slice(1, 4).every((v: any[]) => v[0] === 'lineTo')
    ) {
      const [, x, y] = op.g[1],
        [, x2, y2] = op.g[2],
        [, x3, y3] = op.g[3]
      const dx = a - x2,
        dy = b - y2,
        ex = x - x3,
        ey = y - y3
      const e1x = x - a,
        e1y = y - b,
        e2x = x3 - a,
        e2y = y3 - b
      const isParallelogram = Math.abs(a + x2 - x - x3) + Math.abs(b + y2 - y - y3) < 0.001
      if (isParallelogram && Math.abs(dx * ex + dy * ey) < 0.001) {
        layer = {
          shape: 'diamond',
          x: num((a + x2) / 2 - ox),
          y: num((b + y2) / 2 - oy),
          width: num(Math.hypot(dx, dy)),
          height: num(Math.hypot(ex, ey)),
          rotation: halfTurn(deg(Math.atan2(dy, dx))),
        }
      } else if (isParallelogram && Math.abs(e1x * e2x + e1y * e2y) < 0.001) {
        layer = {
          shape: 'roundedRect',
          x: num((a + x2) / 2 - ox),
          y: num((b + y2) / 2 - oy),
          width: num(Math.hypot(e1x, e1y)),
          height: num(Math.hypot(e2x, e2y)),
          radius: 0,
          rotation: halfTurn(deg(Math.atan2(e1y, e1x))),
        }
      } else layer = pathLayer(op, u.origin, color, resolvePaint, maxExtent)
    } else layer = pathLayer(op, u.origin, color, resolvePaint, maxExtent)
    if (op.dash?.length && !layer.svg?.includes('stroke-dasharray')) partial = true
    if (effectiveAlpha !== 1) layer.opacity = Math.max(0, Math.min(1, num(effectiveAlpha)))
    if (layer.shape === 'svg') {
      if (line) {
        if (lines.length === 1) layer.fillMode = 'line'
        else layer.fillIndex = lines.indexOf(line)
      }
    } else {
      const key = solid ? 'fill' : 'stroke'
      layer.strokeWidth = solid ? 0 : w
      layer.fill = 'none'
      layer[key] = color
      if (line) {
        if (lines.length === 1) layer[key + 'Mode'] = 'line'
        else layer[key + 'Index'] = lines.indexOf(line)
      }
      const prev = result.at(-1)
      if (
        !solid &&
        prev &&
        prev.fill !== 'none' &&
        !prev.strokeWidth &&
        ['shape', 'x', 'y', 'width', 'height', 'radius', 'rotation', 'opacity'].every(
          (k) => prev[k] === layer[k],
        )
      ) {
        Object.assign(prev, {
          stroke: color,
          strokeWidth: w,
          strokeMode: layer.strokeMode,
          strokeIndex: layer.strokeIndex,
        })
        continue
      }
    }
    if (!(
      layer.width >= 0.1 &&
      layer.height >= 0.1 &&
      layer.width <= maxExtent &&
      layer.height <= maxExtent &&
      Math.abs(layer.x) <= maxExtent &&
      Math.abs(layer.y) <= maxExtent &&
      layer.strokeWidth <= 100
    ))
      throw Error('图形超限')
    result.push(layer)
  }
  if (result.length > 64) throw Error('图层超限')
  return { layers: result.reverse(), partial }
}
