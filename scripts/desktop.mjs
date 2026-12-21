import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'

const cli = createRequire(import.meta.url).resolve('@tauri-apps/cli/tauri.js')
const args = process.argv.slice(2)
if (process.env.VITE_SIGNAL_URL) {
  const endpoint = new URL(process.env.VITE_SIGNAL_URL)
  if (
    endpoint.protocol !== 'wss:' &&
    !(endpoint.protocol === 'ws:' && ['localhost', '127.0.0.1', '[::1]'].includes(endpoint.hostname))
  )
    throw Error('Use an absolute wss:// endpoint outside localhost')
  if (endpoint.username || endpoint.password || endpoint.hash)
    throw Error('Use a public signalling URL without credentials')
  const config = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'))
  const csp = config.app.security.csp.replace('connect-src ', 'connect-src ' + endpoint.origin + ' ')
  args.push('--config', JSON.stringify({ app: { security: { csp } } }))
  if (!process.env.VITE_PUBLIC_URL)
    process.env.VITE_PUBLIC_URL = endpoint.origin.replace(/^ws/, 'http') + '/'
}
const build = spawnSync(process.execPath, [cli, ...args], { stdio: 'inherit' })
if (build.error) throw build.error
process.exitCode = build.status ?? 1
