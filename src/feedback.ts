import { useEffect, useRef } from 'react'
import type { Preferences } from './media'
import type { Member, Tracks, Room } from './rtc'

// Delay, fundamental, decay, level and starting pitch ratio. Each attack has a
// short wooden transient, then a soft fundamental with a fading second partial.
type Note = [number, number, number, number, number?]
const score = {
  join: [
    [0, 392, 124, 0.69, 1.08],
    [64, 587, 178, 0.66],
    [110, 784, 200, 0.38],
  ],
  leave: [
    [0, 523, 115, 0.58],
    [65, 349, 155, 0.53, 0.98],
  ],
  arrive: [
    [0, 587, 85, 0.4],
    [42, 784, 120, 0.32],
  ],
  depart: [
    [0, 494, 85, 0.37],
    [45, 392, 106, 0.32],
  ],
  micOn: [
    [0, 460, 80, 0.72, 1.34],
    [24, 690, 66, 0.31],
  ],
  micOff: [
    [0, 310, 82, 0.74, 1.58],
    [17, 155, 64, 0.28],
  ],
  cameraOn: [
    [0, 275, 44, 0.68, 1.6],
    [38, 550, 78, 0.48, 1.26],
  ],
  cameraOff: [
    [0, 390, 48, 0.5, 1.5],
    [30, 245, 65, 0.58, 1.23],
  ],
  live: [
    [0, 440, 108, 0.56],
    [44, 659, 116, 0.55],
    [88, 880, 161, 0.41],
  ],
  stop: [
    [0, 659, 88, 0.42],
    [46, 440, 135, 0.57, 1.05],
  ],
  listen: [
    [0, 523, 93, 0.52],
    [39, 659, 95, 0.42],
  ],
  quiet: [[0, 392, 79, 0.54, 1.25]],
  sent: [[0, 480, 60, 0.32, 0.64]],
  message: [
    [0, 659, 125, 0.52],
    [55, 988, 150, 0.36],
  ],
  saved: [
    [0, 554, 75, 0.41],
    [36, 830, 110, 0.37],
  ],
  error: [
    [0, 247, 84, 0.58],
    [86, 220, 110, 0.48],
  ],
  switch: [[0, 395, 46, 0.38, 1.9]],
} satisfies Record<string, Note[]>
export type Cue = keyof typeof score

function render(ctx: AudioContext, name: Cue) {
  const notes: Note[] = score[name],
    rate = ctx.sampleRate
  const length = Math.ceil((Math.max(...notes.map(([at, , ms]) => at + ms)) * rate) / 1000)
  const buffer = ctx.createBuffer(1, length, rate)
  const samples = buffer.getChannelData(0)
  for (const [at, freq, ms, level, bend = 1] of notes) {
    const from = Math.floor((at * rate) / 1000),
      count = Math.floor((ms * rate) / 1000)
    for (let i = 0; i < count; i++) {
      const t = i / rate
      const phase = 2 * Math.PI * freq * (t + (bend - 1) * 0.012 * (1 - Math.exp(-t / 0.012)))
      const transient = Math.exp(-100 * t)
      const env =
        Math.min(1, t / 0.0025) *
        Math.exp((-4.3 * i) / count) *
        Math.min(1, (count - i) / (0.008 * rate))
      samples[from + i] +=
        level *
        env *
        (Math.sin(phase) +
          0.19 * transient * Math.sin(2.01 * phase) +
          0.09 * transient * Math.sin(4.17 * phase))
    }
  }
  return buffer
}

// This bus is local to the output device. Never connect it to a WebRTC sender.
class Effects {
  private ctx?: AudioContext
  private samples = new Map<Cue, AudioBuffer>()
  private last = new Map<Cue, number>()
  private output = ''
  private route: Promise<void> = Promise.resolve()
  enabled = true
  level = 0.38
  muted = false
  device = ''
  unlock = () => {
    if (!this.enabled || !this.level || !window.AudioContext) return
    try {
      this.ctx ??= new AudioContext({ latencyHint: 'interactive' })
      if (this.ctx.state !== 'running') void this.ctx.resume().catch(() => {})
    } catch {
      /* No audio output available. */
    }
  }
  play(name: Cue, preview?: number) {
    if (preview === undefined && (!this.enabled || this.muted || !this.level)) return
    const now = performance.now()
    const gap = name === 'message' ? 1500 : name === 'arrive' || name === 'depart' ? 500 : 50
    if (now - (this.last.get(name) ?? -Infinity) < gap) return
    this.last.set(name, now)
    try {
      if (preview !== undefined && !this.ctx && window.AudioContext)
        this.ctx = new AudioContext({ latencyHint: 'interactive' })
      const ctx = this.ctx
      if (!ctx) return
      const ready = ctx.state === 'running' ? Promise.resolve() : ctx.resume()
      const sink = ctx as AudioContext & { setSinkId?: (s: string) => Promise<void> }
      if (this.output !== this.device && sink.setSinkId) {
        const requested = this.device
        this.output = requested
        this.route = this.route
          .then(() => sink.setSinkId!(requested))
          .catch(() => {
            this.output = ''
          })
      }
      void Promise.all([this.route, ready])
        .then(() => {
          if (
            ctx.state !== 'running' ||
            performance.now() - now > 350 ||
            (preview === undefined && ((this.muted && name !== 'quiet') || !this.enabled))
          )
            return
          let sample = this.samples.get(name)
          if (!sample) {
            sample = render(ctx, name)
            this.samples.set(name, sample)
          }
          const src = ctx.createBufferSource(),
            gain = ctx.createGain()
          src.buffer = sample
          gain.gain.value = 0.45 * Math.min(1, Math.max(0, preview ?? this.level))
          src.connect(gain).connect(ctx.destination)
          src.onended = () => {
            src.disconnect()
            gain.disconnect()
          }
          src.start()
        })
        .catch(() => {})
    } catch {
      /* Effects must not interrupt a call or device change. */
    }
  }
}
export const sounds = new Effects()
export function useFeedback(
  p: Preferences,
  room: Room | undefined,
  tracks: Tracks,
  deaf: boolean,
  members: Member[],
  messages: number,
) {
  const before = useRef({ room, tracks, deaf, count: members.length, messages })
  useEffect(() => {
    document.addEventListener('pointerdown', sounds.unlock, true)
    document.addEventListener('keydown', sounds.unlock, true)
    return () => {
      document.removeEventListener('pointerdown', sounds.unlock, true)
      document.removeEventListener('keydown', sounds.unlock, true)
    }
  }, [])
  useEffect(() => {
    sounds.enabled = p.effects
    sounds.level = p.effectVolume
    sounds.device = p.output
  }, [p.effects, p.effectVolume, p.output])
  useEffect(() => {
    const old = before.current
    before.current = { room, tracks, deaf, count: members.length, messages }
    // Avoid feeding UI sounds into DAW loopback or system-audio captures.
    sounds.muted = !!(tracks.music || tracks.system) || (deaf && old.deaf)
    if (!room && old.room) sounds.play('leave')
    else if (room && !old.room) sounds.play('join')
    else {
      if (deaf !== old.deaf) sounds.play(deaf ? 'quiet' : 'listen')
      else if (!!tracks.screen !== !!old.tracks.screen || !!tracks.music !== !!old.tracks.music)
        sounds.play(
          (tracks.screen && !old.tracks.screen) || (tracks.music && !old.tracks.music) ? 'live' : 'stop',
        )
      else if (!!tracks.mic !== !!old.tracks.mic) sounds.play(tracks.mic ? 'micOn' : 'micOff')
      else if (!!tracks.camera !== !!old.tracks.camera)
        sounds.play(tracks.camera ? 'cameraOn' : 'cameraOff')
      else if (!deaf && old.count && members.length !== old.count)
        sounds.play(members.length > old.count ? 'arrive' : 'depart')
      else if (!deaf && messages > old.messages && p.notifications) sounds.play('message')
    }
    sounds.muted = deaf || !!(tracks.music || tracks.system)
  }, [room, tracks, deaf, members, messages, p.notifications])
}
