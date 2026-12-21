import { test } from 'node:test'
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { preview } from 'vite'

test('settings, local audio checks, keyboard selection and feedback', { timeout: 60000 }, async (t) => {
  // Exercise the bundled worklet too. Its module loader differs from Vite dev.
  const server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
  t.after(() => server.httpServer.close())
  const browser = await chromium.launch({
    channel: process.env.CI ? undefined : 'chrome',
    args: [
      '--use-fake-device-for-media-stream',
      '--use-fake-ui-for-media-stream',
      ...(process.env.NOISE ? ['--use-file-for-fake-audio-capture=' + process.env.NOISE] : []),
    ],
  })
  t.after(() => browser.close())
  const p = await browser.newPage({ colorScheme: 'dark', viewport: { width: 1180, height: 760 } })
  p.setDefaultTimeout(7500)
  const errors = []
  p.on('pageerror', (err) => errors.push(err.message))
  await p.addInitScript(() => {
    window.cues = []
    const start = AudioBufferSourceNode.prototype.start
    AudioBufferSourceNode.prototype.start = function (...args) {
      window.cues.push([this.buffer.duration, Math.max(...this.buffer.getChannelData(0))])
      return start.apply(this, args)
    }
    const capture = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices)
    navigator.mediaDevices.getUserMedia = async (opts) => {
      window.probe = await capture(opts)
      return window.probe
    }
  })
  await p.goto(server.resolvedUrls.local[0])
  const click = (name) => p.getByRole('button', { name, exact: true }).click()
  const open = (name) => p.getByRole('combobox', { name, exact: true })
  await click('Микрофон')
  await p.waitForFunction(() => window.cues.length > 0)
  await click('Микрофон')
  await p.waitForFunction(() => window.cues.length >= 2)
  const cues = await p.evaluate(() => window.cues)
  assert.notEqual(cues[0][0], cues[1][0])
  assert.ok(cues.every(([duration, peak]) => duration > 0 && peak > 0 && peak < 1))
  const quick = p.getByRole('button', { name: 'Настройки микрофона' })
  await quick.hover()
  await p.getByRole('tooltip').filter({ hasText: 'шумоподавление' }).waitFor()
  await quick.click()
  assert.equal(await p.getByRole('tooltip').count(), 0)
  await open('Устройство ввода').click()
  const bounds = await p.getByRole('listbox').boundingBox()
  assert.ok(
    bounds.x >= 0 &&
      bounds.y >= 0 &&
      bounds.y + bounds.height <= (await open('Устройство ввода').boundingBox()).y,
  )
  await p.keyboard.press('Escape')
  await click('Студийный голос')
  await p.getByText('Включится вместе с микрофоном').waitFor()
  assert.ok(await p.evaluate(() => window.probe.getTracks().every((t) => t.readyState === 'ended')))
  await click('Студийный голос')
  await open('Шумоподавление').click()
  await p.getByRole('option', { name: 'Среднее', exact: true }).click()
  await p.keyboard.press('Escape')
  await p.locator('.micMenu').waitFor({ state: 'detached' })
  await click('Настройки')
  assert.equal(
    await p.locator('.preferences').getByRole('combobox', { name: 'Шумоподавление' }).innerText(),
    'Среднее',
  )
  await open('Микрофон').click()
  const devices = await p.getByRole('listbox').boundingBox()
  const anchor = await open('Микрофон').boundingBox()
  assert.ok(devices.y > anchor.y + anchor.height)
  await p.keyboard.press('ArrowDown')
  await p.keyboard.press('Enter')
  assert.equal(await p.getByRole('listbox').count(), 0)
  async function check(noise) {
    await click('Проверить микрофон')
    await p.getByText('Слышать себя').waitFor()
    const settings = await p.evaluate(() => window.probe.getAudioTracks()[0].getSettings())
    assert.equal(settings.noiseSuppression, noise)
    if (process.env.NOISE) {
      const rms = await p.evaluate(async () => {
        const ctx = new AudioContext(),
          node = ctx.createMediaStreamSource(window.probe),
          an = ctx.createAnalyser()
        await ctx.resume()
        node.connect(an)
        const a = new Float32Array(an.fftSize)
        let sum = 0
        await new Promise((r) => setTimeout(r, 1400))
        for (let i = 0; i < 25; i++) {
          await new Promise((r) => setTimeout(r, 50))
          an.getFloatTimeDomainData(a)
          sum += a.reduce((s, v) => s + v * v, 0) / a.length
        }
        await ctx.close()
        return 10 * Math.log10(sum / 25)
      })
      console.log('White noise, suppression', noise, rms.toFixed(1), 'dBFS')
    }
    await click('Остановить проверку')
    assert.ok(await p.evaluate(() => window.probe.getTracks().every((t) => t.readyState === 'ended')))
  }
  if (process.env.NOISE) {
    await p.getByText('Автоматическая регулировка усиления', { exact: true }).click()
    await p.getByText('Подавление эха', { exact: true }).click()
  }
  await click('Проверить микрофон')
  await p.getByText('Слышать себя').click()
  await p.waitForFunction(() => document.querySelector('.preferences audio')?.srcObject)
  assert.ok(
    await p.evaluate(
      () =>
        document.querySelector('.preferences audio').srcObject.getAudioTracks()[0] !==
        window.probe.getAudioTracks()[0],
    ),
  )
  await p.getByRole('checkbox', { name: 'Студийный голос' }).check()
  assert.ok(await p.evaluate(() => !!document.querySelector('.preferences audio').srcObject))
  await p.getByRole('checkbox', { name: 'Студийный голос' }).uncheck()
  await click('Остановить проверку')
  await p.locator('.preferences').getByRole('combobox', { name: 'Шумоподавление' }).click()
  await p.getByRole('option', { name: 'Стандартное', exact: true }).click()
  await check(true)
  await p.locator('.preferences').getByRole('combobox', { name: 'Шумоподавление' }).click()
  await p.getByRole('option', { name: 'Выкл.', exact: true }).click()
  await check(false)
  await click('Звуки')
  const before = await p.evaluate(() => window.cues.length)
  await click('Начало эфира')
  await p.waitForFunction((n) => window.cues.length > n, before)
  await p.getByText('Звуки интерфейса', { exact: true }).click()
  await click('Оформление')
  await click('Светлая')
  await click('Сохранить')
  await p.locator('.workspace.chalk').waitFor()
  const after = await p.evaluate(() => window.cues.length)
  await click('Микрофон')
  await p.locator('.quickPair [aria-pressed=true][aria-label=Микрофон]').waitFor()
  assert.equal(await p.evaluate(() => window.cues.length), after)
  await click('Микрофон')
  await p.setViewportSize({ width: 375, height: 720 })
  await quick.click()
  await open('Шумоподавление').click()
  const menu = await p.getByRole('listbox').boundingBox()
  assert.ok(menu.x >= 0 && menu.y >= 0 && menu.x + menu.width <= 375 && menu.y + menu.height <= 720)
  await p.keyboard.press('Escape')
  await p.keyboard.press('Escape')
  await click('Настройки')
  for (const name of ['Голос и звук', 'Камера', 'Трансляция', 'Пати', 'Звуки', 'Оформление', 'Сервер']) {
    await p.locator('.preferences nav').getByRole('button', { name, exact: true }).click()
    assert.ok(await p.locator('.prefBody').evaluate((el) => el.scrollWidth <= el.clientWidth + 1), name)
  }
  await click('Отмена')
  assert.deepEqual(errors, [])
})
