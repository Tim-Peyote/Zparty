import { computerAudio } from './media'
import { validGif } from './gifs'
import { tuneVideo, bindScreen, preferHardware } from './stream'
import {
  roomSecret,
  profile,
  palette,
  signProfile,
  verifyProfile,
  type User,
  type Badge,
  type Identity,
} from './identity'
import { digest, admission } from './native'
import Peer, { util, type DataConnection, type PeerOptions } from 'peerjs'

export const audioReceivers = new WeakMap<MediaStreamTrack, RTCRtpReceiver>()
export const slots = ['mic', 'music', 'camera', 'screen', 'system'] as const
export type Slot = (typeof slots)[number]
export type Tracks = Partial<Record<Slot, MediaStreamTrack>>
export type Broadcast = 'screen' | 'music'
type Streams = Partial<Record<Broadcast, string>>
export type Member = User & {
  id: string
  active: Slot[]
  streams: Streams
  surface?: string
  computer?: boolean
}
export type Room = { code: string; title: string; protected?: boolean }
export type Message = User & { author: string; body: string; gif?: string; time: number }
type Signal = { desc?: RTCSessionDescriptionInit; ice?: RTCIceCandidateInit }
type Packet =
  | { type: 'hello'; proof: string; badge: Badge }
  | { type: 'welcome'; proof: string; title: string; badge: Badge }
  | { type: 'roster'; members: Member[] }
  | { type: 'chat'; body: string; gif?: string; author?: string }
  | { type: 'active'; active: Slot[]; streams: Streams; surface?: string; computer?: boolean }
  | { type: 'subscribe'; to: string; from?: string; slot: Broadcast; token: string; enabled: boolean }
  | { type: 'rtc'; to: string; from?: string; signal: Signal }
  | { type: 'denied' }
  | { type: 'profile'; badge: Badge }
type Events = {
  ready: (room: Room, id: string) => void
  error: (description: string) => void
  info: (description: string) => void
  roster: (list: Member[]) => void
  message: (msg: Message) => void
  track: (id: string, slot: Slot, track: MediaStreamTrack) => void
  audience: (counts: Record<Broadcast, number>) => void
  latency: (id: string, rtt: number) => void
}

const clip = (value: unknown, max: number) =>
  typeof value === 'string' ? value.trim().slice(0, max) : ''
const config: RTCConfiguration = import.meta.env.VITE_TEST_PEER_PORT
  ? { iceServers: [] }
  : util.defaultConfig
const localPort = import.meta.env.VITE_TEST_PEER_PORT
const options: PeerOptions = {
  config,
  ...(localPort ? { host: '127.0.0.1', port: Number(localPort), secure: false } : {}),
}

// Give interactive audio priority when a camera and a high-bitrate display
// compete for the same uplink. The engine retains its congestion controller.
async function tuneAudio(sender: RTCRtpSender, slot: Slot) {
  const params = sender.getParameters()
  if (!params.encodings?.length) return
  const encoding = params.encodings[0]
  encoding.maxBitrate = slot === 'mic' ? 64000 : 256000
  encoding.priority = 'high'
  encoding.networkPriority = 'high'
  await sender.setParameters(params).catch(() => {})
}
async function tuneSender(sender: RTCRtpSender, slot: Slot) {
  if (sender.track?.kind === 'video') await tuneVideo(sender, slot === 'screen')
  else if (sender.track?.kind === 'audio') await tuneAudio(sender, slot)
}

// The host only forwards control packets. Each pair negotiates fixed media slots
// once, so toggling an input never tears down the other tracks.
class Link {
  pc = new RTCPeerConnection(config)
  subscribed: Streams = {}
  // The screen and its sound share an MSID so WebRTC can align playout.
  // Voice and instruments retain independent low-latency jitter buffers.
  private presentation = new MediaStream()
  private transceivers: RTCRtpTransceiver[] = []
  private pending: RTCIceCandidateInit[] = []
  private queue = Promise.resolve()
  constructor(
    private room: Session,
    public id: string,
    private offerer: boolean,
  ) {
    this.pc.onicecandidate = (e) => {
      if (e.candidate) this.signal({ ice: e.candidate.toJSON() })
    }
    this.pc.ontrack = (e) => {
      const slot = slots[this.pc.getTransceivers().indexOf(e.transceiver)]
      if (!slot) return
      if (slot !== 'camera' && 'jitterBufferTarget' in e.receiver) {
        try {
          e.receiver.jitterBufferTarget = slot === 'screen' || slot === 'system' ? 25 : 0
        } catch {
          /* optional browser hint */
        }
      }
      if (e.track.kind === 'audio') audioReceivers.set(e.track, e.receiver)
      if (slot === 'screen') bindScreen(e.track, e.receiver)
      room.events.track(id, slot, e.track)
    }
    this.pc.onconnectionstatechange = () => {
      if (this.pc.connectionState === 'connected') void this.measure().catch(() => {})
      if (this.pc.connectionState === 'failed')
        room.events.info('Нет прямого медиасоединения. Проверьте сеть или VPN.')
    }
    if (offerer) {
      this.transceivers = slots.map((s) =>
        this.pc.addTransceiver(['camera', 'screen'].includes(s) ? 'video' : 'audio', {
          direction: 'sendrecv',
          streams: s === 'screen' || s === 'system' ? [this.presentation] : [],
        }),
      )
      this.enqueue(async () => {
        await this.sync()
        await preferHardware(this.transceivers[slots.indexOf('screen')])
        await this.describe(await this.pc.createOffer())
      })
    }
  }
  private enqueue(work: () => Promise<void>) {
    this.queue = this.queue.then(work).catch(() => {
      if (this.pc.signalingState !== 'closed')
        this.room.events.info('Не удалось согласовать медиапотоки')
    })
  }
  private signal(signal: Signal) {
    this.room.send({ type: 'rtc', to: this.id, signal })
  }
  private async describe(desc: RTCSessionDescriptionInit) {
    // Advertise stereo reception and a short packet interval for music.
    let index = -1
    desc.sdp = desc.sdp
      ?.split(/(?=^m=)/m)
      .map((section) => {
        if (!section.startsWith('m=')) return section
        const slot = slots[++index]
        if (slot !== 'music' && slot !== 'system') return section
        const opus = section.match(/a=rtpmap:(\d+) opus\/48000/i)?.[1]
        if (!opus) return section
        const fmtp = new RegExp('a=fmtp:' + opus + ' ([^\\r\\n]+)')
        section = section.replace(fmtp, '$&;stereo=1;sprop-stereo=1;maxaveragebitrate=256000')
        if (slot === 'music')
          section = /^a=ptime:/m.test(section)
            ? section.replace(/^a=ptime:[^\r\n]*/m, 'a=ptime:10')
            : section + 'a=ptime:10\r\n'
        return section
      })
      .join('')
    await this.pc.setLocalDescription(desc)
    this.signal({ desc })
  }
  handle(s: Signal) {
    this.enqueue(async () => {
      if (s.desc && s.desc.type === (this.offerer ? 'answer' : 'offer') && !this.pc.remoteDescription) {
        await this.pc.setRemoteDescription(s.desc)
        if (!this.offerer) {
          this.transceivers = this.pc.getTransceivers()
          this.transceivers.forEach((t, i) => {
            t.direction = 'sendrecv'
            if (slots[i] === 'screen' || slots[i] === 'system') t.sender.setStreams?.(this.presentation)
          })
          await this.sync()
          await preferHardware(this.transceivers[slots.indexOf('screen')])
          await this.describe(await this.pc.createAnswer())
        }
        for (const [i, t] of this.transceivers.entries()) await tuneSender(t.sender, slots[i])
        for (const candidate of this.pending) await this.pc.addIceCandidate(candidate)
        this.pending = []
      } else if (s.ice) {
        if (this.pc.remoteDescription) await this.pc.addIceCandidate(s.ice)
        else if (this.pending.length < 100) this.pending.push(s.ice)
      }
    })
  }
  // A second toggle may arrive before replaceTrack resolves. Compare against
  // the latest local sources and subscriptions only after the prior switch.
  private switches = Promise.resolve()
  sync() {
    const next = this.switches.then(() => this.reconcile())
    this.switches = next.catch(() => {})
    return next
  }
  private async reconcile() {
    if (this.pc.signalingState === 'closed') return
    await Promise.all(
      this.transceivers.map(async (t, i) => {
        const slot = slots[i]
        const stream = slot === 'system' ? 'screen' : slot
        let track = this.room.tracks[slot] ?? null
        if (stream === 'music' || stream === 'screen') {
          const id = this.room.tracks[stream]?.id
          if (!id || this.subscribed[stream] !== id) track = null
        }
        if (t.sender.track === track) return
        await t.sender.replaceTrack(track)
        if (track && this.pc.remoteDescription) await tuneSender(t.sender, slot)
      }),
    )
  }
  async refreshScreen() {
    const sender = this.transceivers[slots.indexOf('screen')]?.sender
    if (sender?.track) await tuneVideo(sender, true)
  }
  async measure() {
    const stats = await this.pc.getStats()
    stats.forEach((r) => {
      if (r.type === 'candidate-pair' && r.nominated && typeof r.currentRoundTripTime === 'number')
        this.room.events.latency(this.id, Math.round(r.currentRoundTripTime * 1000))
    })
  }
}

export class Session {
  private peer?: Peer
  private hostId = ''
  private id = ''
  private upstream?: DataConnection
  private guests = new Map<string, DataConnection>()
  private members: Member[] = []
  private links = new Map<string, Link>()
  private closed = false
  private joined = false
  private timeout?: number
  private interval?: number
  tracks: Tracks = {}
  private secret = ''
  private person(): User {
    return {
      ...profile({
        ...this.user,
        name: this.name,
        color:
          this.user?.color ??
          palette[Array.from(this.name).reduce((sum, c) => sum + c.charCodeAt(0), 0) % 6],
      }),
      login: this.user?.login ?? '',
      tag: this.user?.tag ?? '',
    }
  }
  private badge() {
    return signProfile(this.user, this.person(), this.hostId + this.id)
  }
  async changeIdentity(name: string, user?: Identity) {
    this.name = name
    this.user = user
    this.send({ type: 'profile', badge: await this.badge() })
  }
  constructor(
    public room: Room,
    private host: boolean,
    private name: string,
    public events: Events,
    private user?: Identity,
    private password = '',
  ) {}
  async open() {
    const ticket = await admission(this.host ? undefined : this.room.code)
    this.hostId = ticket.host
    this.room.code = ticket.code
    this.room.protected = !!this.password
    this.secret = await roomSecret(ticket.code, this.password)
    this.password = ''
    if (this.closed) return
    this.id = this.host ? this.hostId : 'zp-' + crypto.randomUUID()
    const peer = (this.peer = new Peer(this.id, options))
    this.timeout = window.setTimeout(
      () =>
        this.fail(
          'Не удалось соединиться. Проверьте сеть и доступ к локальной сети. В настройках можно проверить микрофон и повторить вход.',
        ),
      20000,
    )
    peer.on('error', (e) => {
      const error =
        e.type === 'peer-unavailable'
          ? 'Комната не найдена. Проверьте код или попросите автора открыть её.'
          : e.type === 'unavailable-id'
            ? 'Комната уже открыта. Войдите по коду.'
            : 'Не удалось подключиться к серверу связи'
      if (!this.joined) this.fail(error)
      else if (!this.closed) this.events.info(error)
    })
    peer.on('disconnected', () => {
      if (!this.closed && this.joined) {
        this.events.info('Сервер связи недоступен. Новые подключения временно невозможны.')
        window.setTimeout(() => {
          if (!peer.destroyed && peer.disconnected) peer.reconnect()
        }, 2500)
      }
    })
    peer.on('connection', (c) => this.accept(c))
    peer.on('open', () => {
      if (this.closed || this.joined) return
      if (this.host) {
        this.members = [{ id: this.id, ...this.person(), active: [], streams: {} }]
        this.ready()
        this.roster()
      } else {
        const c = (this.upstream = peer.connect(this.hostId, { reliable: true }))
        c.on('open', async () =>
          c.send({
            type: 'hello',
            badge: await this.badge(),
            proof: await digest('guest' + this.id + this.secret),
          }),
        )
        c.on('data', (data) => this.receive(data as Packet))
        c.on('close', () => this.fail('Организатор закрыл комнату или связь прервалась'))
        c.on('error', () => this.fail('Потеряно соединение с организатором'))
      }
    })
  }
  private ready() {
    clearTimeout(this.timeout)
    this.joined = true
    this.events.ready(this.room, this.id)
  }
  private accept(c: DataConnection) {
    if (!this.host || this.closed || !/^zp-[\da-f-]{36}$/.test(c.peer)) {
      c.close()
      return
    }
    const timeout = setTimeout(() => c.close(), 10000)
    let authenticating = false
    c.on('data', async (data) => {
      const p = data as Packet
      if (!p || this.closed) return
      if (this.guests.get(c.peer) === c) {
        this.route(p, c.peer)
        return
      }
      if (authenticating || p.type !== 'hello') return
      authenticating = true
      const expected = await digest('guest' + c.peer + this.secret)
      const proof = await digest('host' + c.peer + this.secret)
      if (p.proof !== expected) {
        if (c.open) c.send({ type: 'denied' })
        return
      }
      const person = await verifyProfile(p.badge, this.hostId + c.peer)
      const badge = await this.badge()
      if (!c.open || !person || this.guests.has(c.peer) || this.closed) {
        c.close()
        return
      }
      clearTimeout(timeout)
      this.guests.set(c.peer, c)
      this.members.push({ id: c.peer, ...person, active: [], streams: {} })
      c.send({ type: 'welcome', title: this.room.title, badge, proof })
      this.roster()
    })
    const remove = () => {
      clearTimeout(timeout)
      if (this.guests.get(c.peer) !== c || this.closed) return
      this.guests.delete(c.peer)
      this.members = this.members.filter((m) => m.id !== c.peer)
      this.roster()
    }
    c.on('close', remove)
    c.on('error', remove)
  }
  private roster() {
    this.broadcast({ type: 'roster', members: this.members })
  }
  private broadcast(p: Packet) {
    this.guests.forEach((c) => c.send(p))
    this.receive(p)
  }
  private route(p: Packet, from: string) {
    const who = this.members.find((m) => m.id === from)
    if (!who) return
    if (p.type === 'subscribe' && (p.slot === 'music' || p.slot === 'screen')) {
      const target = this.members.find((m) => m.id === p.to)
      if (!target || target.streams[p.slot] !== p.token) return
      const packet = { ...p, from }
      if (p.to === this.id) this.receive(packet)
      else this.guests.get(p.to)?.send(packet)
    }
    if (p.type === 'rtc' && p.signal) {
      const packet = { ...p, from }
      if (p.to === this.id) this.receive(packet)
      else this.guests.get(p.to)?.send(packet)
    }
    if (p.type === 'profile') {
      void verifyProfile(p.badge, this.hostId + from).then((person) => {
        if (!person || this.closed) return
        Object.assign(who, person)
        this.roster()
      })
    }
    if (p.type === 'chat' && clip(p.body, 1500))
      this.broadcast({
        type: 'chat',
        author: from,
        body: clip(p.body, 1500),
        gif: validGif(p.gif) ? p.gif : undefined,
      })
    if (p.type === 'active' && Array.isArray(p.active)) {
      who.active = slots.filter((s) => p.active.includes(s))
      who.surface = ['monitor', 'window', 'browser'].includes(p.surface ?? '') ? p.surface : undefined
      who.computer = p.computer === true
      who.streams = {}
      for (const slot of ['screen', 'music'] as const)
        if (who.active.includes(slot) && clip(p.streams?.[slot], 100))
          who.streams[slot] = clip(p.streams[slot], 100)
      this.roster()
    }
  }
  // Silent listeners share only the room's signaling channel. Open a direct
  // media connection for a broadcaster or a participant with live mic/camera.
  private mediaLink(id: string) {
    if (id === this.id || !this.members.some((m) => m.id === id)) return
    const existing = this.links.get(id)
    if (existing) return existing
    const link = new Link(this, id, this.id < id)
    this.links.set(id, link)
    if (!this.interval)
      this.interval = window.setInterval(
        () => this.links.forEach((l) => void l.measure().catch(() => {})),
        3000,
      )
    return link
  }
  private incoming = Promise.resolve()
  private receive(p: Packet) {
    this.incoming = this.incoming
      .then(async () => {
        if (this.closed || !p) return
        if (p.type === 'denied') return this.fail('Неверный пароль комнаты')
        if (p.type === 'welcome' && !this.joined) {
          if (p.proof !== (await digest('host' + this.id + this.secret)))
            return this.fail('Неверный код')
          if (!(await verifyProfile(p.badge, this.hostId + this.hostId)))
            return this.fail('Не удалось проверить профиль организатора')
          if (this.closed) return
          this.room = { ...this.room, title: clip(p.title, 48) }
          this.ready()
        }
        if (!this.joined) return
        if (p.type === 'roster' && Array.isArray(p.members)) {
          this.members = [...p.members]
          const ids = new Set(this.members.map((m) => m.id))
          for (const [id, link] of this.links)
            if (!ids.has(id)) {
              link.pc.close()
              this.links.delete(id)
            }
          const live = (m: Member) => m.active.includes('mic') || m.active.includes('camera')
          const publishing = this.members.some((m) => m.id === this.id && live(m))
          for (const m of this.members) if (publishing || live(m)) this.mediaLink(m.id)
          if (!this.links.size) {
            clearInterval(this.interval)
            this.interval = undefined
          }
          this.events.roster([...this.members])
          this.countAudience()
        }
        if (p.type === 'chat') {
          const author = this.members.find((m) => m.id === p.author)
          if (author)
            this.events.message({
              ...profile(author),
              author: author.id,
              login: author.login,
              tag: author.tag,
              body: clip(p.body, 1500),
              gif: validGif(p.gif) ? p.gif : undefined,
              time: Date.now(),
            })
        }
        if (p.type === 'subscribe' && p.from && (p.slot === 'music' || p.slot === 'screen')) {
          if (!this.tracks[p.slot] || this.tracks[p.slot]?.id !== p.token) return
          const link = p.enabled ? this.mediaLink(p.from) : this.links.get(p.from)
          if (link) {
            link.subscribed[p.slot] = p.enabled ? p.token : undefined
            this.countAudience()
            await link.sync()
          }
        }
        if (p.type === 'rtc' && p.from) this.mediaLink(p.from)?.handle(p.signal)
      })
      .catch(() => this.fail('Ошибка обмена данными'))
  }
  send(p: Packet) {
    if (this.closed) return
    if (p.type === 'subscribe' && p.enabled) this.mediaLink(p.to)
    if (this.host) this.route(p, this.id)
    else this.upstream?.send(p)
  }
  private countAudience() {
    const counts = { screen: 0, music: 0 }
    for (const link of this.links.values())
      for (const key of ['screen', 'music'] as const)
        if (this.tracks[key] && link.subscribed[key] === this.tracks[key]?.id) counts[key]++
    this.events.audience(counts)
  }
  refreshScreen() {
    return Promise.all([...this.links.values()].map((l) => l.refreshScreen()))
  }
  update(tracks: Tracks) {
    this.tracks = { ...tracks }
    this.links.forEach((l) => l.sync().catch(() => this.events.info('Не удалось переключить источник')))
    this.countAudience()
    this.send({
      type: 'active',
      streams: { screen: tracks.screen?.id, music: tracks.music?.id },
      surface: tracks.screen?.getSettings().displaySurface,
      computer: !!tracks.music && computerAudio.has(tracks.music),
      active: slots.filter((s) => !!tracks[s]?.enabled),
    })
  }
  private fail(reason: string) {
    if (!this.closed) {
      this.close()
      this.events.error(reason)
    }
  }
  close() {
    this.closed = true
    clearTimeout(this.timeout)
    clearInterval(this.interval)
    this.links.forEach((l) => l.pc.close())
    this.peer?.destroy()
  }
}
