// SPDX-License-Identifier: AGPL-3.0-only
import type { Sample } from './compiler'
import type { Drawing, Obj, ParamDecl, Session } from './runtime'
import { hex, num, shapes } from './shapes'
import { type ProbeBudget, fit, emit, evaluate, type NumericIR } from './expressions'

export const close = (a: number, b: number) => Math.abs(a - b) < 0.002
const numeric = ['width', 'height', 'strokeWidth', 'x', 'y', 'rotation', 'fontSize', 'radius']
export const props = [...numeric, 'fill', 'stroke']

export function param(key: string, label: string, value: any, min = 0, max = 500): Obj {
  return typeof value === 'number'
    ? { key, label, type: 'number', default: value, min: Math.min(min, value), max: Math.max(max, value) }
    : { key, label, type: 'color', default: value }
}

// Lightweight static hints only prioritize probes. Avoids host-side AST parsing DoS.
const hints = new WeakMap<Obj, Set<string>>()
function accesses(resource: Obj) {
  if (hints.has(resource)) return hints.get(resource)!
  const keys = new Set<string>()
  const code = typeof resource.code === 'string' ? resource.code : ''
  for (const m of code.matchAll(/\.\s*([A-Za-z_$]\w*)/g)) keys.add(m[1])
  hints.set(resource, keys)
  return keys
}

function numericSamples(d: ParamDecl, v: number): number[] {
  const lo = Number.isFinite(d.min) ? d.min! : Math.min(0, v - 1)
  const hi = Number.isFinite(d.max) ? d.max! : Math.max(1, v + 1)
  const step = Math.max(1e-3, (hi - lo) * 0.25)
  const candidates = [
    v + step,
    v - step,
    (lo + hi) / 2,
    hi,
    lo,
    lo + (hi - lo) * 0.37,
    lo + (hi - lo) * 0.81,
  ].filter((x) => Number.isFinite(x) && x >= lo && x <= hi && Math.abs(x - v) > 1e-6)
  const uniq: number[] = []
  for (const x of candidates) {
    if (!uniq.some((u) => Math.abs(u - x) < 1e-6)) uniq.push(x)
    if (uniq.length >= 4) break
  }
  return uniq
}

function probeAll(session: Session, input: Obj, variants: Obj[]): (Drawing | null)[] {
  if (variants.length <= 6) return session.probeBatch(input, variants)
  const out: (Drawing | null)[] = []
  for (let i = 0; i < variants.length; i += 6) {
    out.push(...session.probeBatch(input, variants.slice(i, i + 6)))
  }
  return out
}

type PropBinding =
  | { kind: 'numeric'; model: NumericIR; declName: string; expr: string }
  | { kind: 'joint'; a: NumericIR; aName: string; b: NumericIR; bName: string; base: number; q: number; expr: string }
  | { kind: 'color'; declName: string; expr: string }
  | { kind: 'map'; declName: string; map: Map<string | boolean, number | string>; expr: string }

type CachedEntry = {
  bindings: Map<string, PropBinding> // key: `${layerIdx}:${prop}`
  usedKeys: Set<string>
  uncertain: string[]
}

export class ProbeCache {
  private entries = new Map<string, CachedEntry[]>()

  key(s: Sample): string {
    const struct = s.layers.map((l) => [
      l.shape,
      l.svg ?? '',
      l.fillMode ?? '',
      l.strokeMode ?? '',
      l.fillIndex ?? -1,
      l.strokeIndex ?? -1,
      l.radiusMode ?? '',
    ])
    const declSig = s.declarations.map((d) => [d.name, typeof s.params[d.name]])
    return JSON.stringify([s.resource.id, s.u.kind, s.u.points.length > 1, struct, declSig])
  }

  get(k: string) {
    return this.entries.get(k)
  }

  add(k: string, entry: CachedEntry) {
    let list = this.entries.get(k)
    if (!list) {
      if (this.entries.size >= 512) this.entries.delete(this.entries.keys().next().value!)
      list = []
      this.entries.set(k, list)
    }
    if (list.length < 4) list.push(entry)
  }
}

function evalBinding(b: PropBinding, paramValues: Obj): number | string | undefined {
  if (b.kind === 'numeric') {
    const x = paramValues[b.declName]
    return typeof x === 'number' ? evaluate(b.model, x) : undefined
  }
  if (b.kind === 'joint') {
    const x = paramValues[b.aName]
    const y = paramValues[b.bName]
    if (typeof x !== 'number' || typeof y !== 'number') return undefined
    return (
      evaluate(b.a, x) +
      evaluate(b.b, y) -
      b.base +
      b.q * (x - b.a.origin) * (y - b.b.origin)
    )
  }
  if (b.kind === 'color') {
    return hex(paramValues[b.declName])
  }
  return b.map.get(paramValues[b.declName])
}

function valueMatches(expected: number | string | undefined, actual: unknown): boolean {
  if (expected === undefined || actual === undefined) return false
  if (typeof expected === 'number' && typeof actual === 'number') return close(expected, actual)
  if (typeof expected === 'string' && typeof actual === 'string') return expected === actual
  return false
}

function buildVerifyVariant(s: Sample): Obj | undefined {
  const variant: Obj = { ...s.params }
  let perturbed = false
  for (const d of s.declarations) {
    const v = s.params[d.name]
    if (typeof v === 'number') {
      const xs = numericSamples(d, v)
      if (!xs.length) continue
      variant[d.name] = xs[0]
      perturbed = true
    } else if (d.type === 'color') {
      variant[d.name] = hex(v) === '#A2B3C4' ? '#C4B3A2' : '#A2B3C4'
      perturbed = true
    } else if (typeof v === 'boolean') {
      variant[d.name] = !v
      perturbed = true
    } else if (d.type === 'enum' && Array.isArray(d.options)) {
      const alt = d.options.find((o: Obj) => typeof o?.value === 'string' && o.value !== v)
      if (!alt) continue
      variant[d.name] = alt.value
      perturbed = true
    }
  }
  return perturbed ? variant : undefined
}

function sameStructure(a: Obj[], b: Obj[]): boolean {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i++) {
    for (const k of ['shape', 'svg', 'fillMode', 'strokeMode', 'fillIndex', 'strokeIndex', 'radiusMode']) {
      if (a[i][k] !== b[i][k]) return false
    }
  }
  return true
}

function makeParamDef(d: ParamDecl, key: string, v: any): Obj {
  const label = String(d.label || d.name).slice(0, 64)
  const p = param(
    key,
    label,
    v,
    Number.isFinite(d.min) ? d.min : Math.min(0, v - 1),
    Number.isFinite(d.max) ? d.max : Math.max(1, v + 1),
  )
  if (typeof v === 'boolean') p.type = 'bool'
  if (d.type === 'enum' && Array.isArray(d.options)) {
    p.type = 'choice'
    p.options = d.options.map((a: Obj) => ({
      value: String(a.value),
      label: String(a.label || a.value).slice(0, 64),
    }))
  }
  return p
}

function tryFastVerify(
  s: Sample,
  params: Obj[],
  layers: Obj[],
  budget: ProbeBudget,
  cache: ProbeCache,
  cacheKey: string,
): string[] | undefined {
  const candidates = cache.get(cacheKey)
  if (!candidates?.length || !s.session) return undefined
  const variant = buildVerifyVariant(s)
  if (!variant || !budget.take(1)) return undefined
  let altLayers: Obj[]
  try {
    const [draw] = s.session.probeBatch(s.input, [variant])
    if (!draw) return undefined
    altLayers = shapes(draw, s.u, s.input.frame.palette).layers
  } catch {
    return undefined
  }
  if (!sameStructure(s.layers, altLayers)) return undefined

  for (const entry of candidates) {
    let ok = true
    for (let i = 0; i < s.layers.length && ok; i++) {
      for (const k of props) {
        const base = s.layers[i][k]
        const alt = altLayers[i][k]
        const b = entry.bindings.get(i + ':' + k)
        if (b) {
          if (!valueMatches(evalBinding(b, s.params), base) || !valueMatches(evalBinding(b, variant), alt)) {
            ok = false
            break
          }
        } else if (base !== alt) {
          ok = false
          break
        }
      }
    }
    if (!ok) continue
    for (const [id, b] of entry.bindings) {
      const sep = id.indexOf(':')
      const i = Number(id.slice(0, sep))
      const k = id.slice(sep + 1)
      layers[i][k] = b.expr
    }
    for (const [idx, d] of s.declarations.entries()) {
      const key = 'source' + idx
      if (entry.usedKeys.has(key)) {
        params.push(makeParamDef(d, key, s.params[d.name]))
      }
    }
    return [...entry.uncertain]
  }
  return undefined
}

export function probes(s: Sample, params: Obj[], layers: Obj[], budget: ProbeBudget, cache?: ProbeCache) {
  if (!s.declarations.length) return []

  const cacheKey = cache ? cache.key(s) : ''
  if (cache) {
    const cached = tryFastVerify(s, params, layers, budget, cache, cacheKey)
    if (cached !== undefined) return cached
  }

  const keys = accesses(s.resource)
  const decls = s.declarations.slice().sort((a, b) => +keys.has(b.name) - +keys.has(a.name))
  const uncertain = new Set<string>()
  const effects = new Map<string, { model: NumericIR; d: Obj; x: number[] }[]>()
  const extras: { at: number; layer: Obj }[] = []
  const bindings = new Map<string, PropBinding>()
  let hasStructuralBranch = false

  for (const d of decls) {
    const v = s.params[d.name],
      key = 'source' + s.declarations.indexOf(d)
    const label = String(d.label || d.name).slice(0, 64)
    let samples: any[] = []
    if (typeof v === 'number') {
      samples = numericSamples(d, v)
    } else if (d.type === 'color') samples = ['#A2B3C4', '#C4B3A2']
    else if (typeof v === 'boolean') samples = [!v]
    else if (d.type === 'enum' && Array.isArray(d.options) && d.options.length <= 12)
      samples = d.options.map((x: Obj) => x?.value).filter((x: any) => x !== v && typeof x === 'string')
    if (!samples.length || !s.session || !budget.take(samples.length)) {
      uncertain.add(d.name)
      continue
    }
    try {
      const validSamples: any[] = []
      const alternatives: Obj[][] = []
      const draws = probeAll(
        s.session,
        s.input,
        samples.map((value) => ({ ...s.params, [d.name]: value })),
      )
      for (const [index, value] of samples.entries()) {
        try {
          const draw = draws[index]
          if (!draw) continue
          alternatives.push(shapes(draw, s.u, s.input.frame.palette).layers)
          validSamples.push(value)
        } catch {
          // Tolerate boundary failures (e.g. width=0) if other interior probes succeed.
        }
      }
      if (!alternatives.length || (typeof v === 'number' && alternatives.length < 2)) {
        uncertain.add(d.name)
        continue
      }
      samples = validSamples
      if (typeof v === 'boolean' && alternatives.length === 1 && alternatives[0].length < s.layers.length) {
        // A visibility switch may remove several layers. Match in paint order.
        const other = alternatives[0],
          absent: number[] = []
        let j = 0
        for (const [i, layer] of s.layers.entries()) {
          if (JSON.stringify(layer) === JSON.stringify(other[j])) j++
          else absent.push(i)
        }
        if (j === other.length && absent.every((i) => !layers[i].when)) {
          for (const i of absent) layers[i].when = v ? key : '!' + key
          params.push({ key, label, type: 'bool', default: v })
          hasStructuralBranch = true
          continue
        }
      }
      if (typeof v === 'boolean' && alternatives.length === 1 && alternatives[0].length > s.layers.length) {
        // Default false: toggling true reveals extra layers. Include them guarded by `when`.
        const other = alternatives[0],
          extra: { at: number; layer: Obj }[] = []
        let j = 0
        for (const [i, layer] of other.entries()) {
          if (j < s.layers.length && JSON.stringify(layer) === JSON.stringify(s.layers[j])) j++
          else extra.push({ at: j, layer })
        }
        if (j === s.layers.length && layers.length + extras.length + extra.length <= 64) {
          for (let k = 0; k < extra.length; k++) {
            const { at, layer } = extra[k]
            extras.push({ at, layer: { ...layer, id: key + '_extra_' + k, when: v ? '!' + key : key } })
          }
          params.push({ key, label, type: 'bool', default: v })
          hasStructuralBranch = true
          continue
        }
      }
      const structuralMismatch = alternatives.some((ls) => !sameStructure(ls, s.layers))
      if (structuralMismatch) {
        // Support enum parameters that switch layer structure/shape across options.
        if (
          d.type === 'enum' &&
          typeof v === 'string' &&
          /^[\w-]{1,32}$/.test(v) &&
          Array.isArray(d.options) &&
          samples.length === d.options.length - 1 &&
          samples.every((x) => typeof x === 'string' && /^[\w-]{1,32}$/.test(x)) &&
          !hasStructuralBranch &&
          layers.every((l) => !l.when)
        ) {
          const total = layers.length + alternatives.reduce((n, ls) => n + ls.length, 0)
          if (total <= 64) {
            for (const l of layers) l.when = key + " == '" + v + "'"
            for (const [optIdx, ls] of alternatives.entries()) {
              const optVal = samples[optIdx]
              for (const [k, l] of ls.entries()) {
                extras.push({
                  at: layers.length,
                  layer: { ...l, id: key + '_opt' + optIdx + '_' + k, when: key + " == '" + optVal + "'" },
                })
              }
            }
            params.push(makeParamDef(d, key, v))
            hasStructuralBranch = true
            continue
          }
        }
        uncertain.add(d.name)
        continue
      }
      let changed = false
      for (let i = 0; i < s.layers.length; i++) {
        for (const k of props) {
          const base = s.layers[i][k],
            values = alternatives.map((ls) => ls[i][k])
          if (values.every((x) => x === base) || base == null) continue
          let expr = ''
          let binding: PropBinding | undefined
          if (
            typeof v === 'number' &&
            typeof base === 'number' &&
            samples.length >= 2 &&
            values.every(Number.isFinite)
          ) {
            const model = fit(key, v, base, samples, values, k)
            if (model) {
              const list = effects.get(i + ':' + k) ?? []
              list.push({ model, d, x: samples })
              effects.set(i + ':' + k, list)
              expr = '=' + emit(model)
              binding = { kind: 'numeric', model, declName: d.name, expr }
            }
          } else if (d.type === 'color' && hex(v) === base && values.every((x, j) => x === samples[j])) {
            expr = '=' + key
            binding = { kind: 'color', declName: d.name, expr }
          } else if (
            (d.type === 'enum' || typeof v === 'boolean') &&
            [base, ...values].every((x) => Number.isFinite(x) || hex(x))
          ) {
            const literal = (x: any) => (typeof x === 'number' ? String(x) : "'" + hex(x) + "'")
            if (typeof v === 'boolean') {
              expr = '=' + key + ' ? ' + literal(v ? base : values[0]) + ' : ' + literal(v ? values[0] : base)
              const map = new Map<string | boolean, number | string>([
                [v, typeof base === 'number' ? base : hex(base)!],
                [!v, typeof values[0] === 'number' ? values[0] : hex(values[0])!],
              ])
              binding = { kind: 'map', declName: d.name, map, expr }
            } else if (samples.every((x) => /^[\w-]{1,32}$/.test(x))) {
              expr =
                '=' +
                samples.map((x, j) => key + " == '" + x + "' ? " + literal(values[j]) + ' : ').join('') +
                literal(base)
              const map = new Map<string | boolean, number | string>([
                [v, typeof base === 'number' ? base : hex(base)!],
              ])
              samples.forEach((x, j) => map.set(x, typeof values[j] === 'number' ? values[j] : hex(values[j])!))
              binding = { kind: 'map', declName: d.name, map, expr }
            }
          }
          if (!expr) uncertain.add(d.name)
          if (expr && binding) {
            layers[i][k] = expr
            bindings.set(i + ':' + k, binding)
            changed = true
          }
        }
      }
      if (changed) {
        params.push(makeParamDef(d, key, v))
      } else uncertain.add(d.name)
    } catch {
      uncertain.add(d.name)
    }
  }
  const joint = new Map<string, Obj[][]>()
  for (const [id, list] of effects) {
    if (list.length < 2) continue
    const sep = id.indexOf(':')
    const i = Number(id.slice(0, sep)),
      k = id.slice(sep + 1),
      base = s.layers[i][k]
    try {
      if (!s.session || list.length !== 2) throw Error()
      const [a, b] = list
      const pairs = [
        [a.x[0], b.x[0]],
        [a.x[1], b.x[0]],
        [a.x[0], b.x[1]],
      ]
      const variants = pairs.map(([x, y]) => ({ ...s.params, [a.d.name]: x, [b.d.name]: y }))
      const cacheKeyJoint = a.model.key + '|' + b.model.key
      let observed = joint.get(cacheKeyJoint)
      if (!observed) {
        if (!budget.take(3)) throw Error()
        observed = s.session
          .probeBatch(s.input, variants)
          .map((draw) => (draw ? shapes(draw, s.u, s.input.frame.palette).layers : []))
        joint.set(cacheKeyJoint, observed)
      }
      const draws = observed
      const mixed = pairs.map(([x, y], j) => {
        const draw = draws[j]
        if (!draw) throw Error()
        const layer = draw[i]
        if (layer.shape !== s.layers[i].shape || !Number.isFinite(layer[k])) throw Error()
        return (
          (layer[k] - evaluate(a.model, x) - evaluate(b.model, y) + base) /
          ((x - a.model.origin) * (y - b.model.origin))
        )
      })
      const q = num(mixed[0])
      if (
        !mixed.every((v, j) =>
          close((v - q) * (pairs[j][0] - a.model.origin) * (pairs[j][1] - b.model.origin), 0),
        )
      )
        throw Error()
      const expr =
        '=(' +
        emit(a.model) +
        ') + (' +
        emit(b.model) +
        ') - (' +
        base +
        ')' +
        (q
          ? ' + ' +
            q +
            ' * (' +
            a.model.key +
            ' - (' +
            a.model.origin +
            ')) * (' +
            b.model.key +
            ' - (' +
            b.model.origin +
            '))'
          : '')
      layers[i][k] = expr
      bindings.set(id, {
        kind: 'joint',
        a: a.model,
        aName: a.d.name,
        b: b.model,
        bName: b.d.name,
        base,
        q,
        expr,
      })
    } catch {
      layers[i][k] = base
      bindings.delete(id)
      for (const v of list) uncertain.add(v.d.name)
    }
  }
  // Insert extra layers in descending anchor index order so earlier splices don't shift later indices.
  if (extras.length) {
    const indexed = extras.map((e, idx) => ({ ...e, idx })).sort((a, b) => b.at - a.at || b.idx - a.idx)
    for (const { at, layer } of indexed) layers.splice(at, 0, layer)
  }
  // Never expose orphan controls after a failed joint validation.
  const live = new Set(
    layers.flatMap((l) =>
      Object.values(l).flatMap((v) => (typeof v === 'string' ? (v.match(/\bsource\d+\b/g) ?? []) : [])),
    ),
  )
  for (let i = params.length - 1; i >= 0; i--) if (!live.has(params[i].key)) params.splice(i, 1)

  if (cache && !hasStructuralBranch) {
    cache.add(cacheKey, { bindings, usedKeys: live, uncertain: [...uncertain] })
  }

  return [...uncertain]
}
