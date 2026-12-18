import type { Mode, Slot, Tracks } from './rtc'

export type Preferences = {
  name: string
  mic: string
  output: string
  music: string
  noise: boolean
  resolution: number
  fps: number
  system: boolean
}
export const defaults: Preferences = {
  name: 'Гость',
  mic: '',
  output: '',
  music: '',
  noise: true,
  resolution: 1080,
  fps: 30,
  system: false,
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
  async start(slot: Exclude<Slot, 'system'>, p: Preferences, mode: Mode) {
    if (this.pending.has(slot)) return
    const generation = this.generation
    this.pending.add(slot)
    try {
      let stream: MediaStream
      if (slot === 'screen') {
        stream = await navigator.mediaDevices.getDisplayMedia({
          video: {
            width: {
              ideal: Math.round((p.resolution * 16) / 9),
              max: Math.round((p.resolution * 16) / 9),
            },
            height: { ideal: p.resolution, max: p.resolution },
            frameRate: { ideal: p.fps, max: p.fps },
          },
          audio: p.system,
        })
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
          audio: audioSettings(music ? p.music : p.mic, music, p.noise),
        })
      }
      if (generation !== this.generation) {
        stream.getTracks().forEach((t) => t.stop())
        return
      }
      const track =
        slot === 'screen' || slot === 'camera' ? stream.getVideoTracks()[0] : stream.getAudioTracks()[0]
      if (!track) throw Error('Missing track')
      if (slot === 'music' || slot === 'mic') {
        const other = this.tracks[slot === 'mic' ? 'music' : 'mic']
        if (other && other.getSettings().deviceId === track.getSettings().deviceId) {
          track.stop()
          this.notice('Для микрофона и секвенсора нужны разные входы')
          return
        }
        track.contentHint = slot === 'music' ? 'music' : 'speech'
        if (slot === 'music' && track.getSettings().channelCount === 1)
          this.notice('Выбранный вход передаёт моно')
      }
      if (slot === 'screen') {
        track.contentHint = mode === 'game' || p.fps === 60 ? 'motion' : 'detail'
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
