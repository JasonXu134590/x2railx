import { build } from 'esbuild'
import { mkdirSync, writeFileSync, readFileSync } from 'node:fs'

mkdirSync('dist', { recursive: true })

const guestBuild = await build({
  entryPoints: ['src/guest.ts'],
  bundle: true,
  minify: true,
  format: 'iife',
  globalName: '__g',
  target: 'es2022',
  write: false,
})
const guestBootstrap = '(function(){' + guestBuild.outputFiles[0].text + ';return __g.default;})()'

for (const entry of ['worker', 'cli'])
  await build({
    entryPoints: ['src/' + entry + '.ts'],
    outfile: 'dist/' + entry + '.mjs',
    bundle: true,
    minify: true,
    format: 'esm',
    platform: entry === 'worker' ? 'browser' : 'node',
    target: 'es2022',
    external: ['module'],
    legalComments: 'eof',
    define: {
      __GUEST_BOOTSTRAP__: JSON.stringify(guestBootstrap),
    },
  })

const names = ['quickjs-emscripten-core', '@jitl/quickjs-singlefile-mjs-release-sync']
writeFileSync(
  'dist/NOTICE.txt',
  names.map((n) => n + '\n' + readFileSync('node_modules/' + n + '/LICENSE', 'utf8')).join('\n'),
)
