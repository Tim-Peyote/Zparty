import { invoke } from '@tauri-apps/api/core'
import { BrowserRoom, connection_endpoint } from './generated/zparty_client'
import type { User } from './identity'
import { native } from './native'

type Command<P> =
  | { op: 'join' | 'rename'; id: string; person: User }
  | { op: 'leave'; id: string }
  | { op: 'send'; id: string; packet: P }
type Delivery<P> = { to?: string; packet: P }
export type Authority<P> = {
  run(command: Command<P>): Promise<Delivery<P> | null>
  close(): void
}

export async function authority<P>(session: string): Promise<Authority<P>> {
  if (native)
    return {
      run: (command) => invoke('room_command', { session, command }),
      close: () => void invoke('room_command', { session, command: null }).catch(() => {}),
    }
  const core = new BrowserRoom()
  return {
    async run(command) {
      const response = core.apply(JSON.stringify(command))
      return response ? JSON.parse(response) : null
    },
    close() {
      core.free()
    },
  }
}

// Self-hosted builds can use a separate wss endpoint. Static Pages hosts run
// the same room authority locally and use the existing signalling transport.
const configured: string =
  import.meta.env.VITE_SIGNAL_URL ||
  (!native && document.querySelector<HTMLMetaElement>('meta[name="zparty-ws"]')?.content) ||
  ''

export const selectableServer = !native && !configured
export function selectedServer() {
  return selectableServer ? connection_endpoint() : ''
}
export const endpoint = () => configured || selectedServer()
