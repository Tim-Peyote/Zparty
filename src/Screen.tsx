import { PinTile } from './Layout'
import { receiverFps } from './stream'
import { useEffect, useRef, useState } from 'react'
import { Maximize, Minimize, VolumeX } from 'lucide-react'
import type { Preferences } from './media'

export function ScreenPicker({
  initial,
  live = false,
  start,
}: {
  live?: boolean
  initial: Preferences
  start: (p: Preferences) => void
}) {
  const [p, set] = useState({ ...initial, screenInput: '' })
  const [devices, setDevices] = useState<MediaDeviceInfo[]>([])
  const [error, setError] = useState('')
  async function scan() {
    try {
      const list = await navigator.mediaDevices.enumerateDevices()
      setDevices(
        list.filter((d) => d.kind === 'audioinput' && d.deviceId && d.deviceId !== 'default' && d.label),
      )
    } catch {
      setError('Список входов недоступен')
    }
  }
  useEffect(() => {
    if (!live) void scan()
  }, [])
  async function request() {
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true })
      stream.getTracks().forEach((t) => t.stop())
      await scan()
    } catch {
      setError('Нет доступа к аудиовходам')
    }
  }
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        start(p)
      }}
    >
      <fieldset>
        <legend>Разрешение</legend>
        <div className="segmented sizes">
          {[480, 720, 1080, 1440, 2160, 0].map((n) => (
            <button
              type="button"
              aria-pressed={p.resolution === n}
              key={n}
              onClick={() => set({ ...p, resolution: n })}
            >
              {n ? n + 'p' : 'Оригинал'}
            </button>
          ))}
        </div>
      </fieldset>
      {p.resolution === 0 && (
        <small>Размер исходного окна или экрана, включая широкоформатные дисплеи.</small>
      )}
      <fieldset>
        <legend>Частота кадров</legend>
        <div className="segmented">
          {[30, 60].map((n) => (
            <button
              type="button"
              aria-pressed={p.fps === n}
              key={n}
              onClick={() => set({ ...p, fps: n })}
            >
              {n} FPS
            </button>
          ))}
        </div>
      </fieldset>
      {!live && (
        <>
          <label className="check">
            <input
              type="checkbox"
              checked={p.system}
              onChange={(e) => set({ ...p, system: e.target.checked })}
            />
            Передавать звук
          </label>
          {p.system && (
            <>
              <label>
                Источник звука
                <select
                  value={p.screenInput}
                  onChange={(e) => set({ ...p, screenInput: e.target.value })}
                >
                  <option value="">Звук выбранного экрана или окна</option>
                  {devices.map((d) => (
                    <option key={d.deviceId} value={d.deviceId}>
                      {d.label}
                    </option>
                  ))}
                </select>
              </label>
              {!p.screenInput ? (
                <small>
                  Включите звук при выборе источника. Если система не предлагает звук, выберите здесь
                  loopback или виртуальный кабель.
                </small>
              ) : (
                <small>Зрители будут слышать выбранный аудиовход вместе с показом экрана.</small>
              )}
              {!devices.length && (
                <button type="button" onClick={request}>
                  Показать аудиовходы
                </button>
              )}
              {error && <small className="warn">{error}</small>}
            </>
          )}
        </>
      )}
      <button className="primary">{live ? 'Применить' : 'Начать показ'}</button>
    </form>
  )
}

export function Screen({
  track,
  featured,
  focus,
  name,
  sound,
}: {
  track: MediaStreamTrack
  featured: boolean
  focus: () => void
  name: string
  sound: boolean
}) {
  const ref = useRef<HTMLVideoElement>(null)
  const [full, fullscreen] = useState(false)
  const [stats, set] = useState('')
  const [blocked, setBlocked] = useState(false)
  useEffect(() => {
    const video = ref.current!
    video.srcObject = new MediaStream([track])
    void video.play().catch(() => setBlocked(true))
    let frames = 0,
      at = performance.now()
    let alive = true
    const sample = async () => {
      const now = performance.now()
      const quality = video.getVideoPlaybackQuality?.()
      const drawn = quality ? quality.totalVideoFrames - quality.droppedVideoFrames : 0
      const fps =
        drawn > 0
          ? Math.max(0, Math.round(((drawn - frames) * 1000) / (now - at)))
          : await receiverFps(track)
      frames = drawn
      at = now
      if (alive && video.videoWidth)
        set(
          video.videoWidth + ' × ' + video.videoHeight + (fps !== undefined ? ' · ' + fps + ' FPS' : ''),
        )
    }
    const timer = setInterval(sample, 1500)
    const update = () => fullscreen(!!document.fullscreenElement)
    document.addEventListener('fullscreenchange', update)
    return () => {
      alive = false
      clearInterval(timer)
      document.removeEventListener('fullscreenchange', update)
      video.srcObject = null
    }
  }, [track])
  function toggle() {
    const video = ref.current!
    if (document.fullscreenElement) void document.exitFullscreen()
    else if (video.parentElement?.requestFullscreen)
      void video.parentElement.requestFullscreen().catch(() => {})
    else (video as HTMLVideoElement & { webkitEnterFullscreen?: () => void }).webkitEnterFullscreen?.()
  }
  return (
    <div className={'stage' + (featured ? ' featured' : '')}>
      <video
        ref={ref}
        autoPlay
        muted
        playsInline
        onDoubleClick={toggle}
        onClick={() => {
          if (!featured && !full) focus()
        }}
      />
      {!full && <PinTile name="экран" selected={featured} change={focus} />}
      <b>
        {name} · Экран {!sound && <VolumeX />}
      </b>
      <span className="quality">{stats || 'Подключение…'}</span>
      {blocked && (
        <button className="resume" onClick={() => ref.current?.play().then(() => setBlocked(false))}>
          Воспроизвести
        </button>
      )}
      <button
        className="icon"
        title={full ? 'Выйти из полноэкранного режима' : 'На весь экран'}
        onClick={toggle}
      >
        {full ? <Minimize /> : <Maximize />}
      </button>
    </div>
  )
}
