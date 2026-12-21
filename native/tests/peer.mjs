// Both directions use real PeerJS data channels and independent media PCs.
// Default to a loopback PeerServer. --public explicitly tests the hosted site.
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { fork, spawn } from 'node:child_process'
import { createServer } from 'vite'
import { chromium } from 'playwright'
import { fileURLToPath } from 'node:url'

process.chdir(fileURLToPath(new URL('../..', import.meta.url)))
const online = process.argv.includes('--public')
let browser, peer, site
const args = ['test', '--locked', '--manifest-path', 'native/Cargo.toml', '--lib']
// Cargo may wait on another build. Start the room timeout only once the test is ready.
const build = spawn(process.env.CARGO || 'cargo', [...args, '--no-run', '--message-format=json'], {
  stdio: ['ignore', 'pipe', 'inherit'],
})
const finished = once(build, 'close')
let executable
for await (const line of createInterface({ input: build.stdout })) {
  const event = JSON.parse(line)
  if (event.reason === 'compiler-message') process.stderr.write(event.message.rendered || '')
  if (event.target?.name === 'zparty_native' && event.profile?.test && event.executable)
    executable = event.executable
}
if ((await finished)[0] !== 0 || !executable) throw Error('Could not build the Rust peer')

const run = async (name, env = {}) => {
  const cmd = spawn(executable, ['--exact', 'session::interop::' + name, '--ignored', '--nocapture'], {
    stdio: 'inherit',
    env: { ...process.env, ...env },
  })
  if ((await once(cmd, 'exit'))[0] !== 0) throw Error(name + ' failed')
}
try {
  if (!online) {
    peer = fork('tests/peer.mjs')
    const [port] = await once(peer, 'message')
    process.env.VITE_TEST_PEER_PORT = String(port)
    site = await createServer({ server: { host: '127.0.0.1', port: 0 } })
    await site.listen()
  }
  process.env.ZPARTY_PEER_SITE = online
    ? 'https://tim-peyote.github.io/Zparty/'
    : site.resolvedUrls.local[0]
  if (!process.argv.includes('--guest-only')) await run('browser_to_native')
  if (!process.argv.includes('--host-only')) {
    browser = await chromium.launch({
      channel: process.env.CI ? undefined : 'chrome',
    })
    const page = await browser.newPage({
      viewport: { width: 1180, height: 760 },
    })
    page.setDefaultTimeout(30000)
    const click = (name) => page.getByRole('button', { name, exact: true }).click()
    await page.goto(process.env.ZPARTY_PEER_SITE)
    await click('Создать канал')
    await page.getByLabel('Название канала').fill('Сцена')
    await page.getByLabel('Пароль комнаты').fill('studio-21')
    await click('Создать')
    await click('Пригласить')
    const code = await page.getByTitle('Скопировать код').innerText()
    await click('Закрыть')
    await Promise.all([
      run('native_to_browser', { ZPARTY_PEER_CODE: code }),
      (async () => {
        await page.getByText('Привет из Rust 🎸', { exact: true }).waitFor()
        await page.locator('.memberList [title^="@rustplayer"]').waitFor()
        await page.getByPlaceholder('Сообщение').fill('https://giphy.com/gifs/JIX9t2j0ZTN9S')
        await click('Отправить')
        await page.locator('img.chatGif[alt="Из Rust"]').waitFor()
        await page.getByPlaceholder('Сообщение').fill('Ответ из браузера')
        await click('Отправить')
      })(),
    ])
  }
} finally {
  await browser?.close()
  await site?.close()
  peer?.kill()
}
