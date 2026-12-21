import { capture_display } from './generated/zparty_client'
import { AudioStats } from './AudioStats'
import { Choice, audioOptions, DeviceAccess, useDevices } from './Choice'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import {
  AudioLines,
  MonitorSpeaker,
  Monitor,
  Square,
  Users,
  Volume2,
  VolumeX,
  X,
  Maximize,
  Minimize,
} from 'lucide-react'
import type { Broadcast, Member, Tracks } from './rtc'
import { surfaceName } from './stream'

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

export type MenuAnchor = { id: string; x: number; y: number; trigger: HTMLElement }

export function MemberMenu({
  anchor,
  member,
  close,
  remote,
  latency,
  self,
  watching,
  audience,
  toggle,
  volume,
  adjust,
  pin,
  pinned,
}: {
  anchor: MenuAnchor
  member: Member
  close: () => void
  remote: Record<string, Tracks>
  latency: Record<string, number>
  self: string
  watching: string[]
  audience: Record<Broadcast, number>
  toggle: (f: Feed) => void
  volume: Record<string, number>
  adjust: (key: string, value: number) => void
  pin: () => void
  pinned: boolean
}) {
  const panel = useRef<HTMLDivElement>(null)
  const own = self === member.id
  const feeds = liveFeeds([member])
  const dismiss = useRef(close)
  dismiss.current = close
  useLayoutEffect(() => {
    const menu = panel.current!
    const place = () => {
      menu.style.left = Math.max(8, Math.min(innerWidth - menu.offsetWidth - 8, anchor.x)) + 'px'
      menu.style.top = Math.max(8, Math.min(innerHeight - menu.offsetHeight - 8, anchor.y)) + 'px'
    }
    const outside = (e: Event) => {
      if (!(e.target instanceof Element) || menu.contains(e.target) || e.target.closest('dialog'))
        return
      dismiss.current()
    }
    const keys = (e: KeyboardEvent) => {
      if (document.querySelector('dialog[open]')) return
      if (e.key === 'Escape') {
        e.preventDefault()
        dismiss.current()
        anchor.trigger.focus({ preventScroll: true })
      } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        if (e.target instanceof HTMLInputElement) return
        const buttons = Array.from(menu.querySelectorAll('button'))
        if (!buttons.length) return
        e.preventDefault()
        const i = buttons.indexOf(document.activeElement as HTMLButtonElement)
        buttons[(i + (e.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length].focus()
      }
    }
    place()
    const observer = new ResizeObserver(place)
    observer.observe(menu)
    menu.querySelector('button')?.focus({ preventScroll: true })
    document.addEventListener('pointerdown', outside, true)
    document.addEventListener('focusin', outside)
    document.addEventListener('keydown', keys)
    window.addEventListener('resize', place)
    return () => {
      observer.disconnect()
      document.removeEventListener('pointerdown', outside, true)
      document.removeEventListener('focusin', outside)
      document.removeEventListener('keydown', keys)
      window.removeEventListener('resize', place)
    }
  }, [anchor])
  function slider(id: string, label: string) {
    return (
      <label className="streamGain" title={label}>
        <Volume2 />
        <input
          aria-label={label}
          type="range"
          min="0"
          max="1"
          step=".01"
          value={volume[id] ?? 1}
          onChange={(e) => adjust(id, +e.target.value)}
        />
        <output>{Math.round((volume[id] ?? 1) * 100)}%</output>
      </label>
    )
  }
  return (
    <div
      ref={panel}
      className="memberMenu"
      role="dialog"
      aria-label={'Действия · ' + member.name}
      onContextMenu={(e) => e.preventDefault()}
    >
      <strong>{member.name}</strong>
      {feeds.map((f) => {
        const key = feedKey(f),
          music = f.slot === 'music',
          active = watching.includes(key)
        const title = music
          ? member.computer
            ? 'Звук компьютера'
            : 'Репетиция'
          : surfaceName(member.surface)
        const audio = remote[member.id]?.[music ? 'music' : 'system']
        const hasAudio = music || member.active.includes('system')
        const label = own
          ? music
            ? 'Завершить пати'
            : 'Остановить показ'
          : music
            ? active
              ? 'Не слушать'
              : 'Слушать'
            : active
              ? 'Не смотреть'
              : 'Смотреть'
        return (
          <section className="streamAction" data-slot={f.slot} key={key}>
            <button
              aria-label={label}
              className={own ? 'endShare' : ''}
              onClick={() => {
                close()
                toggle(f)
              }}
            >
              {own ? <Square /> : active ? <X /> : music ? <AudioLines /> : <Monitor />}
              <span>
                {label}
                <small>{title}</small>
              </span>
              {!hasAudio && (
                <span title="Показ без звука">
                  <VolumeX />
                </span>
              )}
              {own && (
                <span title={music ? 'Слушатели' : 'Зрители'}>
                  <Users />
                  {audience[f.slot]}
                </span>
              )}
            </button>
            {active && hasAudio && (
              <div className="streamTools">
                {slider(key, 'Громкость эфира ' + member.name + ' · ' + title)}
                {audio && (
                  <AudioStats
                    name={member.name + ' · ' + title}
                    track={audio}
                    rtt={latency[member.id]}
                  />
                )}
              </div>
            )}
          </section>
        )
      })}
      {!own && (
        <div className="voiceGain">
          <small>Голос</small>
          {slider(member.id, 'Громкость голоса ' + member.name)}
        </div>
      )}
      <button
        onClick={() => {
          close()
          pin()
        }}
      >
        {pinned ? <Minimize /> : <Maximize />}
        {pinned ? 'Вернуть сетку' : 'В фокус'}
      </button>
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
      const stream: MediaStream = await capture_display('audio', 0, 1, true)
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
              У показа уже есть звук. Выберите другой источник, чтобы слушатели не слышали его
              дважды.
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
            Подключите инструмент к звуковой карте или направьте выход DAW на Loopback. Для
            репетиции используйте наушники.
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
