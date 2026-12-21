import { attach_quality, change_quality } from './generated/zparty_client'
// Display and window capture deliberately share one quality policy.
export type Quality = { resolution: number; fps: number }
export type Surface = 'monitor' | 'window' | 'browser'
export const surfaceName = (surface?: string) =>
  surface === 'window'
    ? 'Окно приложения'
    : surface === 'browser'
      ? 'Вкладка'
      : surface === 'monitor'
        ? 'Весь экран'
        : 'Трансляция'
export function attachQuality(track: MediaStreamTrack, p: Quality) {
  attach_quality(track, p.resolution, p.fps)
}
export async function changeQuality(track: MediaStreamTrack, p: Quality) {
  await change_quality(track, p.resolution, p.fps)
  attachQuality(track, p)
}

export { receiver_fps as receiverFps } from './generated/zparty_client'
