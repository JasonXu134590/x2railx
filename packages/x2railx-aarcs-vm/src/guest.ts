// SPDX-License-Identifier: AGPL-3.0-only
// Standalone JS executed inside QuickJS before untrusted user code.
// Bundled as an IIFE by build.mjs so it gets full TS checking without exposing
// host handles on globalThis.

type Matrix = [number, number, number, number, number, number]
type ClipBox = [number, number, number, number]
type RadiiInput = number | { x?: number; y?: number } | (number | { x?: number; y?: number })[]

interface GradientObj {
  line: [number, number, number, number]
  stops: [number, unknown][]
  radii?: [number, number]
  addColorStop(at: number, color: unknown): void
}

interface GuestStyle {
  params?: unknown
  drawPoint?: (info: unknown, ctx: unknown, frame: unknown, params: unknown) => unknown
  drawCluster?: (info: unknown, layers: unknown, frame: unknown, params: unknown) => unknown
  drawLink?: (info: unknown, layers: unknown, frame: unknown, params: unknown) => unknown
  meta?: (info: unknown, params: unknown) => { noLeader?: unknown; noStaName?: unknown } | null | undefined
}

const KAPPA = 0.5522847498307936

const bootstrap = (() => {
  const _stringify = JSON.stringify
  const _parse = JSON.parse
  const _isArray = Array.isArray
  const _fromEntries = Object.fromEntries
  let style: GuestStyle | null = null
  let cachedFrame: unknown = null

  function measureTextImpl(fontSpec: unknown, text: unknown): { width: number } {
    const size =
      typeof fontSpec === 'object' && fontSpec !== null
        ? Number((fontSpec as { fontSize?: unknown }).fontSize) || 10
        : Number(/([0-9.]+)\s*px/i.exec(String(fontSpec || ''))?.[1]) || 10
    let width = 0
    for (const ch of String(text)) {
      const cp = ch.codePointAt(0) ?? 0
      if (cp >= 0x2e80 || cp > 0xffff) width += 1
      else if (cp > 255) width += 0.9
      else if ("ilI1.,;:'|!()[]".includes(ch)) width += 0.34
      else if ('MWmw@#%&'.includes(ch)) width += 0.82
      else width += 0.56
    }
    return { width: width * size }
  }

  ;(globalThis as Record<string, unknown>).OffscreenCanvas = class {
    getContext() {
      return {
        font: '10px sans-serif',
        measureText(text: unknown) {
          return measureTextImpl(this.font, text)
        },
      }
    }
  }

  ;(globalThis as Record<string, unknown>).register = function (kind: unknown, value: unknown) {
    if (kind === 'staStyle' && value && typeof value === 'object') style = value as GuestStyle
  }

  function setFrame(frameJson: string) {
    cachedFrame = _parse(frameJson)
  }

  function describe(): string {
    return _stringify(style && _isArray(style.params) ? style.params : [])
  }

  function recordOne(info: unknown, kind: string, frame: unknown, params: unknown) {
    let budget = 10000
    let partial = false
    const losses: string[] = []
    function approximate(code: string) {
      partial = true
      if (!losses.includes(code)) losses.push(code)
    }

    function canvas() {
      let path: unknown[][] = []
      let none = false
      let deferred = false
      let clipBox: ClipBox | null = null
      let m: Matrix = [1, 0, 0, 1, 0, 0]
      const ops: Record<string, unknown>[] = []
      const stack: Record<string, unknown>[] = []

      const pt = (x: number, y: number): [number, number] => [
        m[0] * x + m[2] * y + m[4],
        m[1] * x + m[3] * y + m[5],
      ]
      const isIdentity = () =>
        m[0] === 1 && m[1] === 0 && m[2] === 0 && m[3] === 1 && m[4] === 0 && m[5] === 0
      const isAxisAligned = () => Math.abs(m[1]) < 1e-9 && Math.abs(m[2]) < 1e-9
      const scaleAvg = () => (Math.hypot(m[0], m[1]) + Math.hypot(m[2], m[3])) / 2

      const pushOp = (cmd: unknown[]) => {
        if (--budget < 0) throw Error('绘制指令超限')
        path.push(cmd)
      }

      const emit = (g: unknown[][], stroke: boolean, rule?: string) => {
        if ((budget -= 1 + g.length) < 0) throw Error('绘制指令超限')
        const paint = (stroke ? ctx.strokeStyle : ctx.fillStyle) as GradientObj | string | null | undefined
        const hasStops = paint && typeof paint === 'object' && _isArray(paint.stops)
        ops.push({
          g,
          clipBox,
          evenodd: rule === 'evenodd',
          gradient:
            hasStops && (paint.radii || paint.line?.some((v, i) => v !== paint.line[i % 2]))
              ? paint
              : undefined,
          stroke,
          color: hasStops ? paint.stops[0]?.[1] : paint,
          w: ctx.lineWidth * (isIdentity() ? 1 : scaleAvg()),
          cap: ctx.lineCap,
          join: ctx.lineJoin,
          alpha: ctx.globalAlpha,
          dash: ctx.dash.map((v) => v * scaleAvg()),
          dashOffset: ctx.lineDashOffset * scaleAvg(),
          font: typeof ctx.font === 'object' && ctx.font ? { ...(ctx.font as object) } : ctx.font,
          align: ctx.textAlign,
          baseline: ctx.textBaseline,
        })
      }

      const ctx = {
        lineWidth: 1,
        lineCap: 'butt',
        lineJoin: 'miter',
        miterLimit: 10,
        fillStyle: '#000' as unknown,
        strokeStyle: '#000' as unknown,
        globalAlpha: 1,
        textAlign: 'start',
        textBaseline: 'alphabetic',
        font: { fontSize: 10 } as unknown,
        dash: [] as number[],
        lineDashOffset: 0,
        createLinearGradient(x: number, y: number, u: number, v: number): GradientObj {
          return {
            line: [...pt(x, y), ...pt(u, v)],
            stops: [],
            addColorStop(at: number, color: unknown) {
              this.stops.push([at, color])
            },
          }
        },
        createRadialGradient(x: number, y: number, r: number, u: number, v: number, s: number): GradientObj {
          if (!(r >= 0 && s > r)) {
            approximate('GRADIENT')
            return ctx.createLinearGradient(0, 0, 0, 0)
          }
          const gradient = ctx.createLinearGradient(x, y, u, v)
          gradient.radii = [r * scaleAvg(), s * scaleAvg()]
          return gradient
        },
        createConicGradient(): GradientObj {
          approximate('GRADIENT')
          return ctx.createLinearGradient(0, 0, 0, 0)
        },
        clip() {
          if (path.length !== 1 || path[0][0] !== 'rect') {
            approximate('CLIP')
            return
          }
          const [, x, y, w, h] = path[0] as [string, number, number, number, number]
          const a = clipBox
          clipBox = a
            ? [Math.max(a[0], x), Math.max(a[1], y), Math.min(a[2], x + w), Math.min(a[3], y + h)]
            : [x, y, x + w, y + h]
        },
        drawImage() {
          approximate('IMAGE')
        },
        beginPath() {
          path = []
        },
        drawNothing() {
          none = true
        },
        defer() {
          deferred = true
        },
        deferToDefault() {
          deferred = true
        },
        setLineDash(a: unknown) {
          ctx.dash = _isArray(a) ? (a as number[]).slice() : []
        },
        getLineDash() {
          return ctx.dash.slice()
        },
        measureText(text: unknown) {
          approximate('FONT')
          return measureTextImpl(ctx.font, text)
        },
        translate(tx: number, ty: number) {
          m[4] += m[0] * tx + m[2] * ty
          m[5] += m[1] * tx + m[3] * ty
        },
        scale(sx: number, sy: number) {
          m[0] *= sx
          m[1] *= sx
          m[2] *= sy
          m[3] *= sy
        },
        rotate(rad: number) {
          const c = Math.cos(rad)
          const s = Math.sin(rad)
          const a = m[0] * c + m[2] * s
          const b = m[1] * c + m[3] * s
          const nc = m[2] * c - m[0] * s
          const nd = m[3] * c - m[1] * s
          m[0] = a
          m[1] = b
          m[2] = nc
          m[3] = nd
        },
        transform(a: number, b: number, c: number, d: number, e: number, f: number) {
          const na = m[0] * a + m[2] * b
          const nb = m[1] * a + m[3] * b
          const nc = m[0] * c + m[2] * d
          const nd = m[1] * c + m[3] * d
          const ne = m[0] * e + m[2] * f + m[4]
          const nf = m[1] * e + m[3] * f + m[5]
          m = [na, nb, nc, nd, ne, nf]
        },
        setTransform(a: number | Record<string, number>, b?: number, c?: number, d?: number, e?: number, f?: number) {
          if (typeof a === 'object' && a) {
            m = [a.a ?? 1, a.b ?? 0, a.c ?? 0, a.d ?? 1, a.e ?? 0, a.f ?? 0]
          } else {
            m = [(a as number) ?? 1, b ?? 0, c ?? 0, d ?? 1, e ?? 0, f ?? 0]
          }
        },
        resetTransform() {
          m = [1, 0, 0, 1, 0, 0]
        },
        getTransform() {
          return { a: m[0], b: m[1], c: m[2], d: m[3], e: m[4], f: m[5] }
        },
        save() {
          stack.push({
            lineWidth: ctx.lineWidth,
            lineCap: ctx.lineCap,
            lineJoin: ctx.lineJoin,
            miterLimit: ctx.miterLimit,
            fillStyle: ctx.fillStyle,
            strokeStyle: ctx.strokeStyle,
            globalAlpha: ctx.globalAlpha,
            textAlign: ctx.textAlign,
            textBaseline: ctx.textBaseline,
            font: typeof ctx.font === 'object' && ctx.font ? { ...(ctx.font as object) } : ctx.font,
            dash: ctx.dash.slice(),
            lineDashOffset: ctx.lineDashOffset,
            m: m.slice(),
            clipBox,
          })
        },
        restore() {
          const prev = stack.pop()
          if (!prev) return
          m = prev.m as Matrix
          clipBox = prev.clipBox as ClipBox | null
          ctx.lineWidth = prev.lineWidth as number
          ctx.lineCap = prev.lineCap as string
          ctx.lineJoin = prev.lineJoin as string
          ctx.miterLimit = prev.miterLimit as number
          ctx.fillStyle = prev.fillStyle
          ctx.strokeStyle = prev.strokeStyle
          ctx.globalAlpha = prev.globalAlpha as number
          ctx.textAlign = prev.textAlign as string
          ctx.textBaseline = prev.textBaseline as string
          ctx.font = prev.font
          ctx.dash = prev.dash as number[]
          ctx.lineDashOffset = prev.lineDashOffset as number
        },
        moveTo(x: number, y: number) {
          const [px, py] = pt(x, y)
          pushOp(['moveTo', px, py])
        },
        lineTo(x: number, y: number) {
          const [px, py] = pt(x, y)
          pushOp(['lineTo', px, py])
        },
        closePath() {
          pushOp(['closePath'])
        },
        quadraticCurveTo(cpx: number, cpy: number, x: number, y: number) {
          const [p1x, p1y] = pt(cpx, cpy)
          const [px, py] = pt(x, y)
          pushOp(['quadraticCurveTo', p1x, p1y, px, py])
        },
        bezierCurveTo(cp1x: number, cp1y: number, cp2x: number, cp2y: number, x: number, y: number) {
          const [p1x, p1y] = pt(cp1x, cp1y)
          const [p2x, p2y] = pt(cp2x, cp2y)
          const [px, py] = pt(x, y)
          pushOp(['bezierCurveTo', p1x, p1y, p2x, p2y, px, py])
        },
        arcTo(x1: number, y1: number, x2: number, y2: number, r: number) {
          const [p1x, p1y] = pt(x1, y1)
          const [p2x, p2y] = pt(x2, y2)
          pushOp(['arcTo', p1x, p1y, p2x, p2y, r * scaleAvg()])
        },
        arc(x: number, y: number, r: number, s: number, e: number, ccw?: boolean) {
          const [cx, cy] = pt(x, y)
          const sx = Math.hypot(m[0], m[1])
          const sy = Math.hypot(m[2], m[3])
          const det = m[0] * m[3] - m[1] * m[2]
          const rot = Math.atan2(m[1], m[0])
          if (Math.abs(sx - sy) < 1e-6 && det >= 0) {
            pushOp(['arc', cx, cy, r * sx, s + rot, e + rot, !!ccw])
          } else {
            pushOp(['ellipse', cx, cy, r * sx, r * sy, rot, s, e, det < 0 ? !ccw : !!ccw])
          }
        },
        ellipse(x: number, y: number, rx: number, ry: number, rot: number, s: number, e: number, ccw?: boolean) {
          const [cx, cy] = pt(x, y)
          const sx = Math.hypot(m[0], m[1])
          const sy = Math.hypot(m[2], m[3])
          const det = m[0] * m[3] - m[1] * m[2]
          const mrot = Math.atan2(m[1], m[0])
          pushOp(['ellipse', cx, cy, rx * sx, ry * sy, (rot || 0) + mrot, s, e, det < 0 ? !ccw : !!ccw])
        },
        rect(x: number, y: number, w: number, h: number) {
          if (isAxisAligned()) {
            const [x1, y1] = pt(x, y)
            const [x2, y2] = pt(x + w, y + h)
            pushOp(['rect', Math.min(x1, x2), Math.min(y1, y2), Math.abs(x2 - x1), Math.abs(y2 - y1)])
          } else {
            const p0 = pt(x, y)
            const p1 = pt(x + w, y)
            const p2 = pt(x + w, y + h)
            const p3 = pt(x, y + h)
            pushOp(['moveTo', p0[0], p0[1]])
            pushOp(['lineTo', p1[0], p1[1]])
            pushOp(['lineTo', p2[0], p2[1]])
            pushOp(['lineTo', p3[0], p3[1]])
            pushOp(['closePath'])
          }
        },
        roundRect(x: number, y: number, w: number, h: number, radii?: RadiiInput) {
          const extractR = (v: unknown) =>
            typeof v === 'object' && v !== null ? Number((v as { x?: unknown }).x) || 0 : Number(v || 0)
          if (isAxisAligned()) {
            const [x1, y1] = pt(x, y)
            const [x2, y2] = pt(x + w, y + h)
            const sc = scaleAvg()
            const rVal = _isArray(radii) ? radii.map((v) => extractR(v) * sc) : extractR(radii) * sc
            pushOp(['roundRect', Math.min(x1, x2), Math.min(y1, y2), Math.abs(x2 - x1), Math.abs(y2 - y1), rVal])
          } else {
            const rawR = _isArray(radii) ? extractR(radii[0]) : extractR(radii)
            const r = Math.max(0, Math.min(rawR, Math.abs(w) / 2, Math.abs(h) / 2))
            if (r < 1e-4) {
              ctx.rect(x, y, w, h)
              return
            }
            const sx = w < 0 ? -1 : 1
            const sy = h < 0 ? -1 : 1
            const rx = r * sx
            const ry = r * sy
            const kx = rx * (1 - KAPPA)
            const ky = ry * (1 - KAPPA)
            ctx.moveTo(x + rx, y)
            ctx.lineTo(x + w - rx, y)
            ctx.bezierCurveTo(x + w - kx, y, x + w, y + ky, x + w, y + ry)
            ctx.lineTo(x + w, y + h - ry)
            ctx.bezierCurveTo(x + w, y + h - ky, x + w - kx, y + h, x + w - rx, y + h)
            ctx.lineTo(x + rx, y + h)
            ctx.bezierCurveTo(x + kx, y + h, x, y + h - ky, x, y + h - ry)
            ctx.lineTo(x, y + ry)
            ctx.bezierCurveTo(x, y + ky, x + kx, y, x + rx, y)
            ctx.closePath()
          }
        },
        stroke() {
          emit(path.slice(), true)
        },
        fill(rule?: string) {
          emit(path.slice(), false, rule)
        },
        strokeText(text: unknown, x: number, y: number) {
          const [px, py] = pt(x, y)
          emit([['text', text, px, py]], true)
        },
        fillText(text: unknown, x: number, y: number) {
          const [px, py] = pt(x, y)
          emit([['text', text, px, py]], false)
        },
        strokeRect(x: number, y: number, w: number, h: number) {
          const saved = path
          path = []
          ctx.rect(x, y, w, h)
          const g = path
          path = saved
          emit(g, true)
        },
        fillRect(x: number, y: number, w: number, h: number) {
          const saved = path
          path = []
          ctx.rect(x, y, w, h)
          const g = path
          path = saved
          emit(g, false)
        },
      }

      return { ctx, result: () => ({ ops: deferred || none ? [] : ops, none }) }
    }

    const slots =
      kind === 'point'
        ? ['point']
        : kind === 'link'
          ? ['carpet', 'body', 'core']
          : ['carpet', 'body', 'core', 'linkMark', 'top']
    const cs = slots.map(canvas)
    const layers = _fromEntries(slots.map((s, i) => [s, cs[i].ctx]))
    const fn =
      kind === 'point' ? style?.drawPoint : kind === 'link' ? style?.drawLink : style?.drawCluster
    const r = fn ? fn.call(style, info, layers.point || layers, frame, params) : undefined
    const meta =
      kind === 'point' && style && typeof style.meta === 'function' ? style.meta(info, params) : {}
    const parts = cs.map((c) => c.result())
    const skip = r === 'default' || r === 'defer'
    const claimed: number[] = []
    const ops: Record<string, unknown>[] = []
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i]
      if (skip) continue
      if (r === 'none' || part.none || part.ops.length) claimed.push(i)
      if (r !== 'none') {
        for (const op of part.ops) {
          op.slot = i
          ops.push(op)
        }
      }
    }
    return {
      ops,
      claimed,
      none: r === 'none' || parts.every((c) => c.none),
      partial,
      losses,
      meta: {
        noLeader: !!(meta && meta.noLeader === true),
        noStaName: !!(meta && meta.noStaName === true),
      },
    }
  }

  function record(inputJson: string): string {
    const parsed = _parse(inputJson)
    const frame = parsed.frame !== undefined ? parsed.frame : cachedFrame
    if (parsed.variants) {
      const results: unknown[] = []
      let totalOps = 0
      for (const params of parsed.variants) {
        try {
          const out = recordOne(parsed.info, parsed.kind, frame, params)
          totalOps += out.ops.length
          if (totalOps > 1536) throw Error('探测输出超限')
          results.push(out)
        } catch {
          results.push(null)
        }
      }
      const serialized = _stringify(results)
      if (serialized.length > 500000) throw Error('探测输出过大')
      return serialized
    }
    return _stringify(recordOne(parsed.info, parsed.kind, frame, parsed.params))
  }

  return { setFrame, describe, record }
})()

export default bootstrap
