// SPDX-License-Identifier: AGPL-3.0-only
import type { Unit } from './scene'
import type { Obj } from './runtime'
type Candidate = { key: string; owner: Obj; level: number; priority: number; position: number; order: number }
function compare(a: Candidate, b: Candidate) {
  return b.level - a.level || b.priority - a.priority || a.position - b.position || a.order - b.order
}
export function propagate(points: Unit[], clusters: Unit[], links: Unit[], levels: Map<Obj, number>) {
  const incident = new Map<number, Unit[]>()
  for (const edge of [...clusters, ...links]) {
    if (edge.kind === 'link' && [2, 3].includes(edge.info.type)) continue
    for (const p of edge.points) {
      const list = incident.get(p.id) ?? []
      list.push(edge)
      incident.set(p.id, list)
    }
  }
  const byId = new Map(points.map((u) => [u.info.id, u]))
  const winners = new Map<Unit, Candidate>()
  for (const [order, u] of clusters.entries()) {
    const candidates: Candidate[] = []
    for (const owner of u.owners) {
      if (!Array.isArray(owner.staStyleChain)) continue
      for (const [position, key] of owner.staStyleChain.entries()) {
        if (key === 'default') break
        if (typeof key !== 'string' || owner.staStyleChainScopes?.[key]?.cluster === false) continue
        candidates.push({
          key,
          owner,
          level: levels.get(owner) ?? 1,
          priority: owner.staStylePriority || 0,
          position,
          order,
        })
        break
      }
    }
    const head = candidates.sort(compare)[0]
    if (head) winners.set(u, head)
  }
  const visited = new Set<number>()
  for (const start of incident.keys()) {
    if (visited.has(start)) continue
    const stack = [start],
      edges = new Set<Unit>(),
      members: Unit[] = [],
      strong: Candidate[] = []
    const local = new Map<number, Candidate[]>()
    while (stack.length) {
      const id = stack.pop()!
      if (visited.has(id)) continue
      visited.add(id)
      const member = byId.get(id)
      if (member) members.push(member)
      for (const edge of incident.get(id) ?? []) {
        if (edges.has(edge)) continue
        edges.add(edge)
        const head = winners.get(edge)
        const mode = head?.owner.staStyleChainSpread?.[head.key]
        if (head && mode === 'link') strong.push(head)
        for (const p of edge.points) {
          stack.push(p.id)
          if (head && mode === 'cluster') {
            const list = local.get(p.id) ?? []
            list.push(head)
            local.set(p.id, list)
          }
        }
      }
    }
    const ranked = strong.sort(compare)
    const shared = [...new Set(ranked.map((c) => c.key))]
    for (const edge of edges) edge.preferred = shared
    const byCategory = new Map<string, string[]>()
    for (const member of members) {
      const own = local.get(member.info.id)
      const cached = byCategory.get(member.category)
      if (!own && cached) {
        member.preferred = cached
        continue
      }
      const candidates = own ? [...ranked, ...own].sort(compare) : ranked
      member.preferred = [
        ...new Set(
          candidates
            .filter((c) => c.owner.staStyleChainScopes?.[c.key]?.[member.category] !== false)
            .map((c) => c.key),
        ),
      ]
      if (!own) byCategory.set(member.category, member.preferred)
    }
  }
}
