import { createPortal } from 'react-dom'
import { sounds } from './feedback'
import { MicVocal, ChevronUp } from 'lucide-react'
import { Choice, audioOptions, systemDevice } from './Choice'
import { useEffect, useRef, useState, useLayoutEffect } from 'react'
import { register, unregister } from '@tauri-apps/plugin-global-shortcut'
import { native } from './native'
import { hasVoiceProcessor } from './microphone'
import type { Capture, Preferences } from './media'

const modes = [
  { value: 'off', label: 'Выкл.' },
  { value: 'standard', label: 'Стандартное' },
  { value: '1', label: 'Мягкое' },
  { value: '2', label: 'Среднее' },
  { value: '3', label: 'Сильное' },
]
function NoiseChoice({ p, set }: { p: Preferences; set: (p: Preferences) => void }) {
  const mode = !p.noise ? 'off' : !p.neural ? 'standard' : String(p.strength)
  return (
    <Choice
      label="Шумоподавление"
      options={modes}
      value={mode}
      change={(value) => {
        if (value === mode) return
        const strength = value === '1' ? 1 : value === '2' ? 2 : value === '3' ? 3 : p.strength
        set({ ...p, noise: value !== 'off', neural: value !== 'standard', strength })
      }}
    />
  )
}

export function MicMenu({
  p,
  set,
  mic,
  devices,
}: {
  p: Preferences
  set: (p: Preferences) => void
  mic?: MediaStreamTrack
  devices: MediaDeviceInfo[]
}) {
  const button = useRef<HTMLButtonElement>(null)
  const panel = useRef<HTMLDivElement>(null)
  const [open, show] = useState(false)
  const state = !p.studio
    ? ''
    : !mic
      ? 'Включится вместе с микрофоном'
      : !hasVoiceProcessor(mic)
        ? 'Обработка недоступна'
        : !mic.enabled
          ? 'Микрофон заглушён'
          : ''
  useLayoutEffect(() => {
    if (!open) return
    const box = panel.current!,
      anchor = button.current!
    const position = () => {
      const rect = anchor.getBoundingClientRect()
      const left = Math.max(8, Math.min(innerWidth - box.offsetWidth - 8, rect.left - 120))
      const top =
        rect.top >= box.offsetHeight + 16
          ? rect.top - 8 - box.offsetHeight
          : Math.min(innerHeight - box.offsetHeight - 8, rect.bottom + 8)
      box.style.left = left + 'px'
      box.style.top = Math.max(8, top) + 'px'
    }
    position()
    const size = new ResizeObserver(position)
    size.observe(box)
    const close = () => show(false)
    const outside = (e: Event) => {
      if (!box.contains(e.target as Node) && !anchor.contains(e.target as Node)) close()
    }
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) {
        close()
        anchor.focus({ preventScroll: true })
      }
    }
    document.addEventListener('pointerdown', outside, true)
    document.addEventListener('focusin', outside)
    document.addEventListener('keydown', key)
    window.addEventListener('resize', close)
    box.focus({ preventScroll: true })
    return () => {
      size.disconnect()
      document.removeEventListener('pointerdown', outside, true)
      document.removeEventListener('focusin', outside)
      document.removeEventListener('keydown', key)
      window.removeEventListener('resize', close)
    }
  }, [open])
  return (
    <>
      <button
        ref={button}
        className="micMenuButton"
        type="button"
        aria-label="Настройки микрофона"
        data-tip="Микрофон, шумоподавление и студийный голос"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? 'mic-menu' : undefined}
        onClick={() => show(!open)}
      >
        <ChevronUp />
      </button>
      {open &&
        createPortal(
          <div
            id="mic-menu"
            tabIndex={-1}
            ref={panel}
            className="micMenu"
            role="dialog"
            aria-label="Настройки микрофона"
          >
            <Choice
              label="Устройство ввода"
              value={p.mic}
              placeholder="Вход недоступен"
              options={[systemDevice, ...audioOptions(devices)]}
              change={(mic) => set({ ...p, mic })}
            />
            <NoiseChoice p={p} set={set} />
            <button
              type="button"
              className="studioQuick"
              aria-pressed={p.studio}
              aria-label="Студийный голос"
              data-tip="Выравнивает громкость микрофона и смягчает резкие звуки"
              onClick={() => {
                set({ ...p, studio: !p.studio })
                sounds.play('switch')
              }}
            >
              Студийный голос
              <span className="studioTrack" aria-hidden="true" />
            </button>
            {state && <small role="status">{state}</small>}
          </div>,
          button.current!.closest('.workspace')!,
        )}
    </>
  )
}

const keys = ['Control+Shift+Space', 'Control+Shift+V', 'Alt+Shift+Space', 'F8', 'F9']
export function VoiceSettings({ p, set }: { p: Preferences; set: (p: Preferences) => void }) {
  return (
    <>
      <h3>Режим ввода</h3>
      <div className="choices voiceModes" role="group" aria-label="Режим ввода">
        <button type="button" aria-pressed={!p.ptt} onClick={() => set({ ...p, ptt: false })}>
          Активация голосом
        </button>
        <button type="button" aria-pressed={p.ptt} onClick={() => set({ ...p, ptt: true })}>
          Рация
        </button>
      </div>
      {p.ptt && (
        <>
          <Choice
            label="Удерживать для разговора"
            options={keys.map((value) => ({ value, label: value }))}
            value={p.hotkey}
            change={(hotkey) => set({ ...p, hotkey })}
          />
          <small>
            {native
              ? 'Горячая клавиша действует и во время игры.'
              : 'Горячая клавиша действует в активной вкладке.'}
          </small>
        </>
      )}
      <div className="processing">
        <label className="check studioOption">
          <input
            type="checkbox"
            aria-label="Студийный голос"
            checked={p.studio}
            onChange={(e) => set({ ...p, studio: e.target.checked })}
          />
          <span>
            <MicVocal />
            Студийный голос
          </span>
        </label>
        <small>
          Выравнивает громкость микрофона и смягчает резкие звуки. Звук трансляций и репетиций остаётся
          без изменений.
        </small>
      </div>
      <NoiseChoice p={p} set={set} />
      <label className="check">
        <input
          type="checkbox"
          checked={p.echo}
          onChange={(e) => set({ ...p, echo: e.target.checked })}
        />
        Подавление эха
      </label>
      {!p.studio && (
        <label className="check">
          <input
            type="checkbox"
            checked={p.agc}
            onChange={(e) => set({ ...p, agc: e.target.checked })}
          />
          Автоматическая регулировка усиления
        </label>
      )}
    </>
  )
}

let registrations = Promise.resolve()
export function usePushToTalk(
  capture: Capture,
  mic: MediaStreamTrack | undefined,
  p: Preferences,
  info: (text: string) => void,
) {
  useEffect(() => {
    if (!mic) return
    if (!p.ptt) {
      capture.gate(true)
      return
    }
    let disposed = false
    const key = p.hotkey
    const press = (down: boolean) => {
      if (!disposed && capture.tracks.mic === mic) capture.gate(down)
    }
    if (native) {
      let bound = false
      registrations = registrations.then(async () => {
        if (disposed) return
        try {
          await register(key, (event) => press(event.state === 'Pressed'))
          bound = true
        } catch {
          if (!disposed) info('Не удалось назначить клавишу рации. Выберите другую в настройках.')
        }
      })
      return () => {
        press(false)
        disposed = true
        registrations = registrations.then(async () => {
          if (bound) await unregister(key).catch(() => {})
        })
      }
    }
    const parts = key.split('+')
    const code = parts.at(-1) === 'V' ? 'KeyV' : parts.at(-1)
    const down = (e: KeyboardEvent) => {
      if (
        e.repeat ||
        e.code !== code ||
        e.metaKey ||
        e.ctrlKey !== parts.includes('Control') ||
        e.shiftKey !== parts.includes('Shift') ||
        e.altKey !== parts.includes('Alt')
      )
        return
      e.preventDefault()
      press(true)
    }
    const up = (e: KeyboardEvent) => {
      if (e.code === code || parts.includes(e.key)) press(false)
    }
    const release = () => press(false)
    window.addEventListener('keydown', down)
    window.addEventListener('keyup', up)
    window.addEventListener('blur', release)
    return () => {
      release()
      disposed = true
      window.removeEventListener('keydown', down)
      window.removeEventListener('keyup', up)
      window.removeEventListener('blur', release)
    }
  }, [capture, mic, p.ptt, p.hotkey])
}
