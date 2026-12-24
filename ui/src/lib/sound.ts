// Lightweight cross-platform notification chimes synthesized via Web Audio API.
// Zero external audio asset files required; works identically on Windows, macOS, and browser preview.

let audioCtx: AudioContext | null = null

function getCtx(): AudioContext | null {
  if (typeof window === 'undefined') return null
  const Ctor =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext
  if (!Ctor) return null
  if (!audioCtx) {
    audioCtx = new Ctor()
  }
  if (audioCtx.state === 'suspended') {
    void audioCtx.resume()
  }
  return audioCtx
}

interface ToneStep {
  freq: number
  startMs: number
  durationMs: number
  gain: number
  type?: OscillatorType
}

function playSequence(steps: ToneStep[]) {
  const ctx = getCtx()
  if (!ctx) return
  const base = ctx.currentTime
  for (const step of steps) {
    const osc = ctx.createOscillator()
    const amp = ctx.createGain()
    osc.type = step.type ?? 'sine'
    osc.frequency.setValueAtTime(step.freq, base + step.startMs / 1000)

    const start = base + step.startMs / 1000
    const end = start + step.durationMs / 1000
    amp.gain.setValueAtTime(0.0001, start)
    amp.gain.exponentialRampToValueAtTime(step.gain, start + 0.012)
    amp.gain.exponentialRampToValueAtTime(0.0001, end)

    osc.connect(amp)
    amp.connect(ctx.destination)
    osc.start(start)
    osc.stop(end + 0.02)
  }
}

/** Crisp, gentle two-note chime for incoming chat messages (C6 → E6). */
export function playMessageSound() {
  playSequence([
    { freq: 1046.5, startMs: 0, durationMs: 110, gain: 0.075, type: 'sine' },
    { freq: 1318.5, startMs: 75, durationMs: 160, gain: 0.065, type: 'sine' },
  ])
}

/** Warm three-note bell for incoming pairing verification requests. */
export function playPairSound() {
  playSequence([
    { freq: 880, startMs: 0, durationMs: 120, gain: 0.08, type: 'triangle' },
    { freq: 1108.7, startMs: 90, durationMs: 130, gain: 0.075, type: 'triangle' },
    { freq: 1318.5, startMs: 180, durationMs: 220, gain: 0.065, type: 'sine' },
  ])
}

/** Soft ping for incoming file transfer offers. */
export function playTransferOfferSound() {
  playSequence([
    { freq: 783.99, startMs: 0, durationMs: 120, gain: 0.075, type: 'sine' },
    { freq: 1174.66, startMs: 85, durationMs: 190, gain: 0.065, type: 'sine' },
  ])
}

/** Gentle rising confirmation chord when a file transfer finishes. */
export function playTransferCompleteSound() {
  playSequence([
    { freq: 659.25, startMs: 0, durationMs: 140, gain: 0.06, type: 'sine' },
    { freq: 987.77, startMs: 70, durationMs: 180, gain: 0.055, type: 'sine' },
    { freq: 1318.5, startMs: 140, durationMs: 260, gain: 0.05, type: 'sine' },
  ])
}

/** Energetic double-buzz chime for classic window-shake nudges. */
export function playNudgeSound() {
  playSequence([
    { freq: 523.25, startMs: 0, durationMs: 85, gain: 0.1, type: 'triangle' },
    { freq: 783.99, startMs: 65, durationMs: 95, gain: 0.11, type: 'triangle' },
    { freq: 523.25, startMs: 170, durationMs: 85, gain: 0.1, type: 'triangle' },
    { freq: 1046.5, startMs: 235, durationMs: 160, gain: 0.1, type: 'sine' },
  ])
}
