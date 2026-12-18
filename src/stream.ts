// Display and window capture deliberately share one quality policy.
export type Quality = { resolution: number; fps: number }
const quality = new WeakMap<MediaStreamTrack, Quality>()
export function displayOptions(p: Quality, sound: boolean): DisplayMediaStreamOptions {
  const width = Math.round((p.resolution * 16) / 9)
  return {
    video: {
      ...(p.resolution
        ? { width: { ideal: width, max: width }, height: { ideal: p.resolution, max: p.resolution } }
        : {}),
      frameRate: { ideal: p.fps, max: p.fps },
    },
    audio: sound
      ? {
          channelCount: { ideal: 2 },
          echoCancellation: false,
          noiseSuppression: false,
          autoGainControl: false,
        }
      : false,
    systemAudio: 'include',
    windowAudio: 'window',
    surfaceSwitching: 'include',
  } as DisplayMediaStreamOptions
}
export function attachQuality(track: MediaStreamTrack, p: Quality) {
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
        ? 26
        : resolution >= 1080
          ? 15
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
    params.degradationPreference = 'balanced'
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
  const constraints = displayOptions(p, false).video as MediaTrackConstraints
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
