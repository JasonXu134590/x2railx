// SPDX-License-Identifier: AGPL-3.0-only
import { num } from './shapes'

export class ProbeBudget {
  used = 0
  private ceiling = 40000
  // Spread work across all eligible samples. Unused quota carries forward.
  allocate(index: number, total: number) {
    this.ceiling = Math.floor((40000 * index) / total)
  }
  take(n: number) {
    if (this.used + n > this.ceiling) return false
    this.used += n
    return true
  }
}

export type TrigTerms = {
  offset: number
  cos: number
  sin: number
  scale: number // 1 for degrees, 180/PI for radians (emitted for Core's degree-based sin/cos)
}

export type NumericIR = {
  key: string
  origin: number
  slope: number
  intercept: number
  square: number
  clamp?: 'min' | 'max' | 'both'
  bound?: number
  hiBound?: number
  trig?: TrigTerms
}

function linearLeastSquares(pts: { x: number; y: number }[]) {
  const n = pts.length
  let sx = 0,
    sy = 0
  for (const p of pts) {
    sx += p.x
    sy += p.y
  }
  const mx = sx / n,
    my = sy / n
  let sxx = 0,
    sxy = 0
  for (const p of pts) {
    const dx = p.x - mx
    sxx += dx * dx
    sxy += dx * (p.y - my)
  }
  if (sxx < 1e-12) return undefined
  const slope = sxy / sxx
  return { slope, intercept: my - slope * mx }
}

function solve3x3(A: number[][], b: number[]): [number, number, number] | undefined {
  const M = A.map((row, i) => [...row, b[i]])
  for (let col = 0; col < 3; col++) {
    let pivot = col
    for (let r = col + 1; r < 3; r++) if (Math.abs(M[r][col]) > Math.abs(M[pivot][col])) pivot = r
    if (Math.abs(M[pivot][col]) < 1e-9) return undefined
    if (pivot !== col) [M[col], M[pivot]] = [M[pivot], M[col]]
    const div = M[col][col]
    for (let j = col; j < 4; j++) M[col][j] /= div
    for (let r = 0; r < 3; r++) {
      if (r === col) continue
      const f = M[r][col]
      for (let j = col; j < 4; j++) M[r][j] -= f * M[col][j]
    }
  }
  return [M[0][3], M[1][3], M[2][3]]
}

// Fit on observations and check the emitted (rounded) coefficients
// on every sample, including the original drawing.
export function fit(
  key: string,
  v: number,
  base: number,
  x: number[],
  y: number[],
  propName?: string,
): NumericIR | undefined {
  const allX = [v, ...x]
  const allY = [base, ...y]
  const matches = (m: NumericIR) => allX.every((t, i) => Math.abs(evaluate(m, t) - allY[i]) < 0.002)
  const points = allX.map((value, i) => ({ x: value, y: allY[i] })).sort((p, q) => p.x - q.x)

  const ls = linearLeastSquares(points)
  if (ls) {
    const linear: NumericIR = {
      key,
      origin: v,
      slope: num(ls.slope),
      intercept: num(ls.intercept),
      square: 0,
    }
    if (matches(linear)) return linear
  }

  if (points.length >= 4) {
    const minY = Math.min(...allY)
    const maxY = Math.max(...allY)

    // Single-sided clamp: max(lo, body) or min(hi, body)
    for (const clamp of ['min', 'max'] as const) {
      const bound = clamp === 'max' ? minY : maxY
      const free = points.filter((p) => Math.abs(p.y - bound) > 0.002)
      const clampedCount = points.length - free.length
      if (free.length < 2 || clampedCount < 1 || (points.length >= 5 && free.length + clampedCount < 5))
        continue
      if (free.length === 2 && clampedCount < 2) continue
      const fls = linearLeastSquares(free)
      if (!fls) continue
      const model: NumericIR = {
        key,
        origin: v,
        slope: num(fls.slope),
        intercept: num(fls.intercept),
        square: 0,
        clamp,
        bound: num(bound),
      }
      if (matches(model)) return model
    }

    // Double-sided clamp: clamp(slope * key + intercept, lo, hi)
    if (points.length >= 5 && maxY - minY > 0.004) {
      const free = points.filter((p) => p.y > minY + 0.002 && p.y < maxY - 0.002)
      const atLo = points.filter((p) => Math.abs(p.y - minY) <= 0.002)
      const atHi = points.filter((p) => Math.abs(p.y - maxY) <= 0.002)
      const fitSet =
        free.length >= 2
          ? free
          : free.length === 1 && atLo.length >= 2 && atHi.length >= 2
            ? [
                atLo[0].x < atHi[0].x ? atLo[atLo.length - 1] : atLo[0],
                free[0],
                atLo[0].x < atHi[0].x ? atHi[0] : atHi[atHi.length - 1],
              ]
            : undefined
      if (fitSet && atLo.length >= 1 && atHi.length >= 1) {
        const fls = linearLeastSquares(fitSet)
        if (
          fls &&
          atLo.some((p) => fls.slope * p.x + fls.intercept < minY - 0.01) &&
          atHi.some((p) => fls.slope * p.x + fls.intercept > maxY + 0.01)
        ) {
          const model: NumericIR = {
            key,
            origin: v,
            slope: num(fls.slope),
            intercept: num(fls.intercept),
            square: 0,
            clamp: 'both',
            bound: num(minY),
            hiBound: num(maxY),
          }
          if (matches(model)) return model
        }
      }
    }

    // Quadratic fit using 3 well-spaced points
    const p0 = points[0]
    const p1 = points[Math.floor(points.length / 2)]
    const p2 = points[points.length - 1]
    const sol = solve3x3(
      [
        [p0.x * p0.x, p0.x, 1],
        [p1.x * p1.x, p1.x, 1],
        [p2.x * p2.x, p2.x, 1],
      ],
      [p0.y, p1.y, p2.y],
    )
    if (sol) {
      const [q, slope, intercept] = sol
      const quadratic: NumericIR = {
        key,
        origin: v,
        slope: num(slope),
        intercept: num(intercept),
        square: num(q),
      }
      if (matches(quadratic)) return quadratic
    }
  }

  // Trigonometric / polar offset fit for coordinates (x, y)
  if ((propName === 'x' || propName === 'y') && points.length >= 5) {
    for (const scale of [1, 180 / Math.PI]) {
      const degToRad = (t: number) => (t * scale * Math.PI) / 180
      let sol: [number, number, number] | undefined
      for (let i = 0; i < points.length - 2 && !sol; i++) {
        for (let j = i + 1; j < points.length - 1 && !sol; j++) {
          for (let k = j + 1; k < points.length && !sol; k++) {
            const p0 = points[i],
              p1 = points[j],
              p2 = points[k]
            sol = solve3x3(
              [
                [1, Math.cos(degToRad(p0.x)), Math.sin(degToRad(p0.x))],
                [1, Math.cos(degToRad(p1.x)), Math.sin(degToRad(p1.x))],
                [1, Math.cos(degToRad(p2.x)), Math.sin(degToRad(p2.x))],
              ],
              [p0.y, p1.y, p2.y],
            )
          }
        }
      }
      if (!sol) continue
      const [offset, c, s] = sol
      if (Math.hypot(c, s) < 0.01) continue
      const trigModel: NumericIR = {
        key,
        origin: v,
        slope: 0,
        intercept: 0,
        square: 0,
        trig: {
          offset: num(offset),
          cos: num(c),
          sin: num(s),
          scale: scale === 1 ? 1 : num(scale),
        },
      }
      if (matches(trigModel)) return trigModel
    }
  }
}

export function evaluate(m: NumericIR, t: number) {
  if (m.trig) {
    const rad = (t * m.trig.scale * Math.PI) / 180
    return m.trig.offset + m.trig.cos * Math.cos(rad) + m.trig.sin * Math.sin(rad)
  }
  const v = m.square * t * t + m.slope * t + m.intercept
  if (m.clamp === 'both') return Math.max(m.bound!, Math.min(m.hiBound!, v))
  return m.clamp ? Math[m.clamp](v, m.bound!) : v
}

export function emit(m: NumericIR) {
  if (m.trig) {
    const arg = m.trig.scale === 1 ? m.key : m.trig.scale + ' * ' + m.key
    const parts: string[] = []
    if (m.trig.offset) parts.push(String(m.trig.offset))
    if (m.trig.cos) parts.push(m.trig.cos + ' * cos(' + arg + ')')
    if (m.trig.sin) parts.push(m.trig.sin + ' * sin(' + arg + ')')
    return parts.length ? parts.join(' + ') : '0'
  }
  const body =
    (m.square ? m.square + ' * ' + m.key + ' * ' + m.key + ' + ' : '') +
    m.slope +
    ' * ' +
    m.key +
    ' + ' +
    m.intercept
  if (m.clamp === 'both') return 'clamp(' + body + ',' + m.bound + ',' + m.hiBound + ')'
  return m.clamp ? m.clamp + '(' + m.bound + ',' + body + ')' : body
}
