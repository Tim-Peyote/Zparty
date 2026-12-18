import { useEffect } from 'react'
import { register, unregister } from '@tauri-apps/plugin-global-shortcut'
import { native } from './native'
import type { Capture, Preferences } from './media'

const keys = ['Control+Shift+Space', 'Control+Shift+V', 'Alt+Shift+Space', 'F8', 'F9']
export function VoiceSettings({ p, set }: { p: Preferences; set: (p: Preferences) => void }) {
  return (
    <>
      <div className="settingRange">
        Громкость звука <output>{Math.round(p.volume * 100)}%</output>
        <input
          type="range"
          aria-label="Громкость звука"
          min="0"
          max="1"
          step="0.01"
          value={p.volume}
          onChange={(e) => set({ ...p, volume: +e.target.value })}
        />
      </div>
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
          <label>
            Удерживать для разговора
            <select value={p.hotkey} onChange={(e) => set({ ...p, hotkey: e.target.value })}>
              {keys.map((k) => (
                <option key={k}>{k}</option>
              ))}
            </select>
          </label>
          <small>
            {native
              ? 'Горячая клавиша действует и во время игры.'
              : 'Горячая клавиша действует в активной вкладке.'}
          </small>
        </>
      )}
      {(
        [
          ['noise', 'Шумоподавление'],
          ['echo', 'Подавление эха'],
          ['agc', 'Автоматическая регулировка усиления'],
        ] as const
      ).map(([key, title]) => (
        <label key={key} className="check">
          <input
            type="checkbox"
            checked={p[key]}
            onChange={(e) => set({ ...p, [key]: e.target.checked })}
          />
          {title}
        </label>
      ))}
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
