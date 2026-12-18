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
function videoLimits(p: Quality, track?: MediaStreamTrack): MediaTrackConstraints {
  // Use the selected source's physical bounds. Oversized ideals can force
  // Chromium to rasterize tabs at 2x, while display.width is in CSS pixels.
  const caps = !p.resolution ? track?.getCapabilities?.() : undefined
  const width = p.resolution ? Math.round((p.resolution * 16) / 9) : caps?.width?.max
  const height = p.resolution || caps?.height?.max
  return {
    ...(width && height
      ? { width: { ideal: width, max: width }, height: { ideal: height, max: height } }
      : {}),
    frameRate: { ideal: p.fps, max: p.fps },
  }
}
// Request exclusion of this call from system captures where supported.
export function displayAudio(): MediaTrackConstraints {
  return {
    channelCount: { ideal: 2 },
    echoCancellation: false,
    noiseSuppression: false,
    autoGainControl: false,
    restrictOwnAudio: true,
    suppressLocalAudioPlayback: false,
  } as MediaTrackConstraints
}
export function displayOptions(p: Quality, sound: boolean, source: Surface): DisplayMediaStreamOptions {
  return {
    video: { ...videoLimits(p), displaySurface: source },
    audio: sound ? displayAudio() : false,
    monitorTypeSurfaces: source === 'monitor' ? 'include' : 'exclude',
    systemAudio: sound ? 'include' : 'exclude',
    windowAudio: sound ? 'window' : 'exclude',
    selfBrowserSurface: 'exclude',
    surfaceSwitching: 'include',
  } as DisplayMediaStreamOptions
}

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
export function bitrateLimit({ resolution, fps }: Quality) {
  // Ceiling per subscriber, in bits/s. Congestion control can send less.
  const ceiling =
    resolution >= 2160
      ? 48
      : resolution >= 1440
        ? 36
        : resolution >= 1080
          ? 24
          : resolution >= 720
            ? 8
            : 4
  return Math.round(ceiling * 1_000_000 * (fps === 60 ? 1 : 0.7))
}
export async function tuneVideo(sender: RTCRtpSender, screen: boolean) {
  if (!sender.track) return
  const p = quality.get(sender.track)
  if (screen && !p) return
  const params = sender.getParameters()
  if (!params.encodings?.length) return
  const encoding = params.encodings[0]
  encoding.maxBitrate = p ? bitrateLimit(p) : 1_800_000
  encoding.maxFramerate = p?.fps ?? 30
  if (screen) {
    params.degradationPreference = 'maintain-framerate'
    encoding.priority = 'high'
    encoding.networkPriority = 'high'
  }
  try {
    await sender.setParameters(params)
  } catch {
    // WebKit can reject optional priority controls. Preserve the active stream.
    const fallback = sender.getParameters()
    if (fallback.encodings?.length) {
      fallback.encodings[0].maxBitrate = encoding.maxBitrate
      await sender.setParameters(fallback).catch(() => {})
    }
  }
}

export async function changeQuality(track: MediaStreamTrack, p: Quality) {
  const constraints = videoLimits(p, track)
  await track.applyConstraints(constraints)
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
