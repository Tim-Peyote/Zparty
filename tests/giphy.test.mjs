import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fork } from 'node:child_process'
import { once } from 'node:events'
import { chromium } from 'playwright'
import { createServer } from 'vite'

test('GIPHY requests, pagination, stale searches and provider errors', { timeout: 45000 }, async (t) => {
  const peer = fork(new URL('./peer.mjs', import.meta.url))
  t.after(() => peer.kill())
  const [port] = await once(peer, 'message')
  process.env.VITE_TEST_PEER_PORT = String(port)
  process.env.VITE_GIPHY_API_KEY = 'test-only'
  const server = await createServer({ server: { host: '127.0.0.1', port: 0 } })
  await server.listen()
  t.after(() => server.close())
  const browser = await chromium.launch({ channel: process.env.CI ? undefined : 'chrome' })
  t.after(() => browser.close())
  const p = await browser.newPage({ viewport: { width: 1280, height: 800 } })
  p.setDefaultTimeout(7500)
  const requests = []
  let limited = true
  await p.route('https://media.giphy.com/**', (r) =>
    r.fulfill({
      contentType: 'image/gif',
      body: Buffer.from('R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==', 'base64'),
    }),
  )
  await p.route('https://api.giphy.com/**', async (r) => {
    const url = new URL(r.request().url()),
      args = url.searchParams
    requests.push(url)
    const q = args.get('q'),
      offset = Number(args.get('offset'))
    if (q === 'limit' && limited) {
      limited = false
      return r.fulfill({ status: 429 })
    }
    if (q === 'old') await new Promise((resolve) => setTimeout(resolve, 950))
    const data =
      q === 'empty' ? [] : [{ id: 'testid' + offset, title: (q || 'trending') + ' ' + offset }]
    await r.fulfill({ json: { data, pagination: { total_count: 2 } } }).catch(() => {})
  })
  await p.goto(server.resolvedUrls.local[0])
  const button = (name) => p.getByRole('button', { name, exact: true })
  await button('Подключиться').click()
  await button('GIF').click()
  const input = p.getByLabel('Поиск GIF')
  await button('trending 0').waitFor()
  assert.equal(requests[0].pathname, '/v1/gifs/trending')
  const old = p.waitForRequest((r) => r.url().includes('q=old'))
  await input.fill('old')
  await old
  await input.fill('batman')
  await button('batman 0').waitFor()
  await button('Показать ещё').click()
  await button('batman 1').waitFor()
  await p.waitForTimeout(1000)
  assert.equal(await button('old 0').count(), 0)
  assert.equal(await p.locator('.gifList button').count(), 2)
  assert.equal(requests.at(-1).pathname, '/v1/gifs/search')
  assert.equal(requests.at(-1).searchParams.get('offset'), '1')
  await input.fill('кот')
  await button('кот 0').waitFor()
  assert.equal(requests.at(-1).searchParams.get('lang'), 'ru')
  await input.fill('limit')
  await p.getByText('Лимит GIPHY', { exact: false }).waitFor()
  await button('Повторить').click()
  await button('limit 0').waitFor()
  await input.fill('empty')
  await p.getByText('GIPHY не нашёл GIF по этому запросу.').waitFor()
  assert.ok(requests.every((url) => url.searchParams.get('api_key') === 'test-only'))
})
