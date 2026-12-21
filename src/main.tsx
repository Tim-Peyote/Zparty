import clientUrl from './generated/zparty_client_bg.wasm?url'
import startClient, {
  RoomForm,
  invite_code,
  Activity as VoiceDetector,
} from './generated/zparty_client'
import { Tooltips } from './Tooltips'
import { selectableServer } from './room-engine'
import { Settings } from './Settings'
import { Choice, audioOptions, systemDevice, useDevices } from './Choice'
import { sounds, useFeedback } from './feedback'
import { Composer, MessageBody } from './Composer'
import { LayoutSwitch, PinTile, useTileMotion, type Layout } from './Layout'
import { changeQuality, surfaceName } from './stream'
import { MicMenu, usePushToTalk } from './Voice'
import { Screen, ScreenPicker } from './Screen'
import {
  useLayoutEffect,
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type CSSProperties,
} from 'react'
import { createRoot } from 'react-dom/client'
import {
  AudioLines,
  Copy,
  PanelLeft,
  ArrowRight,
  ArrowDown,
  Pencil,
  Headphones,
  HeadphoneOff,
  LockKeyhole,
  UserPlus,
  LogIn,
  MessageSquare,
  Mic,
  MicOff,
  Monitor,
  MonitorUp,
  PhoneOff,
  Plus,
  SettingsIcon,
  Settings2,
  Signal,
  Trash2,
  Users,
  Video,
  VideoOff,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react'
import '@fontsource-variable/inter/index.css'
import './style.css'
import './motion.css'
import './studio.css'
import './settings.css'
import './member-menu.css'
import {
  MemberMenu,
  type MenuAnchor,
  feedKey,
  liveFeeds,
  PartyPicker,
  type Feed,
} from './Broadcasts'
import { native, channels, editChannel, type Channel } from './native'
import { Logo } from './art'
import { Account, Avatar } from './Account'
import { profile, type Identity } from './identity'
import { Session, type Member, type Room, type Tracks, type Message } from './rtc'
import { Capture, defaults, type Preferences } from './media'

const presets: Channel[] = [{ id: 'default', title: 'Общая' }]
const webUrl =
  import.meta.env.VITE_PUBLIC_URL ||
  (!native ? location.origin + location.pathname : 'https://tim-peyote.github.io/Zparty/')
type Modal =
  | 'quality'
  | 'account'
  | 'create'
  | 'join'
  | 'settings'
  | 'share'
  | 'music'
  | 'leave'
  | 'invite'
  | 'remove'
  | null
const read = <T,>(key: string, fallback: T): T => {
  try {
    return JSON.parse(localStorage.getItem(key) ?? 'null') ?? fallback
  } catch {
    return fallback
  }
}
const pretty = (code: string) => code.match(/.{1,4}/g)?.join('-') ?? ''
function ChannelForm({
  create,
  guest,
  code,
  accept,
}: {
  create: boolean
  guest?: string
  code: string
  accept: (key: string, nick: string, pass: string) => void
}) {
  const form = useRef<HTMLFormElement>(null)
  const callback = useRef(accept)
  callback.current = accept
  useLayoutEffect(() => {
    const view = new RoomForm(
      form.current!,
      create,
      code,
      guest,
      (key: string, nick: string, pass: string) => callback.current(key, nick, pass),
    )
    return () => view.free()
  }, [create, guest, code])
  return <form ref={form} />
}
function Dialog({
  title,
  close,
  children,
}: {
  title: string
  close: () => void
  children: ReactNode
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  return (
    <dialog
      ref={dialog}
      onCancel={close}
      onClick={(e) => {
        if (e.target === dialog.current) close()
      }}
    >
      <div className="dialogBody">
        {title && (
          <div className="row">
            <h2>{title}</h2>
            <button className="icon" aria-label="Закрыть" onClick={close}>
              <X />
            </button>
          </div>
        )}
        {children}
      </div>
    </dialog>
  )
}

function Player({
  track,
  video = false,
  output = '',
  volume = 1,
}: {
  track: MediaStreamTrack
  video?: boolean
  output?: string
  volume?: number
}) {
  const ref = useRef<HTMLVideoElement>(null)
  useEffect(() => {
    const el = ref.current!
    el.srcObject = new MediaStream([track])
    if (!video && el.setSinkId && el.sinkId !== output)
      void el.setSinkId(output).catch(() => el.setSinkId(''))
    const resume = () => {
      if (el.paused && el.srcObject) void el.play().catch(() => {})
    }
    resume()
    document.addEventListener('click', resume)
    return () => {
      document.removeEventListener('click', resume)
      el.srcObject = null
    }
  }, [track, output, video])
  useEffect(() => {
    ref.current!.volume = volume
  }, [volume])
  return <video ref={ref} autoPlay playsInline muted={video} hidden={!video} />
}

function VoiceActivity({ track }: { track: MediaStreamTrack }) {
  const marker = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    const detector = VoiceDetector.from_track(track)
    if (!detector) return
    const timer = setInterval(() => {
      marker.current?.classList.toggle('speaking', detector.speaking(performance.now()))
    }, 100)
    return () => {
      clearInterval(timer)
      detector.free()
    }
  }, [track])
  return <span aria-hidden="true" ref={marker} className="voiceActivity" />
}

function Meter({ track }: { track: MediaStreamTrack }) {
  const bar = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const ac = new AudioContext({ latencyHint: 'interactive' })
    const analyser = ac.createAnalyser()
    analyser.fftSize = 512
    ac.createMediaStreamSource(new MediaStream([track])).connect(analyser)
    const data = new Float32Array(analyser.fftSize)
    const timer = setInterval(() => {
      analyser.getFloatTimeDomainData(data)
      const level = Math.sqrt(data.reduce((n, x) => n + x * x, 0) / data.length)
      if (bar.current) {
        bar.current.style.width = Math.min(100, level * 500) + '%'
        bar.current.classList.toggle('speaking', level > 0.018)
      }
    }, 60)
    return () => {
      clearInterval(timer)
      void ac.close()
    }
  }, [track])
  return (
    <span className="meter">
      <div ref={bar} />
    </span>
  )
}

function Lobby({
  prefs,
  nick,
  identity,
  settings,
  preview,
  micMenu,
  tracks,
  reset,
  saveName,
  join,
  connect,
}: {
  prefs: Preferences
  nick: string
  identity?: Identity
  settings: () => void
  preview: Capture
  micMenu: ReactNode
  tracks: Tracks
  reset: () => void
  join: (name: string) => void
  saveName: (name: string) => void
  connect: (name: string, preview: Tracks) => void
}) {
  const [name, rename] = useState(nick)
  const [pending, wait] = useState(false)
  const active = useRef(true)
  useEffect(() => {
    rename(nick)
  }, [nick])
  useEffect(() => {
    active.current = true
    return () => {
      active.current = false
      reset()
    }
  }, [preview])

  async function toggle(slot: 'mic' | 'camera') {
    if (tracks[slot]) return preview.stop(slot)
    wait(true)
    await preview.start(slot, prefs)
    if (active.current) wait(false)
  }
  const guestName = name.trim() || 'Гость'
  return (
    <main className="lobby">
      <form
        className="preflight"
        onSubmit={(e) => {
          e.preventDefault()
          if (pending) return
          const devices = preview.release()
          reset()
          connect(guestName, devices)
        }}
      >
        <div className="selfView">
          {tracks.camera ? (
            <Player track={tracks.camera} video />
          ) : !identity && guestName === 'Гость' ? (
            <span className="avatar">
              <Logo />
            </span>
          ) : (
            <Avatar person={identity ?? profile({ name: guestName })} />
          )}
          {tracks.mic && (
            <div className="deviceState">
              <Mic />
              {prefs.ptt ? <span>{prefs.hotkey}</span> : <Meter track={tracks.mic} />}
            </div>
          )}
          <div className="previewTools">
            <button
              type="button"
              className="icon"
              data-tip={tracks.mic ? 'Выключить микрофон' : 'Проверить и включить микрофон'}
              aria-label="Микрофон при входе"
              disabled={pending}
              aria-pressed={!!tracks.mic}
              onClick={() => toggle('mic')}
            >
              {tracks.mic ? <Mic /> : <MicOff />}
            </button>
            {micMenu}
            <button
              type="button"
              className="icon"
              data-tip={tracks.camera ? 'Выключить камеру' : 'Проверить и включить камеру'}
              aria-label="Камера при входе"
              disabled={pending}
              aria-pressed={!!tracks.camera}
              onClick={() => toggle('camera')}
            >
              {tracks.camera ? <Video /> : <VideoOff />}
            </button>
            <button type="button" className="icon" aria-label="Настройки звука" onClick={settings}>
              <Settings2 />
            </button>
          </div>
        </div>
        <div className="joinStrip">
          <label className="nameField">
            <span>Имя в канале</span>
            <input
              aria-label="Имя в канале"
              maxLength={24}
              value={name}
              placeholder="Гость"
              readOnly={!!identity}
              onChange={(e) => rename(e.target.value)}
              onFocus={(e) => e.currentTarget.select()}
              onBlur={() => {
                saveName(guestName)
                rename(guestName)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Escape') rename(nick)
              }}
            />
            {!identity && <Pencil />}
          </label>
          <button className="joinCode" type="button" onClick={() => join(guestName)}>
            <LogIn />
            Войти по коду
          </button>
          <button className="joinNow" disabled={pending}>
            Подключиться <ArrowRight />
          </button>
        </div>
      </form>
    </main>
  )
}

function App() {
  const [prefs, setPrefs] = useState<Preferences>(() => ({
    ...defaults,
    ...read('preferences', {}),
  }))
  const [dark, setDark] = useState(() =>
    read('zparty.dark', window.matchMedia('(prefers-color-scheme: dark)').matches),
  )
  const [collapsed, collapse] = useState(() => read('zparty.collapsed', false))
  useEffect(() => {
    localStorage.setItem('zparty.collapsed', JSON.stringify(collapsed))
  }, [collapsed])
  const [custom, setCustom] = useState<Channel[]>([])
  const [selected, setSelected] = useState<Channel>(presets[0])
  const [remove, setRemove] = useState<Channel>()
  const [next, setNext] = useState<Channel>()
  const [unread, setUnread] = useState(0)
  const chatOpen = useRef(window.innerWidth > 900)
  useEffect(() => {
    void channels()
      .then(setCustom)
      .catch(() => info('Не удалось загрузить каналы'))
  }, [])
  const [modal, setModal] = useState<Modal>(null)
  const [name, setName] = useState(prefs.name)
  const [identity, setIdentity] = useState<Identity>()
  const [pendingPassword, setPendingPassword] = useState('')
  useEffect(() => {
    const invite = invite_code(location.hash.slice(1))
    if (invite) {
      setCode(invite)
      setModal('join')
      history.replaceState(null, '', location.pathname + location.search)
    }
  }, [])
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState(false)
  const [room, setRoom] = useState<Room>()
  const [self, setSelf] = useState('')
  const [members, setMembers] = useState<Member[]>([])
  const [chat, setChat] = useState(window.innerWidth > 900)
  const [messages, setMessages] = useState<Message[]>([])
  const [draft, setDraft] = useState('')
  const [local, setLocal] = useState<Tracks>({})
  const [previewTracks, setPreviewTracks] = useState<Tracks>({})
  const [previewDevices] = useState(() => new Capture(setPreviewTracks, info))
  const access = useDevices()
  useEffect(() => {
    if (local.mic || previewTracks.mic) void access.refresh()
  }, [local.mic, previewTracks.mic])
  const [compact, shrink] = useState(window.innerWidth <= 670)
  useEffect(() => {
    const sync = () => shrink(window.innerWidth <= 670)
    window.addEventListener('resize', sync)
    return () => window.removeEventListener('resize', sync)
  }, [])

  const [remote, setRemote] = useState<Record<string, Tracks>>({})
  const [latency, setLatency] = useState<Record<string, number>>({})
  const [levels, setLevels] = useState<Record<string, number>>({})
  const [deaf, setDeaf] = useState(false)
  const [notice, setNotice] = useState('')
  const [share, setShare] = useState(prefs)
  const [layout, setLayout] = useState<Layout>('auto')
  const [pinned, pin] = useState('')
  const [watching, setWatching] = useState<string[]>([])
  const [audience, setAudience] = useState({ screen: 0, music: 0 })
  const end = useRef<HTMLDivElement>(null)
  const following = useRef(true)
  function latest() {
    following.current = true
    setUnread(0)
    end.current?.scrollIntoView({ block: 'end' })
  }
  const session = useRef<Session | null>(null)
  const timeout = useRef<number>(0)
  function info(text: string) {
    clearTimeout(timeout.current)
    setNotice(text)
    sounds.play(text.includes('скопирован') ? 'saved' : 'error')
    timeout.current = window.setTimeout(() => setNotice(''), 5000)
  }
  const [capture] = useState(
    () =>
      new Capture((t) => {
        setLocal(t)
        session.current?.update(t)
      }, info),
  )
  useEffect(() => {
    if (chat && (following.current || messages.at(-1)?.author === self)) latest()
  }, [chat, messages, self])
  useEffect(() => {
    const close = () => {
      session.current?.close()
      capture.clear()
    }
    window.addEventListener('beforeunload', close)
    return () => window.removeEventListener('beforeunload', close)
  }, [])

  usePushToTalk(capture, local.mic, prefs, info)
  useFeedback(prefs, room, room ? local : previewTracks, deaf, members, unread)
  useEffect(() => {
    if (modal === 'settings') void access.refresh()
  }, [modal])

  function save(p: Preferences) {
    setPrefs(p)
    localStorage.setItem('preferences', JSON.stringify({ ...p, name: 'Гость' }))
    setModal(null)
    if (room) {
      capture.updateVoice(p, prefs)
      if (local.camera && p.camera !== prefs.camera) void capture.start('camera', p)
      if (!local.screen) setShare(p)
    } else {
      if (previewDevices.tracks.camera && p.camera !== prefs.camera)
        void previewDevices.start('camera', p)
      previewDevices.updateVoice(p, prefs)
    }
  }
  function leave() {
    session.current?.close()
    session.current = null
    capture.clear()
    setRoom(undefined)
    setBusy(false)
    setModal(null)
    setMembers([])
    setLocal({})
    setRemote({})
    setLatency({})
    setLevels({})
    setMessages([])
    setDraft('')
    setWatching([])
    setLayout('auto')
    pin('')
    setAudience({ screen: 0, music: 0 })
    setDeaf(false)
    following.current = true
    setChat(window.innerWidth > 900)
    chatOpen.current = window.innerWidth > 900
    setUnread(0)
    setNext(undefined)
  }
  function enter(
    r: Room,
    host: boolean,
    username: string,
    channel?: Channel,
    pass = '',
    preview?: Tracks,
  ) {
    if (session.current) return
    const nick = identity?.name || username.trim() || 'Гость'
    setPendingPassword('')
    setNotice('')
    setModal(null)
    setBusy(true)
    if (preview) capture.adopt(preview)
    const s = new Session(
      r,
      host,
      nick,
      {
        ready: (data, id) => {
          setRoom(data)
          if (preview) s.update(capture.tracks)
          setSelf(id)
          setBusy(false)
          save({ ...prefs, name: nick })
          setShare({ ...prefs })
          setSelected(channel ?? { id: 'remote', title: data.title })
        },
        info,
        error: (err) => {
          leave()
          info(err)
        },
        watching: setWatching,
        audience: setAudience,
        roster: (list) => {
          setMembers(list)
          pin((id) => (list.some((m) => m.id === id) ? id : ''))
          const valid = new Set(liveFeeds(list).map(feedKey))
          setLevels((old) =>
            Object.fromEntries(
              Object.entries(old).filter(
                ([key]) => valid.has(key) || list.some((m) => m.id === key),
              ),
            ),
          )
          setRemote((prev) =>
            Object.fromEntries(
              Object.entries(prev).filter(([id]) => list.some((m) => m.id === id)),
            ),
          )
        },
        message: (m) => {
          setMessages((prev) => [...prev.slice(-299), m])
          if (!chatOpen.current || !following.current) setUnread((n) => n + 1)
        },
        track: (id, key, t) => setRemote((prev) => ({ ...prev, [id]: { ...prev[id], [key]: t } })),
        latency: (id, rtt) =>
          setLatency((prev) => (prev[id] === rtt ? prev : { ...prev, [id]: rtt })),
      },
      identity,
      pass,
    )
    session.current = s
    void s.open().catch(() => {
      leave()
      info('Ошибка подключения')
    })
  }
  function create() {
    setName(prefs.name)
    setModal('create')
  }
  function connect(channel: Channel, nick = prefs.name, pass = '', preview?: Tracks) {
    if (room && selected.id === channel.id) return
    if (room && owner && members.length > 1) {
      setPendingPassword(pass)
      setNext(channel)
      setModal('leave')
      return
    }
    if (room) leave()
    enter({ title: channel.title, code: '' }, true, nick, channel, pass, preview)
  }
  async function addChannel(title: string, name: string, password: string) {
    try {
      const updated = await editChannel(title.trim())
      setCustom(updated)
      setModal(null)
      connect(updated[updated.length - 1], name, password)
    } catch (error) {
      info(String(error))
    }
  }
  function screen() {
    if (local.screen) capture.stop('screen')
    else setModal('share')
  }
  function toggle(slot: 'camera' | 'mic' | 'music') {
    if (local[slot]) capture.stop(slot)
    else if (slot === 'music') setModal('music')
    else if (room) void capture.start(slot, prefs)
  }
  const owner = members[0]?.id === self
  const get = (m: Member): Tracks => (m.id === self ? local : (remote[m.id] ?? {}))
  const [menu, setMenu] = useState<MenuAnchor>()
  const touchTimer = useRef<number | undefined>(undefined)
  const held = useRef(false)
  const cancelTouch = () => window.clearTimeout(touchTimer.current)
  useEffect(() => cancelTouch, [])
  const menuMember = members.find((m) => m.id === menu?.id)
  useEffect(() => {
    if (!room || modal || !menuMember) setMenu(undefined)
  }, [room, modal, menuMember?.id])
  function menuFor(id: string) {
    function show(trigger: HTMLElement, x?: number, y?: number) {
      const r = trigger.getBoundingClientRect()
      setMenu({ id, trigger, x: x ?? r.right + 6, y: y ?? r.top })
    }
    return {
      tabIndex: 0,
      'aria-haspopup': 'dialog' as const,
      onClick: (e: React.MouseEvent<HTMLElement>) => {
        e.stopPropagation()
        show(e.currentTarget)
      },
      onContextMenu: (e: React.MouseEvent<HTMLElement>) => {
        cancelTouch()
        e.preventDefault()
        e.stopPropagation()
        if (e.clientX || e.clientY) show(e.currentTarget, e.clientX, e.clientY)
        else show(e.currentTarget)
      },
      onKeyDown: (e: React.KeyboardEvent<HTMLElement>) => {
        if (e.target !== e.currentTarget) return
        if (
          e.key === 'Enter' ||
          e.key === ' ' ||
          e.key === 'ContextMenu' ||
          (e.key === 'F10' && e.shiftKey)
        ) {
          e.preventDefault()
          e.stopPropagation()
          show(e.currentTarget)
        }
      },
    }
  }
  const feeds = liveFeeds(members)
  const subscribed = (f: Feed) => watching.includes(feedKey(f))
  const playing = (m: Member, slot: 'screen' | 'music') =>
    feeds.find((f) => f.m.id === m.id && f.slot === slot && subscribed(f))
  const viewed = feeds.find((f) => f.slot === 'screen' && subscribed(f))
  const main = viewed?.m
  const screenTrack = main && get(main).screen
  const focused = layout === 'focus' || (layout === 'auto' && !!screenTrack)
  const target = focused
    ? pinned ||
      (screenTrack
        ? 'screen'
        : members.find((m) => m.id !== self && m.active.includes('camera'))?.id ||
          members.find((m) => m.id !== self)?.id ||
          self)
    : ''
  const tileCount = members.length + Number(!!screenTrack)
  const { gallery, remember } = useTileMotion(target, layout, tileCount)
  function changeLayout(mode: Layout) {
    if (mode !== layout || pinned) remember()
    sounds.play('switch')
    setLayout(mode)
    pin('')
  }
  function focusTile(id: string) {
    if (target === id) changeLayout('grid')
    else {
      remember()
      setLayout('focus')
      pin(id === 'screen' ? '' : id)
    }
  }
  function selectFeed(f: Feed) {
    if (f.m.id === self) {
      capture.stop(f.slot)
      return
    }
    sounds.play(subscribed(f) ? 'quiet' : 'listen')
    session.current?.select(f.m.id, f.slot, f.token)
  }
  const currentMic = room ? local.mic : previewTracks.mic
  const sideControls = !compact && !collapsed
  const micMenu = <MicMenu p={prefs} set={save} mic={currentMic} devices={access.devices} />
  const controls = (
    <>
      <div className="quickPair">
        <button
          className={'icon ' + (!currentMic ? 'muted' : '')}
          aria-pressed={!!currentMic}
          aria-label="Микрофон"
          data-tip={
            currentMic
              ? prefs.ptt && !currentMic.enabled
                ? 'Рация · ' + prefs.hotkey
                : 'Выключить микрофон'
              : 'Включить микрофон'
          }
          data-transmitting={!!currentMic?.enabled}
          onClick={() => {
            if (room) toggle('mic')
            else if (currentMic) previewDevices.stop('mic')
            else void previewDevices.start('mic', prefs)
          }}
        >
          {currentMic ? <Mic /> : <MicOff />}
        </button>
        {micMenu}
      </div>
      <div className="quickPair">
        <button
          className={'icon ' + (deaf ? 'muted' : '')}
          data-tip={deaf ? 'Включить звук' : 'Выключить звук'}
          aria-label="Звук"
          aria-pressed={!deaf}
          onClick={() => setDeaf(!deaf)}
        >
          {deaf ? <HeadphoneOff /> : <Headphones />}
        </button>
        {sideControls &&
          typeof HTMLMediaElement.prototype.setSinkId === 'function' &&
          audioOptions(access.devices, 'audiooutput').length > 0 && (
            <Choice
              compact
              label="Устройство вывода"
              value={prefs.output}
              options={[systemDevice, ...audioOptions(access.devices, 'audiooutput')]}
              change={(output) => save({ ...prefs, output })}
            />
          )}
      </div>
    </>
  )
  const activeChannel = room ? selected : selected.id === 'remote' ? presets[0] : selected
  const Current = Volume2
  const toggleChat = () => {
    sounds.play('switch')
    following.current = true
    chatOpen.current = !chat
    setChat(!chat)
    setUnread(0)
  }
  const disconnect = () => {
    setNext(undefined)
    if (owner && members.length > 1) setModal('leave')
    else leave()
  }
  const join = () => {
    if (room && owner && members.length > 1) {
      info('Сначала завершите текущий звонок для всех участников')
      return
    }
    setName(prefs.name)
    setCode('')
    setModal('join')
  }
  const me = members.find((m) => m.id === self)
  const nick = me?.name ?? prefs.name
  return (
    <>
      <Tooltips />
      <div
        className={'workspace ' + (dark ? 'graphite' : 'chalk') + (collapsed ? ' collapsed' : '')}
      >
        <section className="sidebar">
          <div className="brand">
            <Logo />
            <span>ZParty</span>
            <button
              className="icon fold"
              aria-label="Скрыть каналы"
              data-tip="Скрыть каналы"
              onClick={() => collapse(true)}
            >
              <PanelLeft />
            </button>
          </div>
          <div className="channelList">
            <div className="groupTitle">
              Каналы
              <button
                className="icon"
                data-tip="Создать канал"
                aria-label="Создать канал"
                onClick={() => create()}
              >
                <Plus />
              </button>
            </div>
            {[
              ...[...presets, ...custom].filter(
                (c) => !room || selected.id !== 'remote' || c.title !== room.title,
              ),
              ...(room && !owner && selected.id === 'remote' ? [selected] : []),
            ].map((c) => {
              const Icon = Volume2
              const current = c.id === activeChannel.id
              return (
                <div key={c.id}>
                  <div className={'channel ' + (current ? 'chosen' : '')}>
                    <button onClick={() => connect(c)}>
                      <Icon />
                      <span>{c.title}</span>
                    </button>
                    {current && room ? (
                      <button
                        className="icon"
                        aria-label="Пригласить в канал"
                        onClick={() => (setNotice(''), setModal('invite'))}
                      >
                        <UserPlus />
                      </button>
                    ) : (
                      custom.includes(c) && (
                        <button
                          className="icon del"
                          aria-label="Удалить канал"
                          onClick={() => {
                            setRemove(c)
                            setModal('remove')
                          }}
                        >
                          <Trash2 />
                        </button>
                      )
                    )}
                  </div>
                  {current && room && (
                    <div className="memberList">
                      {members.map((m) => (
                        <div
                          key={m.id}
                          {...menuFor(m.id)}
                          data-member={m.id}
                          data-screen={!!m.streams.screen}
                          data-music={!!m.streams.music}
                          data-tip={
                            m.streams.screen || m.streams.music ? 'Управление эфиром' : undefined
                          }
                        >
                          <Avatar person={m} />
                          <span title={m.tag ? '@' + m.login + ' · ' + m.tag : 'Гость'}>
                            {m.name}
                          </span>
                          {(m.streams.screen || m.streams.music) && (
                            <i
                              className="liveBadge"
                              title={[
                                m.streams.screen && 'Трансляция',
                                m.streams.music && (m.computer ? 'Звук компьютера' : 'Репетиция'),
                              ]
                                .filter(Boolean)
                                .join(' · ')}
                            >
                              В эфире
                            </i>
                          )}
                          {!m.active.includes('mic') && <MicOff />}
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )
            })}
            {room && (
              <>
                <div className="divider" />
                <button className="sideJoin" onClick={join}>
                  <LogIn />
                  Войти по коду
                </button>
              </>
            )}
          </div>
          <div className="profileBar">
            <button
              className="me"
              aria-label="Профиль"
              data-tip={
                identity ? '@' + identity.login + ' · ' + identity.tag : 'Вход и регистрация'
              }
              onClick={() => setModal('account')}
            >
              <Avatar person={identity ?? me ?? profile({ name: nick })} />
              <span>{nick}</span>
            </button>
            {sideControls && controls}
            <button
              className="icon"
              aria-label="Настройки"
              data-tip="Настройки"
              onClick={() => setModal('settings')}
            >
              <SettingsIcon />
            </button>
          </div>
        </section>
        <section className="content">
          <header>
            {collapsed && (
              <button
                className="icon unfold"
                data-tip="Показать каналы"
                aria-label="Показать каналы"
                onClick={() => collapse(false)}
              >
                <PanelLeft />
              </button>
            )}
            <div className="roomName">
              {room ? (
                <span
                  className="led"
                  title={
                    local.mic && prefs.ptt
                      ? local.mic.enabled
                        ? 'В эфире'
                        : prefs.hotkey
                      : 'Подключено'
                  }
                />
              ) : (
                <Current />
              )}
              <b>{activeChannel.title}</b>
              {room?.protected && <LockKeyhole />}
            </div>
            {!room && !identity && (
              <button
                className="invite"
                data-tip="Войти в аккаунт"
                onClick={() => setModal('account')}
              >
                <UserPlus />
                Войти в аккаунт
              </button>
            )}
            {room && (
              <>
                <span
                  className="count"
                  title={collapsed ? 'Показать участников' : 'Участники'}
                  {...(collapsed
                    ? {
                        role: 'button',
                        tabIndex: 0,
                        onClick: () => collapse(false),
                        onKeyDown: (e: React.KeyboardEvent) => {
                          if (e.key === 'Enter' || e.key === ' ') {
                            e.preventDefault()
                            collapse(false)
                          }
                        },
                      }
                    : {})}
                >
                  <Users />
                  {members.length}
                </span>
                <button
                  className="invite"
                  data-tip="Пригласить по ссылке или коду"
                  onClick={() => (setNotice(''), setModal('invite'))}
                >
                  <UserPlus />
                  Пригласить
                </button>
                <LayoutSwitch focused={focused} select={changeLayout} />
                <button
                  aria-label="Чат"
                  aria-expanded={chat}
                  data-tip={
                    unread ? 'Новых сообщений: ' + unread : chat ? 'Скрыть чат' : 'Открыть чат'
                  }
                  className={'icon ' + (chat ? 'lit ' : '') + (unread ? 'unread' : '')}
                  onClick={toggleChat}
                >
                  <MessageSquare />
                  {!!unread && !chat && (
                    <span className="badge">{unread > 99 ? '99+' : unread}</span>
                  )}
                </button>
              </>
            )}
          </header>
          {!room ? (
            !busy && (
              <Lobby
                prefs={prefs}
                nick={nick}
                identity={identity}
                preview={previewDevices}
                micMenu={sideControls ? null : micMenu}
                tracks={previewTracks}
                reset={() => {
                  previewDevices.clear()
                  setPreviewTracks({})
                }}
                settings={() => setModal('settings')}
                join={(guest) => {
                  join()
                  setName(guest)
                }}
                saveName={(name) => setPrefs((old) => ({ ...old, name }))}
                connect={(name, tracks) => connect(activeChannel, name, '', tracks)}
              />
            )
          ) : (
            <main className="call">
              <div className="meeting">
                <div
                  ref={gallery}
                  onContextMenu={(e) => {
                    if (main && e.target instanceof Element && e.target.closest('.stage'))
                      menuFor(main.id).onContextMenu(e)
                  }}
                  data-count={tileCount}
                  className={'people ' + (focused ? 'focus' : 'grid')}
                  style={{ '--thumbs': Math.max(1, tileCount - 1) } as CSSProperties}
                >
                  {viewed && main && screenTrack && (
                    <Screen
                      key={main.streams.screen}
                      volume={levels[feedKey(viewed)] ?? 1}
                      adjust={(value) => setLevels((old) => ({ ...old, [feedKey(viewed)]: value }))}
                      track={screenTrack}
                      featured={target === 'screen'}
                      focus={() => focusTile('screen')}
                      name={main.name}
                      source={surfaceName(main.surface)}
                      sound={main.active.includes('system') ? get(main).system : undefined}
                      master={deaf ? 0 : prefs.volume}
                      output={prefs.output}
                    />
                  )}
                  {members.map((m) => {
                    const mine = self === m.id,
                      musicFeed = playing(m, 'music'),
                      t = get(m),
                      level = levels[m.id] ?? 1
                    return (
                      <div
                        className={'person' + (target === m.id ? ' featured' : '')}
                        key={m.id}
                        onPointerDown={(e) => {
                          held.current = false
                          if (
                            e.pointerType !== 'touch' ||
                            (e.target instanceof Element && e.target.closest('button,input'))
                          )
                            return
                          cancelTouch()
                          const trigger = e.currentTarget,
                            x = e.clientX,
                            y = e.clientY
                          touchTimer.current = window.setTimeout(() => {
                            if (!trigger.isConnected) return
                            held.current = true
                            setMenu({ id: m.id, trigger, x, y })
                          }, 480)
                        }}
                        onPointerUp={cancelTouch}
                        onPointerCancel={cancelTouch}
                        onPointerLeave={cancelTouch}
                        onClickCapture={(e) => {
                          if (held.current) {
                            e.preventDefault()
                            e.stopPropagation()
                            held.current = false
                          }
                        }}
                        onContextMenu={menuFor(m.id).onContextMenu}
                        style={{ '--tint': m.color } as CSSProperties}
                        onClick={(e) => {
                          if (
                            e.target instanceof Element &&
                            !e.target.closest('button,label,input') &&
                            tileCount > 1
                          )
                            focusTile(m.id)
                        }}
                      >
                        {tileCount > 1 && (
                          <PinTile
                            name={m.name}
                            selected={target === m.id}
                            change={() => focusTile(m.id)}
                          />
                        )}
                        {m.active.includes('camera') && t.camera ? (
                          <Player track={t.camera} video />
                        ) : (
                          <Avatar person={m} />
                        )}
                        {!mine && m.active.includes('mic') && t.mic && (
                          <Player
                            track={t.mic}
                            volume={deaf ? 0 : level * prefs.volume}
                            output={prefs.output}
                          />
                        )}
                        {!mine && musicFeed && t.music && m.active.includes('music') && (
                          <Player
                            key={feedKey(musicFeed)}
                            track={t.music}
                            volume={deaf ? 0 : (levels[feedKey(musicFeed)] ?? 1) * prefs.volume}
                            output={prefs.output}
                          />
                        )}
                        {!mine && latency[m.id] != null && (
                          <span className="ping" title="Время прохождения сигнала туда и обратно">
                            <Signal />
                            {latency[m.id]} мс RTT
                          </span>
                        )}
                        <div className="who" {...menuFor(m.id)} aria-label={'Действия · ' + m.name}>
                          {m.active.includes('mic') ? <Mic /> : <MicOff />}
                          <span>
                            {m.name}
                            {mine ? ' (вы)' : ''}
                          </span>
                          {m.active.includes('music') && <AudioLines />}
                          {m.active.includes('screen') && <Monitor />}
                        </div>
                        {mine && (local.music || local.mic) && (
                          <Meter track={(local.music || local.mic)!} />
                        )}
                        {!mine && m.active.includes('mic') && t.mic && (
                          <VoiceActivity track={t.mic} />
                        )}
                      </div>
                    )
                  })}
                </div>
                <footer>
                  <div className="dock">
                    {!sideControls && controls}
                    <button
                      className={'icon ' + (local.camera ? 'on' : '')}
                      onClick={() => toggle('camera')}
                      aria-label="Камера"
                      aria-pressed={!!local.camera}
                      data-tip={local.camera ? 'Выключить камеру' : 'Включить камеру'}
                    >
                      {local.camera ? <Video /> : <VideoOff />}
                    </button>
                    <i className="dockRule" />
                    <button
                      aria-label={local.screen ? 'Остановить' : 'Трансляция'}
                      className={local.screen ? 'on' : ''}
                      onClick={screen}
                      data-tip={
                        local.screen
                          ? 'Остановить трансляцию'
                          : 'Показать игру, окно приложения или весь экран'
                      }
                    >
                      <MonitorUp />
                      <span>{local.screen ? 'Остановить' : 'Трансляция'}</span>
                    </button>
                    {local.screen && (
                      <button
                        className="gear"
                        onClick={() => setModal('quality')}
                        aria-label="Качество трансляции"
                        data-tip="Качество трансляции"
                      >
                        <Settings2 />
                      </button>
                    )}
                    <button
                      aria-label={local.music ? 'Завершить пати' : 'Пати'}
                      data-tip={
                        local.music
                          ? 'Завершить пати'
                          : 'Передать звук компьютера или начать репетицию'
                      }
                      className={local.music ? 'on' : ''}
                      onClick={() => toggle('music')}
                    >
                      <AudioLines />
                      <span>{local.music ? 'Завершить пати' : 'Пати'}</span>
                    </button>
                    <button
                      className="danger"
                      onClick={disconnect}
                      aria-label="Выйти"
                      data-tip="Выйти из канала"
                    >
                      <PhoneOff />
                    </button>
                  </div>
                </footer>
              </div>
              {chat && (
                <aside>
                  <div className="row">
                    <h3>Чат</h3>
                    <button className="icon" aria-label="Скрыть чат" onClick={toggleChat}>
                      <X />
                    </button>
                  </div>
                  <div
                    className="messages"
                    onScroll={(e) => {
                      const el = e.currentTarget
                      following.current = el.scrollHeight - el.scrollTop - el.clientHeight < 38
                      if (following.current && unread) setUnread(0)
                    }}
                  >
                    {!messages.length && (
                      <div className="noMessages">
                        <MessageSquare />
                        <span>Пока нет сообщений</span>
                      </div>
                    )}
                    {messages.map((m, i) => {
                      const prev = messages[i - 1]
                      const grouped =
                        prev?.author === m.author &&
                        prev.name === m.name &&
                        m.time - prev.time < 120000
                      return (
                        <article className={grouped ? 'followup' : ''} key={m.time + ':' + i}>
                          {!grouped && <Avatar person={m} />}
                          <div>
                            {!grouped && (
                              <>
                                <b>{m.name}</b>
                                <time>
                                  {new Date(m.time).toLocaleTimeString('ru-RU', {
                                    hour: '2-digit',
                                    minute: '2-digit',
                                  })}
                                </time>
                              </>
                            )}
                            <MessageBody body={m.body} gif={m.gif} />
                          </div>
                        </article>
                      )
                    })}
                    <div ref={end} />
                  </div>
                  {!!unread && (
                    <button className="jumpLatest" onClick={latest}>
                      <ArrowDown /> Новые сообщения · {unread}
                    </button>
                  )}
                  <Composer
                    draft={draft}
                    edit={setDraft}
                    send={(body, gif) => {
                      session.current?.send({ type: 'chat', body, gif })
                      sounds.play('sent')
                    }}
                  />
                </aside>
              )}
            </main>
          )}
        </section>
        {room && menu && menuMember && !modal && (
          <MemberMenu
            key={menu.id}
            anchor={menu}
            member={menuMember}
            close={() => setMenu(undefined)}
            remote={remote}
            latency={latency}
            self={self}
            audience={audience}
            watching={watching}
            toggle={selectFeed}
            volume={levels}
            adjust={(key, value) => setLevels((old) => ({ ...old, [key]: value }))}
            pin={() => focusTile(menu.id)}
            pinned={target === menu.id}
          />
        )}
      </div>
      {busy ? (
        <Dialog title="Подключаемся…" close={leave}>
          <button onClick={leave}>Отмена</button>
        </Dialog>
      ) : (
        modal && (
          <Dialog
            title={
              {
                account: identity ? 'Мой профиль' : 'Аккаунт ZParty',
                create: 'Создать канал',
                invite: 'Пригласить в канал',
                remove: 'Удалить канал?',
                join: 'Войти по коду',
                settings: '',
                quality: 'Качество трансляции',
                share: 'Трансляция',
                music: 'Пати',
                leave: 'Закрыть канал?',
              }[modal]
            }
            close={() => setModal(null)}
          >
            {modal === 'account' ? (
              <Account
                identity={identity}
                guest={profile({ name: nick })}
                apply={(p, user) => {
                  setIdentity(user)
                  save({ ...prefs, name: p.name })
                  void session.current?.changeIdentity(p.name, user)
                }}
              />
            ) : modal === 'invite' && room ? (
              <div className="inviteBody">
                {selectableServer && session.current?.server && (
                  <small style={{ overflowWrap: 'anywhere' }}>
                    Перед входом выберите в настройках «Сервер» и укажите {session.current.server}
                  </small>
                )}
                <small>
                  Отправьте ссылку друзьям или попросите их нажать «Войти по коду». Приглашение
                  действует до конца звонка.
                </small>
                <button
                  title="Скопировать код"
                  onClick={async () => {
                    try {
                      await navigator.clipboard.writeText(pretty(room.code))
                      info('Код скопирован')
                    } catch {
                      info('Скопируйте код вручную')
                    }
                  }}
                >
                  {pretty(room.code)}
                  <Copy />
                </button>
                <button
                  className="primary"
                  onClick={async () => {
                    try {
                      await navigator.clipboard.writeText(webUrl + '#' + pretty(room.code))
                      info('Ссылка скопирована')
                    } catch {
                      info('Буфер обмена недоступен')
                    }
                  }}
                >
                  Скопировать ссылку
                </button>
                {room.protected && <small>Пароль сообщите отдельно.</small>}
              </div>
            ) : modal === 'remove' && remove ? (
              <>
                <p>{remove.title}</p>
                <button
                  className="danger"
                  onClick={async () => {
                    try {
                      setCustom(await editChannel(undefined, remove.id))
                      if (selected.id === remove.id) setSelected(presets[0])
                      setModal(null)
                    } catch (e) {
                      info(String(e))
                    }
                  }}
                >
                  Удалить
                </button>
              </>
            ) : modal === 'settings' ? (
              <Settings
                prefs={prefs}
                save={save}
                close={() => setModal(null)}
                dark={dark}
                theme={(value) => {
                  setDark(value)
                  localStorage.setItem('zparty.dark', JSON.stringify(value))
                }}
                testing={(on) => capture.monitor(on)}
              />
            ) : modal === 'music' ? (
              <PartyPicker
                sharingSound={!!local.system}
                input={prefs.music}
                start={(id, stream) => {
                  const next = stream ? prefs : { ...prefs, music: id }
                  save(next)
                  void capture.start('music', next, stream)
                }}
              />
            ) : modal === 'leave' ? (
              <>
                <p>Остальные участники тоже отключатся.</p>
                <button
                  className="danger"
                  onClick={() => {
                    leave()
                    if (next)
                      enter(
                        { title: next.title, code: '' },
                        true,
                        prefs.name,
                        next,
                        pendingPassword,
                      )
                  }}
                >
                  Закрыть для всех
                </button>
              </>
            ) : modal === 'quality' ? (
              <ScreenPicker
                initial={share}
                live
                start={async (p) => {
                  const track = local.screen
                  if (!track) {
                    setModal(null)
                    return
                  }
                  try {
                    await changeQuality(track, p)
                    if (capture.tracks.screen !== track) return
                    await session.current?.refreshScreen()
                    setShare(p)
                    setModal(null)
                  } catch {
                    info('Система не разрешила сменить качество. Попробуйте перезапустить показ.')
                  }
                }}
              />
            ) : modal === 'share' ? (
              <ScreenPicker
                initial={share}
                start={(p, stream) => {
                  if (!stream) return
                  setModal(null)
                  setShare(p)
                  void capture.start('screen', p, stream)
                }}
              />
            ) : (
              <ChannelForm
                create={modal === 'create'}
                guest={identity ? undefined : name}
                code={code}
                accept={(key, nick, pass) => {
                  if (modal === 'create') void addChannel(key, nick, pass)
                  else {
                    if (room) leave()
                    enter({ title: '', code: key }, false, nick, undefined, pass)
                  }
                }}
              />
            )}
            {notice && (
              <p className={notice.includes('скопирован') ? 'success' : 'warn'}>{notice}</p>
            )}
          </Dialog>
        )
      )}
      {notice && !modal && (
        <div role="status" className="toast" onClick={() => setNotice('')}>
          {notice}
        </div>
      )}
    </>
  )
}
const root = document.getElementById('root')!
startClient({ module_or_path: clientUrl })
  .then(() => createRoot(root).render(<App />))
  .catch(() => {
    root.textContent = 'Не удалось загрузить ZParty. Обновите страницу.'
  })
