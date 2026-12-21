import { change_quality } from './generated/zparty_client'
// Display and window capture deliberately share one quality policy.
export type Quality = { resolution: number; fps: number }
const quality = new WeakMap<MediaStreamTrack, Quality>()
export type Surface = 'monitor' | 'window' | 'browser'
export const surfaceName = (surface?: string) =>
  surface === 'window'
    ? 'Окно приложения'
    : surface === 'browser'
      ? 'Вкладка'
      : surface === 'monitor'
        ? 'Весь экран'
        : 'Трансляция'
let codecOrder: Promise<RTCRtpCodec[]> | undefined
async function screenCodecs() {
  const codecs = RTCRtpReceiver.getCapabilities('video')?.codecs ?? []
  const capabilities = navigator.mediaCapabilities
  if (!capabilities?.encodingInfo) return []
  const ranked = await Promise.all(
    codecs.map(async (codec) => {
      if (!/^video\/(H26[45]|VP[89]|AV1)$/i.test(codec.mimeType)) return { codec, rank: 0 }
      const video = {
        contentType: codec.mimeType,
        sdpFmtpLine: codec.sdpFmtpLine,
        width: 3840,
        height: 2160,
        framerate: 60,
        bitrate: 48000000,
      }
      try {
        const info = await capabilities.encodingInfo({
          type: 'webrtc',
          video,
        } as MediaEncodingConfiguration)
        return { codec, rank: Number(info.supported && info.smooth && info.powerEfficient) }
      } catch {
        return { codec, rank: 0 }
      }
    }),
  )
  return ranked.some((x) => x.rank) ? ranked.sort((a, b) => b.rank - a.rank).map((x) => x.codec) : []
}
export async function preferHardware(transceiver: RTCRtpTransceiver) {
  if (!transceiver?.setCodecPreferences) return
  try {
    codecOrder ??= screenCodecs()
    const codecs = await Promise.race([
      codecOrder,
      new Promise<null>((r) => setTimeout(() => r(null), 300)),
    ])
    if (codecs?.length) transceiver.setCodecPreferences(codecs)
  } catch {
    // Older engines negotiate their own list. Never remove fallback codecs.
  }
}

export function attachQuality(track: MediaStreamTrack, p: Quality) {
  track.contentHint = 'motion'
  const { width = 0, height = 0 } = track.getSettings()
  const original = Math.max(height, (width * 9) / 16)
  quality.set(track, { resolution: p.resolution || original || 2160, fps: p.fps })
}
export function qualityFor(track: MediaStreamTrack) {
  return quality.get(track)
}
export async function changeQuality(track: MediaStreamTrack, p: Quality) {
  await change_quality(track, p.resolution, p.fps)
  attachQuality(track, p)
}

// WebKit reports zero decoded frames through getVideoPlaybackQuality for
// incoming WebRTC tracks. Read the actual receiver counters on that platform.
const receivers = new WeakMap<MediaStreamTrack, RTCRtpReceiver>()
export function bindScreen(track: MediaStreamTrack, receiver: RTCRtpReceiver) {
  receivers.set(track, receiver)
}
export async function receiverFps(track: MediaStreamTrack) {
  const receiver = receivers.get(track)
  if (!receiver?.getStats) return
  try {
    const stats = await receiver.getStats()
    let fps: number | undefined
    stats.forEach((r) => {
      if (r.type === 'inbound-rtp' && r.kind === 'video' && Number.isFinite(r.framesPerSecond))
        fps = Math.round(r.framesPerSecond)
    })
    return fps
  } catch {
    return
  }
}
