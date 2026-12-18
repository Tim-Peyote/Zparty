export type Gif = { id: string; title: string }
export const validGif = (id: unknown): id is string =>
  typeof id === 'string' && /^[a-zA-Z0-9]{5,64}$/.test(id)

export const gifUrl = (id: string, preview = false) =>
  'https://media.giphy.com/media/' + id + (preview ? '/100w.webp' : '/200.gif')

// Only transmit a provider ID. Never let a peer choose the image host.
export function gifFromLink(text: string): Gif | undefined {
  if (!/^https:\/\//i.test(text.trim())) return
  try {
    const u = new URL(text.trim())
    if (u.username || u.password || u.port) return
    let id: string | undefined
    const parts = u.pathname.split('/').filter(Boolean)
    if (
      /^(www\.)?giphy\.com$/.test(u.hostname) &&
      parts.length === 2 &&
      ['gifs', 'stickers', 'embed'].includes(parts[0])
    ) {
      id = parts[1].split('-').at(-1)
    } else if (/^media\d*\.giphy\.com$/.test(u.hostname) && parts[0] === 'media') {
      const last = parts.at(-1) ?? ''
      id = /^\w+\.(gif|webp|mp4)$/i.test(last) ? parts.at(-2) : last
    } else if (u.hostname === 'i.giphy.com') id = parts.at(-1)?.replace(/\.(gif|webp)$/i, '')
    if (validGif(id)) return { id, title: 'GIF с GIPHY' }
  } catch {
    /* Ignore incomplete URLs while editing. */
  }
}

export const apiKey = (import.meta.env.VITE_GIPHY_API_KEY as string | undefined)?.trim()
export const providerSearch = (query: string) =>
  query.trim()
    ? 'https://giphy.com/search/' + encodeURIComponent(query.trim().replace(/\s+/g, '-'))
    : 'https://giphy.com/'
export async function searchGifs(query: string, signal: AbortSignal, offset = 0) {
  if (!apiKey) throw Error('Missing GIPHY API key')
  const params = new URLSearchParams({
    api_key: apiKey,
    rating: 'pg',
    limit: '24',
    offset: String(offset),
  })
  if (query) {
    params.set('q', query)
    params.set('lang', /[а-яё]/i.test(query) ? 'ru' : 'en')
  }
  const response = await fetch(
    'https://api.giphy.com/v1/gifs/' + (query ? 'search' : 'trending') + '?' + params,
    { signal, referrerPolicy: 'no-referrer' },
  )
  if (!response.ok) throw Error(String(response.status))
  const { data, pagination } = await response.json()
  if (!Array.isArray(data)) throw Error('Invalid response')
  const items: Gif[] = data
    .filter((item) => validGif(item?.id))
    .map((item) => ({ id: item.id, title: String(item.title || 'GIF').slice(0, 100) }))
  const next = offset + data.length
  return { items, next: data.length && next < Math.min(pagination?.total_count ?? 0, 500) ? next : 0 }
}
