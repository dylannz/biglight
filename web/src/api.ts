// Types mirror src/show.rs on the server.

export type Role = 'dimmer' | 'red' | 'green' | 'blue' | 'white' | 'amber' | 'uv' | 'fixed'

export interface Channel {
  role: Role
  value?: number
  label?: string
}

export interface Profile {
  id: string
  name: string
  hint?: string
  channels: Channel[]
  builtin: boolean
}

export interface Calibration {
  red: number
  green: number
  blue: number
  white: number
  level: number
}

export interface Fixture {
  id: string
  name: string
  profile: string
  address: number
  calibration: Calibration
}

export type Effect = 'solid' | 'split' | 'fade' | 'chase' | 'rainbow' | 'pulse' | 'sparkle' | 'strobe'

export interface Look {
  id: string
  name: string
  colors: string[]
  effect: Effect
  speed: number
  brightness: number
}

export interface Settings {
  fade_ms: number
  dmx_port: string | null
}

export interface Show {
  rev: number
  fixtures: Fixture[]
  looks: Look[]
  profiles: Profile[]
  settings: Settings
}

export interface OutputStatus {
  connected: boolean
  name: string | null
  port: string | null
  problem: string | null
}

export interface State {
  show: Show
  profiles: Profile[]
  output: OutputStatus
}

export interface Frame {
  rev: number
  look_id: string | null
  look_name: string
  master: number
  blackout: boolean
  lights: string[]
  output: OutputStatus
}

export const EFFECTS: { id: Effect; name: string; says: string }[] = [
  { id: 'solid', name: 'Solid', says: 'Every light the first colour' },
  { id: 'split', name: 'Split', says: 'Lights take turns through the colours' },
  { id: 'fade', name: 'Fade', says: 'Everything drifts from colour to colour' },
  { id: 'chase', name: 'Chase', says: 'Colour runs along the lights' },
  { id: 'rainbow', name: 'Rainbow', says: 'A rainbow rolling along the lights' },
  { id: 'pulse', name: 'Breathe', says: 'Slowly brighter and dimmer' },
  { id: 'sparkle', name: 'Twinkle', says: 'Random lights sparkle' },
  { id: 'strobe', name: 'Strobe', says: 'Flashing. Can trigger seizures - use with care' },
]

export const ROLES: { id: Role; name: string; color: string }[] = [
  { id: 'dimmer', name: 'Brightness (dimmer)', color: '#dddddd' },
  { id: 'red', name: 'Red', color: '#ff3030' },
  { id: 'green', name: 'Green', color: '#30e060' },
  { id: 'blue', name: 'Blue', color: '#3a6bff' },
  { id: 'white', name: 'White', color: '#ffffff' },
  { id: 'amber', name: 'Amber', color: '#ffae00' },
  { id: 'uv', name: 'UV', color: '#8a3cff' },
  { id: 'fixed', name: 'Leave alone (strobe, mode...)', color: '#555566' },
]

export class ApiError extends Error {
  constructor(message: string, public status: number) {
    super(message)
  }
}

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(path, {
    method,
    headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) {
    let message = `${res.status} ${res.statusText}`
    try {
      message = (await res.json()).error ?? message
    } catch {
      /* not JSON */
    }
    throw new ApiError(message, res.status)
  }
  return res.status === 204 ? (undefined as T) : res.json()
}

export const api = {
  state: () => call<State>('GET', '/api/state'),
  saveShow: (show: Show) => call<{ show: Show; profiles: Profile[] }>('PUT', '/api/show', show),
  go: (id: string) => call<void>('POST', '/api/go', { id }),
  tryLook: (look: Look, fade_ms = 0) => call<void>('POST', '/api/try', { look, fade_ms }),
  master: (value: number) => call<void>('POST', '/api/master', { value }),
  blackout: (on: boolean) => call<void>('POST', '/api/blackout', { on }),
  identify: (id: string, on: boolean) => call<void>('POST', '/api/identify', { id, on }),
  raw: (start: number | null, values: number[] = []) =>
    call<void>('POST', '/api/raw', start === null ? {} : { start, values }),
  calibrate: (id: string, calibration: Calibration) =>
    call<{ rev: number }>('POST', '/api/calibrate', { id, calibration }),
  ports: () => call<{ port: string; name: string }[]>('GET', '/api/ports'),
}

/** Call at most every `ms`, always delivering the last value. */
export function throttle<A extends unknown[]>(fn: (...args: A) => void, ms: number) {
  let last = 0
  let timer: ReturnType<typeof setTimeout> | null = null
  let pending: A | null = null
  return (...args: A) => {
    pending = args
    const wait = last + ms - Date.now()
    if (wait <= 0) {
      last = Date.now()
      fn(...args)
      pending = null
    } else if (!timer) {
      timer = setTimeout(() => {
        timer = null
        last = Date.now()
        if (pending) fn(...pending)
        pending = null
      }, wait)
    }
  }
}

export function newId() {
  return Math.random().toString(36).slice(2, 10)
}

/** CSS background for a look's tile. */
export function lookBackground(look: Look) {
  if (look.effect === 'rainbow') {
    return 'linear-gradient(135deg,#ff3b3b,#ffb000,#3bff6a,#2bb6ff,#7a3bff,#ff3bc4)'
  }
  if (look.colors.length === 1) {
    const c = look.colors[0]
    return `radial-gradient(circle at 30% 20%, ${c}, ${c}cc 45%, ${c}55)`
  }
  return `linear-gradient(135deg, ${look.colors.join(', ')})`
}

/** Next free DMX address after every light already patched. */
export function nextFreeAddress(show: Show, profiles: Profile[]) {
  let end = 0
  for (const f of show.fixtures) {
    const p = profiles.find((p) => p.id === f.profile)
    end = Math.max(end, f.address + (p?.channels.length ?? 1) - 1)
  }
  return end + 1
}

export function pad3(n: number) {
  return String(n).padStart(3, '0')
}
