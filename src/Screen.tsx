import { Choice, audioOptions } from './Choice'
import { native } from './native'
import { PinTile } from './Layout'
import { changeQuality, receiverFps, displayOptions, surfaceName, type Surface } from './stream'
import { useEffect, useRef, useState } from 'react'
import { AppWindow, Monitor, PanelsTopLeft, Maximize, Minimize, VolumeX, Volume2 } from 'lucide-react'
import type { Preferences } from './media'

export function ScreenPicker({
  initial,
  live = false,
  start,
}: {
  live?: boolean
  initial: Preferences
  start: (p: Preferences, stream?: MediaStream) => void
}) {
  const [p, set] = useState({
    ...initial,
    source: initial.source ?? 'window',
    screenInput: live ? initial.screenInput : '',
  })
  const [preview, setPreview] = useState<MediaStream>()
  const pending = useRef<MediaStream | undefined>(undefined)
  const active = useRef(true)
  const [busy, wait] = useState(false)
  const [dimensions, size] = useState('')
  const video = useRef<HTMLVideoElement>(null)
  function release() {
    pending.current?.getTracks().forEach((t) => t.stop())
    pending.current = undefined
  }
  useEffect(() => {
    active.current = true
    return () => {
      active.current = false
      release()
    }
  }, [])
  useEffect(() => {
    if (preview && video.current) video.current.srcObject = new MediaStream(preview.getVideoTracks())
  }, [preview])
  async function pick() {
    if (!navigator.mediaDevices?.getDisplayMedia) {
      setError('Захват недоступен. Откройте ZParty в Chrome или Edge на компьютере.')
      return
    }
    wait(true)
    setError('')
    try {
      const stream = await navigator.mediaDevices.getDisplayMedia(
        displayOptions(p, p.system && !p.screenInput, p.source),
      )
      const track = stream.getVideoTracks()[0]
      if (!active.current || !track || track.readyState === 'ended') {
        stream.getTracks().forEach((t) => t.stop())
        return
      }
      const actual = track.getSettings().displaySurface
      if (p.source !== 'monitor' && actual === 'monitor') {
        stream.getTracks().forEach((t) => t.stop())
        setError(
          'Выбран весь экран. Для показа игры выберите её окно или переключитесь на «Весь экран».',
        )
        return
      }
      pending.current = stream
      track.onended = () => {
        if (pending.current === stream) {
          release()
          setPreview(undefined)
        }
      }
      if (!p.resolution) {
        try {
          await changeQuality(track, p)
        } catch {
          release()
          setError('Не удалось получить исходное разрешение. Выберите размер трансляции.')
          return
        }
      }
      if (active.current && pending.current === stream) setPreview(stream)
    } catch (e) {
      if (active.current && (!(e instanceof DOMException) || e.name !== 'NotAllowedError'))
        setError(
          'Не удалось захватить источник. Проверьте разрешение на запись экрана или выберите весь экран.',
        )
    } finally {
      if (active.current) wait(false)
    }
  }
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
  if (preview) {
    const track = preview.getVideoTracks()[0]
    const sound = !!p.system && (!!preview.getAudioTracks().length || !!p.screenInput)
    return (
      <div className="previewPanel">
        <div className="sourcePreview">
          <video
            ref={video}
            muted
            autoPlay
            playsInline
            onResize={(e) => {
              const el = e.currentTarget
              size(el.videoWidth + ' × ' + el.videoHeight)
            }}
          />
        </div>
        <div className="row">
          <b>{surfaceName(track.getSettings().displaySurface)}</b>
          <small>
            {dimensions} · {p.fps} FPS
          </small>
        </div>
        <small className={'sourceSound ' + (p.system && !sound ? 'warn' : '')}>
          {sound ? <Volume2 /> : <VolumeX />}
          {sound
            ? p.screenInput
              ? 'Звук с выбранного входа'
              : 'Со звуком'
            : p.system
              ? 'Источник без звука. Разрешите звук в окне выбора или укажите аудиовход.'
              : 'Без звука'}
        </small>
        <div className="row">
          <button
            onClick={() => {
              release()
              setPreview(undefined)
              size('')
            }}
          >
            Назад
          </button>
          <button
            className="primary"
            onClick={() => {
              if (pending.current !== preview || track.readyState === 'ended') return
              pending.current = undefined
              track.onended = null
              start(p, preview)
            }}
          >
            {p.system && !sound ? 'Начать без звука' : 'Начать показ'}
          </button>
        </div>
      </div>
    )
  }
  const sources: [Surface, typeof Monitor, string][] = [
    ['window', AppWindow, 'Окно приложения'],
    ['monitor', Monitor, 'Весь экран'],
  ]
  if (!native && /Chrome|Chromium|Edg\//.test(navigator.userAgent))
    sources.push(['browser', PanelsTopLeft, 'Вкладка'])
  return (
    <form
      className="sharePicker"
      onSubmit={(e) => {
        e.preventDefault()
        if (live) start(p)
        else if (!busy) void pick()
      }}
    >
      {!live && (
        <fieldset>
          <legend>Источник</legend>
          <div className="sources">
            {sources.map(([key, Icon, title]) => (
              <button
                type="button"
                aria-pressed={p.source === key}
                key={key}
                onClick={() => {
                  set({ ...p, source: key })
                  setError('')
                }}
              >
                <Icon />
                {title}
              </button>
            ))}
          </div>
          <small>
            {p.source === 'window'
              ? 'Если игры нет в списке окон, выберите «Весь экран».'
              : p.source === 'monitor'
                ? 'Виден весь монитор, включая полноэкранную игру и уведомления.'
                : 'Выберите вкладку с игрой, видео или музыкой.'}
          </small>
        </fieldset>
      )}
      <VideoQuality p={p} set={set} />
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
              <Choice
                label="Источник звука"
                options={[
                  { value: '', label: 'Звук выбранного экрана или окна' },
                  ...audioOptions(devices),
                ]}
                value={p.screenInput ?? ''}
                change={(screenInput) => set({ ...p, screenInput })}
              />
              {!p.screenInput ? (
                <small>Включите звук в окне выбора. Если такой опции нет, укажите loopback-вход.</small>
              ) : (
                <small>Зрители будут слышать выбранный аудиовход вместе с показом экрана.</small>
              )}
              {!devices.length && (
                <button type="button" onClick={request}>
                  Показать аудиовходы
                </button>
              )}
            </>
          )}
        </>
      )}
      {error && <small className="warn">{error}</small>}
      <button className="primary" disabled={busy}>
        {live
          ? 'Применить'
          : busy
            ? 'Выбор источника…'
            : p.source === 'window'
              ? 'Выбрать окно'
              : p.source === 'monitor'
                ? 'Выбрать экран'
                : 'Выбрать вкладку'}
      </button>
    </form>
  )
}

export function Screen({
  track,
  featured,
  focus,
  name,
  source,
  sound,
  output,
  master,
  volume,
  adjust,
}: {
  volume: number
  adjust: (value: number) => void
  track: MediaStreamTrack
  featured: boolean
  focus: () => void
  name: string
  source: string
  sound?: MediaStreamTrack
  output: string
  master: number
}) {
  const ref = useRef<HTMLVideoElement>(null)
  const [full, fullscreen] = useState(false)
  const [idle, hide] = useState(false)
  const timer = useRef<number | undefined>(undefined)
  const beforeMute = useRef(1)
  function reveal() {
    hide(false)
    clearTimeout(timer.current)
    timer.current = window.setTimeout(() => hide(true), 2200)
  }
  useEffect(() => {
    reveal()
    return () => clearTimeout(timer.current)
  }, [full, featured])
  const [stats, set] = useState('')
  const [blocked, setBlocked] = useState(false)
  useEffect(() => {
    const video = ref.current!
    video.volume = master * volume
    video.muted = !sound || video.volume === 0
  }, [master, volume, sound])
  useEffect(() => {
    const video = ref.current!
    if (video.setSinkId && video.sinkId !== output)
      void video.setSinkId(output).catch(() => video.setSinkId('').catch(() => {}))
  }, [output])
  useEffect(() => {
    const video = ref.current!
    // Keep the presentation in one playback element, including fullscreen.
    let alive = true
    video.srcObject = new MediaStream(sound ? [track, sound] : [track])
    setBlocked(false)
    void video.play().catch(() => {
      if (alive) setBlocked(true)
    })
    let frames = 0,
      at = performance.now()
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
  }, [track, sound])
  function toggle() {
    const video = ref.current!
    if (document.fullscreenElement) void document.exitFullscreen()
    else if (video.parentElement?.requestFullscreen)
      void video.parentElement.requestFullscreen().catch(() => {})
    else (video as HTMLVideoElement & { webkitEnterFullscreen?: () => void }).webkitEnterFullscreen?.()
  }
  return (
    <div
      className={'stage' + (featured ? ' featured' : '') + (idle ? ' idle' : '')}
      onPointerMove={reveal}
      onPointerDown={reveal}
      onFocus={reveal}
    >
      <video
        ref={ref}
        autoPlay
        playsInline
        onDoubleClick={toggle}
        onClick={() => {
          if (!featured && !full) focus()
        }}
      />
      {!full && <PinTile name="экран" selected={featured} change={focus} />}
      <b>
        {name} · {source} {!sound && <VolumeX />}
      </b>
      <span className="quality">{stats || 'Подключение…'}</span>
      {blocked && (
        <button className="resume" onClick={() => ref.current?.play().then(() => setBlocked(false))}>
          Воспроизвести
        </button>
      )}
      {full && sound && (
        <div className="stageAudio">
          <button
            className="icon"
            aria-label={volume ? 'Заглушить трансляцию' : 'Вернуть звук трансляции'}
            onClick={() => {
              if (volume) beforeMute.current = volume
              adjust(volume ? 0 : beforeMute.current)
              reveal()
            }}
          >
            {volume ? <Volume2 /> : <VolumeX />}
          </button>
          <input
            type="range"
            min="0"
            max="1"
            step=".01"
            value={volume}
            aria-label="Громкость трансляции"
            onChange={(event) => {
              adjust(+event.target.value)
              reveal()
            }}
          />
        </div>
      )}
      <button
        className="icon expandVideo"
        aria-label={full ? 'Выйти из полноэкранного режима' : 'На весь экран'}
        onClick={toggle}
      >
        {full ? <Minimize /> : <Maximize />}
      </button>
    </div>
  )
}

export function VideoQuality<T extends Preferences>({ p, set }: { p: T; set: (p: T) => void }) {
  return (
    <>
      {' '}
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
    </>
  )
}
