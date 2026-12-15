// SPDX-License-Identifier: AGPL-3.0-only
import type { Drawing, Obj } from './runtime'
import type { Unit } from './scene'
import { num } from './shapes'

// Recognise a complete family of rotated line-colour polygons. Work in
// station-local coordinates before SVG rounding. Check every vertex against
// the proposed transform, including winding, before discarding any geometry.
export function motif(d: Drawing, u: Unit, layers: Obj[], order: Map<number, number>) {
  const lines = [...new Set<number>(u.points.flatMap((p) => p.relatedLines.map((l: Obj) => l.id)))]
  const n = lines.length
  if (n < 2 || n > 32 || layers.length < n || d.ops.length < n) return
  const ops = d.ops.slice(-n)
  const ids = ops.map((o) => {
    const c = o.color as Obj
    return c?.$colorRef === 'line' ? (c.lineId as number) : null
  })
  if (new Set(ids).size !== n || !lines.every((id) => ids.includes(id))) return
  if (
    ops.some(
      (o, i) =>
        layers[i].shape !== 'svg' ||
        o.stroke ||
        o.alpha !== 1 ||
        o.g.length !== ops[0].g.length ||
        o.g.length < 4 ||
        o.g[0][0] !== 'moveTo' ||
        o.g.at(-1)?.[0] !== 'closePath' ||
        o.g.slice(1, -1).some((a: unknown[]) => a[0] !== 'lineTo'),
    )
  )
    return
  const points = ops.map((o) => o.g.slice(0, -1) as [string, number, number][])
  let x = 0,
    y = 0
  for (const polygon of points)
    for (const [, px, py] of polygon) {
      x += px
      y += py
    }
  x /= n * points[0].length
  y /= n * points[0].length
  const r = Math.max(...points[0].map(([, a, b]) => Math.hypot(a - x, b - y)))
  if (!Number.isFinite(r) || r < 0.1 || r > 128) return
  const match = (sign: number) =>
    points.every((polygon, i) => {
      const angle = (sign * i * 2 * Math.PI) / n,
        c = Math.cos(angle),
        s = Math.sin(angle)
      return polygon.every(([, a, b], j) => {
        const dx = points[0][j][1] - x,
          dy = points[0][j][2] - y
        return Math.hypot(dx * c - dy * s - (a - x), dx * s + dy * c - (b - y)) < 0.0001
      })
    })
  const sign = match(1) ? 1 : match(-1) ? -1 : 0
  if (!sign) return
  const path =
    points[0]
      .map(([, a, b], i) => (i ? 'L' : 'M') + num(((a - x) * 100) / r) + ' ' + num(((b - y) * 100) / r))
      .join('') + 'Z'
  const svg =
    "<svg xmlns='http://www.w3.org/2000/svg' viewBox='-100 -100 200 200'><path fill='#000000' d='" +
    path +
    "'/></svg>"
  // The renderer enumerates paths in project order. A cluster script can
  // enumerate them in member order; encode that permutation per instance.
  lines.sort((a, b) => order.get(a)! - order.get(b)!)
  return {
    svg,
    n,
    sign,
    slots: lines.map((id) => ids.indexOf(id)),
    size: num(2 * r),
    x: num(x - u.origin[0]),
    y: num(y - u.origin[1]),
  }
}
export type Motif = NonNullable<ReturnType<typeof motif>>

export class Motifs {
  private groups = new Map<string, { index: number; masks: Map<number, string> }[]>()
  bind(styles: Obj[], resource: Obj, pattern: Motif, base: Obj) {
    const { n, sign, svg, slots, size, x, y } = pattern
    const cyclic = slots.every((v, i) => v === (slots[0] + i) % n)
    if (!cyclic && n > 12) return
    const key = JSON.stringify([
      resource.id,
      sign,
      base.layers,
      base.params.map(({ default: v, ...p }: Obj) => p),
    ])
    const groups = this.groups.get(key) ?? []
    let group = groups.find((g) => g.masks.get(n) === svg) ?? groups.find((g) => !g.masks.has(n))
    if (!group) {
      if (styles.length >= 512) throw Error('样式数量超限')
      group = { index: styles.length, masks: new Map() }
      groups.push(group)
      this.groups.set(key, groups)
      styles.push({
        ...base,
        name: resource.name + ' · 多线图案' + (groups.length > 1 ? ' #' + groups.length : ''),
        clusterOrigin: ['=cluster.center.x', '=cluster.center.y'],
        params: [
          ...base.params,
          { key: 'symbolSize', label: '图案直径', type: 'number', default: size, min: 0.1, max: 256 },
          { key: 'symbolAngle', label: '图案旋转', type: 'number', default: 0, min: -180, max: 180 },
          {
            key: 'symbolX',
            label: '图案水平偏移',
            type: 'number',
            default: 0,
            min: -1000,
            max: 1000,
            advanced: true,
          },
          {
            key: 'symbolY',
            label: '图案垂直偏移',
            type: 'number',
            default: 0,
            min: -1000,
            max: 1000,
            advanced: true,
          },
        ],
      })
    }
    const style = styles[group.index]
    const params: Obj = {}
    for (const p of base.params) params[p.key] = p.default
    Object.assign(params, { symbolSize: size, symbolX: x, symbolY: y })
    if (!group.masks.has(n)) {
      group.masks.set(n, svg)
      const counts = [...group.masks.keys()].sort((a, b) => a - b)
      const previous: Obj[] = style.layers
      style.layers = [
        ...counts.map((k, index) => {
          const conditions = []
          if (index) conditions.push('passengerLineCount >= ' + k)
          if (index + 1 < counts.length) conditions.push('passengerLineCount < ' + counts[index + 1])
          return {
            id: 'pattern' + k,
            shape: 'svg',
            svg: group!.masks.get(k),
            ...(conditions.length ? { when: conditions.join(' && ') } : {}),
            fill: '=item.color',
            strokeWidth: 0,
            repeat: { over: 'lines', count: 32 },
            width: '=symbolSize',
            height: '=symbolSize',
            x: '=symbolX',
            y: '=symbolY',
            rotation:
              previous.find((l) => l.id === 'pattern' + k)?.rotation ??
              '=symbolAngle + i * ' + sign * 360 + ' / max(1,count)',
          }
        }),
        ...base.layers,
      ]
    }
    // Keep the common cyclic case parameter-free except for the start angle.
    if (cyclic) params.symbolAngle = (((sign * 360 * slots[0]) / n + 540) % 360) - 180
    else {
      const layer = style.layers.find((l: Obj) => l.id === 'pattern' + n)

      let expr = 'i'
      for (let i = n - 1; i >= 0; i--) {
        const key = 'slot' + i
        if (!style.params.some((p: Obj) => p.key === key))
          style.params.push({
            key,
            type: 'number',
            label: '线路 ' + (i + 1) + ' 图案位置',
            default: i,
            min: 0,
            max: 31,
            advanced: true,
          })
        params[key] = slots[i]
        expr = 'i == ' + i + ' ? ' + key + ' : (' + expr + ')'
      }
      layer.rotation = '=symbolAngle + (' + expr + ') * ' + sign * 360 + ' / max(1,count)'
    }
    for (const p of style.params) if (params[p.key] === p.default) delete params[p.key]
    return { style: group.index, params }
  }
}
