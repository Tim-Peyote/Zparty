import { useEffect, useRef, useState } from 'react'
import {
  Car,
  Cat,
  Flag,
  Hand,
  Heart,
  Lightbulb,
  Search,
  Send,
  Smile,
  Trophy,
  Utensils,
} from 'lucide-react'
import { apiKey, gifUrl, reactions, searchGifs, validGif, type Gif } from './gifs'

declare const __EMOJI_GROUPS__: string[][]
const groups = __EMOJI_GROUPS__
const categories = [Smile, Hand, Cat, Utensils, Car, Trophy, Lightbulb, Heart, Flag]
const titles = [
  'Смайлы',
  'Люди и жесты',
  'Природа',
  'Еда',
  'Путешествия',
  'Увлечения',
  'Предметы',
  'Символы',
  'Флаги',
]
const recentKey = 'zparty.emoji'
function recentEmoji(): string[] {
  try {
    const saved = JSON.parse(localStorage.getItem(recentKey) || '[]')
    return saved.filter((v: string) => groups.some((g) => g.includes(v))).slice(0, 8)
  } catch {
    return []
  }
}

function EmojiPanel({ insert }: { insert: (emoji: string) => void }) {
  const [category, choose] = useState(0)
  const [recent] = useState(recentEmoji)
  const grid = (items: string[]) => (
    <div className="glyphs">
      {items.map((emoji) => (
        <button
          type="button"
          key={emoji}
          onClick={() => {
            insert(emoji)
            try {
              localStorage.setItem(
                recentKey,
                JSON.stringify([emoji, ...recentEmoji().filter((e) => e !== emoji)].slice(0, 8)),
              )
            } catch {
              /* Storage is optional. */
            }
          }}
        >
          {emoji}
        </button>
      ))}
    </div>
  )
  return (
    <>
      <div className="categories">
        {categories.map((Icon, i) => (
          <button
            type="button"
            className="icon"
            key={i}
            title={titles[i]}
            aria-label={titles[i]}
            aria-pressed={i === category}
            onClick={() => choose(i)}
          >
            <Icon />
          </button>
        ))}
      </div>
      <div className="pickerScroll" key={category}>
        {!category && recent.length > 0 && (
          <>
            <h4>Недавние</h4>
            {grid(recent)}
          </>
        )}
        <h4>{titles[category]}</h4>
        {grid(groups[category])}
      </div>
    </>
  )
}

function GifPanel({ send }: { send: (gif: Gif) => void }) {
  const [query, change] = useState('')
  const [results, set] = useState<Gif[]>()
  const [failed, markFailed] = useState<Set<string>>(() => new Set())
  const q = query.toLowerCase().trim()
  useEffect(() => {
    if (!apiKey) return
    const c = new AbortController()
    const timer = setTimeout(
      () =>
        void searchGifs(q, c.signal)
          .then((items) => {
            if (!c.signal.aborted) set(items)
          })
          .catch(() => {}),
      300,
    )
    return () => {
      clearTimeout(timer)
      c.abort()
    }
  }, [q])
  const items = results ?? reactions.filter((g) => (g.title + ' ' + g.tags).toLowerCase().includes(q))
  return (
    <>
      <label className="gifSearch">
        <Search />
        <input
          autoFocus
          aria-label="Поиск GIF"
          placeholder="Поиск GIF"
          value={query}
          onChange={(e) => {
            change(e.target.value)
            set(undefined)
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') e.preventDefault()
          }}
        />
      </label>
      <div className="pickerScroll" key={q}>
        {items.length === 0 ? (
          <small>Ничего не найдено</small>
        ) : (
          items.every((g) => failed.has(g.id)) && (
            <button type="button" onClick={() => markFailed(new Set())}>
              Загрузить GIF ещё раз
            </button>
          )
        )}
        <div className="gifList">
          {items
            .filter((g) => !failed.has(g.id))
            .map((g) => (
              <button
                type="button"
                key={g.id}
                aria-label={g.title}
                title={g.title}
                onClick={() => send(g)}
              >
                <img
                  referrerPolicy="no-referrer"
                  loading="lazy"
                  src={gifUrl(g.id, true)}
                  alt={g.title}
                  onError={() => markFailed((prev) => new Set(prev).add(g.id))}
                />
              </button>
            ))}
        </div>
      </div>
      <span className="attribution">Powered by GIPHY</span>
    </>
  )
}

export function MessageBody({ body, gif }: { body: string; gif?: string }) {
  const [failed, fail] = useState('')
  if (!validGif(gif)) return <p>{body}</p>
  if (failed === gif)
    return (
      <button className="gifRetry" onClick={() => fail('')}>
        Повторить загрузку GIF
      </button>
    )
  return (
    <img
      key={gif}
      className="chatGif"
      alt={body}
      loading="lazy"
      referrerPolicy="no-referrer"
      src={gifUrl(gif)}
      onError={() => fail(gif)}
    />
  )
}

export function Composer({
  draft,
  edit,
  send,
}: {
  draft: string
  edit: (text: string) => void
  send: (text: string, gif?: string) => void
}) {
  const [panel, show] = useState<'emoji' | 'gif' | null>(null)
  const input = useRef<HTMLInputElement>(null)
  const form = useRef<HTMLFormElement>(null)
  useEffect(() => {
    if (!panel) return
    const close = (e: PointerEvent) => {
      if (!form.current?.contains(e.target as Node)) show(null)
    }
    const escape = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        show(null)
        input.current?.focus()
      }
    }
    document.addEventListener('pointerdown', close)
    document.addEventListener('keydown', escape)
    return () => {
      document.removeEventListener('pointerdown', close)
      document.removeEventListener('keydown', escape)
    }
  }, [panel])
  function insert(emoji: string) {
    const field = input.current!
    const start = field.selectionStart ?? draft.length,
      end = field.selectionEnd ?? start
    const value = draft.slice(0, start) + emoji + draft.slice(end)
    if (value.length > 1500) return
    edit(value)
    field.focus()
    requestAnimationFrame(() => field.setSelectionRange(start + emoji.length, start + emoji.length))
  }
  return (
    <form
      className="composer"
      ref={form}
      onSubmit={(e) => {
        e.preventDefault()
        if (draft.trim()) {
          send(draft)
          edit('')
          show(null)
          input.current?.focus()
        }
      }}
    >
      {panel && (
        <div className="mediaPanel" role="dialog" aria-label={panel === 'emoji' ? 'Смайлы' : 'GIF'}>
          {panel === 'emoji' ? (
            <EmojiPanel insert={insert} />
          ) : (
            <GifPanel
              send={(g) => {
                send(g.title, g.id)
                show(null)
                input.current?.focus()
              }}
            />
          )}
        </div>
      )}
      <input
        ref={input}
        placeholder="Сообщение"
        maxLength={1500}
        value={draft}
        onChange={(e) => edit(e.target.value)}
        onPointerDown={() => show(null)}
      />
      <button
        className="icon"
        type="button"
        aria-label="GIF"
        title="GIF"
        aria-expanded={panel === 'gif'}
        onClick={() => show(panel === 'gif' ? null : 'gif')}
      >
        <span className="gifIcon">GIF</span>
      </button>
      <button
        className="icon"
        type="button"
        aria-label="Эмодзи"
        title="Эмодзи"
        aria-expanded={panel === 'emoji'}
        onClick={() => show(panel === 'emoji' ? null : 'emoji')}
      >
        <Smile />
      </button>
      {draft.trim() && (
        <button className="icon send" aria-label="Отправить">
          <Send />
        </button>
      )}
    </form>
  )
}
