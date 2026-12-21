import { authority, endpoint, type Authority } from './room-engine'
import { computerAudio } from './media'
import { validGif } from './gifs'
import { MediaLink } from './generated/zparty_client'
import { qualityFor, bindScreen, preferHardware } from './stream'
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
  : endpoint
    ? { iceServers: [{ urls: 'stun:stun.l.google.com:19302' }] }
    : util.defaultConfig
const localPort = import.meta.env.VITE_TEST_PEER_PORT
const options: PeerOptions = {
  config,
  ...(localPort ? { host: '127.0.0.1', port: Number(localPort), secure: false } : {}),
}

// DOM events and FIFO ordering stay at the browser boundary. Rust owns the
// peer connection, transceivers, SDP/ICE negotiation and track selection.
class Link {
  pc: RTCPeerConnection
  private media: MediaLink
  subscribed: Streams = {}
  private queue = Promise.resolve()
  constructor(
    private room: Session,
    public id: string,
    offerer: boolean,
  ) {
    this.media = new MediaLink(config, offerer, qualityFor)
    this.pc = this.media.connection()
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
    if (offerer)
      this.enqueue(async () => {
        const desc = await this.media.offer(() => this.sync(), preferHardware)
        this.signal({ desc })
      })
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
  handle(s: Signal) {
    this.enqueue(async () => {
      const desc = await this.media.signal(s, () => this.sync(), preferHardware)
      if (desc) this.signal({ desc })
    })
  }
  private switches = Promise.resolve()
  sync() {
    const next = this.switches.then(() => this.media.reconcile(this.room.tracks, this.subscribed))
    this.switches = next.catch(() => {})
    return next
  }
  refreshScreen() {
    return this.media.refresh()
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
  private core?: Authority<Packet>
  private socket?: WebSocket
  private routing = Promise.resolve()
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
    this.timeout = window.setTimeout(
      () =>
        this.fail(
          'Не удалось соединиться. Проверьте сеть и доступ к локальной сети. В настройках можно проверить микрофон и повторить вход.',
        ),
      20000,
    )
    if (endpoint) return this.openServer()
    if (this.host) this.core = await authority<Packet>(this.hostId)
    if (this.closed) return
    const peer = (this.peer = new Peer(this.id, options))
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
        this.dispatch({ op: 'join', id: this.id, person: this.person() })
        this.ready()
      } else {
        const c = (this.upstream = peer.connect(this.hostId, { reliable: true }))
        c.on('open', async () => c.send(await this.hello()))
        c.on('data', (data) => this.receive(data as Packet))
        c.on('close', () => this.fail('Организатор закрыл комнату или связь прервалась'))
        c.on('error', () => this.fail('Потеряно соединение с организатором'))
      }
    })
  }
  private async hello() {
    return {
      type: 'hello' as const,
      badge: await this.badge(),
      proof: await digest('guest' + this.id + this.secret),
    }
  }
  private async authorize(id: string, hello: Extract<Packet, { type: 'hello' }>) {
    if (hello?.type !== 'hello' || hello.proof !== (await digest('guest' + id + this.secret))) return
    const person = await verifyProfile(hello.badge, this.hostId + id)
    if (!person) return
    const welcome = {
      type: 'welcome' as const,
      title: this.room.title,
      badge: await this.badge(),
      proof: await digest('host' + id + this.secret),
    }
    return { person, welcome }
  }
  private write(p: unknown) {
    if (this.socket?.readyState === WebSocket.OPEN) this.socket.send(JSON.stringify(p))
  }
  private openServer() {
    const url = new URL(endpoint, location.href)
    if (url.protocol === 'http:') url.protocol = 'ws:'
    if (url.protocol === 'https:') url.protocol = 'wss:'
    const ws = (this.socket = new WebSocket(url))
    let started = false
    ws.onmessage = async ({ data }) => {
      try {
        const p = JSON.parse(data)
        if (p.type === 'challenge' && !started) {
          started = true
          if (!this.host) this.id = p.id
          this.write(
            this.host
              ? { type: 'create', room: this.hostId, person: this.person() }
              : { type: 'join', room: this.hostId, hello: await this.hello() },
          )
          return
        }
        if (p.type === 'error')
          return this.fail(
            p.reason === 'missing' ? 'Комната не найдена. Проверьте код.' : 'Не удалось открыть комнату',
          )
        if (p.type === 'opened' && this.host && !this.joined) return this.ready()
        if (p.type === 'request' && this.host) {
          void this.authorize(p.id, p.hello).then((result) =>
            this.write(result ? { type: 'approve', id: p.id, ...result } : { type: 'reject', id: p.id }),
          )
          return
        }
        if (p.type === 'profileRequest' && this.host) {
          void verifyProfile(p.badge, this.hostId + p.id).then((person) => {
            if (person) this.write({ type: 'rename', id: p.id, person })
          })
          return
        }
        this.receive(p)
      } catch {
        this.fail('Ошибка обмена данными')
      }
    }
    ws.onclose = () =>
      this.fail(
        this.joined
          ? 'Организатор закрыл комнату или связь прервалась'
          : 'Не удалось подключиться к серверу связи',
      )
  }
  private dispatch(command: Parameters<Authority<Packet>['run']>[0]) {
    this.routing = this.routing
      .then(async () => {
        if (this.closed || !this.core) return
        const result = await this.core.run(command)
        if (!result || this.closed) return
        const { to, packet } = result
        if (!to) this.guests.forEach((c) => c.send(packet))
        else if (to !== this.id) this.guests.get(to)?.send(packet)
        if (!to || to === this.id) this.receive(packet)
      })
      .catch(() => this.fail('Ошибка обработки комнаты'))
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
      const accepted = await this.authorize(c.peer, p)
      if (!accepted) {
        if (c.open) c.send({ type: 'denied' })
        return
      }
      if (!c.open || this.guests.has(c.peer) || this.closed) {
        c.close()
        return
      }
      clearTimeout(timeout)
      this.guests.set(c.peer, c)
      c.send(accepted.welcome)
      this.dispatch({ op: 'join', id: c.peer, person: accepted.person })
    })
    const remove = () => {
      clearTimeout(timeout)
      if (this.guests.get(c.peer) !== c || this.closed) return
      this.guests.delete(c.peer)
      this.dispatch({ op: 'leave', id: c.peer })
    }
    c.on('close', remove)
    c.on('error', remove)
  }
  private route(p: Packet, id: string) {
    if (p.type === 'profile') {
      void verifyProfile(p.badge, this.hostId + id).then((person) => {
        if (person) this.dispatch({ op: 'rename', id, person })
      })
    } else this.dispatch({ op: 'send', id, packet: p })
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
    if (this.socket) this.write(p)
    else if (this.host) this.route(p, this.id)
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
    this.socket?.close()
    this.core?.close()
    this.peer?.destroy()
  }
}
