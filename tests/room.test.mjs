import { test } from 'node:test'
import { checkLayout } from './gallery.mjs'
import assert from 'node:assert/strict'
import { fork } from 'node:child_process'
import { once } from 'node:events'
import { chromium } from 'playwright'
import { createServer } from 'vite'

test('opt-in screen and music, then eight clients in one channel', { timeout: 135000 }, async (t) => {
  let url = process.env.ZPARTY_TEST_URL
  if (!url) {
    const peer = fork(new URL('./peer.mjs', import.meta.url))
    t.after(() => peer.kill())
    const [port] = await once(peer, 'message')
    process.env.VITE_TEST_PEER_PORT = String(port)
    const server = await createServer({ server: { host: '127.0.0.1', port: 0 } })
    await server.listen()
    t.after(() => server.close())
    url = server.resolvedUrls.local[0]
  }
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
      const gum = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices)
      navigator.mediaDevices.getUserMedia = async (opts) => {
        const media = await gum(opts)
        if (opts.audio?.channelCount?.ideal === 1) window.micInput = media.getAudioTracks()[0]
        return media
      }
      window.pcs = []
      const RTC = window.RTCPeerConnection
      window.RTCPeerConnection = class extends RTC {
        constructor(...args) {
          super(...args)
          window.pcs.push(this)
        }
      }
      navigator.mediaDevices.getDisplayMedia = async (options) => {
        window.captureRequests ??= []
        window.captureRequests.push(options)
        const stream = await navigator.mediaDevices.getUserMedia({
          video: true,
          audio: !!options.audio,
        })
        const video = stream.getVideoTracks()[0]
        window.lastCapture = stream
        const settings = video.getSettings.bind(video)
        video.getSettings = () => ({
          ...settings(),
          displaySurface: window.overrideSurface || options.video.displaySurface,
        })
        return stream
      }
    })
    if (!process.env.SHOTS)
      await p.route('https://media.giphy.com/**', (route) =>
        route.fulfill({
          contentType: 'image/gif',
          body: Buffer.from('R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==', 'base64'),
        }),
      )
    await p.goto(url)
    return p
  }
  const button = (p, name) => p.getByRole('button', { name, exact: true })
  const click = (p, name) => button(p, name).click()
  const member = (p, name) =>
    p.locator('.memberList [data-member]').filter({ has: p.getByText(name, { exact: true }) })
  const openMember = async (p, name, slot) => {
    const row = member(p, name)
    if (slot) await row.and(p.locator('[data-' + slot + '="true"]')).waitFor()
    await row.click({ button: 'right' })
    await p.locator('.memberMenu').waitFor()
  }
  const action = async (p, name, label) => {
    await openMember(
      p,
      name,
      label.includes('смотреть') || label === 'Смотреть' ? 'screen' : 'music',
    )
    await click(p, label)
  }
  const host = await client()
  if (process.env.SHOTS)
    await host.screenshot({ animations: 'disabled', path: '/tmp/zparty-home.png' })
  const preview = await client()
  await preview.getByLabel('Имя в канале').fill('Лена')
  await click(preview, 'Микрофон при входе')
  await click(preview, 'Камера при входе')
  await preview.waitForFunction(() => document.querySelector('.selfView video')?.videoWidth > 0)
  assert.ok(
    await preview.evaluate(() =>
      window.pcs.every(
        (pc) => !pc.remoteDescription && pc.getSenders().every((sender) => !sender.track),
      ),
    ),
  )
  await preview.evaluate(() => {
    window.previewCam = document.querySelector('.selfView video').srcObject.getVideoTracks()[0]
  })
  await click(preview, 'Подключиться')
  await preview.locator('.person').filter({ hasText: 'Лена' }).waitFor()
  await preview.waitForFunction(
    () =>
      document.querySelector('.person video')?.srcObject?.getVideoTracks()[0] ===
      window.previewCam,
  )
  assert.equal(await button(preview, 'Микрофон').getAttribute('aria-pressed'), 'true')
  await click(preview, 'Выйти')
  await preview.waitForFunction(() => window.previewCam.readyState === 'ended')
  await preview.waitForFunction(() => window.micInput.readyState === 'ended')
  await preview.close()
  await click(host, 'Войти в аккаунт')
  assert.deepEqual(
    await host
      .getByRole('group', { name: 'Доступ к профилю' })
      .getByRole('button')
      .allTextContents(),
    ['Вход', 'Регистрация'],
  )
  await click(host, 'Регистрация')
  await host.getByLabel('Отображаемое имя').fill('Артём')
  await host.getByLabel('Логин').fill('soundtest')
  await host.getByLabel('Пароль', { exact: true }).fill('test-access-12345')
  await click(host, 'Зарегистрироваться')
  await host.locator('.me').filter({ hasText: 'Артём' }).waitFor()
  await click(host, 'Профиль')
  assert.deepEqual(
    await host.locator('dialog form button:not(.palette button)').allTextContents(),
    ['Сохранить', 'Выйти'],
  )
  await click(host, 'Выйти')
  await host.reload()
  await click(host, 'Войти в аккаунт')
  await host.getByLabel('Логин').fill('soundtest')
  await host.getByLabel('Пароль', { exact: true }).fill('test-failure')
  await click(host, 'Войти')
  await host.getByText('Неверный логин', { exact: false }).waitFor()
  await host.getByLabel('Пароль', { exact: true }).fill('test-access-12345')
  await click(host, 'Войти')
  await host.locator('.me').filter({ hasText: 'Артём' }).waitFor()
  await click(host, 'Создать канал')
  await host.getByLabel('Название канала').fill('Вечерний джем')
  await host.getByLabel('Пароль комнаты').fill('studio-21')
  await click(host, 'Создать')
  await click(host, 'Пригласить')
  const code = await host.getByTitle('Скопировать код').innerText()
  await click(host, 'Закрыть')
  const stranger = await client()
  await button(stranger, 'Войти по коду').first().click()
  await stranger.getByLabel('Код приглашения').fill(code)
  await stranger.getByLabel('Пароль комнаты').fill('wrong')
  await click(stranger, 'Войти')
  await stranger.getByText('Неверный пароль комнаты').waitFor()
  await stranger.close()
  async function join(name) {
    const p = await client()
    await button(p, 'Войти по коду').first().click()
    await p.getByLabel('Код приглашения').fill(code)
    await p.getByLabel('Пароль комнаты').fill('studio-21')
    await p.getByLabel('Ваше имя').fill(name)
    await click(p, 'Войти')
    await p.locator('.roomName').filter({ hasText: 'Вечерний джем' }).waitFor()
    return p
  }
  const guest = await join('Маша')
  const third = await join('Саша')
  await host.locator('.count').filter({ hasText: /^3$/ }).waitFor()
  await guest.locator('.memberList [title^="@soundtest"]').waitFor()
  await click(host, 'Профиль')
  await host.getByLabel('Отображаемое имя').fill('Арт')
  await click(host, 'Сохранить')
  await guest.locator('.memberList').getByText('Арт', { exact: true }).waitFor()
  await guest.getByPlaceholder('Сообщение').fill('Проверка связи')
  await click(guest, 'Отправить')
  await third.getByText('Проверка связи').waitFor()
  const draft = guest.getByPlaceholder('Сообщение')
  await draft.fill('Привет !')
  await draft.evaluate((el) => el.setSelectionRange(7, 7))
  await click(guest, 'Эмодзи')
  assert.equal(await guest.locator('.mediaPanel input').count(), 0)
  await click(guest, '😎')
  assert.equal(await draft.inputValue(), 'Привет 😎!')
  await guest.keyboard.press('Escape')
  await click(guest, 'Эмодзи')
  await guest.getByText('Недавние', { exact: true }).waitFor()
  if (process.env.SHOTS)
    await guest.screenshot({ animations: 'disabled', path: '/tmp/zparty-emoji.png' })
  await guest.keyboard.press('Escape')
  await draft.press('Enter')
  await third.getByText('Привет 😎!').waitFor()
  await draft.fill('Черновик')
  await click(guest, 'GIF')
  const search = guest.getByLabel('Поиск GIF')
  await search.fill('batman')
  assert.equal(
    await guest.locator('.giphyLink').getAttribute('href'),
    'https://giphy.com/search/batman',
  )
  assert.equal(await guest.locator('.gifList img').count(), 0)
  await search.fill('https://giphy.com/gifs/HBOMax-batman-dc-comics-hbo-max-Sx2jWspiy33gYxNNuo')
  await guest.waitForFunction(() => document.querySelector('.gifList img')?.naturalWidth > 0)
  if (process.env.SHOTS)
    await guest.screenshot({ animations: 'disabled', path: '/tmp/zparty-gif.png' })
  await click(guest, 'GIF с GIPHY')
  await third.waitForFunction(() => document.querySelector('article .chatGif')?.naturalWidth > 0)
  assert.equal(
    await third.locator('.chatGif').getAttribute('src'),
    'https://media.giphy.com/media/Sx2jWspiy33gYxNNuo/200.gif',
  )
  assert.equal(await draft.inputValue(), 'Черновик')
  await draft.fill('')
  await click(guest, 'Фокус')
  await guest.locator('.person.featured').filter({ hasText: 'Арт' }).waitFor()
  await click(guest, 'Закрепить Саша')
  await guest.locator('.person.featured').filter({ hasText: 'Саша' }).waitFor()
  assert.equal(await button(third, 'Сетка').getAttribute('aria-pressed'), 'true')
  await click(guest, 'Сетка')
  for (const p of [host, guest, third])
    assert.equal(
      await p.evaluate(() => window.pcs.filter((pc) => pc.getTransceivers().length > 0).length),
      0,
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
  await click(host, 'Настройки')
  await click(host, 'Рация')
  await click(host, 'Сохранить')
  await guest.locator('video[hidden]').waitFor({ state: 'detached' })
  await host.keyboard.down('Control')
  await host.keyboard.down('Shift')
  await host.keyboard.down('Space')
  await guest.locator('video[hidden]').waitFor({ state: 'attached' })
  await host.keyboard.up('Space')
  await host.keyboard.up('Control')
  await host.keyboard.up('Shift')
  await guest.locator('video[hidden]').waitFor({ state: 'detached' })
  await click(host, 'Настройки')
  await click(host, 'Активация голосом')
  await click(host, 'Сохранить')
  await guest.locator('video[hidden]').waitFor({ state: 'attached' })
  await click(host, 'Камера')
  await guest.waitForFunction(
    () => document.querySelector('.person video:not([hidden])')?.videoWidth > 0,
  )
  await click(host, 'Трансляция')
  await host.getByLabel('Передавать звук').check()
  assert.deepEqual(
    await host
      .getByRole('group', { name: 'Частота кадров' })
      .getByRole('button')
      .allTextContents(),
    ['30 FPS', '60 FPS'],
  )
  assert.equal(await button(host, '60 FPS').getAttribute('aria-pressed'), 'true')
  assert.equal(await button(host, 'Окно приложения').getAttribute('aria-pressed'), 'true')
  await click(host, 'Весь экран')
  await click(host, 'Выбрать экран')
  await host.locator('.sourcePreview video').waitFor()
  assert.equal(await button(guest, 'Смотреть').count(), 0)
  await click(host, 'Начать показ')
  await member(guest, 'Арт').and(guest.locator('[data-screen="true"]')).waitFor()
  assert.equal(await guest.locator('.broadcasts,.memberMenu').count(), 0)
  assert.equal(await button(guest, 'Смотреть').count(), 0)
  await member(guest, 'Арт').click()
  await button(guest, 'Смотреть').waitFor()
  await guest.keyboard.press('Escape')
  await guest.locator('.memberMenu').waitFor({ state: 'detached' })
  await member(guest, 'Арт').press('Shift+F10')
  await button(guest, 'Смотреть').waitFor()
  await sending(host, 3, 0)
  await sending(host, 4, 0)
  await click(guest, 'Смотреть')
  await guest.waitForFunction(() => document.querySelector('.stage video')?.videoWidth > 0)
  await sending(host, 3, 1)
  await sending(host, 4, 1)
  await guest.waitForFunction(() => {
    const el = document.querySelector('.stage video')
    return el?.srcObject?.getAudioTracks().length === 1 && !el.muted && !el.paused
  })
  assert.equal(await third.locator('.stage').count(), 0)
  await guest.locator('.people.grid .stage').waitFor()
  const sizes = [
    [1180, 760],
    [880, 590],
    [390, 844],
    [1680, 740],
  ]
  await checkLayout(guest, 'four', 'grid', sizes)
  await guest.evaluate(() => {
    window.playing = [...document.querySelectorAll('.people video')].map((el) => [
      el,
      el.srcObject,
    ])
  })
  await click(guest, 'Фокус')
  await guest.locator('.stage.featured').waitFor()
  await checkLayout(guest, 'film', 'focus', sizes)
  await guest.locator('.stage').hover()
  await button(guest, 'На весь экран').click()
  await click(guest, 'Заглушить трансляцию')
  await guest.waitForFunction(() => document.querySelector('.stage video').muted)
  assert.equal(await guest.getByLabel('Громкость трансляции').inputValue(), '0')
  await click(guest, 'Вернуть звук трансляции')
  assert.equal(await guest.getByLabel('Громкость трансляции').inputValue(), '1')
  await button(guest, 'Выйти из полноэкранного режима').click()
  await click(guest, 'Закрепить Арт')
  await guest.locator('.person.featured').filter({ hasText: 'Арт' }).waitFor()
  await checkLayout(guest, 'camera', 'focus', [
    [1180, 760],
    [1680, 740],
  ])
  await click(guest, 'Закрепить экран')
  await guest.locator('.stage.featured').waitFor()
  assert.equal(
    await guest.evaluate(() =>
      window.playing.every(([el, stream]) => el.isConnected && el.srcObject === stream),
    ),
    true,
  )
  assert.equal(await button(third, 'Сетка').getAttribute('aria-pressed'), 'true')
  await sending(host, 3, 1)
  await sending(host, 4, 1)
  async function encoding() {
    return host.evaluate(() => {
      const track = window.pcs.map((pc) => pc.getTransceivers()[3]).find((t) => t?.sender.track)
      const p = track.sender.getParameters()
      return [p.encodings[0].maxBitrate, p.encodings[0].maxFramerate, p.degradationPreference]
    })
  }
  assert.deepEqual(await encoding(), [24_000_000, 60, 'maintain-framerate'])
  await guest.locator('.quality').filter({ hasText: 'FPS' }).waitFor()
  await click(host, 'Остановить')
  await guest.locator('.stage').waitFor({ state: 'hidden' })
  await click(host, 'Трансляция')
  await click(host, 'Окно приложения')
  if (process.env.SHOTS)
    await host.screenshot({ animations: 'disabled', path: '/tmp/zparty-sources.png' })
  await click(host, 'Выбрать окно')
  await host.locator('.sourcePreview video').waitFor()
  await click(host, 'Начать показ')
  await openMember(guest, 'Арт', 'screen')
  await guest.locator('.memberMenu').getByText('Окно приложения').waitFor()
  await button(guest, 'Смотреть').waitFor()
  await sending(host, 3, 0)
  await click(guest, 'Смотреть')
  await guest.waitForFunction(() => document.querySelector('.stage video')?.videoWidth > 0)
  assert.deepEqual(await encoding(), [24_000_000, 60, 'maintain-framerate'])
  const requests = await host.evaluate(() => window.captureRequests)
  assert.equal(requests[0].video.displaySurface, 'monitor')
  assert.equal(requests[0].monitorTypeSurfaces, 'include')
  assert.equal(requests[1].video.displaySurface, 'window')
  assert.equal(requests[1].monitorTypeSurfaces, 'exclude')
  assert.deepEqual({ ...requests[0].video, displaySurface: 'window' }, requests[1].video)
  assert.deepEqual(requests[0].audio, requests[1].audio)
  assert.equal(
    await host.evaluate(() => window.lastCapture.getVideoTracks()[0].contentHint),
    'motion',
  )
  await sending(host, 4, 1)
  await click(host, 'Качество трансляции')
  await click(host, '30 FPS')
  await click(host, '720p')
  await click(host, 'Применить')
  await host.locator('dialog').waitFor({ state: 'detached' })
  assert.deepEqual(await encoding(), [5_600_000, 30, 'maintain-framerate'])
  await sending(host, 3, 1)
  await sending(host, 4, 1)
  await guest.waitForFunction(() => document.querySelector('.stage video')?.videoWidth > 0)
  async function music(p) {
    await click(p, 'Пати')
    await click(p, 'Репетиция')
    const inputs = p.getByRole('combobox', { name: 'Инструмент или выход DAW' })
    if (await inputs.isEnabled()) {
      await inputs.click()
      await p.getByRole('option').first().click()
    }
    await click(p, 'Начать эфир')
  }
  // Two independent tones catch silent downmixes after Opus negotiation.
  const stereoInput = (p) =>
    p.evaluate(() => {
      const capture = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices)
      navigator.mediaDevices.getUserMedia = async (constraints) => {
        if (!constraints.audio?.deviceId) return capture(constraints)
        if (
          constraints.audio.noiseSuppression ||
          constraints.audio.echoCancellation ||
          constraints.audio.autoGainControl
        )
          throw Error('Music processing enabled')
        const audio = new AudioContext({ sampleRate: 48000 })
        await audio.resume()
        const stereo = audio.createChannelMerger(2)
        const sink = audio.createMediaStreamDestination()
        const gain = audio.createGain()
        gain.gain.value = 0.1
        stereo.connect(gain).connect(sink)
        for (const [index, hz] of [440, 880].entries()) {
          const source = audio.createOscillator()
          source.frequency.value = hz
          source.connect(stereo, 0, index)
          source.start()
        }
        window.testTone = audio
        return sink.stream
      }
    })
  await stereoInput(host)
  await stereoInput(guest)
  // One publisher, two independently subscribed clients, five live tracks.
  await music(host)
  await guest.locator('.memberList .liveBadge').waitFor()
  await openMember(guest, 'Арт', 'music')
  await button(guest, 'Не смотреть').waitFor()
  await button(guest, 'Слушать').waitFor()
  if (process.env.SHOTS)
    await guest.screenshot({ path: '/tmp/zp-actions.png', animations: 'disabled' })
  await sending(host, 1, 0)
  await click(guest, 'Слушать')
  await action(third, 'Арт', 'Слушать')
  await openMember(host, 'Арт')
  await host.getByTitle('Слушатели').filter({ hasText: /^2$/ }).waitFor()
  await host.keyboard.press('Escape')
  await sending(host, 1, 2)
  await guest.waitForFunction(() =>
    window.pcs.some(
      (pc) =>
        pc.getTransceivers().length === 5 &&
        pc.getTransceivers().every((t) => !t.receiver.track.muted),
    ),
  )
  const voice = await host.evaluate(() => {
    const tracks = window.pcs.find((pc) => pc.getTransceivers().length === 5).getTransceivers()
    window.beforeStudio = tracks.map((t) => t.sender.track)
    return {
      ...window.micInput.getSettings(),
      processed: window.beforeStudio[0] !== window.micInput,
    }
  })
  assert.equal(voice.echoCancellation, true)
  assert.equal(voice.autoGainControl, true)
  assert.equal(voice.noiseSuppression, false)
  assert.ok(voice.processed)
  await click(host, 'Настройки микрофона')
  for (const name of ['Мягкое', 'Среднее', 'Сильное']) {
    await host.getByRole('combobox', { name: 'Шумоподавление' }).click()
    await host.getByRole('option', { name, exact: true }).click()
  }
  await click(host, 'Студийный голос')
  await host.waitForFunction(() => window.micInput.getSettings().autoGainControl === false)
  assert.ok(
    await host.evaluate(() =>
      window.pcs
        .find((pc) => pc.getTransceivers().length === 5)
        .getTransceivers()
        .every((t, i) => t.sender.track === window.beforeStudio[i]),
    ),
  )
  await click(host, 'Студийный голос')
  await host.waitForFunction(() => window.micInput.getSettings().autoGainControl === true)
  await host.keyboard.press('Escape')
  await host.locator('.micMenu').waitFor({ state: 'detached' })
  if (process.env.SHOTS) await guest.screenshot({ path: '/tmp/zparty-five.png' })
  await action(guest, 'Арт', 'Не слушать')
  await sending(host, 1, 1)
  await sending(host, 3, 1)
  await sending(host, 4, 1)
  await click(host, 'Камера')
  await sending(host, 2, 0)
  await sending(host, 1, 1)
  await click(host, 'Камера')
  await sending(host, 2, 2)
  await click(host, 'Завершить пати')
  await sending(host, 1, 0)
  await member(third, 'Арт').and(third.locator('[data-music="false"]')).waitFor()
  await guest.waitForFunction(() => document.querySelector('.stage video')?.videoWidth > 0)
  await music(guest)
  await openMember(third, 'Маша', 'music')
  await button(third, 'Слушать').waitFor()
  await sending(guest, 1, 0)
  await click(third, 'Слушать')
  await sending(guest, 1, 1)
  await third.waitForFunction(
    () =>
      [...document.querySelectorAll('video[hidden]')].filter((el) => el.currentTime > 0)
        .length === 2,
  )
  await third.waitForFunction(() =>
    window.pcs.some((pc) => {
      const t = pc.getTransceivers()[1]?.receiver.track
      return (
        t &&
        !t.muted &&
        [...document.querySelectorAll('video[hidden]')].some((el) =>
          el.srcObject?.getTracks().includes(t),
        )
      )
    }),
  )
  await third.evaluate(async () => {
    const receiver = window.pcs
      .map((pc) => pc.getTransceivers()[1]?.receiver)
      .find(
        (r) =>
          r &&
          !r.track.muted &&
          [...document.querySelectorAll('video[hidden]')].some((el) =>
            el.srcObject?.getTracks().includes(r.track),
          ),
      )
    const audio = new AudioContext({ sampleRate: 48000 })
    await audio.resume()
    const source = audio.createMediaStreamSource(new MediaStream([receiver.track]))
    const split = audio.createChannelSplitter(2)
    source.connect(split)
    window.spectra = [0, 1].map((index) => {
      const analyser = audio.createAnalyser()
      analyser.fftSize = 4096
      analyser.smoothingTimeConstant = 0
      split.connect(analyser, index)
      return analyser
    })
  })
  await third.waitForFunction(() =>
    window.spectra.every((analyser, index) => {
      const data = new Float32Array(analyser.frequencyBinCount)
      analyser.getFloatFrequencyData(data)
      const peak = Math.max(...data)
      const frequency = (data.indexOf(peak) * 48000) / analyser.fftSize
      return peak > -65 && Math.abs(frequency - [440, 880][index]) < 20
    }),
  )
  await openMember(third, 'Маша', 'music')
  await third.locator('.memberMenu .signalStats').click()
  await third
    .locator('.networkStats dd')
    .nth(1)
    .filter({ hasText: /[0-9]+ мс/ })
    .waitFor()
  console.log('Rehearsal receiver', await third.locator('.networkStats dd').allTextContents())
  await click(third, 'Закрыть')
  await music(third)
  await action(guest, 'Саша', 'Слушать')
  await sending(third, 1, 1)
  await click(host, 'Микрофон')
  await sending(host, 0, 0)
  await sending(host, 3, 1)
  if (process.env.SHOTS)
    await guest.screenshot({ animations: 'disabled', path: '/tmp/zparty-call.png' })
  await guest.locator('.stage').click({ button: 'right' })
  await click(guest, 'Не смотреть')
  await sending(host, 3, 0)
  await sending(host, 4, 0)
  await action(third, 'Маша', 'Не слушать')
  await sending(guest, 1, 0)
  await sending(third, 1, 1)
  await click(third, 'Завершить пати')
  await member(guest, 'Саша').and(guest.locator('[data-music="false"]')).waitFor()
  await music(third)
  await member(guest, 'Саша').and(guest.locator('[data-music="true"]')).waitFor()
  await sending(third, 1, 0)
  await click(host, 'Остановить')
  await click(guest, 'Завершить пати')
  await click(third, 'Завершить пати')
  await host.locator('.memberList .liveBadge').waitFor({ state: 'detached' })
  await click(host, 'Пати')
  await click(host, 'Выбрать источник')
  await openMember(guest, 'Арт', 'music')
  await button(guest, 'Слушать').waitFor()
  assert.equal(
    await host.evaluate(() => window.lastCapture.getVideoTracks()[0].readyState),
    'ended',
  )
  await sending(host, 1, 0)
  await sending(host, 3, 0)
  await click(guest, 'Слушать')
  await sending(host, 1, 1)
  await action(third, 'Арт', 'Слушать')
  await sending(host, 1, 2)
  await action(guest, 'Арт', 'Не слушать')
  await sending(host, 1, 1)
  await third.waitForFunction(() =>
    [...document.querySelectorAll('video[hidden]')].some(
      (el) => el.currentTime > 0.2 && !el.srcObject.getAudioTracks()[0].muted,
    ),
  )
  await click(host, 'Завершить пати')
  await sending(host, 1, 0)
  await third.locator('.memberList .liveBadge').waitFor({ state: 'detached' })
  await click(host, 'Трансляция')
  await host.evaluate(() => (window.overrideSurface = 'monitor'))
  await click(host, 'Выбрать окно')
  await host.getByText('Выбран весь экран.', { exact: false }).waitFor()
  assert.equal(
    await host.evaluate(() =>
      window.lastCapture.getTracks().every((t) => t.readyState === 'ended'),
    ),
    true,
  )
  await host.evaluate(() => (window.overrideSurface = undefined))
  await click(host, 'Выбрать окно')
  await click(host, 'Назад')
  assert.equal(
    await host.evaluate(() =>
      window.lastCapture.getTracks().every((t) => t.readyState === 'ended'),
    ),
    true,
  )
  await host.getByLabel('Передавать звук').uncheck()
  await click(host, 'Выбрать окно')
  await click(host, 'Начать показ')
  await member(guest, 'Арт').and(guest.locator('[data-screen="true"]')).waitFor()
  await click(guest, 'Скрыть каналы')
  await guest.locator('.person').filter({ hasText: 'Арт' }).click({ button: 'right' })
  await guest.getByTitle('Показ без звука').waitFor()
  await click(guest, 'Смотреть')
  await sending(host, 3, 1)
  await sending(host, 4, 0)
  await guest.locator('.count').click()
  await member(guest, 'Арт').waitFor()
  // The eighth participant must be able to join, chat and subscribe to an existing stream.
  const listeners = []
  for (const name of ['Иван', 'Крис', 'Борис', 'Лена', 'Нина']) listeners.push(await join(name))
  const eighth = listeners.at(-1)
  await host.locator('.count').filter({ hasText: /^8$/ }).waitFor()
  await eighth.getByPlaceholder('Сообщение').fill('От восьмого')
  await click(eighth, 'Отправить')
  await guest.getByText('От восьмого').waitFor()
  await eighth.setViewportSize({ width: 390, height: 844 })
  await eighth.locator('.who').filter({ hasText: 'Арт' }).click()
  await click(eighth, 'Смотреть')
  await eighth.setViewportSize({ width: 1180, height: 790 })
  await eighth.waitForFunction(() => document.querySelector('.stage video')?.videoWidth > 0)
  await openMember(host, 'Арт')
  await host.getByTitle('Зрители').filter({ hasText: /^2$/ }).waitFor()
  await host.keyboard.press('Escape')
  await click(eighth, 'Сетка')
  await eighth.locator('.people[data-count="9"]').waitFor()
  await checkLayout(eighth, 'nine', 'grid', sizes)
  await click(eighth, 'Фокус')
  await checkLayout(eighth, 'eight-thumbs', 'focus', sizes)
  await click(eighth, 'Чат')
  await checkLayout(eighth, 'no-chat', 'focus', [
    [1180, 760],
    [390, 844],
    [844, 390],
  ])
  await click(eighth, 'Чат')
  for (const listener of listeners) await click(listener, 'Выйти')
  await host.locator('.count').filter({ hasText: /^3$/ }).waitFor()
  await click(host, 'Остановить')
  await guest.locator('.stage').waitFor({ state: 'hidden' })
  await click(guest, 'Закрепить Саша')
  await click(third, 'Выйти')
  await guest.locator('.person.featured').filter({ hasText: 'Арт' }).waitFor()
  await host.locator('.count').filter({ hasText: /^2$/ }).waitFor()
  await click(host, 'Выйти')
  await click(host, 'Закрыть для всех')
  await button(guest, 'Создать канал').waitFor()
  assert.deepEqual(errors, [])
})
