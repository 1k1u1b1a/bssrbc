import { existsSync, mkdirSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { join, relative, resolve, sep } from 'node:path'

const root = resolve(import.meta.dirname, '..')
const outDir = resolve(root, 'desktop/target/web')
mkdirSync(outDir, { recursive: true })

function walkFiles(dir, base = dir) {
  const out = []
  if (!existsSync(dir)) return out
  for (const name of readdirSync(dir)) {
    const full = join(dir, name)
    const st = statSync(full)
    if (st.isDirectory()) out.push(...walkFiles(full, base))
    else if (st.isFile()) out.push([relative(base, full).split(sep).join('/'), full])
  }
  return out
}

const MIME = {
  html: 'text/html; charset=utf-8',
  htm: 'text/html; charset=utf-8',
  js: 'text/javascript; charset=utf-8',
  mjs: 'text/javascript; charset=utf-8',
  css: 'text/css; charset=utf-8',
  json: 'application/json; charset=utf-8',
  svg: 'image/svg+xml',
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  webp: 'image/webp',
  ico: 'image/x-icon',
  woff2: 'font/woff2',
  woff: 'font/woff',
  ttf: 'font/ttf',
  wasm: 'application/wasm',
}

function mimeFor(path) {
  const idx = path.lastIndexOf('.')
  const ext = idx >= 0 ? path.slice(idx + 1).toLowerCase() : ''
  return MIME[ext] || 'application/octet-stream'
}

const distDir = resolve(root, 'dist')
if (!existsSync(resolve(distDir, 'index.html'))) {
  throw new Error(`Missing dist/index.html. Run npm run build first.`)
}

const entries = walkFiles(distDir).map(([name]) => {
  if (!/^[\w./-]+$/.test(name)) throw new Error('Unsupported asset path ' + name)
  return '    "' + name + '" => Some((include_bytes!("../../../dist/' + name + '").to_vec(), "' + mimeFor(name) + '")),'
})
writeFileSync(resolve(outDir, 'assets.rs'), ['match relative {', ...entries, '    _ => None,', '}'].join('\n'))
