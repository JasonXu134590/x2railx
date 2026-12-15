// SPDX-License-Identifier: AGPL-3.0-only
import {
  newQuickJSWASMModuleFromVariant,
  type QuickJSContext,
  type QuickJSHandle,
} from 'quickjs-emscripten-core'
import variant from '@jitl/quickjs-singlefile-mjs-release-sync'
import type { Drawing, Obj, ParamDecl, XY } from './types'
import { GUEST_BOOTSTRAP } from './canvas'

export type { Drawing, Obj, ParamDecl, XY } from './types'
export const engine = () => newQuickJSWASMModuleFromVariant(variant)

function sanitizeDeclarations(raw: unknown): ParamDecl[] {
  if (!Array.isArray(raw)) return []
  const out: ParamDecl[] = []
  for (const d of raw.slice(0, 32)) {
    if (!d || typeof d !== 'object') continue
    if (typeof d.name !== 'string' || !/^[\w-]{1,64}$/.test(d.name)) continue
    const clean: ParamDecl = { name: d.name }
    if (typeof d.label === 'string') clean.label = d.label.slice(0, 64)
    if (typeof d.type === 'string') clean.type = d.type.slice(0, 32)
    if (typeof d.scope === 'string') clean.scope = d.scope
    if (['number', 'string', 'boolean'].includes(typeof d.default)) {
      clean.default = typeof d.default === 'string' ? d.default.slice(0, 128) : d.default
    }
    if (typeof d.min === 'number' && Number.isFinite(d.min)) clean.min = d.min
    if (typeof d.max === 'number' && Number.isFinite(d.max)) clean.max = d.max
    if (Array.isArray(d.options)) {
      clean.options = d.options
        .slice(0, 32)
        .filter((o: any) => o && typeof o === 'object' && typeof o.value === 'string' && o.value.length <= 64)
        .map((o: any) => ({
          value: o.value,
          label: typeof o.label === 'string' ? o.label.slice(0, 64) : o.value,
        }))
    }
    out.push(clean)
  }
  return out
}

export class Session {
  private ctx: QuickJSContext
  private setFrameFn: QuickJSHandle
  private recordFn: QuickJSHandle
  private frameSet = false
  private deadline = 0
  private calls = 0
  readonly declarations: ParamDecl[]

  constructor(
    module: Awaited<ReturnType<typeof engine>>,
    code: string,
    private end: number,
  ) {
    if (typeof code !== 'string' || code.length > 1048576) throw Error('脚本过大')
    this.ctx = module.newContext()
    const rt = this.ctx.runtime
    rt.setMemoryLimit(24 * 1024 * 1024)
    rt.setMaxStackSize(512 * 1024)
    rt.setInterruptHandler(() => Date.now() > this.deadline)

    let hostApi: QuickJSHandle | undefined
    let describeFn: QuickJSHandle | undefined
    let setFrameFn: QuickJSHandle | undefined
    let recordFn: QuickJSHandle | undefined
    try {
      this.deadline = Math.min(this.end, Date.now() + 500)
      const boot = this.ctx.evalCode(GUEST_BOOTSTRAP)
      if (boot.error) throw this.formatError(boot.error)
      hostApi = boot.value
      setFrameFn = this.ctx.getProp(hostApi, 'setFrame')
      describeFn = this.ctx.getProp(hostApi, 'describe')
      recordFn = this.ctx.getProp(hostApi, 'record')
      hostApi.dispose()
      hostApi = undefined

      // Run untrusted user code in a strict function scope without exposing host handles on globalThis.
      this.deadline = Math.min(this.end, Date.now() + 500)
      const userRes = this.ctx.evalCode('(function(){"use strict";\n' + code + '\n})();void 0')
      if (userRes.error) throw this.formatError(userRes.error)
      userRes.value.dispose()

      this.setFrameFn = setFrameFn
      this.recordFn = recordFn
      setFrameFn = undefined
      recordFn = undefined

      const decl = this.callJson(describeFn, undefined, 100)
      this.declarations = sanitizeDeclarations(decl)
      describeFn.dispose()
      describeFn = undefined
    } catch (e) {
      hostApi?.dispose()
      describeFn?.dispose()
      setFrameFn?.dispose()
      recordFn?.dispose()
      this.close()
      throw e
    }
  }

  private formatError(errHandle: QuickJSHandle): Error {
    let detail = ''
    try {
      const dumped = this.ctx.dump(errHandle)
      if (typeof dumped === 'string') detail = dumped
      else if (dumped && typeof dumped === 'object' && dumped.message) detail = String(dumped.message)
    } catch {
      /* ignore dump failure */
    } finally {
      errHandle.dispose()
    }
    return Error(detail ? '脚本执行失败: ' + detail.slice(0, 160) : '脚本执行失败')
  }

  private callJson(fn: QuickJSHandle, payload: string | undefined, ms: number) {
    if (++this.calls > 50000 || Date.now() > this.end) throw Error('运行超时')
    this.deadline = Math.min(this.end, Date.now() + ms)
    let arg: QuickJSHandle | undefined
    try {
      const args = payload !== undefined ? [(arg = this.ctx.newString(payload))] : []
      const result = this.ctx.callFunction(fn, this.ctx.undefined, ...args)
      if (result.error) throw this.formatError(result.error)
      const h = result.value
      try {
        if (this.ctx.typeof(h) !== 'string') return null
        const raw = this.ctx.getString(h)
        if (raw.length > 524288) throw Error('输出过大')
        return JSON.parse(raw)
      } finally {
        h.dispose()
      }
    } finally {
      arg?.dispose()
    }
  }

  setFrame(frame: Obj) {
    if (this.frameSet) return
    this.callJson(this.setFrameFn, JSON.stringify(frame), 100)
    this.frameSet = true
  }

  probeBatch(input: Obj, variants: Obj[]): (Drawing | null)[] {
    if (!variants.length || variants.length > 6) throw Error('探测数量超限')
    const data = this.callJson(
      this.recordFn,
      JSON.stringify({ kind: input.kind, info: input.info, variants }),
      100,
    )
    if (!Array.isArray(data) || data.length !== variants.length) throw Error('无效探测记录')
    return data.map((d) => (Array.isArray(d?.ops) && d.ops.length <= 256 ? d : null))
  }

  run(input: Obj): Drawing {
    let payload: Obj = input
    if (input.frame !== undefined) {
      if (!this.frameSet) this.setFrame(input.frame)
      const { frame: _omit, ...rest } = input
      payload = rest
    }
    const d = this.callJson(this.recordFn, JSON.stringify(payload), 100)
    if (!Array.isArray(d?.ops) || d.ops.length > 256) throw Error('无效绘制记录')
    return d
  }

  close() {
    this.setFrameFn?.dispose()
    this.recordFn?.dispose()
    this.ctx.dispose()
  }
}
