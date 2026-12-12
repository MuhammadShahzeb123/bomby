// Rebuild the optional, fully offline new tab. No package manager, HTTP access
// or remote JavaScript is needed when building the Rust app or running Bomby.
import { readFile, mkdir, writeFile } from 'node:fs/promises'
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { build } from 'esbuild'

const revision = '7780238992b64e7938f45a8273a42c84c7e68f1c'
const repo = 'https://raw.githubusercontent.com/bilalgursen/liquid-glass/' + revision
const files = {
  'dom-snapshot.ts': 'b3a0eadfa044915a5ce15e12cc755da16353a5ca182a461326e27b3fea2d3dad',
  'engine.ts': '204cd470a79e5655c376c719a55cc9110e3b0d85fc3d4a1d92395bf4fd45f1c8',
  'glass-button.tsx': '0d54e0b64d1592c38bad8e8f00254e37d3df82fb99ec846149068fcff24d31ad',
  'glass-input.tsx': '0916056573e6857833f7a98a24b94fec05415ce051176f62d8fb8ba129c0e561',
  'glass-layer.tsx': '753e76d20341a800edeed3538a982e4d127709a2a71321a8fd738fe3ec387bf4',
  LICENSE: 'd2efc5797d974d50e4a7e6270bd6564be163ce3406d58398c5ddbc886e08d669',
}
await mkdir('.sources', { recursive: true })
for (const [file, hash] of Object.entries(files)) {
  const local = '.sources/' + file
  const path = file === 'LICENSE' ? file : 'src/components/liquid-glass/' + file
  let body
  try {
    body = await readFile(local)
  } catch {
    const response = await fetch(repo + '/' + path)
    if (!response.ok) throw new Error('Could not fetch ' + file)
    body = Buffer.from(await response.arrayBuffer())
  }
  if (createHash('sha256').update(body).digest('hex') !== hash) {
    throw new Error('Unexpected upstream content for ' + file)
  }
  await writeFile(local, body)
}
const result = await build({
  entryPoints: ['newtab.tsx'],
  bundle: true, minify: true, write: false, jsx: 'automatic', legalComments: 'none',
  target: 'safari16', platform: 'browser', format: 'iife', charset: 'utf8',
  define: { 'process.env.NODE_ENV': '"production"' },
})
const script = result.outputFiles[0].text
if (/<\/script/i.test(script)) throw new Error('Bundle contains an inline script terminator')
await writeFile('../assets/glass.min.js', script)
execFileSync(process.execPath, ['node_modules/@tailwindcss/cli/dist/index.mjs',
  '-i', 'newtab.css', '-o', '../assets/glass.min.css', '--minify'], { stdio: 'inherit' })
let notes = 'Liquid Glass UI — https://github.com/bilalgursen/liquid-glass/tree/' + revision + '\n\n'
notes += await readFile('.sources/LICENSE', 'utf8')
for (const name of ['@ui-sdk/core','@ui-sdk/react','react','react-dom','scheduler','tailwindcss']) {
  const base = 'node_modules/' + name
  const {version} = JSON.parse(await readFile(base + '/package.json', 'utf8'))
  notes += '\n\n' + name + ' ' + version + '\n\n'
  notes += await readFile(base + '/LICENSE', 'utf8')
}
await writeFile('../assets/glass-notices.txt', notes.trimEnd()+'\n')
