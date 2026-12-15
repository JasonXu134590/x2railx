// SPDX-License-Identifier: AGPL-3.0-only
import { engine, type Obj } from './runtime'
import { scene, chain, parameters } from './scene'
import { motif } from './motifs'
import { merge } from './merge'
import { Pool } from './pool'
import { Report, type Code } from './diagnostics'
import { Compiler, type Sample } from './compiler'
import { fillSlots, linkSegment, type LinkIR } from './drawing'
import { parseFontSize, shapes } from './shapes'

export async function compile(source: Obj) {
  const { frame, units } = scene({ ...source, points: [...source.points].sort((a, b) => a.id - b.id) })
  const module = await engine()
  const resources = new Map<string, Obj>()
  for (const r of source.staStyles)
    resources.set('res:' + r.id, { id: r.id, name: String(r.name || 'AARC').slice(0, 64), code: r.code })
  const report = new Report()
  const segments: LinkIR[] = []
  const expectedLinks = (source.pointLinks ?? []).filter((l: Obj) => l.type !== 4).length
  const failures = new Set<string>()
  const pending: Omit<Sample, 'session'>[] = []
  const compiler = new Compiler()
  const order = new Map<number, number>(source.lines.map((l: Obj, i: number) => [l.id, i]))
  const end = Date.now() + 30000
  const pool = new Pool(module, frame, end)
  let skipped = 0,
    partial = 0,
    links = 0
  const covered = new Set<number>()
  const hidden = new Set<number>()
  try {
    // Avoid LRU thrashing for interleaved resources. Preserve order within each group.
    if (resources.size > 8) {
      const keys = new Map(units.map((u) => [u, chain(u).next().value ?? '']))
      units.sort((a, b) => (keys.get(a)! < keys.get(b)! ? -1 : keys.get(a)! > keys.get(b)! ? 1 : 0))
    }
    for (const u of units) {
      let claimed = false
      const candidates = [...chain(u)]
      function* remaining(start: number) {
        for (let i = start; i < candidates.length; i++) {
          const key = candidates[i],
            r = resources.get(key)
          if (!r || Date.now() > end) continue
          try {
            const s = pool.get(r)
            if (!s) {
              report.add('SCRIPT_INIT', u, r.id)
              continue
            }
            yield s.run({ info: u.info, kind: u.kind, params: parameters(u, key, s.declarations) })
          } catch {
            failures.add(key)
            report.add('SCRIPT_DRAW', u, r.id)
          }
        }
      }
      for (const [i, key] of candidates.entries()) {
        claimed = true
        const r = resources.get(key)
        if (!r) continue
        if (Date.now() > end) {
          report.add('TIMEOUT', u, r.id)
          break
        }
        let stage: Code = 'SCRIPT_DRAW'
        try {
          const session = pool.get(r)
          if (!session) {
            failures.add(key)
            report.add('SCRIPT_INIT', u, r.id)
            continue
          }
          const params = parameters(u, key, session.declarations)
          let input: Obj = { frame, info: u.info, params, kind: u.kind }
          let d = session.run(input)
          const count = u.kind === 'link' ? 3 : 5
          const mixed =
            u.kind !== 'point' &&
            d.claimed?.length &&
            d.claimed.length < count &&
            fillSlots(d, remaining(i + 1), count)
          for (const code of ['IMAGE', 'FONT', 'GRADIENT', 'CLIP'] as const) {
            if (Array.isArray(d.losses) && d.losses.includes(code)) report.add(code, u, r.id)
          }
          if (u.kind === 'link') {
            if (!d.ops.length && !d.none) continue
            const segment = linkSegment(u, d)
            if (segment && u.info.type !== 4) segments.push(segment)
            links++
            report.add('LINK', u, r.id)
            claimed = false
            break
          }
          if (d.none && u.kind === 'point' && (u.info.inCluster || u.info.inLinkCluster)) {
            // Keep an editable detached marker available for a future split.
            input = { ...input, info: { ...u.info, inCluster: false, inLinkCluster: false } }
            d = session.run(input)
          }
          if (d.none) {
            if (u.kind === 'point' && !u.info.inCluster && !u.info.inLinkCluster) {
              report.add('HIDDEN', u, r.id)
              hidden.add(u.info.id)
              pending.push({
                u,
                input,
                params,
                resource: r,
                declarations: [],
                layers: [{ shape: 'ellipse', width: 1, height: 1, fill: 'none', strokeWidth: 0, opacity: 0 }],
                noLeader: d.meta?.noLeader === true,
                noStaName: d.meta?.noStaName === true,
              })
            }
            claimed = false
            break
          }
          if (!d.ops.length) continue
          stage = 'GEOMETRY'
          const g = shapes(d, u, frame.palette)
          if (!g.layers.length) continue
          let approximate = g.partial || d.partial || g.layers.some((l) => l.svg)
          // Reuse the native label instead of baking a name into SVG.
          const text = d.ops.find(
            (op) => op.g?.[0]?.[0] === 'text' && u.points.some((p) => p.name && p.name === op.g[0][1]),
          )
          if (text) {
            const [, name, x, y] = text.g[0],
              p = u.points.find((p) => p.name === name)!
            const box = g.layers.find(
              (l) => l.shape === 'roundedRect' && Math.abs(l.x) < 0.01 && Math.abs(l.y) < 0.01,
            )
            const size = parseFontSize(text.font, frame.palette.nameFont.fontSize)
            const center = box ? u.origin : [x, y]
            const offset = [center[0] - p.pos[0], center[1] - p.pos[1]]
            if (offset.every((n) => Number.isFinite(n) && Math.abs(n) <= 1000) && size >= 1 && size <= 256) {
              input.label = { id: p.id, offset, size }
              approximate = true
            }
          }
          if (approximate) {
            partial++
            report.add('APPROXIMATE', u, r.id)
          }
          pending.push({
            u,
            input,
            params,
            resource: r,
            declarations: mixed ? [] : session.declarations,
            layers: g.layers,
            pattern: !mixed && !session.declarations.length ? motif(d, u, g.layers, order) : undefined,
            noLeader: d.meta?.noLeader === true,
            noStaName: d.meta?.noStaName === true,
          })

          claimed = false
          break
        } catch (e) {
          if (stage === 'SCRIPT_DRAW') failures.add(key)
          report.add(/超时|interrupted/.test(String(e)) ? 'TIMEOUT' : stage, u, r.id)
          if (typeof process !== 'undefined' && process.env.AARCS_DEBUG)
            console.error(key, String(e).slice(0, 180))
        }
      }
      if (claimed && u.kind !== 'link') {
        skipped++
        report.add('DEFAULT', u, null)
      }
    }
    // Do not run speculative draws in a session used for real stations.
    pool.close()
    const drawSessions = pool.created
    compiler.onApproximation = (sample, keys) => report.add('PROBE', sample.u, sample.resource.id, keys)
    // Group analysis work without changing point/cluster override precedence.
    pending.sort(
      (a, b) =>
        Number(a.u.kind === 'cluster') - Number(b.u.kind === 'cluster') || a.resource.id - b.resource.id,
    )
    const needsAnalysis = (s: Sample) =>
      s.declarations.length > 0 ||
      (s.u.kind === 'cluster' &&
        s.u.points.length > 1 &&
        s.layers.length === 1 &&
        s.layers[0].shape === 'ellipse')
    const eligible = pending.filter(needsAnalysis).length
    let cursor = 0
    for (const sample of pending) {
      const { resource: r, u } = sample
      const analyze = needsAnalysis(sample)
      if (analyze) compiler.budget.allocate(++cursor, eligible)
      const session = Date.now() < end && analyze ? pool.get(r) : undefined
      const full = { ...sample, session }
      try {
        compiler.add(full)
      } catch (e) {
        report.add(String(e).includes('样式数量') ? 'LIMIT' : 'COMPILE', u, r.id)
        skipped++
      }
    }
    // A singleton cluster can supersede the preliminary detached marker.
    const bindings = [...new Map(compiler.bindings.map((b) => [b.id + ':' + b.cluster, b])).values()]
    bindings.sort((a, b) => Number(a.cluster) - Number(b.cluster) || a.id - b.id)
    for (const b of bindings) if (b.cluster || !hidden.has(b.id)) covered.add(b.id)
    const styles = merge(compiler.styles, bindings, compiler.observations)
    const notes = [
      'AARC 车站样式：' +
        covered.size +
        ' 个车站，' +
        bindings.filter((v) => v.cluster).length +
        ' 个站簇成员，' +
        styles.length +
        ' 份原生样式。',
    ]
    if (skipped || failures.size)
      notes.push('车站样式：' + skipped + ' 个绘制单元沿用默认外观，' + failures.size + ' 份脚本有异常。')
    if (hidden.size) notes.push('保留 ' + hidden.size + ' 个显式隐藏的站标。')
    if (links) notes.push(links + ' 条自绘连接采用原生换乘连接，端点和线宽可能有差异。')
    if (compiler.uncertain || partial || styles.some((v) => v.layers.some((l: Obj) => l.svg)))
      notes.push('部分脚本参数、文字或复杂路径按当前外观近似，修改后可能不会自动重排。')
    const interchangeColor =
      segments.length === expectedLinks && segments.every((s) => s.color === segments[0].color)
        ? segments[0]?.color
        : undefined
    if (interchangeColor) notes.push('已恢复统一换乘连接颜色 ' + interchangeColor + '。')
    notes.push(...report.notes())
    return {
      styles,
      bindings,
      notes,
      interchangeColor,
      diagnostics: report.diagnostics,
      metrics: {
        units: units.length,
        drawSessions,
        analysisSessions: pool.created - drawSessions,
        probes: compiler.budget.used,
        skipped,
        sourceControls: bindings.filter((b) =>
          styles[b.style].params.some((p: Obj) => /^source\d+$/.test(p.key)),
        ).length,
        vectorBindings: bindings.filter((b) => styles[b.style].layers.some((l: Obj) => l.svg)).length,
      },
    }
  } finally {
    pool.close()
  }
}
