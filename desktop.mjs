import { spawn, spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, readFileSync, renameSync, rmSync } from 'node:fs'
import { homedir } from 'node:os'
import { resolve } from 'node:path'

process.chdir(import.meta.dirname)
const flags = process.argv.slice(2)
const release = flags.includes('--release')
const dev = flags.includes('--dev')
const profile = release ? 'release' : 'debug'
const target = resolve('desktop/target', profile)
const app = resolve('rbc-macro.exe')
const { version } = JSON.parse(readFileSync('package.json', 'utf8'))
const rustVersion = readFileSync('desktop/Cargo.toml', 'utf8').match(/^version\s*=\s*"([^"]+)"/m)?.[1]
const uiVersion = readFileSync('src/data.ts', 'utf8').match(/export const APP_VERSION = 'v([^']+)'/)?.[1]
if (!/^\d+\.\d+\.\d+$/.test(version) || version !== rustVersion || version !== uiVersion) {
  throw new Error('Synchronize package.json, desktop/Cargo.toml and src/data.ts before building.')
}

function run(command, args) {
  let result = spawnSync(command, args, { stdio: 'inherit' })
  if (command === 'cargo' && result.error?.code === 'ENOENT') {
    const cargo = resolve(process.env.CARGO_HOME || resolve(homedir(), '.cargo'), 'bin/cargo.exe')
    if (existsSync(cargo)) result = spawnSync(cargo, args, { stdio: 'inherit' })
  }
  if (result.error) throw result.error
  if (result.status !== 0) process.exit(result.status ?? 1)
}

function publish(file, destination) {
  const built = resolve(target, file)
  if (existsSync(destination) && readFileSync(built).equals(readFileSync(destination))) {
    console.log('Up to date ' + destination)
    return
  }
  const temp = destination + '.' + process.pid + '.tmp'
  try {
    copyFileSync(built, temp)
    try {
      renameSync(temp, destination)
    } catch (error) {
      if (!file.endsWith('.exe') || !['EPERM', 'EBUSY', 'EACCES'].includes(error.code)) throw error
      const previous = resolve(target, 'previous-' + process.pid + '-' + Date.now() + '-' + file.split('/').pop())
      renameSync(destination, previous)
      try {
        renameSync(temp, destination)
      } catch (installError) {
        renameSync(previous, destination)
        throw installError
      }
      console.log('Restart the open copy of ' + destination + ' to load this build.')
    }
    console.log('Copied ' + destination)
  } catch (error) {
    console.error('Cannot update ' + destination + '. Close any running copy and rebuild.')
    throw error
  } finally {
    rmSync(temp, { force: true })
  }
}

run(process.execPath, [process.env.npm_execpath, 'run', 'build'])
run(process.execPath, [resolve('desktop/pack_assets.mjs')])
run('cargo', [
  'build', '--locked', '--manifest-path', 'desktop/Cargo.toml',
  '--target-dir', 'desktop/target', '--bin', 'rbc-macro',
  ...(release ? ['--release'] : []),
])
publish('DirectML.dll', resolve('DirectML.dll'))
publish('rbc-macro.exe', app)
if (release) publish('rbc-macro.exe', resolve('rbc-' + version + '.exe'))
console.log('Updated ' + app + ' (' + profile + ')')
if (flags.includes('--run')) {
  const args = [
    ...(dev ? ['--dev', 'http://127.0.0.1:5173'] : []),
    ...flags.filter(arg => !['--dev', '--run', '--release'].includes(arg)),
  ]
  const window = spawn(app, args, { detached: true, stdio: 'ignore' })
  window.unref()
}
