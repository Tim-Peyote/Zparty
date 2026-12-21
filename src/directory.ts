import { browser_admission, digest as browserDigest, edit_channels } from './generated/zparty_client'
export type Channel = { id: string; title: string }

export async function digest(value: string) {
  return browserDigest(value)
}
export async function admission(invite?: string): Promise<{ code: string; host: string }> {
  return JSON.parse(browser_admission(invite))
}
export async function channels(): Promise<Channel[]> {
  return JSON.parse(localStorage.getItem('channels') ?? '[]')
}
export async function editChannel(title?: string, id?: string): Promise<Channel[]> {
  const next = edit_channels(localStorage.getItem('channels') ?? '[]', id, title)
  localStorage.setItem('channels', next)
  return JSON.parse(next)
}
