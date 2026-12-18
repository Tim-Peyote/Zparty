export function Logo() {
  return (
    <svg viewBox="0 0 40 40" aria-hidden="true">
      <path d="M7.5 6H35L32 14 14 27H30L27 34H1L4 26 22 13H5Z" fill="currentColor" />
      <path d="M32 22v-4m5 7V15" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
    </svg>
  )
}

// A static channel mark. The in-call activity lights use actual microphone levels.
export function ChannelMark() {
  const bars = [4, 8, 4, 12, 8, 20, 10, 5, 14, 30, 18, 8, 36, 64, 28, 12, 42, 20, 9, 16, 6]
  const wave = (
    <svg viewBox="0 0 170 80">
      {bars.map((h, i) => (
        <rect key={i} x={i * 8} y={40 - h / 2} width="3" height={h} rx="1.5" opacity={(i + 1) / 36} />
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
