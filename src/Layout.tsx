import { useLayoutEffect, useRef } from 'react'
import { LayoutGrid, PanelsTopLeft, Pin, PinOff } from 'lucide-react'

export type Layout = 'auto' | 'grid' | 'focus'

export function LayoutSwitch({ focused, select }: { focused: boolean; select: (mode: Layout) => void }) {
  return (
    <div className="viewSwitch" data-focus={focused} role="group" aria-label="Вид комнаты">
      <button
        className="icon"
        data-tip="Сетка · все участники одного размера"
        aria-label="Сетка"
        aria-pressed={!focused}
        onClick={() => select('grid')}
      >
        <LayoutGrid />
      </button>
      <button
        className="icon"
        data-tip="Фокус · увеличить выбранное видео"
        aria-label="Фокус"
        aria-pressed={focused}
        onClick={() => select('focus')}
      >
        <PanelsTopLeft />
      </button>
    </div>
  )
}

export function PinTile({
  name,
  selected,
  change,
}: {
  name: string
  selected: boolean
  change: () => void
}) {
  const label = (selected ? 'Открепить ' : 'Закрепить ') + name
  return (
    <button className="icon pin" data-tip={label} aria-label={label} onClick={change}>
      {selected ? <PinOff /> : <Pin />}
    </button>
  )
}

// Read positions only when the viewer changes the layout. Animate the same
// video elements so switching focus does not interrupt playback or audio.
export function useTileMotion(target: string, layout: Layout, count: number) {
  const gallery = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const root = gallery.current
    if (!root || !count) return
    function fit() {
      if (!root) return
      const w = root.clientWidth,
        h = root.clientHeight
      let columns = Math.max(
        1,
        Math.min(
          count,
          Math.floor(w / 148),
          Math.round(Math.sqrt((count * w) / (Math.max(1, h) * 1.44))),
        ),
      )
      if (count === 3 && w < 2.5 * h) columns = 2
      const rows = Math.ceil(count / columns)
      const gap = 8
      root.style.setProperty('--tile-width', (w - gap * (columns - 1)) / columns - 0.1 + 'px')
      root.style.setProperty(
        '--tile-height',
        Math.max(w < 500 ? 88 : 110, (h - gap * (rows - 1)) / rows - 0.1) + 'px',
      )
      root.style.setProperty('--frame', w + 'px')
    }
    fit()
    const observer = new ResizeObserver(fit)
    observer.observe(root)
    return () => observer.disconnect()
  }, [count])
  const before = useRef(new Map<HTMLElement, DOMRect>())
  const remember = () => {
    const root = gallery.current
    before.current.clear()
    if (!root || matchMedia('(prefers-reduced-motion: reduce)').matches) return
    for (const child of root.children) {
      if (child instanceof HTMLElement) before.current.set(child, child.getBoundingClientRect())
    }
  }
  useLayoutEffect(() => {
    if (gallery.current) gallery.current.scrollTo(0, 0)
    const next = Array.from(before.current, ([tile, old]) => ({
      tile,
      old,
      rect: tile.getBoundingClientRect(),
    }))
    before.current.clear()
    for (const { tile, old, rect } of next) {
      if (!rect.width || !rect.height || !tile.animate) continue
      const x = old.x - rect.x + (old.width - rect.width) / 2
      const y = old.y - rect.y + (old.height - rect.height) / 2
      const scale = Math.min(old.width / rect.width, old.height / rect.height)
      tile.animate(
        [
          {
            transform: 'translate(' + x + 'px,' + y + 'px) scale(' + Math.min(1.25, scale) + ')',
            opacity: 0.64,
          },
          { transform: 'none', opacity: 1 },
        ],
        { duration: 225, easing: 'cubic-bezier(.2,.8,.2,1)' },
      )
    }
  }, [target, layout])
  return { gallery, remember }
}
