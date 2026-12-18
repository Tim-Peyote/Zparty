import { LayoutGrid, PanelsTopLeft, Pin, PinOff } from 'lucide-react'

export type Layout = 'auto' | 'grid' | 'focus'

export function LayoutSwitch({ focused, select }: { focused: boolean; select: (mode: Layout) => void }) {
  return (
    <div className="viewSwitch" role="group" aria-label="Вид комнаты">
      <button
        className="icon"
        title="Сетка"
        aria-label="Сетка"
        aria-pressed={!focused}
        onClick={() => select('grid')}
      >
        <LayoutGrid />
      </button>
      <button
        className="icon"
        title="Фокус"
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
    <button className="icon pin" title={label} aria-label={label} onClick={change}>
      {selected ? <PinOff /> : <Pin />}
    </button>
  )
}
