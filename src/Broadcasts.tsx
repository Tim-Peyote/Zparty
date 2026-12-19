import { AudioStats } from './AudioStats'
import { Choice, audioOptions, DeviceAccess, useDevices } from './Choice'
import { useEffect, useRef, useState } from 'react'
import { AudioLines, MonitorSpeaker, Monitor, Square, Users, Volume2, VolumeX, X } from 'lucide-react'
import type { Broadcast, Member, Tracks } from './rtc'
import { displayAudio, surfaceName } from './stream'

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
  remote,
  latency,
  self,
  watching,
  audience,
  toggle,
  volume,
  adjust,
}: {
  feeds: Feed[]
  remote: Record<string, Tracks>
  latency: Record<string, number>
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
        const audio = remote[m.id]?.[music ? 'music' : 'system']
        const compact = feeds.length > 1
        const title = music ? (m.computer ? 'Звук компьютера' : 'Репетиция') : surfaceName(m.surface)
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
          <div
            className="feed"
            data-slot={slot}
            aria-label={m.name + ' · ' + title}
            data-active={active || own}
            key={key}
          >
            {music ? <AudioLines /> : <Monitor />}
            <div className="feedTitle">
              <div className="liveTitle">
                <b>{own ? 'Вы' : m.name}</b>
                <i className="liveBadge">Эфир</i>
              </div>
              <span title={title}>{compact && !music && m.surface === 'window' ? 'Окно' : title}</span>
            </div>
            {!music && !m.active.includes('system') && (
              <span className="silent" title="Показ без звука">
                <VolumeX />
                Без звука
              </span>
            )}

            {active && audio && (music || m.active.includes('system')) && (
              <AudioStats name={m.name + ' · ' + title} track={audio} rtt={latency[m.id]} />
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
                    title={title}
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
              data-tip={label + ' · ' + title}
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

export function PartyPicker({
  input,
  start,
  sharingSound,
}: {
  input: string
  start: (id: string, stream?: MediaStream) => void
  sharingSound: boolean
}) {
  const access = useDevices()
  const devices = audioOptions(access.devices)
  const [choice, select] = useState(input)
  const [computer, mode] = useState(true)
  const [error, report] = useState('')
  const [pending, wait] = useState(false)
  const active = useRef(true)
  const current = devices.find((d) => d.value === choice)?.value || ''
  const supported = !!navigator.mediaDevices?.getDisplayMedia
  useEffect(() => {
    active.current = true
    return () => {
      active.current = false
    }
  }, [])
  useEffect(() => {
    const loop = devices.find((d) =>
      /loopback|blackhole|cable|soundflower|virtual|vb-audio/i.test(d.label),
    )
    if (!current && loop) select(loop.value)
  }, [access.devices])
  async function pick() {
    wait(true)
    report('')
    try {
      const stream = await navigator.mediaDevices.getDisplayMedia({
        video: { frameRate: { ideal: 1, max: 5 } },
        audio: displayAudio(),
        systemAudio: 'include',
        windowAudio: 'window',
        selfBrowserSurface: 'exclude',
      } as DisplayMediaStreamOptions)
      // Display capture requires video. Discard it before handing off anything to the room.
      const audio = stream.getAudioTracks().find((t) => t.readyState === 'live')
      stream.getTracks().forEach((t) => {
        if (!active.current || t !== audio) t.stop()
      })
      if (!active.current) return
      if (!audio) {
        report(
          'Источник не передал звук. Включите звук при выборе вкладки или используйте Loopback в разделе «Репетиция».',
        )
        return
      }
      start('', new MediaStream([audio]))
    } catch (e) {
      if (active.current && !(e instanceof DOMException && e.name === 'NotAllowedError'))
        report(
          'Захват звука недоступен. Попробуйте вкладку в Chrome или выберите Loopback в разделе «Репетиция».',
        )
    } finally {
      if (active.current) wait(false)
    }
  }
  return (
    <form
      className="partyPicker"
      onSubmit={(e) => {
        e.preventDefault()
        if (pending) return
        if (computer) void pick()
        else if (current) start(current)
      }}
    >
      <div className="segmented soundTabs" role="group" aria-label="Источник пати">
        <button
          type="button"
          disabled={pending}
          aria-pressed={computer}
          onClick={() => {
            mode(true)
            report('')
          }}
        >
          <MonitorSpeaker />
          Звук компьютера
        </button>
        <button
          type="button"
          disabled={pending}
          aria-pressed={!computer}
          onClick={() => {
            mode(false)
            report('')
          }}
        >
          <AudioLines />
          Репетиция
        </button>
      </div>
      {computer ? (
        <>
          <small>
            {supported
              ? 'Выберите вкладку, окно или экран и включите передачу звука. Изображение останется у вас.'
              : 'Для звука компьютера выберите Loopback в разделе «Репетиция» или откройте ZParty в Chrome или Edge.'}
          </small>
          {sharingSound && (
            <small className="warn">
              У показа уже есть звук. Выберите другой источник, чтобы слушатели не слышали его дважды.
            </small>
          )}
        </>
      ) : (
        <>
          {devices.length ? (
            <Choice
              label="Инструмент или выход DAW"
              options={devices}
              placeholder="Выберите аудиовход"
              value={current}
              change={select}
            />
          ) : (
            <DeviceAccess state={access} />
          )}
          <small>
            Подключите инструмент к звуковой карте или направьте выход DAW на Loopback. Для репетиции
            используйте наушники.
          </small>
          <div className="cleanAudio">
            <AudioLines />
            Без шумоподавления и автогромкости
          </div>
        </>
      )}
      {error && (
        <small className="warn" role="alert">
          {error}
        </small>
      )}
      <small>Звук услышат только те, кто нажмёт «Слушать».</small>
      <button className="primary" disabled={pending || (computer ? !supported : !current)}>
        {computer ? (pending ? 'Выбор источника…' : 'Выбрать источник') : 'Начать эфир'}
      </button>
    </form>
  )
}
