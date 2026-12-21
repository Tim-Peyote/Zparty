import { chromium } from 'playwright'

const browser = await chromium.launch({
  channel: process.env.CI ? undefined : 'chrome',
  args: ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream'],
})
try {
  const page = await browser.newPage({
    viewport: { width: 1180, height: 790 },
  })
  page.on('pageerror', (e) => console.error(e.message))
  page.setDefaultTimeout(20000)
  const click = (name) => page.getByRole('button', { name, exact: true }).click()
  await page.addInitScript(() => {
    localStorage.setItem(
      'preferences',
      JSON.stringify({ noise: false, neural: false, echo: false, agc: false }),
    )
    window.peers = []
    const Peer = window.RTCPeerConnection
    window.RTCPeerConnection = class extends Peer {
      constructor(...args) {
        super(...args)
        window.peers.push(this)
      }
    }
    navigator.mediaDevices.getDisplayMedia = async () => {
      const canvas = document.createElement('canvas')
      canvas.width = 320
      canvas.height = 180
      const ctx = canvas.getContext('2d')
      setInterval(() => {
        ctx.fillStyle = '#22ca20'
        ctx.fillRect(0, 0, 320, 180)
        ctx.fillStyle = '#000'
        ctx.fillRect(Math.floor(performance.now() / 20) % 320, 0, 4, 10)
      }, 33)
      const stream = canvas.captureStream(30)
      const track = stream.getVideoTracks()[0]
      const get = track.getSettings.bind(track)
      track.getSettings = () => ({ ...get(), displaySurface: 'monitor' })
      return stream
    }
    navigator.mediaDevices.getUserMedia = async (options) => {
      if (options?.video) return navigator.mediaDevices.getDisplayMedia()
      const ctx = new AudioContext()
      await ctx.resume()
      const tone = ctx.createOscillator()
      const dest = ctx.createMediaStreamDestination()
      tone.connect(dest)
      tone.start()
      window.tone = tone
      return dest.stream
    }
  })
  const invite = new URL(process.env.ZPARTY_TEST_URL)
  if (process.env.ZPARTY_PEER_SITE) {
    await page.goto(process.env.ZPARTY_PEER_SITE + invite.hash)
  } else if (process.env.ZPARTY_STATIC_URL) {
    const site = new URL(process.env.ZPARTY_STATIC_URL)
    if (site.protocol === 'https:')
      await page.context().grantPermissions(['local-network-access'], { origin: site.origin })
    await page.goto(site.href)
    await click('Настройки')
    await click('Сервер')
    const address = page.getByLabel('Сервер ZParty')
    await address.fill('ws://example.org/ws')
    await click('Сохранить')
    await page.getByRole('alert').filter({ hasText: 'wss://' }).waitFor()
    await address.fill('ws://' + invite.host)
    await click('Сохранить')
    await page.locator('.preferences').waitFor({ state: 'detached' })
    await page.reload()
    await click('Настройки')
    await click('Сервер')
    if ((await address.inputValue()) !== 'ws://' + invite.host + '/ws')
      throw Error('Endpoint not retained')
    await click('Отмена')
    site.hash = invite.hash
    await page.goto(site.href)
    await page.reload()
  } else {
    await page.goto(invite.href)
  }
  await page.getByLabel('Пароль комнаты').fill('studio-21')
  await click('Войти')
  await page.locator('.roomName').filter({ hasText: 'Сцена' }).waitFor()
  await page.getByPlaceholder('Сообщение').fill('Проверка связи')
  await click('Отправить')
  await page.getByText('На связи', { exact: true }).waitFor()
  await click('Микрофон')
  await page
    .getByText('Получен Opus', { exact: true })
    .waitFor()
    .catch(async (error) => {
      console.error(
        await page.evaluate(() =>
          Promise.all(
            window.peers.map(async (pc) => ({
              state: pc.connectionState,
              sdp: pc.signalingState,
              sent: [...(await pc.getStats()).values()]
                .filter((r) => r.type === 'outbound-rtp')
                .map((r) => [r.mid, r.packetsSent]),
            })),
          ),
        ),
      )
      throw error
    })
  await page.locator('.memberList [data-music=true]').click({ button: 'right' })
  await page.getByRole('button', { name: 'Слушать', exact: true }).waitFor()
  const counts = (mid = '1') =>
    page.evaluate(async (mid) => {
      const stats = await window.peers
        .find((pc) => pc.connectionState === 'connected' && pc.getTransceivers().length > 0)
        .getStats()
      return (
        [...stats.values()].find((r) => r.type === 'inbound-rtp' && r.mid === mid)
          ?.packetsReceived ?? 0
      )
    }, mid)
  await page.waitForTimeout(500)
  if (await counts()) throw Error('Received rehearsal audio before subscribing')
  await click('Слушать')
  await page.waitForFunction(async () => {
    const stats = await window.peers
      .find((pc) => pc.connectionState === 'connected' && pc.getTransceivers().length > 0)
      .getStats()
    return [...stats.values()].some(
      (r) => r.type === 'inbound-rtp' && r.mid === '1' && r.totalAudioEnergy > 0.001,
    )
  })
  await page.locator('.memberList [data-screen=true]').click({ button: 'right' })
  await page.getByRole('button', { name: 'Смотреть', exact: true }).waitFor()
  const videoPackets = () => counts('3')
  if ((await videoPackets()) || (await counts('4')))
    throw Error('Received screen media before subscribing')
  await click('Смотреть')
  await page.waitForFunction(() => document.querySelector('.stage video')?.videoWidth === 320)
  await page.waitForFunction(async () => {
    const video = document.querySelector('.stage video')
    const stats = await window.peers
      .find((pc) => pc.connectionState === 'connected' && pc.getTransceivers().length > 0)
      .getStats()
    return (
      video &&
      !video.muted &&
      video.srcObject?.getAudioTracks().length === 1 &&
      [...stats.values()].some(
        (r) => r.type === 'inbound-rtp' && r.mid === '4' && r.totalAudioEnergy > 0.001,
      )
    )
  })
  const beforeSound = await counts('4')
  const before = await videoPackets()
  await page.locator('.memberList [data-music=true]').click()
  await click('Не слушать')
  await page.waitForTimeout(350)
  const stopped = await counts()
  await page.waitForTimeout(500)
  if (stopped !== (await counts())) throw Error('Still receiving audio after unsubscribe')
  if ((await videoPackets()) <= before) throw Error('Video stopped with music')
  if ((await counts('4')) <= beforeSound) throw Error('Screen audio stopped with music')
  await page.locator('.stage').click({ button: 'right' })
  await click('Не смотреть')
  await page.waitForTimeout(350)
  const after = await videoPackets()
  const afterSound = await counts('4')
  await page.waitForTimeout(500)
  if ((await counts('4')) !== afterSound) throw Error('Screen audio after unsubscribe')
  if ((await videoPackets()) !== after) throw Error('Video after unsubscribe')
  await click('Камера')
  await page.waitForFunction(async () => {
    const stats = await window.peers
      .find((pc) => pc.connectionState === 'connected' && pc.getTransceivers().length > 0)
      .getStats()
    return [...stats.values()].some(
      (r) => r.type === 'inbound-rtp' && r.mid === '2' && r.framesDecoded > 0,
    )
  })
  await click('Трансляция')
  await click('Весь экран')
  await click('Выбрать экран')
  await page.locator('.sourcePreview video').waitFor()
  await page.getByRole('button', { name: /^Начать (показ|без звука)$/ }).click()
  await page.getByText('Получен H264', { exact: true }).waitFor()
  await click('Выйти')
} finally {
  await browser.close()
}
