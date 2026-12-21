import { spawn, execFileSync } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { join } from 'node:path'

execFileSync(
  process.env.CARGO || 'cargo',
  [
    'build',
    '--locked',
    '--manifest-path',
    'engine/Cargo.toml',
    '--target-dir',
    'engine/target',
    '-p',
    'zparty-server',
  ],
  { stdio: 'inherit' },
)
const server = spawn(
  join(
    'engine',
    'target',
    'debug',
    process.platform === 'win32' ? 'zparty-server.exe' : 'zparty-server',
  ),
  [],
  { env: { ...process.env, ZPARTY_LISTEN: '127.0.0.1:0' }, stdio: ['ignore', 'pipe', 'inherit'] },
)
try {
  const lines = createInterface({ input: server.stdout })
  const [line] = await once(lines, 'line', { signal: AbortSignal.timeout(10000) })
  const port = /127\.0\.0\.1:(\d+)$/.exec(line)?.[1]
  if (!port) throw Error('Missing backend address')
  const url = 'http://127.0.0.1:' + port + '/'
  const html = await (await fetch(url)).text()
  if (!html.includes('name="zparty-ws"')) throw Error('Run npm run build first')
  const tests = spawn(process.execPath, ['--test', 'tests/room.test.mjs'], {
    env: { ...process.env, ZPARTY_TEST_URL: url },
    stdio: 'inherit',
  })
  const [status] = await once(tests, 'exit')
  process.exitCode = status ?? 1
} finally {
  server.kill()
}
