// SPDX-License-Identifier: AGPL-3.0-only
import type { Unit } from './scene'
const messages = {
  IMAGE: '未嵌入外部图片，仅保留其他绘制内容',
  FONT: '字体宽度按字符和字号估算',
  GRADIENT: '无法表示的渐变使用首个色标',
  CLIP: '非矩形裁剪未恢复',
  SCRIPT_INIT: '初始化失败，跳过资源',
  SCRIPT_DRAW: '绘制异常，继续尝试后续样式',
  TIMEOUT: '绘制超时，保留可用外观',
  GEOMETRY: '绘制指令无法转换，尝试后续样式',
  APPROXIMATE: '文字、画布效果或路径按当前外观近似',
  LINK: '自绘连接沿用原生换乘连接',
  PROBE: '部分参数未能验证，保留当前外观',
  COMPILE: '编译失败，保留基础站标',
  LIMIT: '达到样式数量上限，保留基础站标',
  DEFAULT: '未得到可用图层，保留基础站标',
  HIDDEN: '保留显式隐藏站标',
}
export type Code = keyof typeof messages
type Diagnostic = {
  resourceId: number | null
  code: Code
  kind: Unit['kind']
  pointIds: number[]
  count: number
  message: string
  parameters: string[]
}
export class Report {
  private entries = new Map<string, Diagnostic>()
  omitted = 0
  add(code: Code, u: Unit, resourceId: number | null, parameters: string[] = []) {
    const key = [resourceId, u.kind, code].join('/')
    let entry = this.entries.get(key)
    if (!entry) {
      if (this.entries.size >= 256) {
        this.omitted++
        return
      }
      entry = {
        resourceId,
        kind: u.kind,
        code,
        pointIds: [],
        count: 0,
        message: messages[code],
        parameters: [],
      }
      this.entries.set(key, entry)
    }
    entry.count++
    for (const p of u.points)
      if (entry.pointIds.length < 32 && !entry.pointIds.includes(p.id)) entry.pointIds.push(p.id)
    for (const p of parameters)
      if (entry.parameters.length < 32 && !entry.parameters.includes(p)) entry.parameters.push(p)
  }
  get diagnostics() {
    return [...this.entries.values()]
  }
  notes() {
    const notes = this.diagnostics.map(
      (d) =>
        (d.resourceId === null ? '样式链' : '资源 ' + d.resourceId) +
        ' · ' +
        d.message +
        '（' +
        d.count +
        ' 个单元，站点 ID 示例 ' +
        d.pointIds.join(', ') +
        (d.parameters.length ? '，参数 ' + d.parameters.join(', ') : '') +
        '）',
    )
    if (this.omitted) notes.push('另有 ' + this.omitted + ' 条记录未展开。')
    return notes
  }
}
