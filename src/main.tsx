import { Composer, MessageBody } from './Composer'
import { LayoutSwitch, PinTile, useTileMotion, type Layout } from './Layout'
import { changeQuality, surfaceName } from './stream'
import { VoiceSettings, usePushToTalk } from './Voice'
import { Screen, ScreenPicker } from './Screen'
import { useEffect, useRef, useState, type ReactNode, type CSSProperties } from 'react'
import { createRoot } from 'react-dom/client'
import {
  AudioLines,
  Copy,
  DoorOpen,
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
  Music2,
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
import { Broadcasts, feedKey, liveFeeds, MusicPicker, type Feed } from './Broadcasts'
import { channels, editChannel, type Channel } from './native'
import { ChannelMark, Logo } from './art'
import { Account, Avatar } from './Account'
import { profile, type Identity } from './identity'
import { Session, micReceivers, type Member, type Room, type Tracks, type Message } from './rtc'
import { Capture, defaults, type Preferences, audioSettings } from './media'

const presets: Channel[] = [{ id: 'default', title: 'Общая' }]
const webUrl = 'https://tim-peyote.github.io/Zparty/'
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
const clean = (code: string) => code.toUpperCase().replace(/[-\s]/g, '')
function Dialog({ title, close, children }: { title: string; close: () => void; children: ReactNode }) {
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
        <div className="row">
          <h2>{title}</h2>
          <button className="icon" aria-label="Закрыть" onClick={close}>
            <X />
          </button>
        </div>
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
    // RTP audio levels avoid opening an AudioContext per remote participant.
    const receiver = micReceivers.get(track)
    if (!receiver?.getSynchronizationSources) return
    let until = 0
    const timer = setInterval(() => {
      const sample = receiver.getSynchronizationSources()[0]
      const now = performance.now()
      if (sample && now - sample.timestamp < 300 && (sample.audioLevel ?? 0) > 0.018) until = now + 320
      marker.current?.classList.toggle('speaking', now < until)
    }, 100)
    return () => clearInterval(timer)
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

function Settings({ prefs, save }: { prefs: Preferences; save: (p: Preferences) => void }) {
  const [p, set] = useState(prefs)
  const [devices, setDevices] = useState<MediaDeviceInfo[]>([])
  const [test, setTest] = useState<MediaStreamTrack>()
  const [error, setError] = useState('')
  const open = useRef(true)
  useEffect(() => {
    const scan = () =>
      navigator.mediaDevices
        .enumerateDevices()
        .then(setDevices)
        .catch(() => setError('Список устройств недоступен'))
    void scan()
    navigator.mediaDevices.addEventListener('devicechange', scan)
    return () => {
      open.current = false
      navigator.mediaDevices.removeEventListener('devicechange', scan)
    }
  }, [])
  useEffect(() => () => test?.stop(), [test])
  async function check(music = false) {
    setTest(undefined)
    setError('')
    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          ...audioSettings(music ? p.music : p.mic, music, p.noise),
          ...(!music ? { echoCancellation: p.echo, autoGainControl: p.agc } : {}),
        },
      })
      const t = stream.getAudioTracks()[0]
      if (!open.current) {
        t.stop()
        return
      }
      setTest(t)
      setDevices(await navigator.mediaDevices.enumerateDevices())
    } catch {
      setError('Проверьте доступ к микрофону в настройках системы')
    }
  }
  const selector = (key: 'mic' | 'music' | 'output', label: string) => (
    <label>
      {label}
      <select
        value={p[key]}
        onChange={(e) => {
          setTest(undefined)
          set({ ...p, [key]: e.target.value })
        }}
      >
        <option value="">{key === 'music' ? 'Не выбран' : 'Системное устройство'}</option>
        {devices
          .filter(
            (d) =>
              d.deviceId &&
              d.kind === (key === 'output' ? 'audiooutput' : 'audioinput') &&
              d.deviceId !== 'default',
          )
          .map((d, i) => (
            <option key={d.deviceId} value={d.deviceId}>
              {d.label || 'Устройство ' + (i + 1)}
            </option>
          ))}
      </select>
    </label>
  )
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        save({ ...p, name: p.name.trim() || 'Гость' })
      }}
    >
      {selector('mic', 'Микрофон')}
      {selector('output', 'Динамики или наушники')}
      <VoiceSettings p={p} set={set} />
      {selector('music', 'Вход секвенсора · стерео')}
      <small>
        Направьте мастер-выход DAW на Loopback аудиоинтерфейса или виртуальный кабель и выберите его
        здесь. Для музыки обработка отключена.
      </small>
      <div className="row tests">
        <button type="button" onClick={() => check()}>
          <Mic />
          Проверить микрофон
        </button>
        {p.music && (
          <button type="button" onClick={() => check(true)}>
            Проверить DAW
          </button>
        )}
      </div>
      {test && (
        <div className="row">
          <Meter track={test} />
          <button type="button" className="icon" onClick={() => setTest(undefined)}>
            <X />
          </button>
        </div>
      )}
      {error && <small className="warn">{error}</small>}
      <button className="primary">Сохранить</button>
    </form>
  )
}

function App() {
  const [prefs, setPrefs] = useState<Preferences>(() => ({ ...defaults, ...read('preferences', {}) }))
  const [custom, setCustom] = useState<Channel[]>([])
  const [selected, setSelected] = useState<Channel>(presets[0])
  const [remove, setRemove] = useState<Channel>()
  const [next, setNext] = useState<Channel>()
  const [unread, setUnread] = useState(false)
  const chatOpen = useRef(window.innerWidth > 900)
  useEffect(() => {
    void channels()
      .then(setCustom)
      .catch(() => info('Не удалось загрузить каналы'))
  }, [])
  const [modal, setModal] = useState<Modal>(null)
  const [name, setName] = useState(prefs.name)
  const [title, setTitle] = useState('')
  const [identity, setIdentity] = useState<Identity>()
  const [password, setPassword] = useState('')
  const [pendingPassword, setPendingPassword] = useState('')
  useEffect(() => {
    const invite = clean(location.hash.slice(1))
    if (/^[A-HJ-NP-Z2-9]{16}$/.test(invite)) {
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
  const session = useRef<Session | null>(null)
  const timeout = useRef<number>(0)
  function info(text: string) {
    clearTimeout(timeout.current)
    setNotice(text)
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
    void end.current?.scrollIntoView()
  }, [chat, messages])
  useEffect(() => {
    const close = () => {
      session.current?.close()
      capture.clear()
    }
    window.addEventListener('beforeunload', close)
    return () => window.removeEventListener('beforeunload', close)
  }, [])

  usePushToTalk(capture, local.mic, prefs, info)
  function save(p: Preferences) {
    setPrefs(p)
    localStorage.setItem('preferences', JSON.stringify({ ...p, name: 'Гость' }))
    setModal(null)
    if (room) {
      if (local.mic) {
        if (p.ptt !== prefs.ptt) capture.gate(!p.ptt)
        if (
          p.mic !== prefs.mic ||
          p.noise !== prefs.noise ||
          p.echo !== prefs.echo ||
          p.agc !== prefs.agc
        )
          void capture.start('mic', p)
      }
      if (local.music && p.music !== prefs.music) capture.stop('music')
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
    setChat(window.innerWidth > 900)
    chatOpen.current = window.innerWidth > 900
    setUnread(false)
    setNext(undefined)
  }
  function enter(r: Room, host: boolean, username: string, channel?: Channel, pass = '') {
    if (session.current) return
    const nick = identity?.name || username.trim() || 'Гость'
    setPassword('')
    setPendingPassword('')
    setNotice('')
    setModal(null)
    setBusy(true)
    const s = new Session(
      r,
      host,
      nick,
      {
        ready: (data, id) => {
          setRoom(data)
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
        audience: setAudience,
        roster: (list) => {
          setMembers(list)
          pin((id) => (list.some((m) => m.id === id) ? id : ''))
          const valid = new Set(liveFeeds(list).map(feedKey))
          setWatching((prev) => prev.filter((key) => valid.has(key)))
          setRemote((prev) =>
            Object.fromEntries(Object.entries(prev).filter(([id]) => list.some((m) => m.id === id))),
          )
        },
        message: (m) => {
          setMessages((prev) => [...prev.slice(-299), m])
          if (!chatOpen.current) setUnread(true)
        },
        track: (id, key, t) => setRemote((prev) => ({ ...prev, [id]: { ...prev[id], [key]: t } })),
        latency: (id, rtt) => setLatency((prev) => (prev[id] === rtt ? prev : { ...prev, [id]: rtt })),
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
    setPassword('')
    setTitle('')
    setName(prefs.name)
    setModal('create')
  }
  function connect(channel: Channel, nick = prefs.name, pass = '') {
    if (room && selected.id === channel.id) return
    if (room && owner && members.length > 1) {
      setPendingPassword(pass)
      setNext(channel)
      setModal('leave')
      return
    }
    if (room) leave()
    enter({ title: channel.title, code: '' }, true, nick, channel, pass)
  }
  async function addChannel() {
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
  const feeds = liveFeeds(members)
  const subscribed = (f: Feed) => watching.includes(feedKey(f))
  const playing = (m: Member, slot: 'screen' | 'music') =>
    feeds.find((f) => f.m.id === m.id && f.slot === slot && subscribed(f))
  const main = feeds.find((f) => f.slot === 'screen' && subscribed(f))?.m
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
  const { gallery, remember } = useTileMotion(target, layout)
  function changeLayout(mode: Layout) {
    if (mode !== layout || pinned) remember()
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
    const enable = !subscribed(f)
    const update = (item: Feed, enabled: boolean) =>
      session.current?.send({
        type: 'subscribe',
        to: item.m.id,
        slot: item.slot,
        token: item.token,
        enabled,
      })
    const next = feeds.filter((item) => {
      if (!subscribed(item) || feedKey(item) === feedKey(f)) return false
      if (enable && item.slot === 'screen' && f.slot === 'screen') {
        update(item, false)
        return false
      }
      return true
    })
    update(f, enable)
    if (enable) next.push(f)
    setWatching(next.map(feedKey))
  }
  const activeChannel = room ? selected : selected.id === 'remote' ? presets[0] : selected
  const Current = Volume2
  const toggleChat = () => {
    chatOpen.current = !chat
    setChat(!chat)
    setUnread(false)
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
    setPassword('')
    setCode('')
    setModal('join')
  }
  const me = members.find((m) => m.id === self)
  const nick = me?.name ?? prefs.name
  return (
    <>
      <div className="workspace">
        <section className="sidebar">
          <div className="brand">
            <Logo />
            ZParty
          </div>
          <div className="channelList">
            <div className="groupTitle">
              Голосовые каналы
              <button
                className="icon"
                title="Создать канал"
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
                        title="Пригласить в канал"
                        onClick={() => (setNotice(''), setModal('invite'))}
                      >
                        <UserPlus />
                      </button>
                    ) : (
                      custom.includes(c) && (
                        <button
                          className="icon del"
                          title="Удалить канал"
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
                        <div key={m.id}>
                          <Avatar person={m} />
                          <span title={m.tag ? '@' + m.login + ' · ' + m.tag : 'Гость'}>{m.name}</span>
                          {m.active.includes('screen') && <Monitor />}
                          {m.active.includes('music') && <AudioLines />}
                          {!m.active.includes('mic') && <MicOff />}
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )
            })}
            <div className="divider" />
            <button className="sideJoin" onClick={join}>
              <LogIn />
              Войти по коду
            </button>
          </div>
          {room && (
            <div className="connection">
              <div>
                <b>
                  <Signal />
                  Подключено
                </b>
                <small>
                  {local.mic && prefs.ptt ? (local.mic.enabled ? 'В эфире' : prefs.hotkey) : room.title}
                </small>
              </div>
              <button className="icon" onClick={disconnect} title="Отключиться">
                <PhoneOff />
              </button>
            </div>
          )}
          <div className="profileBar">
            <button
              className="me"
              aria-label="Профиль"
              title={identity ? '@' + identity.login + ' · ' + identity.tag : 'Вход и регистрация'}
              onClick={() => setModal('account')}
            >
              <Avatar person={identity ?? me ?? profile({ name: nick })} />
              <span>{nick}</span>
            </button>
            <button
              className={'icon ' + (!local.mic ? 'muted' : '')}
              disabled={!room}
              aria-label="Микрофон"
              title={local.mic ? 'Выключить микрофон' : 'Включить микрофон'}
              onClick={() => toggle('mic')}
            >
              {local.mic ? <Mic /> : <MicOff />}
            </button>
            <button
              className={'icon ' + (deaf ? 'muted' : '')}
              disabled={!room}
              title={deaf ? 'Включить звук' : 'Выключить звук'}
              aria-label="Звук"
              onClick={() => setDeaf(!deaf)}
            >
              {deaf ? <HeadphoneOff /> : <Headphones />}
            </button>
            <button
              className="icon"
              aria-label="Настройки"
              title="Настройки"
              onClick={() => setModal('settings')}
            >
              <SettingsIcon />
            </button>
          </div>
        </section>
        <section className="content">
          <header>
            <div className="roomName">
              <Current />
              <b>{activeChannel.title}</b>
              {room?.protected && <LockKeyhole />}
            </div>
            {!room && !identity && (
              <button className="invite" onClick={() => setModal('account')}>
                <UserPlus />
                Войти в аккаунт
              </button>
            )}
            {room && (
              <>
                <span className="count">
                  <Users />
                  {members.length} / 6
                </span>
                <button className="invite" onClick={() => (setNotice(''), setModal('invite'))}>
                  <UserPlus />
                  Пригласить
                </button>
                <LayoutSwitch focused={focused} select={changeLayout} />
                <button
                  aria-label="Чат"
                  title="Чат канала"
                  className={'icon ' + (chat ? 'lit ' : '') + (unread ? 'unread' : '')}
                  onClick={toggleChat}
                >
                  <MessageSquare />
                </button>
              </>
            )}
          </header>
          {!room ? (
            <main className="standby">
              <ChannelMark />
              <h1>{activeChannel.title}</h1>
              <div className="entry">
                <button className="primary" onClick={() => connect(activeChannel)}>
                  <Headphones />
                  Подключиться
                </button>
                <button onClick={join}>
                  <DoorOpen />
                  Войти по коду
                </button>
              </div>
            </main>
          ) : (
            <main className="call">
              <div className="meeting">
                <Broadcasts
                  feeds={feeds}
                  self={self}
                  audience={audience}
                  watching={watching}
                  toggle={selectFeed}
                  volume={levels}
                  adjust={(key, value) => setLevels({ ...levels, [key]: value })}
                />
                <div
                  ref={gallery}
                  data-count={tileCount}
                  className={'people ' + (focused ? 'focus' : 'grid')}
                  style={{ '--thumbs': Math.max(1, tileCount - 1) } as CSSProperties}
                >
                  {main && screenTrack && (
                    <Screen
                      key={main.streams.screen}
                      track={screenTrack}
                      featured={target === 'screen'}
                      focus={() => focusTile('screen')}
                      name={main.name}
                      source={surfaceName(main.surface)}
                      sound={main.active.includes('system')}
                    />
                  )}
                  {members.map((m) => {
                    const mine = self === m.id,
                      t = get(m),
                      level = levels[m.id] ?? 1
                    return (
                      <div
                        className={'person' + (target === m.id ? ' featured' : '')}
                        key={m.id}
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
                        {!mine &&
                          (['music', 'system'] as const).map((s) => {
                            const feed = playing(m, s === 'system' ? 'screen' : 'music')
                            return (
                              feed &&
                              t[s] &&
                              m.active.includes(s) && (
                                <Player
                                  key={feedKey(feed)}
                                  track={t[s]}
                                  volume={deaf ? 0 : (levels[feedKey(feed)] ?? 1) * prefs.volume}
                                  output={prefs.output}
                                />
                              )
                            )
                          })}
                        {!mine && latency[m.id] != null && (
                          <span className="ping" title="Время прохождения сигнала туда и обратно">
                            <Signal />
                            {latency[m.id]} мс RTT
                          </span>
                        )}
                        {!mine && (
                          <label className="level">
                            <Volume2 />
                            <input
                              aria-label={'Громкость ' + m.name}
                              type="range"
                              min="0"
                              max="1"
                              step=".01"
                              value={level}
                              onChange={(e) => setLevels({ ...levels, [m.id]: Number(e.target.value) })}
                            />
                          </label>
                        )}
                        <div className="who">
                          {m.active.includes('mic') ? <Mic /> : <MicOff />}
                          {m.name}
                          {mine ? ' (вы)' : ''}
                          {m.active.includes('music') && <Music2 />}
                          {m.active.includes('screen') && <Monitor />}
                        </div>
                        {mine && (local.music || local.mic) && (
                          <Meter track={(local.music || local.mic)!} />
                        )}
                        {!mine && m.active.includes('mic') && t.mic && <VoiceActivity track={t.mic} />}
                      </div>
                    )
                  })}
                </div>
                <footer>
                  <button className={local.camera ? 'on' : ''} onClick={() => toggle('camera')}>
                    {local.camera ? <Video /> : <VideoOff />}Камера
                  </button>
                  <button
                    className={local.screen ? 'on' : ''}
                    onClick={screen}
                    title={
                      local.screen
                        ? 'Остановить трансляцию'
                        : 'Показать игру, окно приложения или весь экран'
                    }
                  >
                    <MonitorUp />
                    {local.screen ? 'Остановить' : 'Трансляция'}
                  </button>
                  {local.screen && (
                    <button
                      className="gear"
                      onClick={() => setModal('quality')}
                      aria-label="Качество трансляции"
                      title="Качество трансляции"
                    >
                      <Settings2 />
                    </button>
                  )}
                  <button className={local.music ? 'on' : ''} onClick={() => toggle('music')}>
                    <AudioLines />
                    {local.music ? 'Стоп · DAW' : 'Музыка'}
                  </button>
                  <button
                    className="danger"
                    onClick={disconnect}
                    aria-label="Выйти"
                    title="Выйти из канала"
                  >
                    <PhoneOff />
                  </button>
                </footer>
              </div>
              {chat && (
                <aside>
                  <div className="row">
                    <h3>Чат канала</h3>
                    <button className="icon" title="Скрыть чат" onClick={toggleChat}>
                      <X />
                    </button>
                  </div>
                  <div className="messages">
                    {!messages.length && (
                      <div className="noMessages">
                        <MessageSquare />
                        <span>Пока нет сообщений</span>
                      </div>
                    )}
                    {messages.map((m, i) => (
                      <article key={i}>
                        <Avatar person={m} />
                        <div>
                          <b>{m.name}</b>
                          <time>
                            {new Date(m.time).toLocaleTimeString('ru-RU', {
                              hour: '2-digit',
                              minute: '2-digit',
                            })}
                          </time>
                          <MessageBody body={m.body} gif={m.gif} />
                        </div>
                      </article>
                    ))}
                    <div ref={end} />
                  </div>
                  <Composer
                    draft={draft}
                    edit={setDraft}
                    send={(body, gif) => session.current?.send({ type: 'chat', body, gif })}
                  />
                </aside>
              )}
            </main>
          )}
        </section>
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
                settings: 'Голос и звук',
                quality: 'Качество трансляции',
                share: 'Трансляция',
                music: 'Музыкальный эфир',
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
                <small>
                  Передайте код тем, кого хотите видеть в канале. Он действует до конца звонка.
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
                      info('Код скопирован')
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
              <Settings prefs={prefs} save={save} />
            ) : modal === 'music' ? (
              <MusicPicker
                input={prefs.music}
                start={(id) => {
                  const next = { ...prefs, music: id }
                  save(next)
                  void capture.start('music', next)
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
                      enter({ title: next.title, code: '' }, true, prefs.name, next, pendingPassword)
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
              <form
                onSubmit={(e) => {
                  e.preventDefault()
                  if (modal === 'create') void addChannel()
                  else {
                    if (room) leave()
                    enter({ title: '', code: clean(code) }, false, name, undefined, password)
                  }
                }}
              >
                {modal === 'create' ? (
                  <>
                    <label>
                      Название канала
                      <input
                        maxLength={48}
                        value={title}
                        onChange={(e) => setTitle(e.target.value)}
                        placeholder="Новая комната"
                      />
                    </label>
                  </>
                ) : (
                  <label>
                    Код приглашения
                    <input
                      autoFocus
                      autoComplete="off"
                      maxLength={160}
                      value={code}
                      onChange={(e) => setCode(e.target.value.split('#').pop()!)}
                      placeholder="XXXX-XXXX-XXXX-XXXX"
                    />
                  </label>
                )}
                <label>
                  Пароль комнаты
                  <input
                    type="password"
                    autoComplete="off"
                    maxLength={128}
                    placeholder="Необязательно"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                  />
                </label>
                {!identity && (
                  <label>
                    Ваше имя
                    <input
                      maxLength={24}
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      placeholder="Гость"
                    />
                  </label>
                )}
                <small>Микрофон и камера при входе выключены.</small>
                <button
                  className="primary"
                  disabled={
                    modal === 'create' ? !title.trim() : !/^[A-HJ-NP-Z2-9]{16}$/.test(clean(code))
                  }
                >
                  {modal === 'create' ? 'Создать' : 'Войти'}
                </button>
              </form>
            )}
            {notice && <p className={notice === 'Код скопирован' ? 'success' : 'warn'}>{notice}</p>}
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
createRoot(document.getElementById('root')!).render(<App />)
