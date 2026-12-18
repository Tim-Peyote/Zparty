// The bundled index also works without a GIPHY API key. Image data stays on the CDN.
export type Gif = { id: string; title: string; tags: string }
export const reactions: Gif[] = [
  ['mlvseq9yvZhba', 'Кот', 'котик кошка коты серьёзно cat kitten'],
  ['3o7abKhOpu0NwenH3O', 'Класс', 'да супер круто лайк ок отлично yes ok thumbs up'],
  ['ZqlvCTNHpqrio', 'Смех', 'ахаха ржу смешно хаха лол миньоны laugh lol'],
  ['l3q2XhfQ8oCkm1Ts4', 'Браво', 'хлопаю аплодисменты супер класс clap applause'],
  ['xT9IgG50Fb7Mi0prBC', 'Привет', 'здравствуй пока машу приветствие hello hi wave'],
  ['mCRJDo24UvJMA', 'За работой', 'печатаю собака пёс клавиатура работаю typing dog'],
  ['13HgwGsXF0aiGY', 'Всё горит', 'огонь пожар баг код сломалось fire chaos'],
  ['tIeCLkB8geYtW', 'Одобряю', 'да овца лайк отлично ok yes'],
  ['5VKbvrjxpVJCM', 'Вот это да', 'вау шок удивление восторг радость wow'],
  ['3oriO0OEd9QIDdllqo', 'Погладить котика', 'кот кошка коты любовь милота cat cute'],
  ['l0MYt5jPR6QX5pnqM', 'Танцы', 'танец вечеринка праздник музыка party dance'],
  ['26ufdipQqU2lhNA4g', 'Взрыв мозга', 'шок вау космос mind blown wow'],
  ['jJQC2puVZpTMO4vUs0', 'Поздравляю', 'праздник победа офис congrats win'],
  ['L95W4wv8nnb9K', 'Грустно', 'плачу слёзы пикачу sad cry'],
  ['QvBoMEcQ7DQXK', 'Прячусь', 'собака щенок пёс стыдно дог dog'],
  ['111ebonMs90YLu', 'Лайк', 'да ок круто одобряю супер thumbs up yes'],
  ['11sBLVxNs7v6WA', 'Ура', 'миньоны восторг радость праздник победа happy win'],
  ['TdfyKrN7HGTIY', 'Восторг', 'губка боб радость счастье happy'],
  ['BzyTuYCmvSORqs1ABM', 'Кот и молния', 'котик коты кошка сила магия cat magic'],
  ['8vUEXZA2me7vnuUvrs', 'Нет', 'офис не надо нет no stop'],
  ['d2lcHJTG5Tscg', 'Плачу', 'грусть грустно слезы слёзы sad cry'],
  ['13CoXDiaCcCoyk', 'Кот готовится к прыжку', 'кошка коты атака игра cat jump'],
  ['nXxOjZrbnbRxS', 'Серьёзно', 'офис работа программист really'],
  ['vFKqnCdLPNOKc', 'Сонный котёнок', 'кошки коты спать устал милота sleep cat'],
  ['3o6ZtaO9BZHcOjmErm', 'Щенок', 'собака пес пёс dog puppy'],
  ['26ufcVAp3AiJJsrIs', 'Пока', 'уходить до свидания bye wave'],
  ['l0MYC0LajbaPoEADu', 'Добро пожаловать', 'привет welcome hello'],
  ['1QffP8E6nk4gKYZO5S', 'Спасибо', 'круто кот кошка коты thanks thank you cat'],
  ['krewXUB6LBja', 'Бегу', 'бег цыплёнок спешу run'],
].map(([id, title, tags]) => ({ id, title, tags }))

export const validGif = (id: unknown): id is string =>
  typeof id === 'string' && /^[a-zA-Z0-9]{5,64}$/.test(id)

export const gifUrl = (id: string, preview = false) =>
  'https://media.giphy.com/media/' + id + (preview ? '/100w.webp' : '/200.gif')

export const apiKey = import.meta.env.VITE_GIPHY_API_KEY as string | undefined
export async function searchGifs(query: string, signal: AbortSignal): Promise<Gif[]> {
  const params = new URLSearchParams({
    api_key: apiKey!,
    rating: 'pg',
    lang: 'ru',
    limit: '36',
    q: query,
  })
  const response = await fetch(
    'https://api.giphy.com/v1/gifs/' + (query ? 'search' : 'trending') + '?' + params,
    { signal, referrerPolicy: 'no-referrer' },
  )
  if (!response.ok) throw Error()
  const { data } = await response.json()
  return data
    .filter((item: Gif) => validGif(item.id))
    .map((item: Gif) => ({ id: item.id, title: String(item.title || 'GIF').slice(0, 100), tags: '' }))
}
