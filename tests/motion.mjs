// Manual benchmark with installed Chrome, actual tab capture, two clients and
// PeerJS signaling. Run after npm run build. A flashing patch and a quiet
// tone mark each second. Set ZPARTY_HEIGHT=1440 or 2160 for higher resolutions.
// The results depend on the machine, network and foreground load.
import { chromium } from 'playwright'
import assert from 'node:assert/strict'
import { preview } from 'vite'
const server = process.env.ZPARTY_URL
  ? null
  : await preview({ preview: { host: '127.0.0.1', port: 4343 } })
const url = process.env.ZPARTY_URL || server.resolvedUrls.local[0]
const b = await chromium.launch({
  channel: 'chrome',
  ignoreDefaultArgs: ['--mute-audio'],
  args: [
    '--use-fake-device-for-media-stream',
    '--auto-select-tab-capture-source-by-title=ZP-Synthetic-Test',
    '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding',
  ],
})
const button = (p, name) => p.getByRole('button', { name, exact: true })
const click = (p, name) => button(p, name).click()

async function client(link = url) {
  const ctx = await b.newContext({
    permissions: ['microphone', 'camera'],
    viewport: { width: 1920, height: 1080 },
  })
  const p = await ctx.newPage()
  p.setDefaultTimeout(20000)
  p.on('pageerror', (e) => console.log('error', e.message))
  p.on('console', (m) => {
    if (m.type() === 'error') console.log(m.text().slice(0, 200))
  })
  await p.addInitScript(() => {
    window.pcs = []
    const PC = RTCPeerConnection
    window.RTCPeerConnection = class extends PC {
      constructor(...a) {
        super(...a)
        window.pcs.push(this)
      }
    }
  })
  await p.goto(link)
  return p
}
try {
  const host = await client()
  await host.locator('.preflight').waitFor()
  await host.evaluate(() => document.fonts.ready)
  console.log('Testing bundle', await host.locator('script[type=module]').getAttribute('src'))

  await click(host, 'Подключиться')
  await click(host, 'Пригласить')
  const code = await host.getByTitle('Скопировать код').innerText()
  await click(host, 'Закрыть')
  const guest = await client(url + '#' + code)
  await guest.getByLabel('Ваше имя').fill('Зритель')
  await click(guest, 'Войти')
  await host.locator('.count').filter({ hasText: /^2$/ }).waitFor()
  console.log('Invite URL joined.')
  const tab = await host.context().newPage()
  const height = Number(process.env.ZPARTY_HEIGHT) || 1080,
    width = Math.round((height * 16) / 9)
  await tab.setViewportSize({ width, height })
  await tab.setContent(
    '<title>ZP-Synthetic-Test</title><body style="margin:0"><button style="position:absolute">Play</button><canvas width="' +
      width +
      '" height="' +
      height +
      '"></canvas></body>',
  )
  await tab.evaluate(() => {
    document.querySelector('button').onclick = (e) => {
      e.currentTarget.remove()
      const c = document.querySelector('canvas'),
        g = c.getContext('2d', { alpha: false })
      const bg = document.createElement('canvas')
      bg.width = 4608
      bg.height = 1320
      const a = bg.getContext('2d', { alpha: false })
      let seed = 4
      const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647
      a.fillStyle = '#386590'
      a.fillRect(0, 0, bg.width, bg.height)
      for (let i = 0; i < 2400; i++) {
        a.fillStyle = 'rgba(255,255,255,' + rand() + ')'
        a.fillRect(rand() * 4608, rand() * 650, 2, 2)
      }
      for (let layer = 0; layer < 3; layer++) {
        for (let x = 0; x < 4608;) {
          const w = Math.round(36 + rand() * 141),
            y = Math.floor(420 * rand() + layer * 245)
          a.fillStyle = 'hsl(' + Math.floor(rand() * 80 + 185) + ' 34% ' + (rand() * 19 + 12) + '%)'
          a.fillRect(x, y, w, 1320 - y)
          for (let i = x + 5; i < x + w - 9; i += 12)
            for (let j = y + 8; j < 1320; j += 16) {
              a.fillStyle = rand() < 0.4 ? '#17324c' : rand() < 0.5 ? '#84bdde' : '#fbda8b'
              a.fillRect(i, j, 7, 10)
            }
          a.font = 'bold 22px sans-serif'
          a.fillStyle = 'white'
          a.fillText(String(x), x + 5, y + 29)
          x += w + 3
        }
      }
      const ac = new AudioContext({ latencyHint: 'interactive' }),
        osc = ac.createOscillator(),
        gain = ac.createGain()
      gain.gain.value = 0
      osc.frequency.value = 976
      osc.connect(gain).connect(ac.destination)
      osc.start()
      window.ac = ac
      window.f = 0
      let pulse = false
      const frame = (t) => {
        const sc = 1.05 + 0.05 * Math.sin(t * 0.004),
          w = 1920 / sc,
          h = 1080 / sc
        g.drawImage(
          bg,
          1250 + 1180 * Math.sin(t * 0.0016),
          100 + 80 * Math.sin(t * 0.0024),
          w,
          h,
          0,
          0,
          c.width,
          c.height,
        )
        g.fillStyle = '#000'
        g.fillRect(0, 0, 145, 145)
        const now = t % 1000 < 110
        if (pulse !== now) {
          gain.gain.setValueAtTime(now ? 0.04 : 0, ac.currentTime)
          pulse = now
        }
        g.fillStyle = 'white'
        if (now) g.fillRect(0, 0, 140, 140)
        g.fillRect(c.width / 2 - 20, c.height / 2, 40, 3)
        g.fillRect(c.width / 2, c.height / 2 - 20, 3, 40)
        g.font = 'bold 40px monospace'
        g.fillText(String(++window.f), 170, 95)
        requestAnimationFrame(frame)
      }
      requestAnimationFrame(frame)
    }
  })
  await tab.click('button')
  await host.bringToFront()
  await click(host, 'Трансляция')
  await click(host, height + 'p')
  await click(host, '60 FPS')
  await click(host, 'Вкладка')
  await click(host, 'Выбрать вкладку')
  await click(host, 'Начать показ')
  const senders = () =>
    host.evaluate(() =>
      window.pcs
        .find((pc) => pc.getTransceivers().length === 5)
        ?.getTransceivers()
        .map((t) => !!t.sender.track),
    )
  await guest.locator('.memberList [data-screen=true]').click()
  await button(guest, 'Смотреть').waitFor()
  assert.ok(!(await senders())?.some(Boolean))
  await click(guest, 'Смотреть')
  await guest.waitForFunction(() => document.querySelector('.stage video')?.videoWidth > 0)
  for (const fps of [60, 30]) {
    if (fps === 30) {
      await click(host, 'Качество трансляции')
      await click(host, '30 FPS')
      await click(host, 'Применить')
    }
    await guest.waitForTimeout(12000)
    console.log(
      'presentation',
      await guest.evaluate(async () => {
        const pc = window.pcs.find((p) => p.getTransceivers().length === 5)
        const video = document.querySelector('.stage video'),
          v = video.getVideoPlaybackQuality()
        const a = await pc.getStats()
        const vid = (st) =>
          [...st.values()].find(
            (x) => x.type === 'inbound-rtp' && x.kind === 'video' && x.frameWidth > 640,
          )
        await new Promise((r) => setTimeout(r, 7000))
        const b = await pc.getStats(),
          q = video.getVideoPlaybackQuality()
        return [
          video.videoWidth,
          video.videoHeight,
          vid(b).framesDecoded - vid(a).framesDecoded,
          q.totalVideoFrames - v.totalVideoFrames,
          q.droppedVideoFrames - v.droppedVideoFrames,
          vid(b).freezeCount - vid(a).freezeCount,
          video.srcObject.getTracks().map((t) => t.kind),
          video.muted,
        ]
      }),
    )
    const result = await guest.evaluate(async () => {
      const pc = window.pcs.find((p) => p.getTransceivers().length === 5)
      const video = document.querySelector('.stage video')
      const audio = pc.getTransceivers()[4].receiver.track
      const ac = new AudioContext({ latencyHint: 'interactive' })
      await ac.resume()
      const analyser = ac.createAnalyser()
      analyser.fftSize = 256
      const node = ac.createMediaStreamSource(new MediaStream([audio]))
      node.connect(analyser)
      const d = new Float32Array(256)
      const c = document.createElement('canvas')
      c.width = c.height = 1
      const g = c.getContext('2d', { willReadFrequently: true })
      const tones = [],
        flashes = []
      let white = false,
        sound = false,
        cb = 0
      const read = (t, m) => {
        g.drawImage(video, 0, 0, video.videoWidth * 0.03, video.videoHeight * 0.03, 0, 0, 1, 1)
        const bright = g.getImageData(0, 0, 1, 1).data[0] > 160
        if (bright && !white) flashes.push(m.expectedDisplayTime)
        white = bright
        cb = video.requestVideoFrameCallback(read)
      }
      cb = video.requestVideoFrameCallback(read)
      const id = setInterval(() => {
        analyser.getFloatTimeDomainData(d)
        const loud = d.some((x) => Math.abs(x) > 0.01)
        if (loud && !sound) tones.push(performance.now())
        sound = loud
      }, 4)
      const stats = async () =>
        [...(await pc.getTransceivers()[3].receiver.getStats()).values()].find(
          (x) => x.type === 'inbound-rtp' && x.kind === 'video',
        )
      const a = await stats(),
        va = video.getVideoPlaybackQuality()
      await new Promise((r) => setTimeout(r, 10000))
      const b = await stats(),
        vb = video.getVideoPlaybackQuality()
      video.cancelVideoFrameCallback(cb)
      clearInterval(id)
      await ac.close()
      const diff = (k) => (b[k] ?? 0) - (a[k] ?? 0),
        sec = diff('timestamp') / 1000
      // Visual callback vs. decoded audio tap, not physical speaker latency.
      const deltas = flashes
        .map((f) => tones.map((t) => Math.round(f - t)).sort((a, b) => Math.abs(a) - Math.abs(b))[0])
        .filter((v) => Math.abs(v) < 450)
      return {
        dimensions: [b.frameWidth, b.frameHeight],
        seconds: sec,
        decoded: diff('framesDecoded'),
        fps: diff('framesDecoded') / sec,
        dropped: diff('framesDropped'),
        freezes: diff('freezeCount'),
        lost: diff('packetsLost'),
        Mbps: (diff('bytesReceived') * 8) / sec / 1e6,
        presented:
          vb.totalVideoFrames - va.totalVideoFrames - (vb.droppedVideoFrames - va.droppedVideoFrames),
        displayDrops: vb.droppedVideoFrames - va.droppedVideoFrames,
        flashes: flashes.length,
        tones: tones.length,
        deltas,
      }
    })
    console.log(fps, JSON.stringify(result))
    assert.ok(result.decoded > 0, 'Missing video')
    assert.ok(result.deltas.length >= 5, 'Missing audio or video markers')
    console.log(
      await host.evaluate(async () => {
        const pc = window.pcs.find((pc) => pc.getTransceivers().length === 5),
          stats = await pc.getStats()
        const v = [...stats.values()].find(
          (x) => x.type === 'outbound-rtp' && x.kind === 'video' && x.frameWidth > 640,
        )
        return [
          stats.get(v.codecId)?.mimeType,
          v.encoderImplementation,
          v.qualityLimitationReason,
          v.framesPerSecond,
          v.frameWidth,
          v.frameHeight,
        ]
      }),
    )
  }
  await click(guest, 'Не смотреть')
  await guest.waitForTimeout(500)
  assert.ok(!(await senders())?.some(Boolean))
  await click(guest, 'Выйти')
  await click(host, 'Выйти')
} finally {
  await b.close()
  server?.httpServer.close()
}
