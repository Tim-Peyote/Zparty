import { useEffect, useRef, useState, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import {
  AudioLines,
  Check,
  Clapperboard,
  Copy,
  DoorOpen,
  Gamepad2,
  Headphones,
  HeadphoneOff,
  LockKeyhole,
  UserPlus,
  LogIn,
  Maximize,
  MessageSquare,
  Mic,
  MicOff,
  Monitor,
  MonitorUp,
  Music2,
  PhoneOff,
  Plus,
  Radio,
  Send,
  SettingsIcon,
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
import { Broadcasts, feedKey, liveFeeds, MusicPicker, type Feed } from './Broadcasts'
import { channels, editChannel, type Channel } from './native'
import { Logo } from './art'
import { Session, modes, type Mode, type Member, type Room, type Tracks, type Message } from './rtc'
import { Capture, defaults, type Preferences, audioSettings } from './media'

const types = {
  voice: { title: 'Общение', text: 'Голос и видео', Icon: Headphones },
  game: { title: 'Игры', text: 'Голосовой чат и трансляция до 60 FPS', Icon: Gamepad2 },
  cinema: { title: 'Кинозал', text: 'Совместный просмотр со звуком', Icon: Clapperboard },
  jam: { title: 'Репетиция', text: 'Живой звук из DAW и инструментов', Icon: AudioLines },
}
const presets: Channel[] = modes.map((mode) => ({ mode, id: mode, title: types[mode].title }))
type Modal = 'create' | 'join' | 'settings' | 'share' | 'music' | 'leave' | 'invite' | 'remove' | null
const read = <T,>(key: string, fallback: T): T => {
  try {
    return JSON.parse(localStorage.getItem(key) ?? 'null') ?? fallback
  } catch {
    return fallback
  }
}
const pretty = (code: string) => code.match(/.{1,4}/g)?.join('-') ?? ''
const clean = (code: string) => code.toUpperCase().replace(/[-\s]/g, '')
function Avatar({ name }: { name: string }) {
  return <span className="avatar">{name.trim().slice(0, 1).toUpperCase() || 'Г'}</span>
}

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
    if (!video && output && el.setSinkId) void el.setSinkId(output).catch(() => el.setSinkId(''))
    void el.play().catch(() => {})
    return () => {
      el.srcObject = null
    }
  }, [track, output, video])
  useEffect(() => {
    ref.current!.volume = volume
  }, [volume])
  return <video ref={ref} autoPlay playsInline muted={video} hidden={!video} />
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
      if (bar.current) bar.current.style.width = Math.min(100, level * 500) + '%'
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
        audio: audioSettings(music ? p.music : p.mic, music, p.noise),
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
      <label>
        Ваше имя
        <input value={p.name} onChange={(e) => set({ ...p, name: e.target.value })} maxLength={24} />
      </label>
      {selector('mic', 'Микрофон')}
      <label className="check">
        <input
          type="checkbox"
          checked={p.noise}
          onChange={(e) => set({ ...p, noise: e.target.checked })}
        />
        Шумоподавление микрофона
      </label>
      {selector('output', 'Динамики или наушники')}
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
  const chatOpen = useRef(true)
  useEffect(() => {
    void channels()
      .then(setCustom)
      .catch(() => info('Не удалось загрузить каналы'))
  }, [])
  const [modal, setModal] = useState<Modal>(null)
  const [name, setName] = useState(prefs.name)
  const [title, setTitle] = useState('')
  const [mode, setMode] = useState<Mode>('voice')
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState(false)
  const [room, setRoom] = useState<Room>()
  const [self, setSelf] = useState('')
  const [members, setMembers] = useState<Member[]>([])
  const [chat, setChat] = useState(true)
  const [messages, setMessages] = useState<Message[]>([])
  const [draft, setDraft] = useState('')
  const [local, setLocal] = useState<Tracks>({})
  const [remote, setRemote] = useState<Record<string, Tracks>>({})
  const [latency, setLatency] = useState<Record<string, number>>({})
  const [levels, setLevels] = useState<Record<string, number>>({})
  const [deaf, setDeaf] = useState(false)
  const [notice, setNotice] = useState('')
  const [share, setShare] = useState(prefs)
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

  function save(p: Preferences) {
    setPrefs(p)
    localStorage.setItem('preferences', JSON.stringify(p))
    setModal(null)
    if (room) {
      if (local.mic && (p.mic !== prefs.mic || p.noise !== prefs.noise))
        void capture.start('mic', p, room.mode)
      if (local.music && p.music !== prefs.music) capture.stop('music')
      if (p.name !== prefs.name) info('Новое имя появится при следующем входе')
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
    setAudience({ screen: 0, music: 0 })
    setDeaf(false)
    setChat(true)
    chatOpen.current = true
    setUnread(false)
    setNext(undefined)
  }
  function enter(r: Room, host: boolean, username: string, channel?: Channel) {
    if (session.current) return
    const nick = username.trim() || 'Гость'
    setNotice('')
    setModal(null)
    setBusy(true)
    const s = new Session(r, host, nick, {
      ready: (data, id) => {
        setRoom(data)
        setSelf(id)
        setBusy(false)
        save({ ...prefs, name: nick })
        setShare({ ...prefs, fps: data.mode === 'game' ? 60 : 30, system: data.mode === 'cinema' })
        setSelected(channel ?? { id: 'remote', mode: data.mode, title: data.title })
      },
      info,
      error: (err) => {
        leave()
        info(err)
      },
      audience: setAudience,
      roster: (list) => {
        setMembers(list)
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
    })
    session.current = s
    void s.open().catch(() => {
      leave()
      info('Ошибка подключения')
    })
  }
  function create(m: Mode) {
    setMode(m)
    setTitle('')
    setName(prefs.name)
    setModal('create')
  }
  function connect(channel: Channel, nick = prefs.name) {
    if (room && selected.id === channel.id) return
    if (room && owner && members.length > 1) {
      setNext(channel)
      setModal('leave')
      return
    }
    if (room) leave()
    enter({ mode: channel.mode, title: channel.title, code: '' }, true, nick, channel)
  }
  async function addChannel() {
    try {
      const updated = await editChannel(mode, title.trim())
      setCustom(updated)
      setModal(null)
      connect(updated[updated.length - 1], name)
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
    else if (room) void capture.start(slot, prefs, room.mode)
  }
  const owner = members[0]?.id === self
  const get = (m: Member): Tracks => (m.id === self ? local : (remote[m.id] ?? {}))
  const feeds = liveFeeds(members)
  const subscribed = (f: Feed) => watching.includes(feedKey(f))
  const playing = (m: Member, slot: 'screen' | 'music') =>
    feeds.find((f) => f.m.id === m.id && f.slot === slot && subscribed(f))
  const main = feeds.find((f) => f.slot === 'screen' && subscribed(f))?.m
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
  const Current = types[activeChannel.mode].Icon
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
    setCode('')
    setModal('join')
  }
  const nick = members.find((m) => m.id === self)?.name ?? prefs.name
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
                onClick={() => create('voice')}
              >
                <Plus />
              </button>
            </div>
            {[
              ...presets,
              ...custom,
              ...(room && !owner && selected.id === 'remote' ? [selected] : []),
            ].map((c) => {
              const Icon = types[c.mode].Icon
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
                          <Avatar name={m.name} />
                          <span>{m.name}</span>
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
                <small>{room.title}</small>
              </div>
              <button className="icon" onClick={disconnect} title="Отключиться">
                <PhoneOff />
              </button>
            </div>
          )}
          <div className="profileBar">
            <button className="me" title={nick} onClick={() => setModal('settings')}>
              <Avatar name={nick} />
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
              <LockKeyhole />
            </div>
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
              <div className="readyIcon">
                <Current />
              </div>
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
                {main && get(main).screen && (
                  <div className="stage">
                    <Player track={get(main).screen!} video />
                    <b>{main.name} · Экран</b>
                    <button
                      className="icon"
                      title="На весь экран"
                      onClick={(e) =>
                        document.fullscreenElement
                          ? document.exitFullscreen()
                          : e.currentTarget.parentElement?.requestFullscreen()
                      }
                    >
                      <Maximize />
                    </button>
                  </div>
                )}
                <div className={'people ' + (main ? 'strip' : '')}>
                  {members.map((m) => {
                    const mine = self === m.id,
                      t = get(m),
                      level = levels[m.id] ?? 1
                    return (
                      <div className="person" key={m.id}>
                        {m.active.includes('camera') && t.camera ? (
                          <Player track={t.camera} video />
                        ) : (
                          <Avatar name={m.name} />
                        )}
                        {!mine && m.active.includes('mic') && t.mic && (
                          <Player track={t.mic} volume={deaf ? 0 : level} output={prefs.output} />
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
                                  volume={deaf ? 0 : (levels[feedKey(feed)] ?? 1)}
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
                      </div>
                    )
                  })}
                </div>
                <footer>
                  <button className={local.camera ? 'on' : ''} onClick={() => toggle('camera')}>
                    {local.camera ? <Video /> : <VideoOff />}Камера
                  </button>
                  <button className={local.screen ? 'on' : ''} onClick={screen}>
                    <MonitorUp />
                    {local.screen ? 'Остановить' : 'Экран'}
                  </button>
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
                        <Avatar name={m.name} />
                        <div>
                          <b>{m.name}</b>
                          <time>
                            {new Date(m.time).toLocaleTimeString('ru-RU', {
                              hour: '2-digit',
                              minute: '2-digit',
                            })}
                          </time>
                          <p>{m.body}</p>
                        </div>
                      </article>
                    ))}
                    <div ref={end} />
                  </div>
                  <form
                    onSubmit={(e) => {
                      e.preventDefault()
                      if (draft.trim()) {
                        session.current?.send({ type: 'chat', body: draft })
                        setDraft('')
                      }
                    }}
                  >
                    <input
                      placeholder="Сообщение"
                      maxLength={1500}
                      value={draft}
                      onChange={(e) => setDraft(e.target.value)}
                    />
                    <button className="icon" aria-label="Отправить">
                      <Send />
                    </button>
                  </form>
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
                create: 'Создать канал',
                invite: 'Пригласить в канал',
                remove: 'Удалить канал?',
                join: 'Войти по коду',
                settings: 'Настройки',
                share: 'Показ экрана или окна',
                music: 'Музыкальный эфир',
                leave: 'Закрыть канал?',
              }[modal]
            }
            close={() => setModal(null)}
          >
            {modal === 'invite' && room ? (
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
              </div>
            ) : modal === 'remove' && remove ? (
              <>
                <p>{remove.title}</p>
                <button
                  className="danger"
                  onClick={async () => {
                    try {
                      setCustom(await editChannel(remove.mode, undefined, remove.id))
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
                  void capture.start('music', next, room!.mode)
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
                      enter({ mode: next.mode, title: next.title, code: '' }, true, prefs.name, next)
                  }}
                >
                  Закрыть для всех
                </button>
              </>
            ) : modal === 'share' ? (
              <form
                onSubmit={(e) => {
                  e.preventDefault()
                  setModal(null)
                  void capture.start('screen', share, room!.mode)
                }}
              >
                <div className="row">
                  <label>
                    Разрешение
                    <select
                      value={share.resolution}
                      onChange={(e) => setShare({ ...share, resolution: +e.target.value })}
                    >
                      {[480, 720, 1080, 1440, 2160].map((n) => (
                        <option key={n} value={n}>
                          до {n}p
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Частота кадров
                    <select
                      value={share.fps}
                      onChange={(e) => setShare({ ...share, fps: +e.target.value })}
                    >
                      {[15, 30, 60].map((n) => (
                        <option key={n} value={n}>
                          {n} FPS
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={share.system}
                    onChange={(e) => setShare({ ...share, system: e.target.checked })}
                  />
                  Передавать весь системный звук
                </label>
                {share.system && (
                  <small>
                    В эфир могут попасть другие приложения, звонок и уведомления. Доступность зависит от
                    ОС.
                  </small>
                )}
                <button className="primary">Начать показ</button>
              </form>
            ) : (
              <form
                onSubmit={(e) => {
                  e.preventDefault()
                  if (modal === 'create') void addChannel()
                  else {
                    if (room) leave()
                    enter({ mode, title: '', code: clean(code) }, false, name)
                  }
                }}
              >
                {modal === 'create' ? (
                  <>
                    <div className="choices">
                      {modes.map((m) => {
                        const { Icon, title } = types[m]
                        return (
                          <button
                            key={m}
                            type="button"
                            className={mode === m ? 'selected' : ''}
                            onClick={() => setMode(m)}
                          >
                            <Icon />
                            {title}
                            {mode === m && <Check />}
                          </button>
                        )
                      })}
                    </div>
                    <label>
                      Название канала
                      <input
                        maxLength={48}
                        value={title}
                        onChange={(e) => setTitle(e.target.value)}
                        placeholder={types[mode].title}
                      />
                    </label>
                  </>
                ) : (
                  <label>
                    Код приглашения
                    <input
                      autoFocus
                      autoComplete="off"
                      maxLength={30}
                      value={code}
                      onChange={(e) => setCode(e.target.value)}
                      placeholder="XXXX-XXXX-XXXX-XXXX"
                    />
                  </label>
                )}
                <label>
                  Ваше имя
                  <input
                    maxLength={24}
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="Гость"
                  />
                </label>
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
