import { invoke, isTauri } from '@tauri-apps/api/core'
import type { Mode } from './rtc'
export type Channel = { id: string; title: string; mode: Mode }
export const native = isTauri()

// The browser harness runs without a desktop process.
export function inviteCode() {
  const alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789'
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (x) => alphabet[x % 32]).join('')
}
export async function digest(value: string) {
  if (native) return invoke<string>('digest', { value })
  const bytes = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value))
  return Array.from(new Uint8Array(bytes), (x) => x.toString(16).padStart(2, '0')).join('')
}
export async function admission(invite?: string) {
  if (native) return invoke<{ code: string; host: string }>('admission', { invite: invite ?? null })
  const code = invite ?? inviteCode()
  return { code, host: 'zp-' + (await digest(code)).slice(0, 32) }
}
export async function channels(): Promise<Channel[]> {
  return native ? invoke('channels') : JSON.parse(localStorage.getItem('channels') ?? '[]')
}
export async function editChannel(mode: Mode, title?: string, id?: string): Promise<Channel[]> {
  if (native) return invoke('edit_channel', { mode, title: title ?? null, id: id ?? null })
  const current = await channels()
  const next = id
    ? current.filter((c) => c.id !== id)
    : [...current, { id: inviteCode(), mode, title: title! }]
  localStorage.setItem('channels', JSON.stringify(next))
  return next
}
