import { attachQuality, type Surface } from './stream'
import type { Slot, Tracks } from './rtc'

export type Preferences = {
  name: string
  mic: string
  output: string
  music: string
  echo: boolean
  agc: boolean
  volume: number
  ptt: boolean
  hotkey: string
  noise: boolean
  resolution: number
  fps: number
  source?: Surface
  screenInput?: string
  system: boolean
}
export const defaults: Preferences = {
  name: 'Гость',
  mic: '',
  output: '',
  music: '',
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

export function audioSettings(device: string, music: boolean, noise: boolean): MediaTrackConstraints {
  return {
    ...(device ? { deviceId: { exact: device } } : {}),
    echoCancellation: !music,
    noiseSuppression: !music && noise,
    autoGainControl: !music,
    channelCount: { ideal: music ? 2 : 1 },
    sampleRate: { ideal: 48000 },
    latency: { ideal: 0.01 },
  } as MediaTrackConstraints
}

export class Capture {
  tracks: Tracks = {}
  private generation = 0
  private pending = new Set<Slot>()
  constructor(
    private changed: (t: Tracks) => void,
    private notice: (s: string) => void,
  ) {}
  gate(open: boolean) {
    const mic = this.tracks.mic
    if (!mic || mic.enabled === open) return
    mic.enabled = open
    this.changed({ ...this.tracks })
  }
  stop(slot: Slot) {
    this.tracks[slot]?.stop()
    delete this.tracks[slot]
    if (slot === 'screen') {
      this.tracks.system?.stop()
      delete this.tracks.system
    }
    this.changed({ ...this.tracks })
  }
  clear() {
    this.generation++
    this.pending.clear()
    Object.values(this.tracks).forEach((t) => t?.stop())
    this.tracks = {}
  }
  // Move locally previewed devices into the call only on explicit join.
  release() {
    const devices = this.tracks
    this.tracks = {}
    this.clear()
    return devices
  }
  adopt(devices: Tracks) {
    this.clear()
    for (const slot of ['mic', 'camera'] as const) {
      const track = devices[slot]
      if (!track || track.readyState !== 'live') continue
      this.tracks[slot] = track
      track.onended = () => {
        if (this.tracks[slot] === track) this.stop(slot)
      }
    }
    this.changed({ ...this.tracks })
  }
  async start(slot: Exclude<Slot, 'system'>, p: Preferences, display?: MediaStream) {
    if (this.pending.has(slot)) {
      display?.getTracks().forEach((t) => t.stop())
      return
    }
    const generation = this.generation
    this.pending.add(slot)
    try {
      let stream: MediaStream
      if (slot === 'screen') {
        if (!display) throw Error('Missing capture')
        stream = display
        if (p.system && p.screenInput && generation === this.generation) {
          try {
            const input = await navigator.mediaDevices.getUserMedia({
              audio: audioSettings(p.screenInput, true, false),
            })
            const audio = input.getAudioTracks()[0]
            if (!audio) throw Error()
            stream.addTrack(audio)
          } catch {
            stream.getTracks().forEach((t) => t.stop())
            if (generation === this.generation)
              this.notice('Выбранный аудиовход недоступен. Показ не начат.')
            return
          }
        }
      } else if (slot === 'camera')
        stream = await navigator.mediaDevices.getUserMedia({
          video: { height: { ideal: 720 }, frameRate: 30 },
        })
      else {
        const music = slot === 'music'
        if (music && !p.music) {
          this.notice('Сначала выберите вход секвенсора')
          return
        }
        stream = await navigator.mediaDevices.getUserMedia({
          audio: {
            ...audioSettings(music ? p.music : p.mic, music, p.noise),
            ...(!music ? { echoCancellation: p.echo, autoGainControl: p.agc } : {}),
          },
        })
      }
      if (generation !== this.generation) {
        stream.getTracks().forEach((t) => t.stop())
        return
      }
      const track =
        slot === 'screen' || slot === 'camera' ? stream.getVideoTracks()[0] : stream.getAudioTracks()[0]
      if (!track || track.readyState === 'ended') {
        stream.getTracks().forEach((t) => t.stop())
        throw Error('Missing track')
      }
      if (slot === 'music' || slot === 'mic') {
        if (slot === 'mic') track.enabled = !p.ptt
        const other = this.tracks[slot === 'mic' ? 'music' : 'mic']
        const device = track.getSettings().deviceId
        if (
          device &&
          (other?.getSettings().deviceId === device ||
            this.tracks.system?.getSettings().deviceId === device)
        ) {
          track.stop()
          this.notice('Этот вход уже передаётся в другом потоке')
          return
        }
        track.contentHint = slot === 'music' ? 'music' : 'speech'
        if (slot === 'music' && track.getSettings().channelCount === 1)
          this.notice('Выбранный вход передаёт моно')
      }
      if (slot === 'screen') {
        const audio = stream.getAudioTracks()[0]
        if (
          audio &&
          p.screenInput &&
          [this.tracks.mic, this.tracks.music].some((t) => t?.getSettings().deviceId === p.screenInput)
        ) {
          stream.getTracks().forEach((t) => t.stop())
          this.notice('Этот вход уже используется. Выберите другой источник звука.')
          return
        }
        attachQuality(track, p)
        if (audio) {
          audio.contentHint = 'music'
          audio.onended = () => {
            if (this.tracks.system === audio) this.stop('system')
          }
        }
        this.tracks.system?.stop()
        this.tracks.system = stream.getAudioTracks()[0]
        if (p.system && !this.tracks.system)
          this.notice('Системный звук недоступен. Передаётся только видео.')
      }
      this.tracks[slot]?.stop()
      this.tracks[slot] = track
      track.onended = () => {
        if (this.tracks[slot] === track) this.stop(slot)
      }
      this.changed({ ...this.tracks })
    } catch {
      if (generation === this.generation)
        this.notice(
          slot === 'screen'
            ? 'Показ отменён или нет доступа к записи экрана'
            : 'Нет доступа к устройству. Проверьте выбор входа и разрешения системы.',
        )
    } finally {
      if (generation === this.generation) this.pending.delete(slot)
    }
  }
}
