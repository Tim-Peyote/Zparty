import { browser_admission, digest as browserDigest, edit_channels } from './generated/zparty_client'
import { invoke, isTauri } from '@tauri-apps/api/core'
export type Channel = { id: string; title: string }
export const native = isTauri()

export async function digest(value: string) {
  return native ? invoke<string>('digest', { value }) : browserDigest(value)
}
export async function admission(invite?: string): Promise<{ code: string; host: string }> {
  return native ? invoke('admission', { invite: invite ?? null }) : JSON.parse(browser_admission(invite))
}
export async function channels(): Promise<Channel[]> {
  return native ? invoke('channels') : JSON.parse(localStorage.getItem('channels') ?? '[]')
}
export async function editChannel(title?: string, id?: string): Promise<Channel[]> {
  if (native) return invoke('edit_channel', { title: title ?? null, id: id ?? null })
  const next = edit_channels(localStorage.getItem('channels') ?? '[]', id, title)
  localStorage.setItem('channels', next)
  return JSON.parse(next)
}
