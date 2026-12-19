import { useState } from 'react'
import { Camera, Check, LogOut } from 'lucide-react'
import { palette, profile, register, revise, unlock, type Identity, type Profile } from './identity'
export function Avatar({ person }: { person: Profile }) {
  const p = profile(person)
  return (
    <span className="avatar" style={{ background: p.color }}>
      {p.avatar ? <img alt="" src={p.avatar} /> : Array.from(p.name)[0].toUpperCase()}
    </span>
  )
}
async function thumbnail(file: File) {
  if (file.size > 5_000_000 || !/^image\/(png|jpeg|webp)$/.test(file.type))
    throw Error('Выберите JPG, PNG или WebP до 5 МБ')
  const bitmap = await createImageBitmap(file)
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = 96
  const side = Math.min(bitmap.width, bitmap.height)
  canvas
    .getContext('2d')!
    .drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, 96, 96)
  bitmap.close()
  for (const q of [0.8, 0.65, 0.45, 0.25]) {
    const image = canvas.toDataURL('image/jpeg', q)
    if (image.length <= 8200) return image
  }
  throw Error('Выберите другое изображение')
}
export function Account({
  identity,
  guest,
  apply,
}: {
  identity?: Identity
  guest: Profile
  apply: (person: Profile, user?: Identity) => void
}) {
  const [tab, setTab] = useState<'login' | 'register' | 'edit'>(identity ? 'edit' : 'login')
  const [p, set] = useState(profile(identity ?? guest))
  const [login, setLogin] = useState('')
  const [password, secret] = useState('')
  const [next, change] = useState('')
  const [message, notify] = useState('')
  const [busy, wait] = useState(false)
  const edit = tab === 'edit' || tab === 'register'
  function selectTab(value: 'login' | 'register') {
    if (busy || value === tab) return
    setTab(value)
    notify('')
    secret('')
  }
  async function submit() {
    wait(true)
    notify('')
    try {
      const handle = login.toLowerCase().trim()
      const user =
        tab === 'edit'
          ? await revise(identity!, p, password, next)
          : tab === 'register'
            ? await register(handle, password, p)
            : await unlock(handle, password)
      apply(profile(user), user)
    } catch (e) {
      notify((e as Error).message)
    } finally {
      wait(false)
    }
  }
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        void submit()
      }}
    >
      {!identity && (
        <div className="segmented" role="group" aria-label="Доступ к профилю">
          {(['login', 'register'] as const).map((item) => (
            <button key={item} type="button" aria-pressed={item === tab} onClick={() => selectTab(item)}>
              {item === 'login' ? 'Вход' : 'Регистрация'}
            </button>
          ))}
        </div>
      )}
      {edit && (
        <>
          <div className="persona">
            <label className="upload" title="Выбрать аватар">
              <Avatar person={p} />
              <Camera />
              <input
                type="file"
                accept="image/jpeg,image/png,image/webp"
                onChange={async (e) => {
                  const file = e.target.files?.[0]
                  if (file)
                    try {
                      set({ ...p, avatar: await thumbnail(file) })
                    } catch (err) {
                      notify((err as Error).message)
                    }
                }}
              />
            </label>
            <div className="palette">
              {palette.map((color, i) => (
                <button
                  type="button"
                  aria-label={'Цвет ' + (i + 1)}
                  key={color}
                  style={{ background: color }}
                  onClick={() => set({ ...p, color, avatar: '' })}
                >
                  {color === p.color && !p.avatar && <Check />}
                </button>
              ))}
            </div>
          </div>
          <label>
            Отображаемое имя
            <input
              maxLength={24}
              required
              value={p.name}
              onChange={(e) => set({ ...p, name: e.target.value })}
            />
          </label>
        </>
      )}
      {identity ? (
        <>
          <small>
            @{identity.login} · ID {identity.tag}
          </small>
          <label>
            Новый пароль
            <input
              autoComplete="new-password"
              type="password"
              placeholder="Оставьте пустым, чтобы не менять"
              value={next}
              onChange={(e) => change(e.target.value)}
            />
          </label>
        </>
      ) : (
        <label>
          Логин
          <input
            required
            autoComplete="username"
            value={login}
            onChange={(e) => setLogin(e.target.value)}
            maxLength={30}
          />
        </label>
      )}
      {(!identity || next) && (
        <label>
          {identity ? 'Текущий пароль' : 'Пароль'}
          <input
            required
            type="password"
            autoComplete={tab === 'register' ? 'new-password' : 'current-password'}
            maxLength={128}
            value={password}
            placeholder={tab === 'register' ? 'Не менее 10 символов' : ''}
            onChange={(e) => secret(e.target.value)}
          />
        </label>
      )}
      {tab === 'register' && (
        <small>Профиль хранится на этом устройстве. Восстановить пароль по почте нельзя.</small>
      )}
      {message && <small role="status">{message}</small>}
      <button className="primary" disabled={busy}>
        {busy
          ? 'Подождите…'
          : {
              register: 'Зарегистрироваться',
              edit: 'Сохранить',
              login: 'Войти',
            }[tab]}
      </button>
      {identity && (
        <button type="button" onClick={() => apply(profile({ name: 'Гость' }))}>
          <LogOut />
          Выйти
        </button>
      )}
    </form>
  )
}
