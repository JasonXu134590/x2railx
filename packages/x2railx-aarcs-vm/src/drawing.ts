// SPDX-License-Identifier: AGPL-3.0-only
import type { Obj, XY } from './runtime'
import type { Unit } from './scene'
import { parseColor } from './shapes'

export type Drawing = {
  ops: Obj[]
  claimed?: number[]
  meta: Obj
  none: boolean
  losses?: string[]
  partial?: boolean
}
export type LinkIR = { ends: [XY, XY]; color: string; width: number }

// Only one global paint is available for native transfer segments.
export function linkSegment(u: Unit, d: Drawing): LinkIR | undefined {
  const [op] = d.ops
  if (
    d.partial ||
    op?.gradient ||
    op?.clipBox ||
    d.ops.length !== 1 ||
    !op.stroke ||
    op.alpha !== 1 ||
    op.g?.length !== 2 ||
    op.g[0][0] !== 'moveTo' ||
    op.g[1][0] !== 'lineTo'
  )
    return
  const paint = parseColor(op.color)
  if (!paint || paint.alpha !== 1 || !Number.isFinite(op.w) || op.w <= 0) return
  const ends = u.info.pts as [XY, XY]
  const matches = (reverse: boolean) =>
    ends.every(([x, y], i) => {
      const cmd = op.g[reverse ? 1 - i : i]
      return Math.hypot(cmd[1] - x, cmd[2] - y) < 0.001
    })
  if (matches(false) || matches(true)) return { ends, color: paint.color, width: op.w }
}

// Each slot can independently defer to the next resource or explicitly draw nothing.
export function fillSlots(first: Drawing, others: Iterable<Drawing>, count: number) {
  const claimed = new Set(first.claimed)
  let mixed = false
  for (const next of others) {
    for (const slot of next.claimed ?? []) {
      if (claimed.has(slot)) continue
      claimed.add(slot)
      const ops = next.ops.filter((op) => op.slot === slot)
      if (!ops.length) continue
      if (first.ops.length + ops.length > 256) throw Error('图层超限')
      first.ops.push(...ops)
      mixed = true
    }
    if (claimed.size === count) break
  }
  if (mixed) {
    first.ops.sort((a, b) => a.slot - b.slot)
    first.partial = true
  }
  first.none = claimed.size === count && !first.ops.length
  return mixed
}
