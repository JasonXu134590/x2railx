// SPDX-License-Identifier: AGPL-3.0-only
import { propagate } from './spread'
import type { Obj, XY } from './runtime'
export type Unit = {
  info: Obj
  kind: 'point' | 'cluster' | 'link'
  points: Obj[]
  origin: XY
  owners: Obj[]
  category: string
  preferred?: string[]
}
function unitVector(x: number, y: number): XY | undefined {
  const n = Math.hypot(x, y)
  return n > 1e-7 ? [x / n, y / n] : undefined
}
// AARC constrained paths leave a control point on a cardinal or diagonal
// ray. A chord to the next control point cuts through intervening bends.
function tangentAt(p: Obj, q: Obj | undefined) {
  if (!q) return
  const x = q.pos[0] - p.pos[0],
    y = q.pos[1] - p.pos[1]
  if (p.free || q.free) return unitVector(x, y)
  const ax = Math.abs(x),
    ay = Math.abs(y)
  if (Math.min(ax, ay) < 0.001) return unitVector(ax < 0.001 ? 0 : x, ay < 0.001 ? 0 : y)
  if (p.dir === 1 || Math.abs(ax - ay) < 0.001) return unitVector(Math.sign(x), Math.sign(y))
  return ax > ay ? unitVector(x, 0) : unitVector(0, y)
}

function convexHull(pts: XY[]): XY[] {
  if (pts.length <= 2) return pts.slice()
  const sorted = pts.slice().sort((a, b) => a[0] - b[0] || a[1] - b[1])
  const cross = (o: XY, a: XY, b: XY) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
  const lower: XY[] = []
  for (const p of sorted) {
    while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], p) <= 0) lower.pop()
    lower.push(p)
  }
  const upper: XY[] = []
  for (let i = sorted.length - 1; i >= 0; i--) {
    const p = sorted[i]
    while (upper.length >= 2 && cross(upper[upper.length - 2], upper[upper.length - 1], p) <= 0) upper.pop()
    upper.push(p)
  }
  lower.pop()
  upper.pop()
  const hull = lower.concat(upper)
  return hull.length >= 2 ? hull : pts.slice()
}

export function scene(source: Obj) {
  const c = source.config || {}
  const palette = {
    bg: c.bgColor || '#ffffff',
    mark: '#999999',
    markActive: '#000000',
    staFill: c.ptStaFillColor || '#ffffff',
    exchange: c.ptStaExchangeLineColor || '#999999',
    linkMark: '#cccccc',
    staSize: c.ptStaSize || 10,
    staLineWidth: c.ptStaLineWidth || 4,
    bareSize: c.ptBareSize || 12,
    bareLineWidth: c.ptBareLineWidth || 3,
    lineWidth: c.lineWidth || 14,
    nameFont: {
      font: c.staNameFont || '',
      fontSize: c.staNameFontSize || 26,
      color: c.staNameColor || '#000000',
    },
    nameSubFont: {
      font: c.staNameSubFont || '',
      fontSize: c.staNameSubFontSize || 18,
      color: c.staNameSubColor || '#888888',
    },
  }
  const frame = { palette, exporting: true, transparentMode: false }
  const points = new Map<number, Obj>(),
    raw = new Map<number, Obj>(),
    routes = new Map<number, Obj>()
  const groups = new Map<number, Obj>()
  for (const g of source.lineGroups || []) groups.set(g.id, g)
  for (const p of source.points) {
    raw.set(p.id, p)
    if (p.sta !== 1) continue
    const { id, pos, dir, sta, name, nameS, nameP } = p
    points.set(id, {
      id,
      pos,
      dir,
      sta,
      name,
      nameS,
      nameP,
      free: !!p.free,
      size: 0,
      relatedLines: [],
      active: false,
      cvsSize: source.cvsSize,
    })
  }
  for (const l of source.lines) {
    routes.set(l.id, l)
    const width = l.width || 1
    const size = l.ptSize || c.lineWidthMapped?.[width]?.staSize || width
    const seen = new Set<number>()
    for (const [i, id] of l.pts.entries()) {
      const p = points.get(id)
      if (!p || seen.has(id)) continue
      seen.add(id)
      const side = (j: number) => {
        const q = raw.get(l.pts[j])
        return tangentAt(p, q)
      }
      const tangent = {
        prev: side(!i && l.pts.at(-1) === id ? l.pts.length - 2 : i - 1),
        next: side(i + 1),
      }
      p.size = Math.max(p.size, size)
      const a = raw.get(id)!
      p.relatedLines.push({
        id: l.id,
        parent: l.parent,
        type: l.type || 0,
        locked: !!l.locked,
        width,
        nameShort: l.nameShort,
        staNumber: a.staNumberPerLine?.[l.id],
        runningDir: a.runningDirPerLine?.[l.id],
        tangent,
        color: { base: l.color, ref: { $colorRef: 'line', lineId: l.id } },
      })
      const t = tangent.next || tangent.prev
      if (t && p.nameP && !p.nameNormal) {
        const sign = Math.sign(t[0] * p.nameP[1] - t[1] * p.nameP[0])
        if (sign) p.nameNormal = [-sign * t[1], sign * t[0]]
      }
    }
  }
  const owners = (pts: Obj[]) => {
    const lines = [
      ...new Set<Obj>(
        pts.flatMap((p) =>
          p.relatedLines.flatMap((l: Obj) => {
            const own = routes.get(l.id)
            const par = l.parent ? routes.get(l.parent) : undefined
            return [own, par].filter(Boolean)
          }),
        ),
      ),
    ]
    const gs = [...new Set(lines.map((l) => groups.get(l.groupId ?? l.group)).filter(Boolean))] as Obj[]
    const byPriority = (a: Obj, b: Obj) => (b.staStylePriority || 0) - (a.staStylePriority || 0)
    return [
      ...pts.map((p) => raw.get(p.id)!),
      ...lines.sort(byPriority),
      ...gs.sort(byPriority),
      c.lineGroupDefault || {},
      c,
    ]
  }
  const units: Unit[] = [],
    clusters: Unit[] = [],
    links: Unit[] = []
  const linked = new Set<number>()
  for (const l of source.pointLinks || []) {
    if (l.type !== 2 && l.type !== 3) for (const id of l.pts) linked.add(id)
    const ps = l.pts.map((id: number) => points.get(id)).filter(Boolean)
    if (ps.length !== 2) continue
    links.push({
      kind: 'link',
      points: ps,
      category: 'cluster',
      origin: ps[0].pos,
      owners: owners(ps),
      info: {
        endIds: l.pts,
        pts: ps.map((p: Obj) => p.pos),
        staEnds: [true, true],
        type: l.type,
        active: false,
        sizeRatio: Math.max(ps[0].size, ps[1].size) || 1,
        endSizes: ps.map((p: Obj) => p.size || 1),
      },
    })
  }
  for (const p of points.values()) {
    p.size = p.size || 1
    if (linked.has(p.id)) p.inLinkCluster = true
  }
  function cluster(ps: Obj[]) {
    if (!ps.length || ps.length > 256) return
    const xs = ps.map((p) => p.pos[0]),
      ys = ps.map((p) => p.pos[1])
    const bbox = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)]
    const origin: XY = [(bbox[0] + bbox[2]) / 2, (bbox[1] + bbox[3]) / 2]
    clusters.push({
      kind: 'cluster',
      points: ps,
      category: 'cluster',
      origin,
      owners: owners(ps),
      info: {
        pts: ps,
        outline: convexHull(ps.map((p) => p.pos)),
        maxStaSize: Math.max(...ps.map((p) => p.size)),
        isFromLink: false,
        ill: false,
        bbox,
        cvsSize: source.cvsSize,
      },
    })
  }
  for (const ids of source.clusters || []) {
    const ps = ids.map((id: number) => points.get(id)).filter(Boolean)
    if (ps.length < 2) continue
    for (const p of ps) p.inCluster = true
    cluster(ps)
  }
  for (const p of points.values()) {
    if (!p.inCluster && p.inLinkCluster) cluster([p])
    const category = p.inCluster
      ? 'clusterMember'
      : new Set(p.relatedLines.map((l: Obj) => l.parent || l.id)).size > 1
        ? 'singlePtTransfer'
        : 'singleLine'
    units.push({ kind: 'point', category, info: p, points: [p], origin: p.pos, owners: owners([p]) })
  }
  const levels = new Map<Obj, number>()
  for (const p of raw.values()) levels.set(p, 4)
  for (const line of routes.values()) levels.set(line, 3)
  for (const group of groups.values()) levels.set(group, 2)
  propagate(units, clusters, links, levels)
  return { frame, units: [...units, ...clusters, ...links] }
}

export function* chain(u: Unit) {
  const used = new Set<string>()
  for (const key of u.preferred ?? []) {
    used.add(key)
    yield key
  }
  for (const o of u.owners) {
    if (!Array.isArray(o.staStyleChain)) continue
    for (const k of o.staStyleChain) {
      if (k === 'default') return
      if (typeof k !== 'string' || used.has(k) || o.staStyleChainScopes?.[k]?.[u.category] === false) continue
      used.add(k)
      yield k
    }
  }
}

export function parameters(u: Unit, k: string, decl: Obj[]) {
  const out: Obj = Object.create(null)
  for (const d of decl) {
    let v = d.default
    for (let i = u.owners.length - 1; i >= 0; i--) {
      if (
        (d.scope === 'global' && i !== u.owners.length - 1) ||
        (d.scope === 'unit' && i === u.owners.length - 1)
      )
        continue
      const o = u.owners[i]
      if (o.staStyleChainScopes?.[k]?.[u.category] === false) continue
      const x = o.staStyleParams?.[k]?.[d.name]
      if (
        x != null &&
        (d.default === undefined
          ? ['number', 'string', 'boolean'].includes(typeof x)
          : typeof x === typeof d.default)
      )
        v = x
    }
    if (typeof v === 'number') v = Math.max(d.min ?? -1e6, Math.min(d.max ?? 1e6, v))
    if (['number', 'string', 'boolean'].includes(typeof v)) out[d.name] = v
  }
  return out
}
