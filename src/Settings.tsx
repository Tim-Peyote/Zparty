import { disposeTrack, microphone, setStudio, setStrength } from './microphone'
import { useEffect, useRef, useState, type CSSProperties } from 'react'
import {
  AudioLines,
  Bell,
  Check,
  Mic,
  MonitorUp,
  Moon,
  Palette,
  Play,
  Square,
  Sun,
  Server,
  Video,
  X,
} from 'lucide-react'
import { Choice, DeviceAccess, audioOptions, useDevices, systemDevice } from './Choice'
import { VideoQuality } from './Screen'
import { VoiceSettings } from './Voice'
import { sounds, type Cue } from './feedback'
import { selectedServer, selectableServer } from './room-engine'
import { capture_device, use_endpoint } from './generated/zparty_client'
import { type Preferences } from './media'

const pages = [
  ['voice', 'Голос и звук', Mic],
  ['camera', 'Камера', Video],
  ['screen', 'Трансляция', MonitorUp],
  ['music', 'Пати', AudioLines],
  ['sounds', 'Звуки', Bell],
  ['appearance', 'Оформление', Palette],
  ['server', 'Сервер', Server],
] as const
type Page = (typeof pages)[number][0]
function Slider({
  label,
  value,
  change,
}: {
  label: string
  value: number
  change: (n: number) => void
}) {
  return (
    <label className="volumeControl">
      <span>
        {label}
        <output>{Math.round(value * 100)}%</output>
      </span>
      <input
        type="range"
        min="0"
        max="1"
        step=".01"
        aria-label={label}
        value={value}
        style={{ '--value': value * 100 + '%' } as CSSProperties}
        onChange={(e) => change(+e.target.value)}
      />
    </label>
  )
}
function Level({ stream }: { stream?: MediaStream }) {
  const meter = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    if (!stream || !stream.getAudioTracks().length) return
    const ctx = new AudioContext(),
      source = ctx.createMediaStreamSource(stream),
      analyser = ctx.createAnalyser()
    source.connect(analyser)
    analyser.fftSize = 1024
    const samples = new Float32Array(analyser.fftSize)
    const timer = setInterval(() => {
      analyser.getFloatTimeDomainData(samples)
      const rms = Math.sqrt(samples.reduce((s, n) => s + n * n, 0) / samples.length)
      const value = Math.max(0, Math.min(1, (20 * Math.log10(rms || 1e-6) + 60) / 60))
      if (meter.current) meter.current.style.width = value * 100 + '%'
    }, 45)
    return () => {
      clearInterval(timer)
      source.disconnect()
      void ctx.close()
      meter.current?.style.removeProperty('width')
    }
  }, [stream])
  return (
    <span className="soundLevel" aria-hidden="true">
      <span ref={meter} />
    </span>
  )
}
function CameraTest({ stream }: { stream?: MediaStream }) {
  const ref = useRef<HTMLVideoElement>(null)
  useEffect(() => {
    const video = ref.current!
    video.srcObject = stream ?? null
    return () => {
      video.srcObject = null
    }
  }, [stream])
  return (
    <div className="cameraTest">
      <Video />
      <video hidden={!stream} muted autoPlay playsInline ref={ref} />
    </div>
  )
}

export function Settings({
  prefs,
  save,
  dark,
  theme,
  close,
  testing,
}: {
  prefs: Preferences
  save: (p: Preferences) => void
  dark: boolean
  theme: (v: boolean) => void
  close: () => void
  testing: (on: boolean) => void
}) {
  const [p, set] = useState(prefs)
  const [initialServer] = useState(selectedServer)
  const [server, setServer] = useState(initialServer)
  const [page, go] = useState<Page>('voice')
  const [night, choose] = useState(dark)
  const [test, preview] = useState<MediaStream>()
  const [error, report] = useState('')
  const [pending, wait] = useState(false)
  const version = useRef(0)
  const source = useRef<MediaStream | undefined>(undefined)
  const access = useDevices()
  const inputs = audioOptions(access.devices)
  const cameras = audioOptions(access.devices, 'videoinput')
  const outputs = audioOptions(access.devices, 'audiooutput')
  const selected = pages.find(([key]) => key === page)!
  const music = page === 'music',
    camera = page === 'camera'
  const soundTest = useRef<HTMLAudioElement>(null)
  const [listening, monitor] = useState(false)
  function stop() {
    version.current++
    source.current?.getTracks().forEach(disposeTrack)
    source.current = undefined
    if (soundTest.current) soundTest.current.srcObject = null
    testing(false)
    preview(undefined)
    monitor(false)
    report('')
    wait(false)
  }
  useEffect(
    () => () => {
      version.current++
      source.current?.getTracks().forEach(disposeTrack)
      testing(false)
    },
    [],
  )
  async function check() {
    if (test) {
      stop()
      return
    }
    const request = ++version.current
    wait(true)
    report('')
    try {
      const stream: MediaStream =
        camera || music
          ? await capture_device(camera ? p.camera : p.music, camera)
          : await microphone(p, (text) => {
              if (request === version.current) report(text)
            })
      if (request !== version.current) {
        stream.getTracks().forEach(disposeTrack)
        return
      }
      if (!camera) testing(true)
      source.current = stream
      stream.getTracks().forEach((t) => {
        t.onended = () => {
          if (version.current === request) stop()
        }
      })
      preview(stream)
      void access.refresh()
    } catch {
      if (request === version.current)
        report(camera ? 'Нет доступа к камере' : 'Проверьте доступ к выбранному входу')
    } finally {
      if (request === version.current) wait(false)
    }
  }
  async function listen() {
    const audio = soundTest.current,
      request = version.current
    if (!audio || !test) return
    if (listening) {
      audio.srcObject = null
      monitor(false)
      return
    }
    try {
      if (audio.setSinkId) await audio.setSinkId(p.output)
      if (request !== version.current) return
      audio.srcObject = test
      audio.volume = p.volume
      await audio.play()
      if (request === version.current) monitor(true)
    } catch {
      if (request === version.current) {
        audio.srcObject = null
        report('Не удалось включить прослушивание')
      }
    }
  }
  function change(changes: Partial<Preferences>) {
    stop()
    set({ ...p, ...changes })
  }
  const checkLabel = camera ? 'Проверить камеру' : music ? 'Проверить DAW' : 'Проверить микрофон'
  const inputTest = (
    <div className="testBox">
      <div className="testRow">
        <button
          className="probe"
          type="button"
          disabled={pending || (music && !p.music)}
          onClick={check}
        >
          {test ? <Square /> : camera ? <Video /> : music ? <AudioLines /> : <Mic />}
          {pending ? 'Подключение…' : test ? 'Остановить проверку' : checkLabel}
        </button>
        {!camera && <Level stream={test} />}
      </div>
      {test && !camera && (
        <>
          <label className="check">
            <input type="checkbox" checked={listening} onChange={listen} />
            Слышать себя
          </label>
          <small>
            На время проверки ваш микрофон в канале выключен. Для прослушивания используйте наушники.
          </small>
        </>
      )}
    </div>
  )
  const hasAudio = inputs.length > 0
  const outputSupported = typeof HTMLMediaElement.prototype.setSinkId === 'function'
  return (
    <form
      className="preferences"
      onSubmit={(e) => {
        e.preventDefault()
        if (selectableServer && initialServer !== server) {
          try {
            use_endpoint(server)
          } catch (reason) {
            stop()
            go('server')
            report(typeof reason === 'string' ? reason : 'Не удалось сохранить адрес в этой вкладке')
            return
          }
        }
        stop()
        theme(night)
        save(p)
        if (p.effects && !sounds.muted) sounds.play('saved', p.effectVolume)
      }}
    >
      <audio ref={soundTest} hidden />
      <nav aria-label="Настройки приложения">
        <h2>Настройки</h2>
        {pages
          .filter(([key]) => key !== 'server' || selectableServer)
          .map(([key, title, Icon]) => (
            <button
              type="button"
              key={key}
              aria-current={page === key ? 'page' : undefined}
              onClick={() => {
                if (page !== key) {
                  stop()
                  go(key)
                }
              }}
            >
              <Icon />
              {title}
            </button>
          ))}
      </nav>
      <section className="prefPage">
        <div className="prefTop">
          <h2>{selected[1]}</h2>
          <button type="button" className="icon" aria-label="Закрыть" onClick={close}>
            <X />
          </button>
        </div>
        <div key={page} className="prefBody">
          {page === 'server' && (
            <>
              <label>
                Сервер ZParty
                <input
                  value={server}
                  maxLength={512}
                  placeholder="По умолчанию · PeerJS"
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(e) => {
                    setServer(e.target.value)
                    report('')
                  }}
                />
              </label>
              <small>
                Для входа в комнату ZParty Native укажите тот же адрес wss://, что и в приложении.
                Выбирайте доверенный сервер — через него проходит чат.
              </small>
              <small>Адрес действует в этой вкладке со следующего входа в комнату.</small>
              {server && (
                <button
                  type="button"
                  className="cancel"
                  onClick={() => {
                    setServer('')
                    report('')
                  }}
                >
                  Вернуть PeerJS
                </button>
              )}
            </>
          )}
          {page === 'voice' && (
            <>
              <div className="deviceGrid">
                <Choice
                  label="Микрофон"
                  options={[systemDevice, ...inputs]}
                  value={p.mic}
                  placeholder="Вход недоступен"
                  change={(mic) => change({ mic })}
                />
                <Choice
                  label="Динамики или наушники"
                  options={[systemDevice, ...(outputSupported ? outputs : [])]}
                  value={outputSupported ? p.output : ''}
                  placeholder="Выход недоступен"
                  change={(output) => change({ output })}
                />
              </div>
              {inputTest}
              <Slider
                label="Громкость звука"
                value={p.volume}
                change={(volume) => {
                  if (soundTest.current) soundTest.current.volume = volume
                  set({ ...p, volume })
                }}
              />
              <VoiceSettings
                p={p}
                set={(next) => {
                  if (
                    test &&
                    p.neural &&
                    p.noise &&
                    next.neural &&
                    next.noise &&
                    p.strength !== next.strength &&
                    setStrength(test.getAudioTracks()[0], next.strength)
                  ) {
                    set(next)
                    return
                  }
                  if (
                    test &&
                    next.studio !== p.studio &&
                    setStudio(test.getAudioTracks()[0], next.studio, next.agc)
                  ) {
                    set(next)
                    return
                  }
                  stop()
                  set(next)
                }}
              />
            </>
          )}
          {camera && (
            <>
              <Choice
                label="Устройство"
                options={[systemDevice, ...cameras]}
                value={p.camera}
                change={(camera) => change({ camera })}
              />
              <CameraTest stream={test} />
              {inputTest}
            </>
          )}
          {page === 'screen' && (
            <>
              <VideoQuality p={p} set={set} />
              <label className="check">
                <input
                  type="checkbox"
                  checked={p.system}
                  onChange={(e) => set({ ...p, system: e.target.checked })}
                />
                Передавать звук
              </label>
              <small>
                Эти настройки применятся при следующем показе. Во время эфира качество можно изменить
                рядом с кнопкой трансляции.
              </small>
            </>
          )}
          {music && (
            <>
              {hasAudio ? (
                <Choice
                  label="Стереовход"
                  options={[{ value: '', label: 'Выберите аудиовход' }, ...inputs]}
                  value={p.music}
                  change={(music) => change({ music })}
                />
              ) : (
                <DeviceAccess state={access} />
              )}
              <small>
                Для репетиции выберите вход инструмента или Loopback с выходом DAW. Выбор применится при
                следующем запуске.
              </small>
              {hasAudio && inputTest}
              <div className="cleanAudio">
                <AudioLines />
                Стерео без шумоподавления и автогромкости
              </div>
            </>
          )}
          {page === 'sounds' && (
            <>
              <label className="check">
                <input
                  type="checkbox"
                  checked={p.effects}
                  onChange={(e) => set({ ...p, effects: e.target.checked })}
                />
                Звуки интерфейса
              </label>
              {p.effects && (
                <>
                  <Slider
                    label="Громкость эффектов"
                    value={p.effectVolume}
                    change={(effectVolume) => set({ ...p, effectVolume })}
                  />
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={p.notifications}
                      onChange={(e) => set({ ...p, notifications: e.target.checked })}
                    />
                    Новые сообщения в скрытом чате
                  </label>
                  <h3>Прослушать</h3>
                  <div className="audition">
                    {(
                      [
                        ['join', 'Вход'],
                        ['leave', 'Выход'],
                        ['micOn', 'Микрофон включён'],
                        ['micOff', 'Микрофон выключен'],
                        ['live', 'Начало эфира'],
                        ['message', 'Сообщение'],
                      ] as [Cue, string][]
                    ).map(([cue, title]) => (
                      <button type="button" key={cue} onClick={() => sounds.play(cue, p.effectVolume)}>
                        <Play />
                        {title}
                      </button>
                    ))}
                  </div>
                  <small>
                    Автоматические звуки приостанавливаются при передаче системного звука и музыки.
                  </small>
                </>
              )}
            </>
          )}
          {page === 'appearance' && (
            <div className="themes">
              {[false, true].map((n) => (
                <button
                  type="button"
                  key={String(n)}
                  aria-pressed={night === n}
                  onClick={() => choose(n)}
                >
                  <span className={n ? 'darkSample' : 'lightSample'}>
                    <i />
                    <i />
                    <i />
                  </span>
                  <span>
                    {n ? <Moon /> : <Sun />}
                    {n ? 'Тёмная' : 'Светлая'}
                    {night === n && <Check />}
                  </span>
                </button>
              ))}
            </div>
          )}
          {error && (
            <small role="alert" className="warn">
              {error}
            </small>
          )}
        </div>
        <div className="prefActions">
          <button type="button" className="cancel" onClick={close}>
            Отмена
          </button>
          <button className="primary">Сохранить</button>
        </div>
      </section>
    </form>
  )
}
