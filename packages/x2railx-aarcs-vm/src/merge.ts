// SPDX-License-Identifier: AGPL-3.0-only
import type { Obj } from './runtime'

// Token-aware identifier rewrite that skips string literals and `.property` accesses.
export function rewriteExpr(expr: string, keys: Set<string>, prefix: string): string {
  return expr.replace(
    /'(?:\\.|[^'\\])*'|"(?:\\.|[^"\\])*"|(\.\s*[a-zA-Z_$]\w*)|([a-zA-Z_$]\w*)/g,
    (match, prop, ident) => {
      if (prop) return match
      if (ident && keys.has(ident)) return prefix + ident
      return match
    },
  )
}

// A point style can switch with passenger count only when the observed
// mapping is unambiguous. Keep link endpoints and cluster styles independent.
export function merge(st: Obj[], bindings: Obj[], observations: Map<Obj, { resource: Obj; count: number }>) {
  const byResource = new Map<Obj, Map<number, Set<number>>>()
  const byStyle = new Map<number, Obj[]>()
  const excluded = new Set<number>()
  for (const b of bindings) {
    let list = byStyle.get(b.style)
    if (!list) byStyle.set(b.style, (list = []))
    list.push(b)
    const obs = observations.get(b)
    if (!obs) {
      excluded.add(b.style)
      continue
    }
    let table = byResource.get(obs.resource)
    if (!table) byResource.set(obs.resource, (table = new Map()))
    let group = table.get(obs.count)
    if (!group) table.set(obs.count, (group = new Set()))
    group.add(b.style)
  }
  const removed = new Set<number>()
  for (const [resource, table] of byResource) {
    if (!table.has(1) || table.size < 2 || [...table.values()].some((v) => v.size !== 1)) continue
    const counts = [...table.keys()].sort((a, b) => a - b)
    if (counts[0] !== 1) continue
    const indexes = counts.map((n) => [...table.get(n)!][0])
    const choices = [...new Set(indexes)]
    if (choices.length < 2 || choices.length > 4 || choices.some((i) => excluded.has(i))) continue
    const defs = choices.map((i) => st[i])
    if (
      defs.reduce((n, s) => n + s.layers.length, 0) > 128 ||
      defs.some((d) => d.layers.some((l: Obj) => l.repeat || l.when || l.codePathId != null)) ||
      defs.reduce((n, s) => n + s.params.length, 0) > 24
    )
      continue
    const mode: Obj = {
      key: 'appearance',
      label: '站标类型',
      type: 'choice',
      default: 'auto',
      options: [{ value: 'auto', label: '自动' }],
    }
    const combined: Obj = {
      schema: 2,
      name: resource.name,
      context: true,
      clusterFallback: true,
      params: [mode],
      layers: [],
    }
    const dest = choices[0]
    for (const [v, index] of choices.entries()) {
      const prefix = 'v' + v + '_',
        style = st[index]
      const ids = counts.filter((_, ci) => indexes[ci] === index)
      const label =
        (ids[0] === 1 ? '单线站' : ids.join(' / ') + ' 线换乘') +
        ' · ' +
        style.name.slice(resource.name.length + 3).split(' #')[0]
      mode.options.push({ value: 'v' + v, label })
      const lastCount = counts[counts.length - 1]
      const test = ids
        .map((n) => {
          const ci = counts.indexOf(n)
          if (ci === 0) return 'passengerLineCount <= ' + n
          if (n === lastCount) {
            const prev = counts[ci - 1]
            return 'passengerLineCount >= ' + (prev + 1)
          }
          const prev = counts[ci - 1]
          return prev + 1 === n
            ? 'passengerLineCount == ' + n
            : '(passengerLineCount >= ' + (prev + 1) + ' && passengerLineCount <= ' + n + ')'
        })
        .join(' || ')
      const when = "appearance == 'v" + v + "' || (appearance == 'auto' && (" + test + '))'
      const keys = new Set<string>(style.params.map((p: Obj) => p.key))
      for (const p of style.params)
        combined.params.push({ ...p, key: prefix + p.key, group: label, visibleWhen: when })
      for (const l of style.layers) {
        const layer: Obj = { ...l, id: prefix + l.id, when }
        for (const [k, x] of Object.entries(l))
          if (typeof x === 'string' && x.startsWith('=')) {
            layer[k] = rewriteExpr(x, keys, prefix)
          }
        combined.layers.push(layer)
      }
      for (const b of byStyle.get(index) || []) {
        b.style = dest
        b.params = Object.fromEntries(Object.entries(b.params).map(([k, x]) => [prefix + k, x]))
      }
      if (index !== dest) removed.add(index)
    }
    st[dest] = combined
  }
  const remap = new Map<number, number>()
  const styles = st.filter((_, i) => {
    if (removed.has(i)) return false
    remap.set(i, remap.size)
    return true
  })
  for (const b of bindings) b.style = remap.get(b.style)
  return styles
}
