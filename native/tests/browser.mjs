import { chromium } from 'playwright'

const browser = await chromium.launch({
  channel: process.env.CI ? undefined : 'chrome',
  args: ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream'],
})
try {
  const page = await browser.newPage({ viewport: { width: 1180, height: 790 } })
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
    navigator.mediaDevices.getUserMedia = async () => {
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
  await page.goto(process.env.ZPARTY_TEST_URL)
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
  await page.getByRole('button', { name: 'Слушать', exact: true }).waitFor()
  const counts = () =>
    page.evaluate(async () => {
      const stats = await window.peers[0].getStats()
      return (
        [...stats.values()].find((r) => r.type === 'inbound-rtp' && r.mid === '1')?.packetsReceived ?? 0
      )
    })
  await page.waitForTimeout(500)
  if (await counts()) throw Error('Received rehearsal audio before subscribing')
  await click('Слушать')
  await page.waitForFunction(async () => {
    const stats = await window.peers[0].getStats()
    return [...stats.values()].some(
      (r) => r.type === 'inbound-rtp' && r.mid === '1' && r.totalAudioEnergy > 0.001,
    )
  })
  await click('Не слушать')
  await page.waitForTimeout(350)
  const stopped = await counts()
  await page.waitForTimeout(500)
  if (stopped !== (await counts())) throw Error('Still receiving audio after unsubscribe')
  await click('Выйти')
} finally {
  await browser.close()
}
