// SPDX-License-Identifier: AGPL-3.0-only
import { compile } from './index'
self.onmessage = async ({ data }) => {
  try {
    const { diagnostics, metrics, ...patch } = await compile(JSON.parse(data))
    self.postMessage({ patch: JSON.stringify(patch), diagnostics, metrics })
  } catch (error) {
    const cause = error instanceof Error ? error.message.slice(0, 160) : '未知错误'
    self.postMessage({ warning: '车站样式转换失败：' + cause })
  }
}
