import { useEffect, useState } from 'react'
import { AudioLines, Monitor, Square, Users, Volume2, VolumeX, X } from 'lucide-react'
import type { Broadcast, Member } from './rtc'
import { surfaceName } from './stream'
import { audioSettings } from './media'

export type Feed = { m: Member; slot: Broadcast; token: string }
export function liveFeeds(members: Member[]): Feed[] {
  return members.flatMap((m) =>
    (['screen', 'music'] as const).flatMap((slot) => {
      const token = m.streams[slot]
      return token ? [{ m, slot, token }] : []
    }),
  )
}
export const feedKey = ({ m, slot, token }: Feed) => m.id + ':' + slot + ':' + token

export function Broadcasts({
  feeds,
  self,
  watching,
  audience,
  toggle,
  volume,
  adjust,
}: {
  feeds: Feed[]
  self: string
  watching: string[]
  audience: Record<Broadcast, number>
  toggle: (f: Feed) => void
  volume: Record<string, number>
  adjust: (key: string, value: number) => void
}) {
  if (!feeds.length) return null
  return (
    <div className="broadcasts">
      {feeds.map((f) => {
        const { m, slot } = f,
          key = feedKey(f),
          own = m.id === self,
          music = slot === 'music',
          active = watching.includes(key)
        const compact = feeds.length > 1
        const title = music ? 'Музыка' : surfaceName(m.surface)
        const label = own
          ? 'Завершить'
          : active
            ? music
              ? 'Не слушать'
              : 'Не смотреть'
            : music
              ? 'Слушать'
              : 'Смотреть'
        const stop = compact && (own || active)
        return (
          <div className="feed" data-active={active || own} key={key}>
            {music ? <AudioLines /> : <Monitor />}
            <div className="feedTitle">
              <b>{own ? 'Вы' : m.name}</b>
              <span title={title}>{compact && !music && m.surface === 'window' ? 'Окно' : title}</span>
            </div>
            {!music && !m.active.includes('system') && (
              <span className="silent" title="Показ без звука">
                <VolumeX />
                Без звука
              </span>
            )}

            {own ? (
              <span title={music ? 'Слушатели' : 'Зрители'}>
                <Users />
                {audience[slot]}
              </span>
            ) : (
              active &&
              (music || m.active.includes('system')) && (
                <label className="feedVolume" title="Громкость эфира">
                  <Volume2 />
                  <input
                    aria-label={'Громкость эфира ' + m.name}
                    type="range"
                    min="0"
                    max="1"
                    step=".01"
                    value={volume[key] ?? 1}
                    onChange={(e) => adjust(key, +e.target.value)}
                  />
                </label>
              )
            )}
            <button
              onClick={() => toggle(f)}
              title={label}
              aria-label={label}
              className={stop ? 'feedStop' : own || active ? '' : 'primary'}
            >
              {stop ? own ? <Square size={13} fill="currentColor" /> : <X size={15} /> : label}
            </button>
          </div>
        )
      })}
    </div>
  )
}

export function MusicPicker({ input, start }: { input: string; start: (id: string) => void }) {
  const [devices, setDevices] = useState<MediaDeviceInfo[]>([])
  const [choice, select] = useState(input)
  const [error, setError] = useState('')
  const [request, setRequest] = useState(false)
  useEffect(() => {
    async function scan() {
      try {
        const list = (await navigator.mediaDevices.enumerateDevices()).filter(
          (d) => d.kind === 'audioinput' && d.deviceId && d.deviceId !== 'default',
        )
        setDevices(list)
        const loop = list.find((d) =>
          /loopback|blackhole|cable|soundflower|virtual|vb-audio/i.test(d.label),
        )
        select((prev) => list.find((d) => d.deviceId === prev)?.deviceId || loop?.deviceId || '')
      } catch {
        setError('Не удалось получить список устройств')
      }
    }
    void scan()
    navigator.mediaDevices.addEventListener('devicechange', scan)
    return () => navigator.mediaDevices.removeEventListener('devicechange', scan)
  }, [request])
  async function allow() {
    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: audioSettings('', true, false),
      })
      stream.getTracks().forEach((t) => t.stop())
      setRequest(!request)
      setError('')
    } catch {
      setError('Разрешите доступ к аудиовходам в настройках системы')
    }
  }
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        start(choice)
      }}
    >
      {devices.length ? (
        <label>
          Инструмент или выход DAW
          <select value={choice} onChange={(e) => select(e.target.value)}>
            <option value="">Выберите аудиовход</option>
            {devices.map((d, i) => (
              <option key={d.deviceId} value={d.deviceId}>
                {d.label || 'Вход ' + (i + 1)}
              </option>
            ))}
          </select>
        </label>
      ) : (
        <button type="button" onClick={allow}>
          Показать аудиовходы
        </button>
      )}
      {error && <small className="warn">{error}</small>}
      <small>
        Для секвенсора направьте мастер на Loopback аудиоинтерфейса или виртуальный кабель и выберите его
        здесь. Можно подключить инструмент напрямую через звуковую карту.
      </small>
      <div className="musicNote">
        <AudioLines />
        Стерео · без обработки микрофона
      </div>
      <small>
        Участники смогут слушать вас и включать свои инструменты в этой же комнате. Используйте наушники.
      </small>
      <button className="primary" disabled={!choice}>
        Начать эфир
      </button>
    </form>
  )
}
