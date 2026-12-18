import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fork } from 'node:child_process'
import { once } from 'node:events'
import { chromium } from 'playwright'
import { createServer } from 'vite'

test('three clients, opt-in screen and music in a regular channel', { timeout: 100000 }, async (t) => {
  const peer = fork(new URL('./peer.mjs', import.meta.url))
  t.after(() => peer.kill())
  const [port] = await once(peer, 'message')
  process.env.VITE_TEST_PEER_PORT = String(port)
  const server = await createServer({ server: { host: '127.0.0.1', port: 0 } })
  await server.listen()
  t.after(() => server.close())
  const browser = await chromium.launch({
    channel: process.env.CI ? undefined : 'chrome',
    args: [
      '--use-fake-device-for-media-stream',
      '--use-fake-ui-for-media-stream',
      '--autoplay-policy=no-user-gesture-required',
      '--disable-background-timer-throttling',
      '--disable-renderer-backgrounding',
    ],
  })
  t.after(() => browser.close())
  const errors = []
  async function client() {
    const p = await browser.newPage({ viewport: { width: 1180, height: 790 } })
    p.setDefaultTimeout(12500)
    p.on('pageerror', (e) => {
      errors.push(e.message)
      console.error(e.message)
    })
    p.on('console', (m) => {
      if (m.type() === 'error') console.error(m.text().slice(0, 300))
    })
    await p.addInitScript(() => {
      window.pcs = []
      const RTC = window.RTCPeerConnection
      window.RTCPeerConnection = class extends RTC {
        constructor(...args) {
          super(...args)
          window.pcs.push(this)
        }
      }
      navigator.mediaDevices.getDisplayMedia = async () =>
        navigator.mediaDevices.getUserMedia({ video: true, audio: true })
    })
    await p.goto(server.resolvedUrls.local[0])
    return p
  }
  const button = (p, name) => p.getByRole('button', { name, exact: true })
  const click = (p, name) => button(p, name).click()
  const host = await client()
  if (process.env.SHOTS) await host.screenshot({ path: '/tmp/zparty-home.png' })
  await click(host, 'Создать канал')
  await host.getByLabel('Название канала').fill('Вечерний джем')
  await host.getByLabel('Ваше имя').fill('Артём')
  await click(host, 'Создать')
  await click(host, 'Пригласить')
  const code = await host.getByTitle('Скопировать код').innerText()
  await click(host, 'Закрыть')
  async function join(name) {
    const p = await client()
    await button(p, 'Войти по коду').first().click()
    await p.getByLabel('Код приглашения').fill(code)
    await p.getByLabel('Ваше имя').fill(name)
    await click(p, 'Войти')
    await p.locator('.roomName').filter({ hasText: 'Вечерний джем' }).waitFor()
    return p
  }
  const guest = await join('Маша')
  const third = await join('Саша')
  await host.getByText('3 / 6').waitFor()
  await guest.getByPlaceholder('Сообщение').fill('Проверка связи')
  await click(guest, 'Отправить')
  await third.getByText('Проверка связи').waitFor()
  for (const p of [host, guest, third])
    await p.waitForFunction(
      () =>
        window.pcs.filter(
          (pc) => pc.getTransceivers().length === 5 && pc.connectionState === 'connected',
        ).length === 2,
    )
  const sending = (p, slot, count) =>
    p.waitForFunction(
      ([slot, count]) =>
        window.pcs.filter((pc) => pc.getTransceivers()[slot]?.sender.track).length === count,
      [slot, count],
    )
  await click(host, 'Микрофон')
  await sending(host, 0, 2)
  await guest.waitForFunction(() => document.querySelector('video[hidden]')?.currentTime > 0)
  await click(host, 'Камера')
  await guest.waitForFunction(
    () => document.querySelector('.person video:not([hidden])')?.videoWidth > 0,
  )
  await click(host, 'Экран')
  await host.getByLabel('Передавать весь системный звук').check()
  await click(host, 'Начать показ')
  await button(guest, 'Смотреть').waitFor()
  await sending(host, 3, 0)
  await sending(host, 4, 0)
  await click(guest, 'Смотреть')
  await guest.waitForFunction(() => document.querySelector('.stage video')?.videoWidth > 0)
  await sending(host, 3, 1)
  await sending(host, 4, 1)
  assert.equal(await third.locator('.stage').count(), 0)
  async function music(p) {
    await click(p, 'Музыка')
    await p.locator('dialog select').selectOption({ index: 1 })
    await click(p, 'Начать эфир')
  }
  await music(guest)
  await button(third, 'Слушать').waitFor()
  await sending(guest, 1, 0)
  await click(third, 'Слушать')
  await sending(guest, 1, 1)
  await third.waitForFunction(
    () =>
      [...document.querySelectorAll('video[hidden]')].filter((el) => el.currentTime > 0).length === 2,
  )
  await music(third)
  await click(guest, 'Слушать')
  await sending(third, 1, 1)
  await click(host, 'Микрофон')
  await sending(host, 0, 0)
  await sending(host, 3, 1)
  if (process.env.SHOTS) await guest.screenshot({ path: '/tmp/zparty-call.png' })
  await click(guest, 'Не смотреть')
  await sending(host, 3, 0)
  await sending(host, 4, 0)
  await click(third, 'Не слушать')
  await sending(guest, 1, 0)
  await sending(third, 1, 1)
  await click(third, 'Стоп · DAW')
  await button(guest, 'Не слушать').waitFor({ state: 'hidden' })
  await music(third)
  await button(guest, 'Слушать').waitFor()
  await sending(third, 1, 0)
  await click(third, 'Выйти')
  await host.getByText('2 / 6').waitFor()
  await click(host, 'Выйти')
  await click(host, 'Закрыть для всех')
  await button(guest, 'Создать канал').waitFor()
  assert.deepEqual(errors, [])
})
