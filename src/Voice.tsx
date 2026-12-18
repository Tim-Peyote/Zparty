import { Radio } from 'lucide-react'
import { Choice } from './Choice'
import { useEffect } from 'react'
import { register, unregister } from '@tauri-apps/plugin-global-shortcut'
import { native } from './native'
import type { Capture, Preferences } from './media'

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
            <Radio />
            Студийный голос
          </span>
        </label>
        <small>Эквалайзер, компрессор, смягчение свистящих и ограничение пиков.</small>
      </div>
      <fieldset>
        <legend>Шумоподавление</legend>
        <div className="segmented noiseMode" role="group" aria-label="Шумоподавление">
          <button type="button" aria-pressed={!p.noise} onClick={() => set({ ...p, noise: false })}>
            Выкл.
          </button>
          <button
            type="button"
            aria-pressed={p.noise && !p.neural}
            onClick={() => set({ ...p, noise: true, neural: false })}
          >
            Стандартное
          </button>
          <button
            type="button"
            aria-pressed={p.noise && p.neural}
            onClick={() => set({ ...p, noise: true, neural: true })}
          >
            Нейросеть
          </button>
        </div>
      </fieldset>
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
