import { ReactNode, useEffect, useMemo, useRef, useState } from 'react'
import {
  api,
  Area,
  Colours,
  Effect,
  EFFECTS,
  Fixture,
  Frame,
  Height,
  HEIGHTS,
  Look,
  Layer,
  lookBackground,
  newId,
  newLayer,
  Plan as PlanResult,
  Position,
  Rect,
  sameArea,
  SetList,
  shapesOf,
  throttle,
} from './api'
import { ALL_AT_ONCE, AS_IT_COMES, Motion, MOTIONS, Tune } from './api'
import { Mind, MindStrip, MOODS } from './Mind'
import { PointerKind } from './Plan'
import { Stage, StagePoint, View, VIEWS, WALL_REACH, wallPoint } from './Stage'
import { useLights } from './store'
import { canPoint, forgetRoom, PointButton, pointSurface } from './phone'
import { TempoControl } from './Tempo'
import { ColorPicker, Sheet, Slider, SWATCHES } from './ui'
import './control.css'

const PAINT_EFFECTS: Effect[] = ['solid', 'chase', 'fade', 'pulse', 'sparkle', 'rainbow', 'strobe']
const OFF = '#000000'
/** Effects that go through several colours: tapping adds to them. */
const SEVERAL: Effect[] = ['fade', 'chase', 'sparkle']
/** Effects that only ever show the first. */
const ONE: Effect[] = ['solid', 'strobe']
/** Every colour there's a button for. */
const PAINTS = [...SWATCHES, ['All four colours', ALL_AT_ONCE]] as const
const isSwatch = (hex: string) => PAINTS.some(([, h]) => h === hex)

type Panel = 'looks' | 'spots' | 'mind' | 'colour' | 'setlist' | 'areas' | 'where' | 'move'
/** What people call them, where the drivers' own names are fussier. */
const CALLED: Record<string, string> = { SlimPAR: 'Pars', Par: 'Pars', '4-bar': '4-bars' }
const called = (kind: string) => CALLED[kind] ?? kind
const MOVERS = 'Movers'
/** The kinds of light a layer is for, of those there are. */
const kindsOf = (l: Layer, all: string[]) =>
  l.kinds?.length
    ? l.kinds
    : l.lights === 'movers'
      ? [MOVERS]
      : l.lights === 'fixed'
        ? all.filter((k) => k !== MOVERS)
        : all
/** The layer that keeps the moving heads where they were pointed. */
const isPointed = (l: Layer) => l.lights === 'movers' && !!l.area.rect

/** All at one spot, spread out round it, or each at a spot of its own. */
type Spread = 'same' | 'fan' | 'each'
const SPREADS: { id: Spread; name: string; about: string }[] = [
  { id: 'same', name: 'Together', about: 'All the movers point at one spot.' },
  { id: 'fan', name: 'Spread out', about: 'Side by side, centred on the spot.' },
  { id: 'each', name: 'Separate', about: 'Each has its own spot: drag them one at a time.' },
]
/** What can be changed about each movement, in words that suit it. */
const TUNES: Partial<Record<Motion, [keyof Omit<Tune, 'pace'>, string][]>> = {
  sweep: [
    ['size', 'How wide'],
    ['apart', 'Out of step'],
  ],
  circle: [
    ['size', 'How big'],
    ['apart', 'Out of step'],
  ],
  eight: [
    ['size', 'How wide'],
    ['deep', 'How deep'],
    ['apart', 'Out of step'],
  ],
  wave: [
    ['deep', 'How far it swings'],
    ['size', 'Space between beams'],
    ['apart', 'One after another'],
  ],
  fan: [['size', 'How wide it opens']],
  roam: [
    ['size', 'How wide'],
    ['deep', 'How deep'],
  ],
}
const PACES: [number, string][] = [
  [0.5, 'Half speed'],
  [1, 'Usual speed'],
  [2, 'Double speed'],
]

/** What pointed beams are doing, whichever phone pointed them. */
const spreadOf = (pointed: Layer[]): Spread =>
  pointed.some((l) => l.only?.length)
    ? 'each'
    : pointed.some((l) => Math.abs(l.area.rect!.x1 - l.area.rect!.x0) > 0.5)
      ? 'fan'
      : 'same'
const middle = (l: Layer): StagePoint => {
  const q = l.area.rect!
  return { x: (q.x0 + q.x1) / 2, y: (q.y0 + q.y1) / 2, z: l.z }
}

/**
 * One tap for all of it: colour, movement, shape and effect. None of them
 * flash hard enough to be a worry, so anyone can press anything.
 */
interface Scene {
  name: string
  colors: string[]
  /** For lights that have none of those. */
  basic: string[]
  effect: Effect
  speed: number
  motion: Motion
  gobo: string | null
}
const SCENES: Scene[] = [
  {
    name: 'Chill',
    colors: ['#ff8a2a', '#ff2aa8', '#8a2cff'],
    basic: ['#ff1a1a'],
    effect: 'fade',
    speed: 0.17,
    motion: 'roam',
    gobo: null,
  },
  {
    name: 'Ocean',
    colors: ['#1b3dff', '#00c8ff', '#00ffc8'],
    basic: ['#1b3dff'],
    effect: 'fade',
    speed: 0.33,
    motion: 'wave',
    gobo: null,
  },
  {
    name: 'Groove',
    colors: ['#8a2cff', '#ff2aa8', '#1b3dff'],
    basic: ['#1b3dff'],
    effect: 'fade',
    speed: 0.5,
    motion: 'eight',
    gobo: 'Shape 2',
  },
  {
    name: 'Party',
    colors: ['#ff1a1a', '#ffd000', '#14ff4a', '#1b3dff', '#ff00ff'],
    basic: ['#ff1a1a'],
    effect: 'chase',
    speed: 0.5,
    motion: 'circle',
    gobo: 'Shape 4',
  },
  {
    name: 'Wild',
    colors: [ALL_AT_ONCE, '#ffffff', '#ff00ff', '#1b3dff'],
    basic: ['#ffffff'],
    effect: 'sparkle',
    speed: 0.5,
    motion: 'fan',
    gobo: 'Shape 5 shaking',
  },
]

/** Remembered on this phone between visits. */
function useStored<T extends string>(key: string, initial: T): [T, (v: T) => void] {
  const [v, setV] = useState<T>(() => (localStorage.getItem(key) as T) || initial)
  return [
    v,
    (next: T) => {
      localStorage.setItem(key, next)
      setV(next)
    },
  ]
}

/** Which colours each kind of light has, asked of the box once per setup. */
function useColours(rev: number | undefined) {
  const [known, setKnown] = useState<Colours>({})
  useEffect(() => {
    if (rev != null) api.colours(PAINTS.map(([, hex]) => hex)).then(setKnown, () => null)
  }, [rev])
  /** Ask about a colour that isn't one of the swatches. */
  const learn = async (hex: string) => {
    const more = await api.colours([hex]).catch(() => ({}) as Colours)
    const all: Colours = {}
    for (const [k, v] of Object.entries({ ...known, ...more }))
      all[k] = { mix: v.mix, colours: { ...known[k]?.colours, ...more[k]?.colours } }
    setKnown(all)
    return all
  }
  return [known, learn] as const
}

/**
 * The screen people use during the show. One screen, no scrolling: choose
 * lights (the tiles), then change them. The stage is always there to steer
 * the moving heads and to say where.
 */
export function Run({ openSetup }: { openSetup: () => void }) {
  const { state, frame, say, save, driver } = useLights()
  // Painting: a look being built by tapping lights and colours, not saved yet.
  const [scratch, setScratchState] = useState<Look | null>(null)
  const latest = useRef<Look | null>(null)
  /** Tiles being slid, and where they set off from. */
  const [moving, setMoving] = useState<Record<string, number> | null>(null)
  /** By the tile under each finger: the levels it set off from. */
  const slideFrom = useRef<Record<string, Record<string, number>>>({})
  /** Everything the slides going on now have asked for. */
  const slidTo = useRef<Record<string, number>>({})
  const settle = useRef<ReturnType<typeof setTimeout>>()
  const pushLevels = useMemo(
    () =>
      throttle(async (to: Record<string, number>) => {
        await Promise.all(Object.entries(to).map(([k, v]) => (k === 'all' ? api.master(v) : api.level(`kind:${k}`, v))))
      }, 60),
    [],
  )
  /** When the mix was last changed on this screen. */
  const edited = useRef(0)
  const setScratch = (l: Look | null) => {
    latest.current = l
    setScratchState(l)
  }
  const [zones, setZones] = useState<string[]>([])
  const [box, setBox] = useState<Rect | null>(null)
  /** The kinds of light chosen; none means all of them. */
  const [chosen, setChosen] = useState<string[]>([])
  const [height, setHeight] = useState<Height>('people')
  /** The movers' shape and movement, for when nothing's lighting them yet. */
  const [gobo, setGobo] = useState<string | null>(null)
  const [motion, setMotion] = useState<Motion>('still')
  /** What they were doing before being dragged: they hold still for that. */
  const paused = useRef<Motion | null>(null)
  /** The stage on its own, with the controls out of the way. */
  const [big, setBig] = useState(false)
  /** How the movers will point when they're next steered. */
  const [spread, setSpread] = useState<Spread>('same')
  const [heldId, setHeld] = useState<string | null>(null)
  /** The mover being dragged, when each has its own spot. */
  const grabbed = useRef<string | null>(null)
  const [view, setView] = useStored<View>('view', 'plan')
  const [panel, setPanel] = useState<Panel | null>(null)
  const [menu, setMenu] = useState(false)
  const [lightMenu, setLightMenu] = useState<string | null>(null)
  const [recentred, setRecentred] = useState(0)
  const [locked, setLockedState] = useState(() => localStorage.getItem('locked') === '1')
  const setLocked = (on: boolean) => {
    localStorage.setItem('locked', on ? '1' : '')
    setLockedState(on)
  }
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null)
  const lastSpot = useRef<StagePoint | null>(null)
  /** Where pointing the phone has got to, allowed past the edges onto the walls. */
  const aimed = useRef<{ x: number; y: number } | null>(null)
  const aimedZ = useRef<number | null>(null)
  const undo = useRef<{ scratch: Look | null; lookId: string | null }[]>([])
  const sendSpot = useMemo(() => throttle((l: Look) => api.tryLook(l, 0), 50), [])
  const [listId, setListId] = useStored<string>('setlist', '')
  const [known, learn] = useColours(state?.show.rev)

  const blackout = frame?.blackout ?? false
  const painted = scratch && !frame?.look_id
  useEffect(() => {
    if (frame?.look_id) setScratch(null)
  }, [frame?.look_id])

  // Carry on with whatever mix is playing, made here or on another phone; but
  // not in the middle of changing it here, when the box is a moment behind.
  const mix = frame?.mix ? JSON.stringify(frame.mix) : null
  useEffect(() => {
    if (!mix) return
    const t = setTimeout(() => setScratch(JSON.parse(mix)), Math.max(0, edited.current + 1500 - Date.now()))
    return () => clearTimeout(t)
  }, [mix])

  if (!state) return null
  const { room, fixtures, looks } = state.show
  const positions = state.show.positions ?? []
  const lists = state.show.setlists ?? []

  const groups = frame?.groups ?? []
  const allKinds = groups.filter((g) => g.key.startsWith('kind:')).map((g) => g.name)
  const picked = chosen.filter((k) => allKinds.includes(k))
  const who = picked.length ? picked : allKinds
  const steerable = fixtures.filter((f) => f.aim?.pose)
  const canSteer = who.includes(MOVERS) && steerable.length > 0
  /** The mover picked up by tapping it: the next tap or drag is its alone. */
  const held = canSteer ? steerable.find((f) => f.id === heldId)?.id : undefined

  const area: Area = box ? { zones: [], rect: box } : { zones }
  const everywhere = !zones.length && !box

  /* ------------------------------------------------------ changing a look */

  const remember = () => {
    undo.current.push({ scratch: latest.current, lookId: frame?.look_id ?? null })
    if (undo.current.length > 30) undo.current.shift()
  }
  const undoLast = () => {
    const prev = undo.current.pop()
    if (!prev) return say('Nothing to undo')
    edited.current = Date.now()
    if (prev.scratch) {
      setScratch(prev.scratch)
      api.tryLook(prev.scratch, 600).catch((e) => say(e.message))
    } else if (prev.lookId) api.go(prev.lookId).catch((e) => say(e.message))
    else api.tryLook({ id: '', name: 'Off', layers: [] }, 600)
  }

  const base = (): Look => {
    if (latest.current) return { ...structuredClone(latest.current), id: '', name: 'Your own mix' }
    const active = looks.find((l) => l.id === frame?.look_id)
    return { id: '', name: 'Your own mix', layers: active ? structuredClone(active.layers) : [] }
  }

  const show = (look: Look) => {
    remember()
    edited.current = Date.now()
    setScratch(look)
    api.tryLook(look, 600).catch((e) => say(e.message))
  }

  const goLook = (id: string) => {
    remember()
    setPanel(null)
    api.go(id).catch((e) => say(e.message))
  }

  /** The part of the look one kind of light is following here. */
  const following = (look: Look, kind: string) => {
    const pointed = look.layers.find(isPointed)
    if (kind === MOVERS && everywhere && pointed) return pointed
    return look.layers
      .filter((l) => !isPointed(l) && sameArea(l.area, area))
      .reverse()
      .find((l) => kindsOf(l, allKinds).includes(kind))
  }

  /** What the movers are doing, wherever they are. */
  const moversIn = (look: Look) =>
    look.layers.find(isPointed) ?? [...look.layers].reverse().find((l) => kindsOf(l, allKinds).includes(MOVERS))

  /** Give these kinds of light these colours here, leaving the others be. */
  const put = (look: Look, kinds: string[], colors: string[], fx: Effect) => {
    const pointed = look.layers.filter(isPointed)
    const movers = kinds.includes(MOVERS)
    const were = moversIn(look)
    const only = movers && kinds.length === 1
    // A new effect starts off in time with the beat; new colours keep the pace.
    const before = following(look, kinds[0])
    if (pointed.length && movers && everywhere) {
      pointed.forEach((l) => Object.assign(l, { colors, effect: fx, speed: l.effect === fx ? l.speed : 0.5 }))
      // Unless some movers are still following the look.
      if (only && steerable.every((f) => pointed.some((l) => !l.only?.length || l.only.includes(f.id)))) return
    }
    const layer: Layer = {
      ...newLayer(colors, area),
      effect: fx,
      speed: before?.effect === fx ? before.speed : 0.5,
      motion: movers ? (were?.motion ?? motion) : 'still',
      height,
      lights: only ? 'movers' : 'all',
      kinds: only || kinds.length === allKinds.length ? [] : kinds,
      gobo: movers ? (were ? were.gobo : gobo) : null,
    }
    // Take these lights out of whatever coloured them here before.
    const kept = look.layers
      .filter((l) => !isPointed(l))
      .flatMap((l) => {
        if (!(everywhere || sameArea(l.area, area))) return [l]
        const had = kindsOf(l, allKinds)
        const left = had.filter((k) => !kinds.includes(k))
        if (left.length === had.length) return [l]
        return left.length ? [{ ...l, lights: 'all' as const, kinds: left }] : []
      })
    // The pointed beams stay put, unless the movers were just sent somewhere else.
    look.layers = [...kept, layer, ...(movers && !everywhere ? [] : pointed)]
  }

  const has = (kind: string, hex: string, can: Colours = known) => hex === OFF || can[kind]?.colours[hex] !== 'no'
  const lacking = (hex: string, can: Colours = known) => who.filter((k) => !has(k, hex, can))

  /**
   * The colours the chosen lights have between them, in order: each kind has
   * all of these that it can make. Null if they're doing different things.
   */
  const coloursOf = (look: Look, can: Colours = known): string[] | null => {
    const each = who.map((k) => following(look, k)?.colors.map((c) => c.toLowerCase()))
    const fits = (all: string[]) =>
      who.every((k, i) => {
        const mine = all.filter((c) => has(k, c, can))
        return !mine.length || mine.join() === each[i]?.join()
      })
    const found = each.filter((l): l is string[] => !!l && fits(l))
    return found.sort((a, b) => b.length - a.length)[0] ?? null
  }

  /** Tap: this colour, or one more of them for an effect that goes through several. Hold: only this. */
  const paint = async (hex: string, name = 'that colour', only = false) => {
    const can = hex === OFF || isSwatch(hex) ? known : await learn(hex)
    const cant = lacking(hex, can)
    const able = who.filter((k) => !cant.includes(k))
    if (!able.length) return say(`${listed(cant)} can't make ${name}`)
    const look = base()
    const effects = able.map((k) => following(look, k)?.effect ?? 'solid')
    const fx = effects.every((e) => e === effects[0]) ? effects[0] : 'solid'

    let list = [hex]
    const several = SEVERAL.includes(fx) && hex !== OFF && !only
    if (several) {
      const now = (coloursOf(look, can) ?? []).filter((c) => c !== OFF)
      const custom = now.findIndex((c) => !isSwatch(c))
      if (isSwatch(hex) && now.includes(hex)) list = now.filter((c) => c !== hex)
      // Dragging about the colour pad moves the one odd colour, not adds dozens.
      else if (!isSwatch(hex) && custom >= 0) list = now.map((c, i) => (i === custom ? hex : c))
      else list = [...now, hex]
      if (!list.length) return say('It needs at least one colour')
    }
    // Each kind gets those it can make; one with none stays as it was,
    // rather than going dark.
    const same = new Map<string, string[]>()
    for (const k of who) {
      const mine = list.filter((c) => has(k, c, can))
      if (mine.length) same.set(mine.join(), [...(same.get(mine.join()) ?? []), k])
    }
    same.forEach((kinds, colors) => put(look, kinds, colors.split(','), fx))
    show(look)
    if (fx === 'rainbow' && hex !== OFF) say('Rainbow uses every colour. Pick another effect to see yours')
    else if (cant.length && list.includes(hex))
      say(`${listed(cant)} can't make ${name}, so they ${list.length > 1 ? 'skip it' : 'stayed as they were'}`)
  }

  /** The same colours, doing something else: each kind keeps its own. */
  const changeEffect = (fx: Effect) => {
    const look = base()
    const same = new Map<string, string[]>()
    for (const k of who) {
      const colors = JSON.stringify(following(look, k)?.colors ?? ['#ffffff'])
      same.set(colors, [...(same.get(colors) ?? []), k])
    }
    same.forEach((kinds, colors) => put(look, kinds, JSON.parse(colors), fx))
    show(look)
    if (fx === 'fade' && (coloursOf(look)?.length ?? 1) < 2) say('Now tap the colours to fade between')
  }

  /** Change just the movers' shape or movement, whatever else is going on. */
  const changeMovers = (to: { gobo: string | null } | { motion: Motion }) => {
    if (!who.includes(MOVERS)) return
    if ('gobo' in to) setGobo(to.gobo)
    else setMotion(to.motion)
    const look = base()
    const theirs = look.layers.filter((l) => kindsOf(l, allKinds).includes(MOVERS))
    if (!theirs.length) return say('Now pick a colour to light the movers')
    theirs.forEach((l) => Object.assign(l, to))
    show(look)
  }

  /** Everything at once: every light, wherever the movers are pointed. */
  const playScene = (s: Scene) => {
    const shape = s.gobo && shapes.includes(s.gobo) ? s.gobo : null
    const same = new Map<string, string[]>()
    for (const k of allKinds) {
      const can = s.colors.filter((c) => has(k, c))
      const mine = can.length ? can : s.basic.filter((c) => has(k, c))
      if (mine.length) same.set(mine.join(), [...(same.get(mine.join()) ?? []), k])
    }
    const all = { effect: s.effect, speed: s.speed, motion: s.motion, gobo: shape }
    const layers: Layer[] = []
    same.forEach((kinds, colors) =>
      layers.push({
        ...newLayer(colors.split(','), { zones: [] }),
        ...all,
        height,
        kinds: kinds.length === allKinds.length ? [] : kinds,
      }),
    )
    const theirs = layers.find((l) => kindsOf(l, allKinds).includes(MOVERS))
    const pointed = base()
      .layers.filter(isPointed)
      .map((l) => ({ ...l, ...all, brightness: 1, colors: theirs?.colors ?? l.colors }))
    setChosen([])
    setZones([])
    setBox(null)
    setHeld(null)
    setGobo(shape)
    setMotion(s.motion)
    show({ id: '', name: s.name, layers: [...layers, ...pointed] })
  }

  /** The movers go back to whatever the rest of the look has them do. */
  const stopPointing = () => {
    const look = base()
    look.layers = look.layers.filter((l) => !isPointed(l))
    lastSpot.current = null
    setHeld(null)
    show(look)
  }

  /** Point movers here: all of them, or just one. */
  const pointLayer = (look: Look, p: StagePoint, h: Height, how: Spread, one?: string): Layer => {
    const s = how === 'fan' ? 0.9 : 0.04
    const pointed = look.layers.filter(isPointed)
    const held = (one && pointed.find((l) => l.only?.includes(one))) || pointed[0] || following(look, MOVERS)
    const i = fixtures.findIndex((f) => (one ? f.id === one : f.aim?.pose))
    const now = i >= 0 ? frame?.lights?.[i]?.c : undefined
    const lit = held?.colors.some((c) => c !== OFF)
    return {
      ...newLayer(lit ? held!.colors : now && now !== OFF ? [now] : ['#ffffff'], {
        zones: [],
        rect: { x0: p.x - s, y0: p.y - s, x1: p.x + s, y1: p.y + s },
      }),
      effect: held?.effect ?? 'solid',
      speed: held?.speed ?? 0.5,
      brightness: held?.brightness ?? 1,
      gobo: held ? held.gobo : gobo,
      motion: held ? held.motion : motion,
      lights: 'movers',
      height: h,
      z: p.z ?? null,
      only: one ? [one] : [],
    }
  }

  /** Where a mover's beam is now, or the mover itself if it's dark. */
  const beamAt = (f: Fixture): StagePoint => {
    const at = frame?.lights?.[fixtures.indexOf(f)]?.at
    const [x, y, z] = at ?? f.aim!.pose!.pos
    return { x, y, z }
  }

  /** The spot a mover has been given, rather than where a movement has it now. */
  const homeOf = (look: Look, f: Fixture): StagePoint | undefined => {
    const pointed = look.layers.filter(isPointed)
    const own = pointed.find((l) => l.only?.includes(f.id))
    if (own) return middle(own)
    const shared = pointed.find((l) => !l.only?.length)
    if (!shared) return frame?.lights?.[fixtures.indexOf(f)]?.at ? beamAt(f) : undefined
    const spot = middle(shared)
    if (spreadOf([shared]) !== 'fan') return spot
    const across = [...steerable].sort((a, b) => a.aim!.pose!.pos[0] - b.aim!.pose!.pos[0]).indexOf(f)
    const { x0, x1 } = shared.area.rect!
    return { ...spot, x: clamp(x0 + ((x1 - x0) * (across + 0.5)) / steerable.length, room.width) }
  }

  /** The mover whose beam is nearest the finger, as this view shows it. */
  const nearest = (p: StagePoint) => {
    const far = (f: Fixture) => {
      const b = beamAt(f)
      return Math.hypot(b.x - p.x, view === 'front' ? (b.z ?? 0) - (p.z ?? 0) : b.y - p.y)
    }
    return steerable.reduce((a, b) => (far(b) < far(a) ? b : a)).id
  }

  // The moving heads go where the finger is, keeping their colour.
  const spotAt = (
    kind: PointerKind,
    p: StagePoint,
    h: Height = height,
    how: Spread = spreadNow,
    mine: string | null = held ?? null,
  ) => {
    if (!steerable.length) return
    lastSpot.current = p
    edited.current = Date.now()
    if (kind === 'down') {
      remember()
      grabbed.current = mine ?? (how === 'each' ? nearest(p) : null)
    }
    const one = mine ?? (how === 'each' ? (grabbed.current ??= nearest(p)) : undefined)
    const look = base()
    if (one) {
      // The others stay where they are, whether pointed as one or by the look.
      const own = look.layers.filter((l) => isPointed(l) && l.only?.length)
      const shared = look.layers.find((l) => isPointed(l) && !l.only?.length)
      const apart = steerable
        .filter((f) => !own.some((l) => l.only!.includes(f.id)))
        .flatMap((f) => {
          const at = homeOf(look, f)
          return at ? [pointLayer(look, at, h, 'each', f.id)] : []
        })
      look.layers = [...look.layers.filter((l) => l !== shared), ...apart]
    }
    const layer = pointLayer(look, p, h, one ? 'each' : how, one)
    look.layers = [...look.layers.filter((l) => !isPointed(l) || (one && !l.only?.includes(one))), layer]
    // They hold still under the finger, then carry on about their new spot.
    paused.current ??= layer.motion
    for (const l of look.layers) if (isPointed(l)) l.motion = kind === 'up' ? paused.current : 'still'
    setScratch(look)
    if (kind === 'up') {
      grabbed.current = null
      paused.current = null
      api.tryLook(look, 0).catch((e) => say(e.message))
    } else sendSpot(look)
  }

  /** Tap a mover to pick it up, and again to put it down. Other lights have a menu. */
  const tapLight = (id: string) => {
    const f = steerable.find((x) => x.id === id)
    if (!f) return setLightMenu(id)
    setLightMenu(null)
    if (!who.includes(MOVERS)) setChosen([MOVERS])
    setHeld(held === id ? null : id)
    if (held !== id && !localStorage.getItem('toldHeld')) {
      localStorage.setItem('toldHeld', '1')
      say(`Now tap where ${f.name} should point. Tap it again when you're done`)
    }
  }

  /** Together, spread out, or each on its own: beams already pointed change to suit. */
  const changeSpread = (how: Spread) => {
    setSpread(how)
    setHeld(null)
    setPanel(null)
    if (how === 'each') say("Drag each mover's beam where you want it")
    const look = base()
    const pointed = look.layers.filter(isPointed)
    if (!pointed.length || how === spreadOf(pointed)) return
    const layers =
      how === 'each'
        ? steerable.map((f) => pointLayer(look, homeOf(look, f) ?? beamAt(f), height, how, f.id))
        : [pointLayer(look, lastSpot.current ?? middle(pointed[0]), height, how)]
    look.layers = [...look.layers.filter((l) => !isPointed(l)), ...layers]
    show(look)
  }

  /** Send the movers to a whole area, spread out over it. */
  const goArea = (rect: Rect) => {
    setHeld(null)
    setPanel(null)
    const look = base()
    const c = { x: (rect.x0 + rect.x1) / 2, y: (rect.y0 + rect.y1) / 2 }
    const layer = pointLayer(look, c, height, 'fan')
    layer.area = { zones: [], rect }
    layer.z = null
    look.layers = [...look.layers.filter((l) => !isPointed(l)), layer]
    lastSpot.current = c
    show(look)
  }

  const goPosition = (p: Position) => {
    setHeight(p.height)
    setHeld(null)
    const each = p.each?.filter((e) => steerable.some((f) => f.id === e.light)) ?? []
    if (each.length) {
      setSpread('each')
      const look = base()
      const layers = each.map((e) => pointLayer(look, e, p.height, 'each', e.light))
      look.layers = [...look.layers.filter((l) => !isPointed(l)), ...layers]
      lastSpot.current = { x: p.x, y: p.y, z: p.z }
      return show(look)
    }
    const how = spreadNow === 'each' ? 'same' : spreadNow
    setSpread(how)
    spotAt('down', { x: p.x, y: p.y, z: p.z }, p.height, how, null)
    spotAt('up', { x: p.x, y: p.y, z: p.z }, p.height, how, null)
  }

  const savePosition = async () => {
    const pointed = now.layers.filter(isPointed)
    if (!pointed.length) return say('Drag the beams somewhere first')
    const name = prompt('Name this position (who or what is there?)')
    if (!name) return
    const own = pointed.filter((l) => l.only?.length)
    const each = own.map((l) => ({ light: l.only![0], ...middle(l) }))
    const mean = (vs: number[]) => vs.reduce((a, b) => a + b, 0) / vs.length
    const p = each.length
      ? { x: mean(each.map((e) => e.x)), y: mean(each.map((e) => e.y)), z: null }
      : middle(pointed[0])
    const ok = await save((s) => {
      s.positions = [
        ...(s.positions ?? []),
        { id: newId(), name, x: p.x, y: p.y, height, z: p.z ?? null, ...(each.length ? { each } : {}) },
      ]
    })
    if (ok) say(`Saved "${name}"`)
  }

  const forgetPosition = async (p: Position) => {
    if (locked || !confirm(`Forget "${p.name}"?`)) return
    await save((s) => {
      s.positions = (s.positions ?? []).filter((q) => q.id !== p.id)
    })
  }

  // Sliding a chosen tile moves every chosen one, keeping the balance between
  // them; any other moves alone. The All tile is the whole rig's brightness.
  const levelOf = (kind: string) => groups.find((g) => g.key === `kind:${kind}`)?.level ?? 1
  const slideTiles = (tile: string, v: number) => {
    const together = picked.includes(tile) ? picked : [tile]
    const from = (slideFrom.current[tile] ??=
      tile === 'all' ? { all: frame?.master ?? 1 } : Object.fromEntries(together.map((k) => [k, levelOf(k)])))
    const top = from[tile]
    const to = Object.fromEntries(
      Object.entries(from).map(([k, l]) => [k, k === tile || top <= 0 ? v : clamp((l / top) * v, 1)]),
    )
    clearTimeout(settle.current)
    slidTo.current = { ...slidTo.current, ...to }
    setMoving(slidTo.current)
    pushLevels(slidTo.current)
  }
  const slid = (tile: string) => {
    delete slideFrom.current[tile]
    if (Object.keys(slideFrom.current).length) return
    slidTo.current = {}
    clearTimeout(settle.current)
    settle.current = setTimeout(() => setMoving(null), 400)
  }

  const toggleZone = (id: string) => {
    setBox(null)
    setZones((zs) => (zs.includes(id) ? zs.filter((z) => z !== id) : [...zs, id]))
  }

  // On the plan: drag to steer the movers (or, with only fixed lights
  // chosen, to draw round the ones you want); tap a light, or a zone.
  const onPlan = (kind: PointerKind, x: number, y: number) => {
    if (kind === 'down') {
      drag.current = { x, y, moved: false }
      return
    }
    const d = drag.current
    if (!d) return
    const at = wallPoint(x, y, room, height)
    if (kind === 'move') {
      const first = !d.moved && Math.hypot(x - d.x, y - d.y) > Math.max(room.width, room.depth) / 40
      if (!d.moved && !first) return
      d.moved = true
      if (canSteer) spotAt(first ? 'down' : 'move', at)
      else setBox({ x0: d.x, y0: d.y, x1: x, y1: y })
      return
    }
    drag.current = null
    if (d.moved) {
      if (canSteer) spotAt('up', at)
      return
    }
    // The nearest light under the finger, a mover first.
    const size = Math.max(room.width, room.depth)
    const far = (f: Fixture) => {
      const b = bodyOf(f)
      return b ? Math.hypot(clamp(b[0], room.width) - x, clamp(b[1], room.depth) - y) : Infinity
    }
    const closest = (fs: Fixture[], reach: number) =>
      fs.filter((f) => far(f) < reach).sort((a, b) => far(a) - far(b))[0]
    const light = closest(steerable, size / (held ? 16 : 11)) ?? closest(fixtures, size / 22)
    if (light) return tapLight(light.id)
    if (held) {
      spotAt('down', at)
      return spotAt('up', at)
    }
    const z = room.zones.find(({ rect: r }) => {
      const inside = (v: number, a: number, b: number) => v >= Math.min(a, b) && v <= Math.max(a, b)
      return inside(x, r.x0, r.x1) && inside(y, r.y0, r.y1)
    })
    if (z) toggleZone(z.id)
    else {
      setZones([])
      setBox(null)
    }
  }

  const saveScratch = async () => {
    const mix = latest.current
    if (!mix) return
    const name = prompt('Name this look')
    if (!name) return
    const id = newId()
    if (await save((s) => void s.looks.push({ ...mix, id, name }))) {
      say(`Saved "${name}"`)
      api.go(id)
    }
  }

  /* ------------------------------------------------------------ the show */

  // Go: the next step of the set list running (or picked), else the next look.
  const list: SetList | undefined =
    lists.find((l) => l.id === frame?.cue?.list) ?? lists.find((l) => l.id === listId) ?? lists[0]
  const cueIndex = list && frame?.cue?.list === list.id ? frame.cue.index : -1
  const nextLook = (() => {
    if (list) {
      const c = list.cues[cueIndex + 1]
      return c ? looks.find((l) => l.id === c.look_id) : undefined
    }
    const i = looks.findIndex((l) => l.id === frame?.look_id)
    return looks[(i + 1) % Math.max(1, looks.length)]
  })()
  const go = () => {
    remember()
    if (list) {
      if (cueIndex + 1 >= list.cues.length) return say('That was the last step')
      api.cue(list.id, { index: cueIndex + 1 }).catch((e) => say(e.message))
    } else if (nextLook) api.go(nextLook.id).catch((e) => say(e.message))
  }
  const back = () => {
    if (list && cueIndex > 0) api.cue(list.id, { index: cueIndex - 1 }).catch((e) => say(e.message))
  }

  /* -------------------------------------------------------------- pieces */

  const now = scratch ?? looks.find((l) => l.id === frame?.look_id) ?? { id: '', name: '', layers: [] }
  const pointedNow = now.layers.filter(isPointed)
  const spreadNow = pointedNow.length ? spreadOf(pointedNow) : spread
  /** Where the movers are pointed, in a word or two. */
  const places: [string, Rect][] = [
    ...room.zones.map((z): [string, Rect] => [z.name, z.rect]),
    ['Whole room', { x0: 0, y0: 0, x1: room.width, y1: room.depth }],
  ]
  const alike = (a: Rect, b: Rect) => (['x0', 'y0', 'x1', 'y1'] as const).every((k) => Math.abs(a[k] - b[k]) < 0.01)
  const whereNow = (() => {
    if (pointedNow.length === 1) return places.find(([, r]) => alike(r, pointedNow[0].area.rect!))?.[0] ?? 'A spot'
    if (pointedNow.length) return 'Own spots'
    const a = moversIn(now)?.area
    if (a?.rect) return 'An area'
    return a?.zones.length
      ? a.zones.map((id) => room.zones.find((z) => z.id === id)?.name ?? '').join(' + ')
      : 'Whole room'
  })()
  /** The phone points them all, never one. */
  const byPhone: Spread = spreadNow === 'each' ? 'same' : spreadNow
  const theirs = who.map((k) => following(now, k))
  const onEffect = theirs.every((l) => l && l.effect === theirs[0]?.effect) ? theirs[0]?.effect : null
  const colours = coloursOf(now) ?? []
  /** The colours in use, in order, to mark on the swatches. */
  const inUse = onEffect && ONE.includes(onEffect) ? colours.slice(0, 1) : colours
  const place = (hex: string) => {
    const i = inUse.indexOf(hex)
    return i < 0 ? null : inUse.length > 1 ? i + 1 : 0
  }
  const odd = inUse.find((c) => c !== OFF && !isSwatch(c))
  const pointing = now.layers.some(isPointed)
  const shapes = shapesOf(fixtures, state.drivers)
  const moversNow = moversIn(now)
  const shapeNow = moversNow ? (moversNow.gobo ?? null) : gobo
  const motionNow = paused.current ?? moversNow?.motion ?? motion
  const sceneNow = !frame?.look_id && !blackout ? now.name : null

  const modes = { solo: frame?.solo ?? [], out: frame?.out ?? [], hold: frame?.hold ?? [] }
  const anyModes = modes.solo.length + modes.out.length + modes.hold.length > 0
  const menuFixture = fixtures.find((f) => f.id === lightMenu)

  /** The colour a kind of light is showing now, for its tile. */
  const showing = (kind: string) => {
    const i = fixtures.findIndex((f, i) => {
      const d = driver(f.driver)
      return (d?.caps.moves ? MOVERS : (d?.short ?? d?.name)) === kind && frame?.lights?.[i]?.c !== OFF
    })
    const l = frame?.lights?.[i]
    return l?.heads?.find((h) => h.c !== OFF)?.c ?? l?.c ?? OFF
  }

  const pickKind = (k: string) =>
    setChosen(picked.includes(k) ? (picked.length > 1 ? picked.filter((x) => x !== k) : picked) : [...picked, k])

  const autoOn = !!frame?.auto?.on
  const ask = (mood: (typeof ASKS)[number][0]) => api.askAuto(mood).catch((e) => say(e.message))

  const item = (name: string, run: () => void, stay = false) => (
    <button
      key={name}
      onClick={() => {
        if (!stay) setMenu(false)
        run()
      }}
    >
      {name}
    </button>
  )

  return (
    <div className={`cs ${big ? 'big' : ''}`}>
      <header className="cs-head">
        <Status />
        <h1>{blackout ? 'Blackout' : (frame?.look_name ?? '')}</h1>
        {anyModes && (
          <button className="cs-letgo" onClick={() => api.lightMode(null, 'none')}>
            Let all lights go
          </button>
        )}
        <TempoControl />
        <button className="cs-bare" aria-label="Menu" aria-expanded={menu} onClick={() => setMenu(!menu)}>
          <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <circle cx="5" cy="12" r="2" />
            <circle cx="12" cy="12" r="2" />
            <circle cx="19" cy="12" r="2" />
          </svg>
        </button>
      </header>

      <div className="cs-body">
        <div className={`cs-stage ${canSteer && positions.length ? 'spotted' : ''}`}>
          {fixtures.length === 0 ? (
            <button className="empty" onClick={openSetup}>
              <b>No lights set up yet</b>
              <span>Tap here to add your lights - it takes a minute.</span>
            </button>
          ) : (
            <Stage
              view={view}
              room={room}
              fixtures={fixtures}
              lights={frame?.lights}
              selectedZones={box ? [] : zones}
              highlight={box ? [box] : []}
              spot={canSteer}
              height={height}
              onPointer={onPlan}
              onSpot={spotAt}
              onLight={tapLight}
              held={held}
              maxHeight="100%"
              marks={canSteer ? positions : undefined}
            />
          )}
          {fixtures.length > 0 && (
            <div className="cs-views" role="group" aria-label="View">
              {VIEWS.map((v) => (
                <button
                  key={v.id}
                  className={view === v.id ? 'on' : ''}
                  aria-pressed={view === v.id}
                  onClick={() => {
                    setView(v.id)
                    if (v.id === '3d' && canSteer && !localStorage.getItem('told3d')) {
                      localStorage.setItem('told3d', '1')
                      say('One finger points the movers. Two fingers turn the view, and pinch to zoom')
                    }
                  }}
                >
                  {v.name}
                </button>
              ))}
              <span className="grow" />
              {held && (
                <button
                  className="cs-held"
                  aria-label={`More for ${fixtures.find((f) => f.id === held)?.name}`}
                  onClick={() => setLightMenu(lightMenu === held ? null : held)}
                >
                  {fixtures.find((f) => f.id === held)?.name} ⋯
                </button>
              )}
              <button
                className={big ? 'on' : ''}
                aria-pressed={big}
                aria-label={big ? 'Bring the controls back' : 'Just the stage'}
                onClick={() => setBig(!big)}
              >
                <svg
                  width="16"
                  height="16"
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  aria-hidden="true"
                >
                  <path d="M6 2H2v4M10 14h4v-4M2 2l4.500 4.500M14 14l-4.500-4.500" strokeLinecap="round" />
                </svg>
              </button>
            </div>
          )}
          {canSteer && positions.length > 0 && (
            <Spots
              spots={positions}
              onGo={goPosition}
              onForget={locked ? undefined : forgetPosition}
              onSave={pointing && !locked ? savePosition : undefined}
              onAll={() => setPanel('spots')}
            />
          )}
          <div className="cs-pills">
            {autoOn && (
              <div className="cs-ask">
                {ASKS.map(([mood, name]) => (
                  <button
                    key={name}
                    className={frame?.auto?.asked && frame.auto.mood === mood ? 'on' : ''}
                    // As it's touched, not when it's let go: this is played in time.
                    onPointerDown={(e) => {
                      if (e.button === 0) ask(mood)
                    }}
                    onClick={(e) => {
                      if (e.detail === 0) ask(mood)
                    }}
                  >
                    {name}
                  </button>
                ))}
              </div>
            )}
            {autoOn && <MindStrip frame={frame!} onOpen={() => setPanel('mind')} />}
            {!autoOn && pointing && canSteer && (
              <>
                <button onClick={stopPointing}>Reset</button>
                {!locked && !positions.length && <button onClick={savePosition}>Save spot</button>}
              </>
            )}
            {!autoOn && <span className="grow" />}
            {!autoOn && canSteer && !room.upside_down && (
              <button
                aria-label={`The movers aim at: ${HEIGHTS.find((h) => h.id === height)?.name}. Tap to change`}
                onClick={() => {
                  const h = HEIGHTS[(HEIGHTS.findIndex((x) => x.id === height) + 1) % HEIGHTS.length].id
                  setHeight(h)
                  const look = base()
                  const pointed = look.layers.filter(isPointed)
                  const layers = pointed.length ? pointed : [following(look, MOVERS)]
                  for (const l of layers) if (l) Object.assign(l, { height: h }, isPointed(l) ? { z: null } : {})
                  show(look)
                }}
              >
                {height === 'floor' ? 'At floor' : height === 'people' ? 'At people' : 'Up'}
              </button>
            )}
            {!autoOn && canSteer && (
              <button
                className="cs-where"
                aria-label={`The movers point at: ${whereNow}. Tap to change`}
                onClick={() => setPanel('where')}
              >
                Movers: {whereNow} ▾
              </button>
            )}
          </div>
          {menuFixture && (
            <div className="cs-light">
              <b>{menuFixture.name}</b>
              <div>
                {(['solo', 'hold', 'out'] as const).map((m) => (
                  <button
                    key={m}
                    className={modes[m].includes(menuFixture.id) ? 'on' : ''}
                    onClick={() => {
                      api.lightMode(menuFixture.id, modes[m].includes(menuFixture.id) ? 'none' : m)
                      setLightMenu(null)
                    }}
                  >
                    {m === 'solo' ? 'Only this' : m === 'hold' ? 'Keep its colour' : 'Leave it out'}
                  </button>
                ))}
              </div>
              <div>
                <button
                  onClick={() =>
                    api
                      .identify(menuFixture.id, true)
                      .then(() => setTimeout(() => api.identify(menuFixture.id, false), 2000))
                  }
                >
                  Flash it
                </button>
                <button onClick={() => setLightMenu(null)}>Close</button>
              </div>
            </div>
          )}
        </div>

        <div className="cs-side">
          <div className="cs-tiles" role="group" aria-label="Which lights, and how bright">
            <Tile
              name="All"
              color="#8a8aa0"
              level={frame?.master ?? 1}
              on={!picked.length}
              onPick={() => setChosen([])}
              moving={moving?.all}
              onSlide={(v) => slideTiles('all', v)}
              onDone={() => slid('all')}
            />
            {allKinds.length > 1 &&
              allKinds.map((k) => (
                <Tile
                  key={k}
                  name={called(k)}
                  color={showing(k)}
                  level={levelOf(k)}
                  moving={moving?.[k]}
                  on={picked.includes(k)}
                  onPick={() => pickKind(k)}
                  onSlide={(v) => slideTiles(k, v)}
                  onDone={() => slid(k)}
                />
              ))}
          </div>

          <div className="cs-colours" role="group" aria-label="Colour">
            {PAINTS.map(([name, hex]) => {
              const cant = lacking(hex)
              // Only for choosing the lights that have it.
              if (hex === ALL_AT_ONCE && cant.length * 2 > who.length) return null
              // Nothing chosen has it: no use showing it.
              if (cant.length === who.length && who.length) return null
              return (
                <Swatch
                  key={hex}
                  color={hex === ALL_AT_ONCE ? undefined : hex}
                  className={hex === ALL_AT_ONCE ? 'every' : ''}
                  place={place(hex)}
                  label={cant.length ? `${name} (not ${listed(cant)})` : name}
                  onTap={() => paint(hex, name.toLowerCase())}
                  onHold={() => paint(hex, name.toLowerCase(), true)}
                >
                  {cant.length > 0 && (
                    <span className="cs-cant">
                      <NotIcon />
                      <span>{`${called(cant[0])}${cant.length > 1 ? ` +${cant.length - 1}` : ''}`}</span>
                    </span>
                  )}
                </Swatch>
              )
            })}
            {who.some((k) => known[k]?.mix) && (
              <Swatch
                className="any"
                place={odd ? place(odd) : null}
                label="Any colour"
                onTap={() => setPanel('colour')}
              />
            )}
            <button className={`off ${inUse[0] === OFF ? 'on' : ''}`} onClick={() => paint(OFF)}>
              Off
            </button>
          </div>

          {steerable.length > 0 && (
            <Group name="Move" off={!who.includes(MOVERS)}>
              {MOTIONS.map((m) => (
                <button
                  key={m.id}
                  className={motionNow === m.id ? 'on' : ''}
                  aria-pressed={motionNow === m.id}
                  title={m.says}
                  aria-label={motionNow === m.id && TUNES[m.id] && !locked ? `${m.name}. Tap to adjust it` : m.name}
                  onClick={() =>
                    motionNow === m.id && TUNES[m.id] && !locked ? setPanel('move') : changeMovers({ motion: m.id })
                  }
                >
                  {m.name}
                  {motionNow === m.id && TUNES[m.id] && !locked && <small aria-hidden="true">Adjust</small>}
                </button>
              ))}
            </Group>
          )}
          {shapes.length > 1 && (
            <Group name="Shape" off={!who.includes(MOVERS)}>
              <ShapeKeys shapes={shapes} value={shapeNow} onChange={(gobo) => changeMovers({ gobo })} />
            </Group>
          )}
          <Group name="Effect">
            {PAINT_EFFECTS.map((fx) => (
              <button
                key={fx}
                className={onEffect === fx ? 'on' : ''}
                aria-pressed={onEffect === fx}
                onClick={() => changeEffect(fx)}
              >
                {EFFECTS.find((e) => e.id === fx)?.name}
              </button>
            ))}
          </Group>
        </div>

        <div className="cs-looks" role="group" aria-label="Everything at once">
          {SCENES.map((s) => (
            <button
              key={s.name}
              className={`cs-look ${sceneNow === s.name ? 'on' : ''}`}
              aria-pressed={sceneNow === s.name}
              style={{ background: `linear-gradient(120deg, ${s.colors.filter((c) => c !== ALL_AT_ONCE).join(', ')})` }}
              onClick={() => playScene(s)}
            >
              <span>{s.name}</span>
            </button>
          ))}
        </div>

        <footer className="cs-bar">
          {canSteer && (
            <PointButton
              key={recentred}
              recentre={false}
              small
              label="Hold to point the movers"
              onStart={() => {
                const p = lastSpot.current ?? { x: room.width / 2, y: room.depth / 2 }
                aimed.current = { x: p.x, y: p.y }
                remember()
              }}
              surface={pointSurface(room)}
              marks={[
                { x: room.width / 2, y: Math.min(0.15, room.depth / 4) },
                { x: Math.min(0.15, room.width / 4), y: room.depth / 2 },
              ]}
              onPoint={(x, y, z) => {
                const v = aimed.current
                if (!v) return
                v.x = Math.max(-WALL_REACH, Math.min(room.width + WALL_REACH, x))
                v.y = Math.max(-WALL_REACH, Math.min(room.depth + WALL_REACH, y))
                // Pointing at the other surface (the real floor, rehearsing
                // upside down): straight there, at its height.
                aimedZ.current = z ?? null
                spotAt('move', z != null ? { x: v.x, y: v.y, z } : wallPoint(v.x, v.y, room, height), height, byPhone)
              }}
              onEnd={() => {
                const v = aimed.current
                const z = aimedZ.current
                if (v)
                  spotAt('up', z != null ? { x: v.x, y: v.y, z } : wallPoint(v.x, v.y, room, height), height, byPhone)
                aimed.current = null
              }}
            />
          )}
          <Presets looks={looks} now={blackout ? null : frame?.look_id} onGo={goLook} onAll={() => setPanel('looks')} />
          {list && (
            <button className="cs-go" onClick={go} disabled={!nextLook}>
              <b>Go</b>
              {nextLook && <span>{nextLook.name}</span>}
            </button>
          )}
          <button
            className={`cs-auto ${autoOn ? 'on' : ''}`}
            aria-pressed={autoOn}
            aria-label={autoOn ? `Auto is on: ${thinking(frame!)}` : 'Auto: run the lights from the music'}
            onClick={() => api.auto(!autoOn).catch((e) => say(e.message))}
          >
            <b>Auto</b>
            {autoOn && <span>{thinking(frame!)}</span>}
          </button>
          <button className={`cs-blackout ${blackout ? 'on' : ''}`} onClick={() => api.blackout(!blackout)}>
            {blackout ? 'Lights on' : 'Blackout'}
          </button>
        </footer>
      </div>

      {menu && (
        <div className="cs-menu-back" onClick={() => setMenu(false)}>
          <div className="cs-menu" onClick={(e) => e.stopPropagation()}>
            {item('Undo', undoLast, true)}
            {groups.some((g) => g.key.startsWith('zone:')) && item('Brightness by area', () => setPanel('areas'))}
            {list && item('Set list', () => setPanel('setlist'))}
            {canPoint() && item('Recentre phone pointing', () => (forgetRoom(), setRecentred((n) => n + 1)))}
            {item('Status display', () => location.assign('/display'))}
            {locked ? (
              <Unlock
                onUnlock={() => {
                  setLocked(false)
                  setMenu(false)
                  say('Unlocked')
                }}
              />
            ) : (
              <>
                {item('Lock Setup', () => setLocked(true))}
                {item('Setup', openSetup)}
              </>
            )}
          </div>
        </div>
      )}

      {panel === 'looks' && (
        <Sheet title="Saved looks" onClose={() => setPanel(null)}>
          {painted && !locked && (
            <button className="wide primary" onClick={saveScratch}>
              Save what's on now as a look
            </button>
          )}
          <div className="cs-all">
            {looks.map((look) => (
              <LookButton
                key={look.id}
                look={look}
                on={frame?.look_id === look.id && !blackout}
                onGo={() => goLook(look.id)}
              />
            ))}
          </div>
          <p className="hint">
            A saved look sets everything: colour, movement, shape and effect. Tap to fade to it. Hold to flash it until
            you let go.
          </p>
        </Sheet>
      )}
      {panel === 'mind' && frame && (
        <Sheet title="What Auto is thinking" onClose={() => setPanel(null)}>
          <Mind frame={frame} />
        </Sheet>
      )}
      {panel === 'spots' && (
        <Sheet title="Saved spots" onClose={() => setPanel(null)}>
          <div className="cs-all">
            {positions.map((p) => (
              <SpotButton
                key={p.id}
                spot={p}
                onGo={() => (setPanel(null), goPosition(p))}
                onForget={locked ? undefined : () => forgetPosition(p)}
              />
            ))}
          </div>
          <p className="hint">Tap to point the movers there. Hold to forget it.</p>
        </Sheet>
      )}
      {panel === 'colour' && (
        <Sheet title="Any colour" onClose={() => setPanel(null)}>
          <AnyColour onPick={(hex) => void paint(hex)} />
        </Sheet>
      )}
      {panel === 'move' && TUNES[motionNow] && (
        <Sheet title={`Adjust ${MOTIONS.find((m) => m.id === motionNow)?.name}`} onClose={() => setPanel(null)}>
          <TuneMove
            key={motionNow}
            motion={motionNow}
            tune={{ ...AS_IT_COMES, ...room.moves?.[motionNow] }}
            onError={(e) => say(e.message)}
          />
        </Sheet>
      )}
      {panel === 'where' && (
        <Sheet title="Where the movers point" onClose={() => setPanel(null)}>
          <div className="cs-places">
            {places.map(([name, rect]) => (
              <button
                key={name}
                className={whereNow === name ? 'on' : ''}
                aria-pressed={whereNow === name}
                onClick={() => goArea(rect)}
              >
                {name}
              </button>
            ))}
          </div>
          <p className="hint">Or close this and drag on the picture to point them at one spot:</p>
          {SPREADS.map((x) => (
            <button
              key={x.id}
              className={`cs-choice ${x.id === spreadNow ? 'on' : ''}`}
              aria-pressed={x.id === spreadNow}
              onClick={() => changeSpread(x.id)}
            >
              <b>{x.name}</b>
              <span>{x.about}</span>
            </button>
          ))}
        </Sheet>
      )}
      {panel === 'areas' && (
        <Sheet title="Brightness by area" onClose={() => setPanel(null)}>
          <AreaFaders />
        </Sheet>
      )}
      {panel === 'setlist' && list && (
        <Sheet title="Set list" onClose={() => setPanel(null)}>
          <SetListPanel
            lists={lists}
            list={list}
            index={cueIndex}
            onPick={(l) => setListId(l)}
            onJump={(i) => (remember(), api.cue(list.id, { index: i }).catch((e) => say(e.message)))}
          />
          <button className="wide" onClick={back} disabled={cueIndex <= 0}>
            Back a step
          </button>
        </Sheet>
      )}
    </div>
  )
}

/** The few things worth changing about a movement, felt on the lights as they're slid, and kept with the room. */
function TuneMove({ motion, tune, onError }: { motion: Motion; tune: Tune; onError: (e: Error) => void }) {
  const [now, setNow] = useState(tune)
  const send = useMemo(() => throttle((t: Tune) => api.tuneMove(motion, t).catch(onError), 200), [motion])
  const change = (to: Partial<Tune>) => {
    const next = { ...now, ...to }
    setNow(next)
    send(next)
  }
  // As it comes is in the middle, a third the size to three times either side.
  const slid = (k: keyof Tune) => (k === 'apart' ? now.apart / apartMost : (Math.log(now[k]) / Math.log(3) + 1) / 2)
  const apartMost = motion === 'wave' ? 2 : 1
  const says = (k: keyof Tune) =>
    k !== 'apart'
      ? Math.abs(now[k] - 1) < 0.03
        ? 'Usual'
        : `${Math.round(now[k] * 100)}%`
      : now.apart < 0.03
        ? 'All together'
        : `${Math.round((now.apart / apartMost) * 100)}%`
  return (
    <>
      {TUNES[motion]!.map(([k, name]) => (
        <Slider
          key={k}
          label={name}
          value={clamp(slid(k), 1)}
          format={() => says(k)}
          onChange={(v) => {
            const size = 3 ** (2 * v - 1)
            change({ [k]: k === 'apart' ? (v < 0.03 ? 0 : v * apartMost) : Math.abs(size - 1) < 0.06 ? 1 : size })
          }}
        />
      ))}
      <div className="cs-places" role="group" aria-label="Speed">
        {PACES.map(([pace, name]) => (
          <button
            key={pace}
            className={now.pace === pace ? 'on' : ''}
            aria-pressed={now.pace === pace}
            onClick={() => change({ pace })}
          >
            {name}
          </button>
        ))}
      </div>
      <button className="wide" onClick={() => change(AS_IT_COMES)}>
        Back to usual
      </button>
      <p className="hint">Kept for this room. Every look, and Auto, uses it.</p>
    </>
  )
}

const clamp = (v: number, hi: number, lo = 0) => Math.min(hi, Math.max(lo, v))

/** "Movers", or "Movers and Revo". */
const listed = (kinds: string[]) => kinds.map(called).join(' and ')

/** Where a light is drawn on the plan. */
const bodyOf = (f: Fixture): [number, number] | null => {
  const at = f.aim?.pose?.pos ?? f.aim?.at ?? f.mount
  return at ? [at[0], at[1]] : f.place ? [f.place.x, f.place.y] : null
}

function NotIcon() {
  return (
    <svg
      viewBox="0 0 16 16"
      width="14"
      height="14"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      aria-hidden="true"
    >
      <circle cx="8" cy="8" r="6" />
      <path d="M4 12 12 4" />
    </svg>
  )
}

/** A colour: tap for it, hold for only it. Wears a ring when in use, and its place among several. */
function Swatch({
  color,
  place,
  label,
  className = '',
  onTap,
  onHold,
  children,
}: {
  color?: string
  /** Null: not in use. 0: the only one. Else which one it is, from 1. */
  place: number | null
  label: string
  className?: string
  onTap: () => void
  onHold?: () => void
  children?: ReactNode
}) {
  const timer = useRef<ReturnType<typeof setTimeout>>()
  const held = useRef(false)
  const stop = () => clearTimeout(timer.current)
  return (
    <button
      className={`${className} ${place != null ? 'on' : ''}`}
      style={{ background: color }}
      aria-pressed={place != null}
      aria-label={place ? `${label}, number ${place}` : label}
      title={label}
      onPointerDown={() => {
        held.current = false
        if (onHold)
          timer.current = setTimeout(() => {
            held.current = true
            onHold()
          }, 450)
      }}
      onPointerUp={stop}
      onPointerLeave={stop}
      onPointerCancel={stop}
      onContextMenu={(e) => e.preventDefault()}
      onClick={() => {
        if (!held.current) onTap()
        held.current = false
      }}
    >
      {!!place && <span className="cs-nth">{place}</span>}
      {children}
    </button>
  )
}

/** Saved looks along the bottom: as many as fit, and a button for the rest. */
function Presets({
  looks,
  now,
  onGo,
  onAll,
}: {
  looks: Look[]
  now?: string | null
  onGo: (id: string) => void
  onAll: () => void
}) {
  const box = useRef<HTMLDivElement>(null)
  const [fit, setFit] = useState(0)
  useEffect(() => {
    const el = box.current!
    const seen = new ResizeObserver(() => {
      const gap = parseFloat(getComputedStyle(el).columnGap) || 0
      const wide = el.clientWidth > 500 ? 84 : 50
      setFit(Math.max(0, Math.floor((el.clientWidth - 36) / (wide + gap))))
    })
    seen.observe(el)
    return () => seen.disconnect()
  }, [])
  // First those that do more than a colour button or a scene above does.
  const same = (l: Look) =>
    SCENES.some((s) => s.name === l.name) || l.layers.every((x) => x.effect === 'solid' && x.colors.length < 2)
  const ranked = [...looks].sort((a, b) => Number(same(a)) - Number(same(b)))
  return (
    <div ref={box} className="cs-presets" role="group" aria-label="Saved looks">
      {ranked.slice(0, fit).map((l) => (
        <LookButton key={l.id} look={l} on={now === l.id} onGo={() => onGo(l.id)} />
      ))}
      <button className="cs-saved" aria-label="All saved looks" onClick={onAll}>
        {fit ? 'All' : 'Saved'}
      </button>
    </div>
  )
}

/** Moods Auto can be put in by hand, for 8 bars from the beat it's touched on, or none. */
const ASKS = [
  ['big', 'Go hard'],
  ['groove', 'Go mid'],
  ['lull', 'Go soft'],
  [null, 'Beat 1'],
] as const

/** What Auto makes of the music, in a few words. */
function thinking({ auto, ear }: Frame) {
  if (!ear?.on) return 'No input'
  return MOODS[auto?.mood ?? 'silent']
}

/** A saved spot: tap to point the movers there, hold to forget it. */
function SpotButton({ spot, onGo, onForget }: { spot: Position; onGo: () => void; onForget?: () => void }) {
  return (
    <Swatch className="cs-spot" place={null} label={`Point the movers at ${spot.name}`} onTap={onGo} onHold={onForget}>
      <span className={spot.name.length > 18 ? 'long' : ''}>{spot.name}</span>
    </Swatch>
  )
}

/** The saved spots down the side of the stage: as many as fit, then the rest in a list. */
function Spots({
  spots,
  onGo,
  onForget,
  onSave,
  onAll,
}: {
  spots: Position[]
  onGo: (p: Position) => void
  onForget?: (p: Position) => void
  onSave?: () => void
  onAll: () => void
}) {
  const box = useRef<HTMLDivElement>(null)
  const [room, setRoom] = useState(3)
  useEffect(() => {
    const seen = new ResizeObserver(([e]) => setRoom(Math.max(2, Math.floor((e.contentRect.height + 5) / 41))))
    seen.observe(box.current!)
    return () => seen.disconnect()
  }, [])
  const left = room - (onSave ? 1 : 0)
  const fit = spots.length <= left ? spots.length : left - 1
  return (
    <div ref={box} className="cs-spots" role="group" aria-label="Saved spots">
      {spots.slice(0, fit).map((p) => (
        <SpotButton key={p.id} spot={p} onGo={() => onGo(p)} onForget={onForget && (() => onForget(p))} />
      ))}
      {fit < spots.length && <button onClick={onAll}>{fit ? `${spots.length - fit} more` : 'Spots'}</button>}
      {onSave && (
        <button className="save" onClick={onSave}>
          + Save
        </button>
      )}
    </div>
  )
}

/** How far a finger can roll and still be tapping, in pixels. */
const TAP_ROLL = 10

/** A kind of light: tap to choose it, slide up or down on it to dim it. */
function Tile({
  name,
  color,
  level,
  moving,
  on,
  onPick,
  onSlide,
  onDone,
}: {
  name: string
  color: string
  level: number
  /** Where a slide, here or on another chosen tile, has it right now. */
  moving?: number
  on: boolean
  onPick: () => void
  onSlide: (v: number) => void
  onDone: () => void
}) {
  /** `moved`: it has changed the level, so it isn't a tap. */
  const slide = useRef<{ y: number; from: number; h: number; sliding: boolean; moved: boolean } | null>(null)
  const v = moving ?? level
  const pct = `${Math.round(v * 100)}%`
  const end = () => {
    if (slide.current?.sliding) onDone()
    slide.current = null
  }
  return (
    <button
      className={`cs-tile ${on ? 'on' : ''}`}
      aria-pressed={on}
      aria-label={`${name}, ${pct}`}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId)
        slide.current = { y: e.clientY, from: v, h: e.currentTarget.offsetHeight, sliding: false, moved: false }
      }}
      onPointerMove={(e) => {
        const s = slide.current
        if (!s) return
        const up = s.y - e.clientY
        // A finger rolls a little as it taps. Past that it slides, from where
        // it is by then, so the level doesn't jump.
        if (!s.sliding) {
          if (Math.abs(up) <= TAP_ROLL) return
          s.sliding = true
          s.y -= Math.sign(up) * TAP_ROLL
        }
        // A finger's travel of about one and a half tiles is the whole range.
        const to = clamp(s.from + (s.y - e.clientY) / (s.h * 1.5), 1)
        if (!s.moved && Math.round(to * 100) === Math.round(s.from * 100)) return
        s.moved = true
        onSlide(to)
      }}
      onPointerUp={() => {
        if (slide.current && !slide.current.moved) onPick()
        end()
      }}
      onPointerCancel={end}
      onKeyDown={(e) => {
        const step = e.key === 'ArrowUp' ? 0.05 : e.key === 'ArrowDown' ? -0.05 : 0
        if (step) {
          onSlide(clamp(v + step, 1))
          onDone()
        }
        if (e.key === 'Enter' || e.key === ' ') onPick()
      }}
    >
      <span className="cs-fill" style={{ height: pct }} />
      <span className="cs-strip" style={{ background: color }} />
      {on && (
        <svg className="tick" viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="8" cy="8" r="8" />
          <path d="m4.5 8.3 2.4 2.4 4.6-5" />
        </svg>
      )}
      <b>{name}</b>
      <span className="pct">{pct}</span>
    </button>
  )
}

/** Tap to fade to it; hold to flash it until you let go. */
function LookButton({ look, on, onGo }: { look: Look; on: boolean; onGo: () => void }) {
  const timer = useRef<number | null>(null)
  const flashing = useRef(false)
  const [held, setHeld] = useState(false)
  const end = () => {
    if (timer.current) clearTimeout(timer.current)
    timer.current = null
    if (flashing.current) {
      flashing.current = false
      setHeld(false)
      api.flash(null)
      return true
    }
    return false
  }
  return (
    <button
      className={`cs-look ${on ? 'on' : ''} ${held ? 'held' : ''}`}
      style={{ background: lookBackground(look) }}
      onPointerDown={() => {
        timer.current = window.setTimeout(() => {
          flashing.current = true
          setHeld(true)
          api.flash({ id: look.id })
        }, 350)
      }}
      onPointerUp={() => {
        if (!end()) onGo()
      }}
      onPointerLeave={() => end()}
      onPointerCancel={() => end()}
      onContextMenu={(e) => e.preventDefault()}
    >
      <span>{look.name}</span>
    </button>
  )
}

/** While locked, Setup is hidden; hold this to get it back. */
function Unlock({ onUnlock }: { onUnlock: () => void }) {
  const timer = useRef<ReturnType<typeof setTimeout>>()
  const stop = () => clearTimeout(timer.current)
  return (
    <button onPointerDown={() => (timer.current = setTimeout(onUnlock, 1200))} onPointerUp={stop} onPointerLeave={stop}>
      Hold here to unlock Setup
    </button>
  )
}

/** A fader for each area of the room. */
function AreaFaders() {
  const { frame } = useLights()
  const [local, setLocal] = useState<Record<string, number>>({})
  const send = useMemo(() => {
    const per: Record<string, (v: number) => void> = {}
    return (key: string, v: number) => {
      per[key] ??= throttle((x: number) => api.level(key, x), 80)
      per[key](v)
    }
  }, [])
  return (
    <div className="cs-areas">
      {(frame?.groups ?? [])
        .filter((g) => g.key.startsWith('zone:'))
        .map((g) => (
          <Slider
            key={g.key}
            label={g.name}
            color="#5a5a6e"
            value={local[g.key] ?? g.level}
            onChange={(v) => {
              setLocal((l) => ({ ...l, [g.key]: v }))
              send(g.key, v)
            }}
            onDone={() => setTimeout(() => setLocal({}), 400)}
          />
        ))}
    </div>
  )
}

function SetListPanel({
  lists,
  list,
  index,
  onPick,
  onJump,
}: {
  lists: SetList[]
  list: SetList
  index: number
  onPick: (id: string) => void
  onJump: (i: number) => void
}) {
  const { state } = useLights()
  const looks = state?.show.looks ?? []
  const fade = state?.show.settings.fade_ms ?? 1500
  return (
    <div className="pf-setlist">
      {lists.length > 1 ? (
        <select value={list.id} onChange={(e) => onPick(e.target.value)} aria-label="Set list">
          {lists.map((l) => (
            <option key={l.id} value={l.id}>
              {l.name}
            </option>
          ))}
        </select>
      ) : (
        <b>{list.name}</b>
      )}
      {list.cues.map((c, i) => {
        const look = looks.find((l) => l.id === c.look_id)
        return (
          <button
            key={i}
            className={`pf-cue ${i === index ? 'on' : ''} ${i === index + 1 ? 'next' : ''}`}
            onClick={() => onJump(i)}
          >
            <span className="n">{i + 1}</span>
            <span className="sw" style={{ background: look ? lookBackground(look) : '#333' }} />
            <span className="name">
              {look?.name ?? 'Deleted look'}
              {c.note && <small>{c.note}</small>}
            </span>
            <span className="fade">{((c.fade_ms ?? fade) / 1000).toFixed(1)}s</span>
          </button>
        )
      })}
    </div>
  )
}

/** Floor / People / Up: how high the moving heads aim. */
export function HeightButtons({ value, onChange }: { value: Height; onChange: (h: Height) => void }) {
  return (
    <div className="pf-seg" role="group" aria-label="Moving heads point at">
      {HEIGHTS.map((h) => (
        <button key={h.id} className={value === h.id ? 'on' : ''} onClick={() => onChange(h.id)}>
          {h.name}
        </button>
      ))}
    </div>
  )
}

/** A row of buttons that change one thing and leave the rest alone. */
const Group = ({ name, off = false, children }: { name: string; off?: boolean; children: ReactNode }) => (
  <fieldset className="cs-group" disabled={off} title={off ? 'Only the movers can do this' : undefined}>
    <span aria-hidden="true">{name}</span>
    <div className="cs-fx" role="group" aria-label={name}>
      {children}
    </div>
  </fieldset>
)

/** The shapes (gobos) the moving heads can put in their beams. */
export function ShapeButtons(props: ShapeProps) {
  return (
    <div className="pf-fx pf-shapes" role="group" aria-label="Shape in the beam">
      <ShapeKeys {...props} />
    </div>
  )
}

interface ShapeProps {
  shapes: string[]
  value: string | null
  onChange: (name: string | null) => void
}

function ShapeKeys({ shapes, value, onChange }: ShapeProps) {
  const shaking = !!value?.endsWith(' shaking')
  const plain = value?.replace(' shaking', '') ?? 'Open'
  const canShake = shapes.includes(`${plain} shaking`)
  const pick = (name: string, shake = shaking) =>
    onChange(name === 'Open' ? null : shake && shapes.includes(`${name} shaking`) ? `${name} shaking` : name)
  return (
    <>
      {shapes
        .filter((s) => !s.endsWith(' shaking'))
        .map((s) => (
          <button
            key={s}
            className={plain === s ? 'on' : ''}
            aria-pressed={plain === s}
            aria-label={s === 'Open' ? 'No shape' : s}
            onClick={() => pick(s)}
          >
            {s === 'Open' ? 'None' : s === 'Spinning' ? 'Spin' : s.replace('Shape ', '')}
          </button>
        ))}
      <button
        className={shaking ? 'on' : ''}
        aria-pressed={shaking}
        disabled={!canShake}
        onClick={() => pick(plain, !shaking)}
      >
        Shake
      </button>
    </>
  )
}

export function PlanNote({
  used,
  skipped,
}: {
  used: PlanResult['layers'][0]['used']
  skipped: PlanResult['layers'][0]['skipped']
}) {
  const cant = skipped.filter((s) => s.why === 'colour' || s.why === 'reach')
  return (
    <span className="plan-note">
      {used.length === 0 ? (
        <span className="warn">No lights can do this here</span>
      ) : (
        <span>
          {used.length} light{used.length > 1 ? 's' : ''}
          {used.some((u) => u.note === 'aimed here') && ' (incl. moving heads)'}
        </span>
      )}
      {cant.length > 0 && (
        <span className="dim">
          {' '}
          · {cant.map((c) => c.name).join(', ')} can't {cant[0].why === 'reach' ? 'reach' : 'make that colour'}
        </span>
      )}
    </span>
  )
}

function AnyColour({ onPick }: { onPick: (hex: string) => void }) {
  const [color, setColor] = useState('#ffb46b')
  const latest = useRef(onPick)
  latest.current = onPick
  const send = useMemo(() => throttle((hex: string) => latest.current(hex), 150), [])
  return (
    <ColorPicker
      swatches={false}
      value={color}
      onChange={(hex) => {
        setColor(hex)
        send(hex)
      }}
    />
  )
}

function Status() {
  const { frame, online, state } = useLights()
  const output = frame?.output ?? state?.output
  const [cls, text] = !online
    ? ['bad', 'Not connected to the light box']
    : !output?.connected
      ? ['warn', output?.problem ?? 'No DMX interface']
      : ['ok', `${state?.show.venue ?? ''} · lights connected`]
  return (
    <span className={`cs-status ${cls}`} title={text} role="img" aria-label={text}>
      <span className="dot" aria-hidden="true" />
      {cls !== 'ok' && <span className="text">{cls === 'bad' ? 'Offline' : 'No lights'}</span>}
    </span>
  )
}
