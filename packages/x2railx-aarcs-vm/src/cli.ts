// SPDX-License-Identifier: AGPL-3.0-only
import { readFileSync } from 'node:fs'
import { compile } from './index'

const timeout = setTimeout(() => {
  process.stderr.write('aarcs-vm timeout\n')
  process.exit(1)
}, 45000)
timeout.unref()

try {
  const input = JSON.parse(readFileSync(0, 'utf8'))
  const output = await compile(input)
  if (process.env.AARCS_METRICS) process.stderr.write(String(process.resourceUsage().maxRSS))
  process.stdout.write(JSON.stringify(output))
} catch (err) {
  process.stderr.write(String(err instanceof Error ? err.message : err).slice(0, 300) + '\n')
  process.exitCode = 1
} finally {
  clearTimeout(timeout)
}
