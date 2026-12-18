import { digest } from './native'

export type Profile = { name: string; color: string; avatar: string }
export type User = Profile & { login: string; tag: string }
type Vault = Profile & { login: string; key: JsonWebKey }
export type Identity = User & { vault: Vault; seal: CryptoKey; salt: string }
export type Badge = { profile: Profile; login: string; pub: string; signature: string }
export const palette = [
  '#485568',
  '#467565',
  '#566c87',
  '#936b37',
  '#8b5963',
  '#686962',
  '#815bd9',
  '#3177bd',
  '#148475',
  '#b04a7f',
  '#af5939',
  '#b74923',
  '#4d5ba8',
]
const encoder = new TextEncoder()
const base64 = (data: Uint8Array) => btoa(String.fromCharCode(...data))
const bytes = (text: string) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0))
const keyName = (login: string) => 'zparty.account.' + login
const algo = { name: 'ECDSA', namedCurve: 'P-256' }
const signParams = { name: 'ECDSA', hash: 'SHA-256' }
export function profile(p: Partial<Profile>): Profile {
  return {
    name: typeof p.name === 'string' ? p.name.trim().slice(0, 24) || 'Гость' : 'Гость',
    color: palette.includes(p.color ?? '') ? p.color! : palette[0],
    avatar:
      typeof p.avatar === 'string' &&
      p.avatar.length <= 8200 &&
      /^data:image\/jpeg;base64,[a-zA-Z0-9+/=]+$/.test(p.avatar)
        ? p.avatar
        : '',
  }
}
async function derive(password: string, salt: Uint8Array<ArrayBuffer>) {
  const key = await crypto.subtle.importKey('raw', encoder.encode(password), 'PBKDF2', false, [
    'deriveKey',
  ])
  return crypto.subtle.deriveKey(
    { name: 'PBKDF2', salt, iterations: 600000, hash: 'SHA-256' },
    key,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt', 'decrypt'],
  )
}
export async function roomSecret(code: string, password: string) {
  if (!password) return code
  const key = await crypto.subtle.importKey('raw', encoder.encode(password), 'PBKDF2', false, [
    'deriveBits',
  ])
  const result = await crypto.subtle.deriveBits(
    { name: 'PBKDF2', salt: encoder.encode('ZParty room ' + code), iterations: 600000, hash: 'SHA-256' },
    key,
    256,
  )
  return base64(new Uint8Array(result))
}
const publicKey = (v: Vault) => JSON.stringify({ kty: 'EC', crv: 'P-256', x: v.key.x, y: v.key.y })
const fingerprint = async (pub: string) => (await digest(pub)).slice(0, 12)
const validLogin = (s: string) => /^[a-z0-9_.-]{3,30}$/.test(s)
async function store(v: Vault, seal: CryptoKey, salt: string): Promise<Identity> {
  const iv = crypto.getRandomValues(new Uint8Array(12))
  const encrypted = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: encoder.encode(v.login) },
    seal,
    encoder.encode(JSON.stringify(v)),
  )
  localStorage.setItem(keyName(v.login), [salt, base64(iv), base64(new Uint8Array(encrypted))].join('.'))
  return { ...profile(v), login: v.login, vault: v, seal, salt, tag: await fingerprint(publicKey(v)) }
}
export async function register(login: string, password: string, p: Profile) {
  if (!validLogin(login)) throw Error('Логин — от 3 до 30 латинских букв, цифр или знаков . _ -')
  if (localStorage.getItem(keyName(login))) throw Error('Такой логин уже есть на устройстве')
  if (password.length < 10) throw Error('Используйте не менее 10 символов')
  const salt = crypto.getRandomValues(new Uint8Array(16))
  const keys = await crypto.subtle.generateKey(algo, true, ['sign', 'verify'])
  const key = await crypto.subtle.exportKey('jwk', keys.privateKey)
  return store({ ...profile(p), login, key }, await derive(password, salt), base64(salt))
}
export function backup(user: Identity) {
  return 'ZP1:' + user.login + ':' + localStorage.getItem(keyName(user.login))
}
export async function unlock(login: string, password: string, transfer = ''): Promise<Identity> {
  let data = localStorage.getItem(keyName(login))
  if (transfer) {
    const [format, id, record] = transfer.trim().split(':')
    if (format !== 'ZP1' || !validLogin(id) || !record || record.length > 24000)
      throw Error('Проверьте код переноса')
    login = id
    data = record
    if (localStorage.getItem(keyName(id))) throw Error('На устройстве уже есть профиль с таким логином')
  }
  try {
    if (!data) throw Error()
    const [salt, iv, cipher] = data.split('.')
    const seal = await derive(password, bytes(salt))
    const result = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: bytes(iv), additionalData: encoder.encode(login) },
      seal,
      bytes(cipher),
    )
    const v: Vault = JSON.parse(new TextDecoder().decode(result))
    if (v.login !== login) throw Error()
    await crypto.subtle.importKey('jwk', v.key, algo, false, ['sign'])
    if (transfer) localStorage.setItem(keyName(login), data)
    return { ...profile(v), login, vault: v, seal, salt, tag: await fingerprint(publicKey(v)) }
  } catch {
    throw Error('Неверный логин или пароль. Для нового устройства перенесите профиль.')
  }
}
export async function revise(u: Identity, p: Profile, current: string, next: string) {
  const v = { ...u.vault, ...profile(p) }
  if (!next) return store(v, u.seal, u.salt)
  await unlock(u.login, current)
  if (next.length < 10) throw Error('Новый пароль должен содержать не менее 10 символов')
  const salt = crypto.getRandomValues(new Uint8Array(16))
  return store(v, await derive(next, salt), base64(salt))
}
const payload = (challenge: string, b: Omit<Badge, 'signature'>) =>
  encoder.encode(JSON.stringify([challenge, b.login, b.pub, profile(b.profile)]))
export async function signProfile(
  u: Identity | undefined,
  p: Profile,
  challenge: string,
): Promise<Badge> {
  const badge = { profile: profile(p), login: u?.login ?? '', pub: u ? publicKey(u.vault) : '' }
  if (!u) return { ...badge, signature: '' }
  const key = await crypto.subtle.importKey('jwk', u.vault.key, algo, false, ['sign'])
  const sig = await crypto.subtle.sign(signParams, key, payload(challenge, badge))
  return { ...badge, signature: base64(new Uint8Array(sig)) }
}
export async function verifyProfile(b: Badge, challenge: string): Promise<User | null> {
  try {
    const p = profile(b.profile)
    if (!b.pub && !b.login && !b.signature) return { ...p, login: '', tag: '' }
    if (!validLogin(b.login) || b.pub.length > 400 || b.signature.length > 120) return null
    const key = await crypto.subtle.importKey('jwk', JSON.parse(b.pub), algo, false, ['verify'])
    if (!(await crypto.subtle.verify(signParams, key, bytes(b.signature), payload(challenge, b))))
      return null
    return { ...p, login: b.login, tag: await fingerprint(b.pub) }
  } catch {
    return null
  }
}
