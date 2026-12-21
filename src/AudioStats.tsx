import { useEffect, useRef, useState } from 'react'
import { Activity, X } from 'lucide-react'
import { createPortal } from 'react-dom'
import { AudioProbe } from './generated/zparty_client'

type Reading = { buffer?: number; jitter?: number; loss?: number; codec?: string }
const ms = (n?: number) => (n === undefined ? '—' : n + ' мс')
export function AudioStats({
  track,
  rtt,
  name,
}: {
  track: MediaStreamTrack
  rtt?: number
  name: string
}) {
  const [open, show] = useState(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const [reading, update] = useState<Reading>({})
  useEffect(() => {
    if (!open) return
    dialog.current?.showModal()
    const probe = new AudioProbe()
    let cancelled = false
    let timer: number
    async function sample() {
      try {
        const reading = await probe.read(track)
        if (!cancelled) update(reading)
      } catch {
        if (!cancelled) update({})
      }
      if (!cancelled) timer = window.setTimeout(sample, 1000)
    }
    void sample()
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [open, track])
  return (
    <>
      <button
        className="signalStats"
        aria-label={'Качество звука · ' + name}
        data-tip="Качество звука и задержка"
        onClick={() => {
          update({})
          show(true)
        }}
      >
        <Activity />
      </button>
      {open &&
        createPortal(
          <dialog
            ref={dialog}
            aria-label="Качество звука"
            onCancel={() => show(false)}
            onClick={(e) => {
              if (e.target === dialog.current) show(false)
            }}
          >
            <div className="dialogBody networkStats">
              <div className="row">
                <h2>Качество звука</h2>
                <button className="icon" aria-label="Закрыть" onClick={() => show(false)}>
                  <X />
                </button>
              </div>
              <small>
                {name}
                {reading.codec ? ' · ' + reading.codec : ''}
              </small>
              <dl>
                <dt>До участника и обратно (RTT)</dt>
                <dd>{ms(rtt)}</dd>
                <dt>Буфер воспроизведения</dt>
                <dd>{ms(reading.buffer)}</dd>
                <dt>Колебание задержки</dt>
                <dd>{ms(reading.jitter)}</dd>
                <dt>Потеря пакетов</dt>
                <dd>{reading.loss === undefined ? '—' : reading.loss + '%'}</dd>
              </dl>
              <small>
                Буфер сглаживает перебои сети. Задержка аудиокарты и наушников в эти замеры не входит.
              </small>
            </div>
          </dialog>,
          document.getElementById('root')!,
        )}
    </>
  )
}
