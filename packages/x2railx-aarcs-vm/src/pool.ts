// SPDX-License-Identifier: AGPL-3.0-only
import { engine, Session, type Obj } from './runtime'
export class Pool {
  private sessions = new Map<number, Session>()
  private failed = new Set<number>()
  created = 0
  constructor(
    private module: Awaited<ReturnType<typeof engine>>,
    private frame: Obj,
    private end: number,
  ) {}
  get(r: Obj) {
    if (this.failed.has(r.id)) return
    let s = this.sessions.get(r.id)
    if (s) this.sessions.delete(r.id)
    else {
      if (this.sessions.size >= 8) {
        const id = this.sessions.keys().next().value!
        this.sessions.get(id)!.close()
        this.sessions.delete(id)
      }
      try {
        s = new Session(this.module, r.code, this.end)
        this.created++
        s.setFrame(this.frame)
      } catch {
        s?.close()
        this.failed.add(r.id)
        return
      }
    }
    this.sessions.set(r.id, s)
    return s
  }
  close() {
    for (const s of this.sessions.values()) s.close()
    this.sessions.clear()
  }
}
