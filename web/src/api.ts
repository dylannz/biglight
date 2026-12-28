// Types mirror src/show.rs and src/driver.rs on the server.

export type Cap =
  | 'dimmer'
  | 'red'
  | 'green'
  | 'blue'
  | 'white'
  | 'amber'
  | 'uv'
  | 'pan'
  | 'pan_fine'
  | 'tilt'
  | 'tilt_fine'
  | 'speed'
  | 'shutter'
  | 'color_wheel'
  | 'gobo'
  | 'zoom'
  | 'fixed'

export interface ChannelDef {
  cap: Cap
  value?: number
  label?: string
  /** Settings a wheel can be put on. */
  slots?: { value: number; name: string; color?: string }[]
  /** Which head, for a light with several (a 4-bar). */
  head?: number
}

/** How many separately controlled heads a light has: 0 for most. */
export function headCount(d: DriverDef | undefined) {
  return Math.max(0, ...(d?.channels ?? []).map((c) => c.head ?? 0))
}

export interface Caps {
  color: 'mix' | 'wheel' | 'single'
  moves: boolean
  zoom: boolean
  pan_range: number
  tilt_range: number
}

export interface DriverDef {
  id: string
  name: string
  manufacturer?: string
  short?: string
  hint?: string
  pan_range?: number
  tilt_range?: number
  color?: string
  channels: ChannelDef[]
  /** How to set the light up by hand; see setupSteps. */
  setup?: string[]
  builtin: boolean
}

/** DIP switches for an address: the ones to turn ON (switch n is worth 2^(n-1)). */
export function dipSwitches(address: number) {
  return Array.from({ length: 9 }, (_, i) => i + 1).filter((n) => address & (1 << (n - 1)))
}

/** Step-by-step: how to set this light, by hand, to this address. Lights
 * without their own instructions get general ones that suit most. */
export function setupSteps(d: DriverDef | undefined, address: number | null) {
  const channels = d?.channels.length ?? 1
  const fill = (s: string) =>
    s
      .split('{address3}')
      .join(address === null ? 'its address' : pad3(address))
      .split('{address}')
      .join(address === null ? 'its address' : String(address))
      .split('{channels}')
      .join(String(channels))
      .split('{dips}')
      .join(address === null ? '(see the address sheet)' : dipSwitches(address).join(', '))
  if (d?.setup?.length) return d.setup.map(fill)
  const steps = [
    'Find the buttons on the light (usually MODE or MENU, UP, DOWN and ENTER) and press MODE/MENU until you see an address, like A001 or d001.',
    'Press ENTER, then UP or DOWN until it shows {address3}, then ENTER.',
  ]
  if (channels > 1) steps.push('If the menu has a channel mode (shown like 7CH), set it to {channels}CH.')
  steps.push(
    address === null
      ? 'If it has DIP switches instead of a display, the address sheet says which to turn on.'
      : `If it has DIP switches instead of a display: turn ON switch ${dipSwitches(address).join(', ')} and all the others OFF.`,
  )
  return steps.map(fill)
}

export interface Driver extends DriverDef {
  caps: Caps
}

export interface Calibration {
  red: number
  green: number
  blue: number
  white: number
  level: number
}

export interface Rect {
  x0: number
  y0: number
  x1: number
  y1: number
}

export interface Zone {
  id: string
  name: string
  rect: Rect
  floor: number
  front: 'top' | 'bottom'
  color?: string | null
}

export interface Mark {
  id: string
  name: string
  x: number
  y: number
}

export interface Room {
  width: number
  depth: number
  ceiling?: number
  zones: Zone[]
  marks: Mark[]
  /** Practising with lights on the floor shining up: the ceiling stands in for the floor. */
  upside_down?: boolean
  /** How each movement has been made to suit this room. */
  moves?: Partial<Record<Motion, Tune>>
}

/** A movement made bigger, slower and so on: 1 is as it comes. */
export interface Tune {
  size: number
  deep: number
  /** How far each light runs behind the last: 0 is all in step. */
  apart: number
  pace: number
}
export const AS_IT_COMES: Tune = { size: 1, deep: 1, apart: 1, pace: 1 }

/** What a light's height is measured from: the floor, or the ceiling when practising upside down. */
export const heightLabel = (room: Room) =>
  room.upside_down
    ? 'How far from the ceiling (your stand-in floor) to the middle of its head'
    : 'How high is it? (floor to the middle of its head)'

/** Where each patch of a fixed light lands: one, or one per head. */
export const landings = (f: Fixture): (Place | null)[] =>
  f.heads?.length ? f.heads.map((p) => p ?? f.place ?? null) : [f.place ?? null]

export interface Place {
  x: number
  y: number
  r: number
}

export interface Sample {
  x: number
  y: number
  z: number
  pan: number
  tilt: number
  /** Marked on the ceiling: the light is below it. */
  ceiling?: boolean
}

export interface Pose {
  rot: number[][]
  pos: [number, number, number]
  error_deg: number
}

export interface Fixture {
  id: string
  name: string
  driver: string
  address: number
  calibration: Calibration
  /** Where its light lands, for a light that stays put. */
  place?: Place | null
  /** Where a light that stays put sits: x, y and height. */
  mount?: [number, number, number] | null
  aim?: {
    samples: Sample[]
    pose: Pose | null
    draft?: Sample[]
    near?: [number, number] | null
    at?: [number, number, number] | null
  } | null
  /** For a light with heads: where each head's light lands (else `place`). */
  heads?: (Place | null)[]
}

export type Effect = 'solid' | 'split' | 'fade' | 'chase' | 'rainbow' | 'pulse' | 'sparkle' | 'strobe'
export type Part = 'left' | 'centre' | 'right' | 'front' | 'back'

export interface Area {
  zones: string[]
  part?: Part | null
  rect?: Rect | null
}

export type Motion = 'still' | 'sweep' | 'circle' | 'eight' | 'wave' | 'fan' | 'roam'
export const MOTIONS: { id: Motion; name: string; says: string }[] = [
  { id: 'still', name: 'Still', says: 'Hold still' },
  { id: 'sweep', name: 'Sweep', says: 'Side to side' },
  { id: 'circle', name: 'Circle', says: 'Round and round' },
  { id: 'eight', name: 'Figure 8', says: 'A figure of eight' },
  { id: 'wave', name: 'Wave', says: 'Back and forth, one after another' },
  { id: 'fan', name: 'Fan', says: 'In to the middle and out wide' },
  { id: 'roam', name: 'Roam', says: 'Wandering about' },
]

export interface Layer {
  area: Area
  colors: string[]
  effect: Effect
  speed: number
  brightness: number
  lights: 'all' | 'fixed' | 'movers'
  motion: Motion
  height?: Height
  /** Aim exactly this high (a follow spot up a wall). */
  z?: number | null
  /** The shape in the beam, by name; open if left out. */
  gobo?: string | null
  /** Only these kinds of light ("Movers", "4-bar"); any if empty. */
  kinds?: string[]
  /** Only these lights, by id: one mover pointed on its own. */
  only?: string[]
}

/** The shapes any of these lights can put in its beam: Open first. */
export const shapesOf = (fixtures: Fixture[], drivers: DriverDef[]) => [
  ...new Set(
    fixtures.flatMap(
      (f) =>
        drivers
          .find((d) => d.id === f.driver)
          ?.channels.find((c) => c.cap === 'gobo')
          ?.slots?.map((s) => s.name) ?? [],
    ),
  ),
]

/** A step of a set list. */
export interface Cue {
  look_id: string
  fade_ms?: number | null
  note?: string
}

export interface SetList {
  id: string
  name: string
  cues: Cue[]
}

/** A saved place for the moving heads. */
export interface Position {
  id: string
  name: string
  x: number
  y: number
  height: Height
  z?: number | null
  /** When each mover had its own spot. */
  each?: { light: string; x: number; y: number; z?: number | null }[]
}

export interface Group {
  key: string
  name: string
  level: number
}

/** How high moving heads aim, above the floor wherever they point. */
export type Height = 'floor' | 'people' | 'air'
export const HEIGHTS: { id: Height; name: string; icon: string }[] = [
  { id: 'floor', name: 'Floor', icon: '⤓' },
  { id: 'people', name: 'People', icon: '☺︎' },
  { id: 'air', name: 'Up / ceiling', icon: '⤒' },
]

export interface Look {
  id: string
  name: string
  layers: Layer[]
}

export interface Settings {
  fade_ms: number
  dmx_port: string | null
}

export interface Show {
  rev: number
  venue: string
  room: Room
  fixtures: Fixture[]
  looks: Look[]
  drivers: DriverDef[]
  settings: Settings
  setlists?: SetList[]
  positions?: Position[]
}

export interface OutputStatus {
  connected: boolean
  name: string | null
  port: string | null
  problem: string | null
}

export interface State {
  show: Show
  drivers: Driver[]
  output: OutputStatus
}

export interface LightFrame {
  c: string
  /** Where it lands on the plan, and for a moving head how high. */
  at: [number, number] | [number, number, number] | null
  /** Where a moving head's beam really ends: on the floor or a wall. */
  to?: [number, number, number] | null
  /** The pan and tilt a moving head is sent, in degrees. */
  aim?: [number, number] | null
  heads?: { c: string; at: [number, number] | null }[]
}

/** A part of a song: A for the first heard, then B. */
export interface SongPart {
  name: string
  kind: 'chorus' | 'verse' | null
  /** Bars into it, and times it has come round. */
  bars: number
  times: number
  song: [string, number][]
}

/** What the box's audio input is hearing. */
export interface Ear {
  /** Against how the song usually is: dB louder, times as busy, and -1 minor to 1 major. */
  feel?: { loud: number; busy: number; major: number; build?: number }
  /** Somebody's singing, as far as it can tell. */
  voice?: boolean
  /** The key, and the last eight bars' chords in it, like I, IV, vi. */
  harmony?: { key: string | null; chords: string[] }
  /** Which part of the song it is, and each part so far with its length in bars. */
  part?: SongPart | null
  on: boolean
  problem: string | null
  level: number
  /** Goes up by one with every kick. */
  kicks: number
  bpm: number | null
  /** The trained model has the beat, rather than the kicks alone. */
  trained?: boolean
  /** Seconds since the last kick. */
  quiet: number | null
}

/** For each kind of light: whether it mixes any colour, and which of those asked about it has. */
export type Colours = Record<string, { mix: boolean; colours: Record<string, 'exact' | 'close' | 'no'> }>

export interface Frame {
  rev: number
  build?: string
  look_id: string | null
  look_name: string
  /** What's playing, when it was made by hand rather than a saved look. */
  mix?: Look | null
  master: number
  blackout: boolean
  lights: LightFrame[]
  output: OutputStatus
  groups?: Group[]
  tempo?: number | null
  /** Keeping time with what the box hears, at this many times its beat. */
  follow?: boolean
  /** The box choosing the looks itself, and what it makes of the music. */
  auto?: {
    on: boolean
    mood: 'silent' | 'breakdown' | 'build' | 'lull' | 'groove' | 'big'
    /** The mood is one somebody asked for. */
    asked?: boolean
    next: number
    /** What it will do next, and when. */
    plan?: string | null
    /** Which beat of the bar (1 to 4) and bar of the section (1 to 32). */
    beat?: number | null
    bar?: number | null
    /** Beats in a bar. */
    per?: number
    /** Bars in a phrase: 8, or 12 for a blues. */
    phrase?: number
    /** How sure it is of the 1, and of where 8, 16 and 32 bars start. */
    sure?: [number, number, number, number] | null
    /** What it did lately: seconds ago, and why. */
    why?: [number, string][]
  }
  /** Flashing on each kick, not the beat. */
  hits?: boolean
  /** Milliseconds early the beat is taken. */
  early?: number
  times?: number
  ear?: Ear
  cue?: { list: string; index: number } | null
  flash?: boolean
  solo?: string[]
  out?: string[]
  hold?: string[]
  /** Lights being steered or found from Setup, whatever the look says. */
  manual?: string[]
  identify?: string[]
  /** Setup is sending its own channel values. */
  raw?: boolean
  /** The DMX values going out, two hex digits each, up to the last in use. */
  dmx?: string
  fps?: number
  /** Seconds since it started. */
  up?: number
  screens?: number
}

export interface PlanLight {
  id: string
  name: string
  note?: string | null
  why?: 'colour' | 'reach' | 'covered'
}

export interface Plan {
  layers: { used: PlanLight[]; skipped: PlanLight[] }[]
}

export const EFFECTS: { id: Effect; name: string; says: string }[] = [
  { id: 'solid', name: 'Solid', says: 'Every light the first colour' },
  { id: 'split', name: 'Split', says: 'Lights take turns through the colours' },
  { id: 'fade', name: 'Fade', says: 'Everything drifts from colour to colour' },
  { id: 'chase', name: 'Chase', says: 'Colour runs across the lights' },
  { id: 'rainbow', name: 'Rainbow', says: 'A rainbow rolling across the lights' },
  { id: 'pulse', name: 'Breathe', says: 'Slowly brighter and dimmer' },
  { id: 'sparkle', name: 'Twinkle', says: 'Random lights sparkle' },
  { id: 'strobe', name: 'Strobe', says: 'Flashing. Can trigger seizures - use with care' },
]

export const PARTS: { id: Part | null; name: string }[] = [
  { id: null, name: 'All of it' },
  { id: 'left', name: 'Left' },
  { id: 'centre', name: 'Centre' },
  { id: 'right', name: 'Right' },
  { id: 'front', name: 'Front' },
  { id: 'back', name: 'Back' },
]

export const CAPS: { id: Cap; name: string; color: string }[] = [
  { id: 'dimmer', name: 'Brightness (dimmer)', color: '#dddddd' },
  { id: 'red', name: 'Red', color: '#ff3030' },
  { id: 'green', name: 'Green', color: '#30e060' },
  { id: 'blue', name: 'Blue', color: '#3a6bff' },
  { id: 'white', name: 'White', color: '#ffffff' },
  { id: 'amber', name: 'Amber', color: '#ffae00' },
  { id: 'uv', name: 'UV', color: '#8a3cff' },
  { id: 'pan', name: 'Pan (side to side)', color: '#888' },
  { id: 'pan_fine', name: 'Pan fine', color: '#666' },
  { id: 'tilt', name: 'Tilt (up and down)', color: '#888' },
  { id: 'tilt_fine', name: 'Tilt fine', color: '#666' },
  { id: 'zoom', name: 'Zoom', color: '#888' },
  { id: 'fixed', name: 'Leave alone (strobe, mode...)', color: '#555566' },
]

export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
  ) {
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
  saveShow: (show: Show) => call<{ show: Show; drivers: Driver[] }>('PUT', '/api/show', show),
  go: (id: string) => call<void>('POST', '/api/go', { id }),
  tryLook: (look: Look, fade_ms = 0) => call<void>('POST', '/api/try', { look, fade_ms }),
  plan: (look: Look) => call<Plan>('POST', '/api/plan', look),
  master: (value: number) => call<void>('POST', '/api/master', { value }),
  /** Hold a look over the top at full; null lets go. */
  flash: (what: { id?: string; look?: Look } | null) => call<void>('POST', '/api/flash', what ?? {}),
  tuneMove: (motion: Motion, tune: Tune) => call<void>('POST', '/api/move', { motion, tune }),
  level: (key: string, value: number) => call<void>('POST', '/api/level', { key, value }),
  tempo: (bpm: number | null) => call<void>('POST', '/api/tempo', { bpm }),
  follow: () => call<void>('POST', '/api/tempo', { follow: true }),
  /** Let the box run the lights from the music. */
  auto: (on: boolean) => call<void>('POST', '/api/auto', { on }),
  /** Count from now, in this mood for 8 bars, or by the music with none. */
  askAuto: (mood: 'big' | 'groove' | 'lull' | null) => call<void>('POST', '/api/auto/ask', { mood }),
  /** A tempo from tapping: the last tap was on the beat. */
  tapped: (bpm: number) => call<void>('POST', '/api/tempo', { bpm, tapped: true }),
  /** How the lights go with the beat there is, however it's set. */
  beat: (
    now: { follow?: boolean; tempo?: number | null },
    how: { times?: number; hits?: boolean; shift?: boolean; early?: number },
  ) => call<void>('POST', '/api/tempo', { follow: !!now.follow, bpm: now.follow ? null : now.tempo, ...how }),
  colours: (hexes: string[]) => call<Colours>('POST', '/api/colours', hexes),
  /** One light mid-show; no id with 'none' lets every light go. */
  lightMode: (id: string | null, mode: 'solo' | 'hold' | 'out' | 'none') =>
    call<void>('POST', '/api/light', { id, mode }),
  cue: (list: string, to: { index?: number; step?: number } = {}) =>
    call<{ index: number }>('POST', '/api/cue', { list, ...to }),
  blackout: (on: boolean) => call<void>('POST', '/api/blackout', { on }),
  identify: (id: string, on: boolean) => call<void>('POST', '/api/identify', { id, on }),
  raw: (start: number | null, values: number[] = []) =>
    call<void>('POST', '/api/raw', start === null ? {} : { start, values }),
  calibrate: (id: string, calibration: Calibration) =>
    call<{ rev: number }>('POST', '/api/calibrate', { id, calibration }),
  manual: (id: string, state: { color: string; pan?: number; tilt?: number; zoom?: number } | null) =>
    call<void>('POST', '/api/manual', { id, ...(state ?? {}) }),
  point: (id: string, x: number, y: number, z?: number, color?: string) =>
    call<{ pan: number; tilt: number }>('POST', '/api/point', { id, x, y, z, color }),
  guessAim: (id: string, samples: Sample[], x: number, y: number, z?: number, at?: [number, number, number]) =>
    call<{ pan: number; tilt: number }>('POST', '/api/aim/guess', { id, samples, x, y, z, at }),
  /** Keep a mover's spots and work out where it is and how it faces. `at`
   * is where it is, measured: then only how it faces is worked out. */
  saveAim: (
    id: string,
    samples: Sample[],
    opts: { draft?: boolean; near?: [number, number]; at?: [number, number, number]; unmeasured?: boolean } = {},
  ) => call<{ rev: number; pose: Pose | null; fixed?: string | null }>('POST', '/api/aim', { id, samples, ...opts }),
  /** Where a moving head is, at any time (none to forget it). */
  setWhere: (id: string, at: [number, number, number] | null) =>
    call<{ rev: number; pose: Pose | null; fixed?: string | null; note?: string | null }>('POST', '/api/where', {
      id,
      at,
    }),
  ports: () => call<{ port: string; name: string }[]>('GET', '/api/ports'),
  venues: () => call<{ current: string; others: { name: string; lights: number }[] }>('GET', '/api/venues'),
  openVenue: (name: string) => call<{ show: Show; drivers: Driver[] }>('POST', '/api/venues/open', { name }),
  newVenue: (name: string, copy: boolean) =>
    call<{ show: Show; drivers: Driver[] }>('POST', '/api/venues/new', { name, copy }),
  forgetVenue: (name: string) => call<void>('POST', '/api/venues/forget', { name }),
}

/** Every colour a light has, lit together, for lights that can (the Revo). */
export const ALL_AT_ONCE = '#fffffe'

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

export function newLayer(colors: string[], area: Area = { zones: [] }): Layer {
  return { area, colors, effect: 'solid', speed: 0.5, brightness: 1, lights: 'all', motion: 'still', height: 'people' }
}

/** CSS background for a look's tile. */
export function lookBackground(look: Look) {
  const layers = look.layers
  if (layers.length === 0) return '#222'
  if (layers.length === 1 && layers[0].effect === 'rainbow') {
    return 'linear-gradient(135deg,#ff3b3b,#ffb000,#3bff6a,#2bb6ff,#7a3bff,#ff3bc4)'
  }
  const colors = layers.flatMap((l) => l.colors)
  if (colors.length === 1) {
    const c = colors[0]
    return `radial-gradient(circle at 30% 20%, ${c}, ${c}cc 45%, ${c}55)`
  }
  return `linear-gradient(135deg, ${colors.join(', ')})`
}

/** Next free DMX address after every light already patched. */
export function nextFreeAddress(show: Show, drivers: DriverDef[]) {
  let end = 0
  for (const f of show.fixtures) {
    const d = drivers.find((d) => d.id === f.driver)
    end = Math.max(end, f.address + (d?.channels.length ?? 1) - 1)
  }
  return end + 1
}

/** Lights whose channels run into each other. Two lights of the same type
 * on the same address are fine - they just do the same thing. */
export function addressClashes(show: Show, drivers: DriverDef[]) {
  const width = (f: Fixture) => drivers.find((d) => d.id === f.driver)?.channels.length ?? 1
  const out = new Map<string, string[]>()
  const shared = new Map<string, string[]>()
  for (const a of show.fixtures) {
    for (const b of show.fixtures) {
      if (a === b) continue
      const overlap = a.address <= b.address + width(b) - 1 && b.address <= a.address + width(a) - 1
      if (!overlap) continue
      const twin = a.address === b.address && a.driver === b.driver
      const into = twin ? shared : out
      into.set(a.id, [...(into.get(a.id) ?? []), b.name])
    }
  }
  return { clashes: out, shared }
}

export function channelSpan(f: Fixture, drivers: DriverDef[]) {
  const n = drivers.find((d) => d.id === f.driver)?.channels.length ?? 1
  return n === 1 ? pad3(f.address) : `${pad3(f.address)}–${pad3(f.address + n - 1)}`
}

/** A name for the next light of this type: "SlimPAR 3" after SlimPAR 1 and 2. */
export function nextName(show: Show, d: DriverDef, offset = 0) {
  const base = d.short ?? d.name.split(/[,(]/)[0].trim()
  const used = show.fixtures
    .map((f) => f.name.match(new RegExp(`^${base.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')} (\\d+)$`)))
    .map((m) => (m ? Number(m[1]) : 0))
  return `${base} ${Math.max(0, ...used) + 1 + offset}`
}

export function pad3(n: number) {
  return String(n).padStart(3, '0')
}

export function sameArea(a: Area, b: Area) {
  return (
    JSON.stringify([...a.zones].sort()) === JSON.stringify([...b.zones].sort()) &&
    (a.part ?? null) === (b.part ?? null) &&
    JSON.stringify(a.rect ?? null) === JSON.stringify(b.rect ?? null)
  )
}

/** "Left of the Stage", "Stage and Audience", "Everywhere". */
export function describeArea(area: Area, room: Room) {
  if (area.rect) return 'A box on the plan'
  const names = area.zones.map((id) => room.zones.find((z) => z.id === id)?.name ?? '?')
  const where = names.length === 0 ? 'everywhere' : names.join(' + ')
  const part = PARTS.find((p) => p.id === (area.part ?? null))
  if (!area.part) return where === 'everywhere' ? 'Everywhere' : where
  return `${part?.name} of ${where}`
}

export function isMover(f: Fixture, drivers: Driver[]) {
  return !!drivers.find((d) => d.id === f.driver)?.caps.moves
}

export function zoneRects(area: Area, room: Room): Rect[] {
  if (area.rect) return [area.rect]
  const cut = (r: Rect, front: 'top' | 'bottom'): Rect => {
    const w = (r.x1 - r.x0) / 3
    const mid = (r.y0 + r.y1) / 2
    switch (area.part) {
      case 'left':
        return { ...r, x1: r.x0 + w }
      case 'centre':
        return { ...r, x0: r.x0 + w, x1: r.x0 + 2 * w }
      case 'right':
        return { ...r, x0: r.x0 + 2 * w }
      case 'front':
        return front === 'top' ? { ...r, y1: mid } : { ...r, y0: mid }
      case 'back':
        return front === 'bottom' ? { ...r, y1: mid } : { ...r, y0: mid }
      default:
        return r
    }
  }
  if (area.zones.length === 0) return [cut({ x0: 0, y0: 0, x1: room.width, y1: room.depth }, 'bottom')]
  return area.zones.flatMap((id) => {
    const z = room.zones.find((z) => z.id === id)
    return z ? [cut(z.rect, z.front)] : []
  })
}
