import { Sources } from './generated/zparty_client'
import { deviceOf, disposeTrack, microphone, setStudio, setStrength } from './microphone'
import type { Surface } from './stream'
import type { Slot, Tracks } from './rtc'

export type Preferences = {
  effects: boolean
  effectVolume: number
  notifications: boolean
  camera: string
  name: string
  mic: string
  output: string
  music: string
  echo: boolean
  agc: boolean
  volume: number
  ptt: boolean
  hotkey: string
  neural: boolean
  strength: 1 | 2 | 3
  studio: boolean
  noise: boolean
  resolution: number
  fps: number
  source?: Surface
  screenInput?: string
  system: boolean
}
export const defaults: Preferences = {
  effects: true,
  effectVolume: 0.38,
  notifications: true,
  camera: '',
  name: 'Гость',
  mic: '',
  output: '',
  music: '',
  neural: true,
  strength: 3,
  studio: false,
  noise: true,
  echo: true,
  agc: true,
  volume: 1,
  ptt: false,
  hotkey: 'Control+Shift+Space',
  resolution: 1080,
  fps: 60,
  system: true,
}

export const computerAudio = new WeakSet<MediaStreamTrack>()
export class Capture {
  private sources: Sources
  constructor(changed: (t: Tracks) => void, notice: (s: string) => void) {
    this.sources = new Sources({
      changed,
      notice,
      deviceOf,
      disposeTrack,
      computer: (track: MediaStreamTrack) => computerAudio.add(track),
      watch: (slot: Slot, track: MediaStreamTrack) => {
        track.onended = () => {
          if (this.tracks[slot] === track) this.stop(slot)
        }
      },
      microphone: async (p: Preferences, ticket: number) => {
        let output: MediaStreamTrack | undefined
        const media = await microphone(p, (message) => {
          if (this.sources.is_current(ticket) || (output && output === this.tracks.mic)) notice(message)
        })
        output = media.getAudioTracks()[0]
        return media
      },
    })
  }
  get tracks(): Tracks {
    return this.sources.tracks
  }
  monitor(on: boolean) {
    this.sources.monitor(on)
  }
  gate(open: boolean) {
    this.sources.gate(open)
  }
  stop(slot: Slot) {
    this.sources.stop(slot)
  }
  clear() {
    this.sources.clear()
  }
  release(): Tracks {
    return this.sources.release()
  }
  adopt(devices: Tracks) {
    this.sources.adopt(devices)
  }
  start(slot: Exclude<Slot, 'system'>, p: Preferences, display?: MediaStream) {
    return this.sources.start(slot, this.sources.begin(slot), p, display)
  }
  updateVoice(p: Preferences, old: Preferences) {
    const mic = this.tracks.mic
    if (!mic && !this.sources.pending_mic()) return
    const strengthChanged = p.strength !== old.strength && p.noise && p.neural
    const reset =
      p.mic !== old.mic ||
      p.noise !== old.noise ||
      p.neural !== old.neural ||
      p.echo !== old.echo ||
      p.agc !== old.agc ||
      (strengthChanged && (!mic || this.sources.pending_mic() || !setStrength(mic, p.strength)))
    if (!reset && p.studio === old.studio && p.ptt === old.ptt) return
    if (p.ptt !== old.ptt) this.gate(!p.ptt)
    if (
      !reset &&
      mic &&
      !this.sources.pending_mic() &&
      (p.studio === old.studio || setStudio(mic, p.studio, p.agc))
    )
      return
    void this.start('mic', p)
  }
}
