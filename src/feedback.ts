import { useEffect, useRef } from 'react'
import type { Preferences } from './media'
import type { Member, Tracks, Room } from './rtc'

import { render_cue as render } from './generated/zparty_client'
export type Cue =
  | 'join'
  | 'leave'
  | 'arrive'
  | 'depart'
  | 'micOn'
  | 'micOff'
  | 'cameraOn'
  | 'cameraOff'
  | 'live'
  | 'stop'
  | 'listen'
  | 'quiet'
  | 'sent'
  | 'message'
  | 'saved'
  | 'error'
  | 'switch'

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
