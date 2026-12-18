export function Logo() {
  return (
    <svg viewBox="0 0 40 40" aria-hidden="true">
      <path d="M4 5H36V12L17 27H30V35H3V28L22 13H4Z" fill="currentColor" />
      <circle cx="35" cy="31" r="3" fill="currentColor" />
    </svg>
  )
}

// A static channel mark. The in-call activity lights use actual microphone levels.
export function ChannelMark() {
  const bars = [4, 8, 4, 12, 8, 20, 10, 5, 14, 30, 18, 8, 36, 64, 28, 12, 42, 20, 9, 16, 6]
  const wave = (
    <svg viewBox="0 0 170 80">
      {bars.map((h, i) => (
        <rect key={i} x={i * 8} y={40 - h / 2} width="3" height={h} rx="1" opacity={(i + 1) / 29} />
      ))}
    </svg>
  )
  return (
    <div className="channelMark" aria-hidden="true">
      {wave}
      <div className="readyIcon">
        <Logo />
      </div>
      {wave}
    </div>
  )
}
