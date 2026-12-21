import { mic_constraints } from './generated/zparty_client'
import voiceModule from './voice-processor.ts?worker&url'
import dspUrl from './generated/voice.wasm?url'
import modelUrl from '@sapphi-red/gtcrn-wasm/gtcrn.wasm?url'
import type { Preferences } from './media'

type Chain = {
  neural: boolean
  raw: MediaStreamTrack
  close: () => void
  node: AudioWorkletNode
  gain: (enable: boolean) => void
}
const chains = new WeakMap<MediaStreamTrack, Chain>()
export function hasVoiceProcessor(track: MediaStreamTrack) {
  return chains.has(track)
}
export function setStrength(track: MediaStreamTrack, strength: Preferences['strength']) {
  const chain = chains.get(track)
  if (!chain?.neural) return false
  chain.node.port.postMessage({ strength })
  return true
}
export function deviceOf(track?: MediaStreamTrack) {
  return track ? (chains.get(track)?.raw ?? track).getSettings().deviceId : undefined
}
export function disposeTrack(track?: MediaStreamTrack) {
  if (!track) return
  chains.get(track)?.close()
  track.stop()
}
export function setStudio(track: MediaStreamTrack, studio: boolean, agc: boolean) {
  const chain = chains.get(track)
  if (!chain) return false
  chain.node.port.postMessage(studio)
  if (agc) chain.gain(!studio)
  return true
}

const binaries = new Map<string, Promise<ArrayBuffer>>()
function load(url: string) {
  const cached = binaries.get(url)
  if (cached) return cached
  const task = fetch(url)
    .then((r) => {
      if (!r.ok) throw Error('Missing model')
      return r.arrayBuffer()
    })
    .catch((e) => {
      binaries.delete(url)
      throw e
    })
  binaries.set(url, task)
  return task
}
function deadline<T>(task: Promise<T>) {
  let id: number
  const timeout = new Promise<never>((_, reject) => {
    id = window.setTimeout(() => reject(Error('Audio setup timeout')), 5000)
  })
  return Promise.race([task, timeout]).finally(() => clearTimeout(id))
}
export async function microphone(p: Preferences, notice: (v: string) => void) {
  const neural = p.noise && p.neural
  const studio = p.studio
  const constraints = (native: boolean): MediaTrackConstraints =>
    mic_constraints(p.mic, p.echo, p.agc && (native || !studio), p.noise && (native || !neural))
  if (!neural && !studio) return navigator.mediaDevices.getUserMedia({ audio: constraints(true) })
  let ctx: AudioContext | undefined,
    node: AudioWorkletNode | undefined,
    source: MediaStreamAudioSourceNode | undefined
  let raw: MediaStreamTrack | undefined,
    closed = false
  const cleanup = () => {
    if (closed) return
    closed = true
    source?.disconnect()
    if (node) {
      node.onprocessorerror = null
      node.port.postMessage('stop')
      node.port.close()
      node.disconnect()
    }
    if (ctx) void ctx.close().catch(() => {})
  }
  try {
    ctx = new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' })
    const [, , binary, dsp] = await deadline(
      Promise.all([
        ctx.resume(),
        ctx.audioWorklet.addModule(voiceModule),
        neural ? load(modelUrl) : undefined,
        load(dspUrl),
      ]),
    )
    node = new AudioWorkletNode(ctx, 'zparty-voice', {
      numberOfInputs: 1,
      numberOfOutputs: 1,
      channelCount: 1,
      channelCountMode: 'explicit',
      outputChannelCount: [1],
      processorOptions: { binary, dsp, studio, strength: p.strength },
    })
    const processor = node
    await deadline(
      new Promise<void>((ok, fail) => {
        processor.port.onmessage = (e) => (e.data === 'ready' ? ok() : fail(Error('Model unavailable')))
        processor.onprocessorerror = () => fail(Error('Audio worklet unavailable'))
      }),
    )
  } catch {
    cleanup()
    notice('Обработка голоса недоступна. Используются системные настройки микрофона.')
    return navigator.mediaDevices.getUserMedia({ audio: constraints(true) })
  }
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: constraints(false) })
    raw = stream.getAudioTracks()[0]
    let input = raw
    const dest = ctx.createMediaStreamDestination()
    dest.channelCount = 1
    const output = dest.stream.getAudioTracks()[0]
    source = ctx.createMediaStreamSource(stream)
    source.connect(node).connect(dest)
    const close = () => {
      input.onended = null
      input.stop()
      cleanup()
      chains.delete(output)
    }
    const lost = () => {
      if (closed) return
      close()
      output.stop()
      output.dispatchEvent(new Event('ended'))
    }
    input.onended = lost
    node.onprocessorerror = () => {
      lost()
      notice('Сбой обработки голоса. Микрофон выключен. Выберите стандартное шумоподавление.')
    }
    // Chromium may accept applyConstraints without actually changing AGC.
    // Replace only the raw input, keeping the sender and processor alive.
    const context = ctx,
      processor = node
    let sequence = 0
    async function gain(enable: boolean) {
      const ticket = ++sequence
      const audio = { ...constraints(false), autoGainControl: { exact: enable } }
      await input.applyConstraints(audio).catch(() => {})
      if (closed || ticket !== sequence || input.getSettings().autoGainControl === enable) return
      let replacement: MediaStreamTrack | undefined
      try {
        const stream = await navigator.mediaDevices.getUserMedia({ audio })
        replacement = stream.getAudioTracks()[0]
        if (closed || ticket !== sequence) {
          replacement?.stop()
          return
        }
        if (!replacement || replacement.readyState !== 'live') throw Error()
        const next = context.createMediaStreamSource(stream)
        next.connect(processor)
        source?.disconnect()
        input.onended = null
        input.stop()
        source = next
        input = replacement
        input.onended = lost
        chains.set(output, { neural, raw: input, close, node: processor, gain })
      } catch {
        replacement?.stop()
        if (!closed && ticket === sequence) notice('Не удалось изменить автоусиление микрофона.')
      }
    }
    chains.set(output, { neural, raw: input, close, node, gain })
    return dest.stream
  } catch (e) {
    raw?.stop()
    cleanup()
    throw e
  }
}
