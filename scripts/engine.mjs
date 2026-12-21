import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'

const local = join(
  process.env.CARGO_HOME || join(homedir(), '.cargo'),
  'bin',
  process.platform === 'win32' ? 'cargo.exe' : 'cargo',
)
const cargo = process.env.CARGO || (existsSync(local) ? local : 'cargo')
const target = 'wasm32-unknown-unknown'
const flags = ['--manifest-path', 'engine/Cargo.toml', '--locked', '--target-dir', 'engine/target']
const run = (...args) => execFileSync(cargo, args, { stdio: 'inherit' })
run('build', ...flags, '--release', '--target', target, '-p', 'zparty-client', '-p', 'zparty-voice')
mkdirSync('src/generated', { recursive: true })
copyFileSync(`engine/target/${target}/release/zparty_voice.wasm`, 'src/generated/voice.wasm')
run('run', ...flags, '-p', 'zparty-bind')
