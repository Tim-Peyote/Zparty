import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { Check, ChevronDown, ChevronUp } from 'lucide-react'
import { sounds } from './feedback'

export type Option = { value: string; label: string }
export function audioOptions(devices: MediaDeviceInfo[], kind: MediaDeviceKind = 'audioinput') {
  return devices
    .filter((d) => d.kind === kind && d.deviceId && !['default', 'communications'].includes(d.deviceId))
    .map((d, i) => ({ value: d.deviceId, label: d.label || 'Устройство ' + (i + 1) }))
}
export const systemDevice = { value: '', label: 'По умолчанию' }
export function useDevices() {
  const [devices, set] = useState<MediaDeviceInfo[]>([])
  const [error, report] = useState('')
  const [waiting, wait] = useState(false)
  const [checked, mark] = useState(false)
  const active = useRef(true)
  async function refresh() {
    try {
      const list = await navigator.mediaDevices.enumerateDevices()
      if (active.current) set(list)
    } catch {
      report('Список устройств недоступен')
    }
  }
  useEffect(() => {
    active.current = true
    void refresh()
    navigator.mediaDevices?.addEventListener('devicechange', refresh)
    return () => {
      active.current = false
      navigator.mediaDevices?.removeEventListener('devicechange', refresh)
    }
  }, [])
  async function request() {
    wait(true)
    report('')
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true })
      try {
        await refresh()
      } finally {
        stream.getTracks().forEach((t) => t.stop())
      }
    } catch {
      report('Нет доступа к аудиовходам. Проверьте разрешение на микрофон.')
    } finally {
      wait(false)
      mark(true)
    }
  }
  return { devices, refresh, error, waiting, checked, request }
}
export function DeviceAccess({ state }: { state: ReturnType<typeof useDevices> }) {
  return (
    <div className="deviceAccess">
      <button type="button" disabled={state.waiting} onClick={state.request}>
        {state.waiting
          ? 'Проверяем устройства…'
          : state.checked
            ? 'Проверить снова'
            : 'Показать аудиовходы'}
      </button>
      {state.error ? (
        <small className="warn" role="alert">
          {state.error}
        </small>
      ) : (
        state.checked && !state.waiting && <small>Доступных входов нет</small>
      )}
    </div>
  )
}
export function Choice({
  label,
  options,
  value,
  change,
  compact = false,
  placeholder = 'Выберите устройство',
}: {
  label: string
  options: Option[]
  value: string
  change: (value: string) => void
  compact?: boolean
  placeholder?: string
}) {
  const id = useId(),
    root = useRef<HTMLDivElement>(null),
    button = useRef<HTMLButtonElement>(null)
  const [open, show] = useState(false)
  const selected = options.findIndex((o) => o.value === value)
  const [cursor, move] = useState(0)
  const [place, position] = useState({ above: false, height: 220, left: 0 })
  const disabled = !options.length || (options.length === 1 && selected === 0 && !compact)
  function close() {
    show(false)
    button.current?.focus({ preventScroll: true })
  }
  function pick(i: number) {
    const option = options[i]
    if (!option) return
    change(option.value)
    if (i !== selected) sounds.play('switch')
    close()
  }
  function expand() {
    if (disabled) return
    const node = button.current!,
      r = node.getBoundingClientRect()
    const area = node.closest('.prefBody,dialog')?.getBoundingClientRect()
    const below = (area?.bottom ?? window.innerHeight) - r.bottom - 14
    const above = root.current!.getBoundingClientRect().top - (area?.top ?? 0) - 14
    const needed = Math.min(236, options.length * 42 + (compact ? 46 : 12))
    const up = (!!node.closest('.micMenu') && above >= needed) || (below < needed && above > below)
    position({
      above: up,
      left: Math.max(8, Math.min(window.innerWidth - 226, r.right - 160)) - r.left,
      height: Math.max(58, Math.min(236, up ? above : below)),
    })
    move(Math.max(0, selected))
    show(true)
  }
  useEffect(() => {
    if (!open) return
    const away = (e: Event) => {
      if (!root.current?.contains(e.target as Node)) show(false)
    }
    const resize = () => show(false)
    document.addEventListener('pointerdown', away, true)
    window.addEventListener('resize', resize)
    return () => {
      document.removeEventListener('pointerdown', away, true)
      window.removeEventListener('resize', resize)
    }
  }, [open])
  useLayoutEffect(() => {
    if (open) document.getElementById(id + '-' + cursor)?.scrollIntoView({ block: 'nearest' })
  }, [open, cursor])
  return (
    <div ref={root} className={'choice' + (compact ? ' compact' : '')} data-open={open}>
      {!compact && <span>{label}</span>}
      <button
        type="button"
        role="combobox"
        ref={button}
        aria-label={label}
        aria-controls={open ? id : undefined}
        aria-expanded={open}
        aria-activedescendant={open ? id + '-' + cursor : undefined}
        disabled={disabled}
        data-tip={compact ? label : undefined}
        title={compact ? undefined : options[selected]?.label}
        className="choiceButton"
        onBlur={() => show(false)}
        onClick={(e) => {
          e.currentTarget.focus({ preventScroll: true })
          if (open) close()
          else expand()
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape' && open) {
            e.stopPropagation()
            e.preventDefault()
            close()
            return
          }
          if (e.key === 'Tab') {
            show(false)
            return
          }
          if (!['ArrowDown', 'ArrowUp', 'Home', 'End', ' ', 'Enter'].includes(e.key)) return
          e.preventDefault()
          if (!open) {
            expand()
            return
          }
          if (e.key === 'Enter' || e.key === ' ') {
            pick(cursor)
            return
          }
          move(
            e.key === 'Home'
              ? 0
              : e.key === 'End'
                ? options.length - 1
                : (cursor + (e.key === 'ArrowDown' ? 1 : -1) + options.length) % options.length,
          )
        }}
      >
        {!compact && <span>{options[selected]?.label || placeholder}</span>}
        {!disabled && (compact ? <ChevronUp /> : <ChevronDown />)}
      </button>
      {open && (
        <div
          className={'choiceMenu' + (place.above ? ' above' : '')}
          style={{ maxHeight: place.height, ...(compact ? { left: place.left, right: 'auto' } : {}) }}
          role="listbox"
          aria-label={label}
          id={id}
          onMouseDown={(e) => e.preventDefault()}
        >
          {compact && <strong>{label}</strong>}
          {options.map((o, i) => (
            <div
              key={o.value}
              id={id + '-' + i}
              role="option"
              aria-selected={i === selected}
              data-point={i === cursor}
              onPointerMove={() => move(i)}
              onClick={() => pick(i)}
            >
              <span>{o.label}</span>
              {i === selected && <Check />}
            </div>
          ))}
        </div>
      )}
    </div>
  )
}
