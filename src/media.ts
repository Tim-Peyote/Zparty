import { deviceOf, disposeTrack, microphone, setStudio, setStrength } from './microphone'
import { attachQuality, type Surface } from './stream'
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

export function cameraSettings(camera: string) {
  return { ...(camera ? { deviceId: { exact: camera } } : {}), height: { ideal: 720 }, frameRate: 30 }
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

export const computerAudio = new WeakSet<MediaStreamTrack>()
export class Capture {
  private checking = false
  private desired = false
  monitor(on: boolean) {
    this.checking = on
    this.gate(this.desired)
  }
  tracks: Tracks = {}
  private generation = 0
  private pending = new Map<Slot, symbol>()
  constructor(
    private changed: (t: Tracks) => void,
    private notice: (s: string) => void,
  ) {}
  gate(open: boolean) {
    this.desired = open
    open = open && !this.checking
    const mic = this.tracks.mic
    if (!mic || mic.enabled === open) return
    mic.enabled = open
    this.changed({ ...this.tracks })
  }
  updateVoice(p: Preferences, old: Preferences) {
    const mic = this.tracks.mic
    if (!mic && !this.pending.has('mic')) return
    const strengthChanged = p.strength !== old.strength && p.noise && p.neural
    const reset =
      p.mic !== old.mic ||
      p.noise !== old.noise ||
      p.neural !== old.neural ||
      p.echo !== old.echo ||
      p.agc !== old.agc ||
      (strengthChanged && (!mic || this.pending.has('mic') || !setStrength(mic, p.strength)))
    if (!reset && p.studio === old.studio && p.ptt === old.ptt) return
    if (p.ptt !== old.ptt) this.gate(!p.ptt)
    if (
      !reset &&
      mic &&
      !this.pending.has('mic') &&
      (p.studio === old.studio || setStudio(mic, p.studio, p.agc))
    )
      return
    void this.start('mic', p)
  }
  stop(slot: Slot) {
    this.pending.delete(slot)
    disposeTrack(this.tracks[slot])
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
    Object.values(this.tracks).forEach(disposeTrack)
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
      if (slot === 'mic') this.desired = track.enabled
      track.onended = () => {
        if (this.tracks[slot] === track) this.stop(slot)
      }
    }
    this.changed({ ...this.tracks })
  }
  async start(slot: Exclude<Slot, 'system'>, p: Preferences, display?: MediaStream) {
    if (slot !== 'mic' && this.pending.has(slot)) {
      display?.getTracks().forEach((t) => t.stop())
      return
    }
    const generation = this.generation
    const ticket = Symbol()
    this.pending.set(slot, ticket)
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
            stream.getTracks().forEach(disposeTrack)
            if (generation === this.generation)
              this.notice('Выбранный аудиовход недоступен. Показ не начат.')
            return
          }
        }
      } else if (slot === 'music' && display) {
        stream = display
        const sound = stream.getAudioTracks()[0]
        if (sound) computerAudio.add(sound)
      } else if (slot === 'camera')
        stream = await navigator.mediaDevices.getUserMedia({
          video: cameraSettings(p.camera),
        })
      else if (slot === 'mic') {
        stream = await microphone(p, (text) => {
          if (
            generation === this.generation &&
            (this.pending.get(slot) === ticket || !this.pending.has(slot))
          )
            this.notice(text)
        })
      } else {
        if (!p.music) {
          this.notice('Сначала выберите вход секвенсора')
          return
        }
        stream = await navigator.mediaDevices.getUserMedia({
          audio: audioSettings(p.music, true, false),
        })
      }
      if (generation !== this.generation || this.pending.get(slot) !== ticket) {
        stream.getTracks().forEach(disposeTrack)
        return
      }
      const track =
        slot === 'screen' || slot === 'camera' ? stream.getVideoTracks()[0] : stream.getAudioTracks()[0]
      if (!track || track.readyState === 'ended') {
        stream.getTracks().forEach(disposeTrack)
        throw Error('Missing track')
      }
      if (slot === 'music' || slot === 'mic') {
        const other = this.tracks[slot === 'mic' ? 'music' : 'mic']
        const device = deviceOf(track)
        if (
          device &&
          (deviceOf(other) === device || this.tracks.system?.getSettings().deviceId === device)
        ) {
          disposeTrack(track)
          this.notice('Этот вход уже передаётся в другом потоке')
          return
        }
        if (slot === 'mic') {
          this.desired = !p.ptt
          track.enabled = this.desired && !this.checking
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
          [this.tracks.mic, this.tracks.music].some((t) => deviceOf(t) === p.screenInput)
        ) {
          stream.getTracks().forEach(disposeTrack)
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
      disposeTrack(this.tracks[slot])
      this.tracks[slot] = track
      track.onended = () => {
        if (this.tracks[slot] === track) this.stop(slot)
      }
      this.changed({ ...this.tracks })
    } catch {
      if (generation === this.generation && this.pending.get(slot) === ticket)
        this.notice(
          slot === 'screen'
            ? 'Показ отменён или нет доступа к записи экрана'
            : 'Нет доступа к устройству. Проверьте выбор входа и разрешения системы.',
        )
    } finally {
      if (this.pending.get(slot) === ticket) this.pending.delete(slot)
    }
  }
}
