import { ReactNode, useEffect, useMemo, useRef, useState } from 'react'
import {
  api,
  Area,
  describeArea,
  Effect,
  EFFECTS,
  Height,
  HEIGHTS,
  Look,
  Layer,
  lookBackground,
  newId,
  newLayer,
  Part,
  PARTS,
  Plan as PlanResult,
  Position,
  Rect,
  sameArea,
  SetList,
  shapesOf,
  throttle,
  zoneRects,
} from './api'
import { PointerKind } from './Plan'
import { Stage, StagePoint, View, VIEWS, WALL_REACH, wallPoint } from './Stage'
import { useLights } from './store'
import { PointButton, pointSurface } from './phone'
import { ColorPicker, Sheet, Slider, SWATCHES } from './ui'

const PAINT_EFFECTS: Effect[] = ['solid', 'chase', 'fade', 'pulse', 'sparkle', 'rainbow', 'strobe']

type Layout = 'phone' | 'tablet' | 'desktop'
type Tab = 'colour' | 'looks' | 'spot' | 'groups'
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

/** Phone, tablet or desktop, from the window's size. */
function useLayout(): Layout {
  const get = (): Layout => {
    const w = window.innerWidth
    const h = window.innerHeight
    if (w < 700 || (w < 900 && h > w)) return 'phone'
    if (w < 1280) return 'tablet'
    return 'desktop'
  }
  const [layout, setLayout] = useState(get)
  useEffect(() => {
    const on = () => setLayout(get())
    window.addEventListener('resize', on)
    return () => window.removeEventListener('resize', on)
  }, [])
  return layout
}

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

/** The screen people actually use during the show. */
export function Run({ openSetup }: { openSetup: () => void }) {
  const { state, frame, say, save } = useLights()
  const layout = useLayout()
  const [master, setMaster] = useState<number | null>(null)
  const sendMaster = useMemo(() => throttle((v: number) => api.master(v), 60), [])

  // Painting: a look being built by tapping areas and colours, not saved yet.
  const [scratch, setScratch] = useState<Look | null>(null)
  const [zones, setZones] = useState<string[]>([])
  const [part, setPart] = useState<Part | null>(null)
  const [box, setBox] = useState<Rect | null>(null)
  // Colours start on everything, but on just the movers while pointing them.
  const [whoIn, setWhoIn] = useState<{ colour: string[]; spot: string[] }>({ colour: [], spot: [MOVERS] })
  const [height, setHeight] = useState<Height>('people')
  const [picking, setPicking] = useState(false)
  const [gobo, setGobo] = useState<string | null>(null)
  const [plan, setPlan] = useState<PlanResult | null>(null)
  const [view, setView] = useStored<View>('view', 'plan')
  const [tab, setTab] = useStored<Tab>('tab', 'colour')
  const [spread, setSpread] = useState<'same' | 'fan'>('same')
  const [lightMenu, setLightMenu] = useState<string | null>(null)
  const [setlistOpen, setSetlistOpen] = useState(false)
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

  const blackout = frame?.blackout ?? false
  const painted = scratch && !frame?.look_id
  useEffect(() => {
    if (frame?.look_id) setScratch(null)
  }, [frame?.look_id])

  // The looks strip lives under the stage on bigger screens.
  const panelTab: Tab =
    layout !== 'phone' && tab === 'looks' ? 'colour' : layout === 'desktop' && tab === 'groups' ? 'colour' : tab
  const spot = panelTab === 'spot'
  // Movers, 4-bars, pars...: each its own to colour, or several at once.
  const allKinds = (frame?.groups ?? []).filter((g) => g.key.startsWith('kind:')).map((g) => g.name)
  const picked = whoIn[spot ? 'spot' : 'colour'].filter((k) => allKinds.includes(k))
  const who = picked.length ? picked : allKinds

  if (!state) return null
  const { room, fixtures, looks } = state.show
  const positions = state.show.positions ?? []
  const lists = state.show.setlists ?? []
  const area: Area = box ? { zones: [], rect: box } : { zones, part }
  const movers = fixtures.filter((f) => f.aim?.pose).length

  const remember = () => {
    undo.current.push({ scratch, lookId: frame?.look_id ?? null })
    if (undo.current.length > 30) undo.current.shift()
  }
  const undoLast = () => {
    const prev = undo.current.pop()
    if (!prev) return say('Nothing to undo')
    if (prev.scratch) {
      setScratch(prev.scratch)
      api.tryLook(prev.scratch, 600).catch((e) => say(e.message))
    } else if (prev.lookId) api.go(prev.lookId).catch((e) => say(e.message))
    else api.tryLook({ id: '', name: 'Off', layers: [] }, 600)
  }

  const base = (): Look => {
    if (scratch) return structuredClone(scratch)
    const active = looks.find((l) => l.id === frame?.look_id)
    return { id: '', name: 'Painted', layers: active ? structuredClone(active.layers) : [] }
  }

  const show = async (look: Look, fade = 600) => {
    remember()
    setScratch(look)
    api.tryLook(look, fade).catch((e) => say(e.message))
    setPlan(await api.plan(look).catch(() => null))
  }

  const goLook = (id: string) => {
    remember()
    api.go(id).catch((e) => say(e.message))
  }

  const everywhere = !area.zones.length && !area.part && !area.rect
  /** Colours for the movers go to the pointed beams, if they're being pointed. */
  const toPointed = who.length === 1 && who[0] === MOVERS && (spot || everywhere)

  /** The part of the look these lights are following here, topmost first. */
  const following = (look: Look) => {
    const pointed = look.layers.find(isPointed)
    if (toPointed && pointed) return pointed
    return look.layers
      .filter((l) => !isPointed(l) && sameArea(l.area, toPointed ? { zones: [] } : area))
      .reverse()
      .find((l) => who.every((k) => kindsOf(l, allKinds).includes(k)))
  }
  const effect = following(base())?.effect ?? 'solid'

  const paint = (colors: string[], fx: Effect = effect) => {
    const look = base()
    const pointed = look.layers.find(isPointed)
    if (pointed && who.includes(MOVERS) && (spot || everywhere)) {
      pointed.colors = colors
      pointed.effect = fx
      if (toPointed) return show(look)
    }
    const justMovers = who.length === 1 && who[0] === MOVERS
    const layer: Layer = {
      ...newLayer(colors, toPointed ? undefined : area),
      effect: fx,
      motion: fx === 'solid' ? 'still' : 'sweep',
      height,
      lights: justMovers ? 'movers' : 'all',
      kinds: justMovers || who.length === allKinds.length ? [] : who,
      gobo: who.includes(MOVERS) ? gobo : null,
    }
    // Take these lights out of whatever coloured them here before.
    const kept = look.layers
      .filter((l) => !isPointed(l))
      .flatMap((l) => {
        if (!(everywhere || toPointed || sameArea(l.area, area))) return [l]
        const had = kindsOf(l, allKinds)
        const left = had.filter((k) => !who.includes(k))
        if (left.length === had.length) return [l]
        return left.length ? [{ ...l, lights: 'all' as const, kinds: left }] : []
      })
    // The pointed beams stay put, unless the movers were just sent somewhere else.
    const movedAway = who.includes(MOVERS) && !spot && !everywhere
    look.layers = [...kept, layer, ...(pointed && !movedAway ? [pointed] : [])]
    show(look)
  }

  /** The same colours, doing something else. */
  const changeEffect = (fx: Effect) => {
    const now = following(base())
    paint(now?.colors ?? ['#ffffff'], fx)
  }

  /** Put a shape in the movers' beams, wherever the look has them. */
  const changeGobo = (name: string | null) => {
    setGobo(name)
    const look = base()
    const theirs = look.layers.filter((l) => kindsOf(l, allKinds).includes(MOVERS))
    theirs.forEach((l) => (l.gobo = name))
    if (theirs.length) show(look)
  }

  /** The movers go back to whatever the rest of the look has them do. */
  const stopPointing = () => {
    const look = base()
    look.layers = look.layers.filter((l) => !isPointed(l))
    lastSpot.current = null
    show(look)
  }

  const changeHeight = (h: Height) => {
    setHeight(h)
    const look = base()
    const layer = spot ? look.layers.find(isPointed) : following(look)
    if (layer) {
      layer.height = h
      if (spot) layer.z = null
      show(look)
    }
  }

  // Follow spot: the moving heads go where the finger is, keeping their colour.
  const spotAt = (kind: PointerKind, p: StagePoint, h: Height = height, spreadOut = spread) => {
    lastSpot.current = p
    const look = base()
    const s = spreadOut === 'fan' ? 0.9 : 0.04
    const held = look.layers.find(isPointed)
    const i = fixtures.findIndex((f) => f.aim?.pose)
    const now = i >= 0 ? frame?.lights?.[i]?.c : undefined
    const colors = held?.colors ?? (now && now !== '#000000' ? [now] : ['#ffffff'])
    const layer = {
      ...newLayer(colors, { zones: [], rect: { x0: p.x - s, y0: p.y - s, x1: p.x + s, y1: p.y + s } }),
      effect: held?.effect ?? ('solid' as const),
      speed: held?.speed ?? 0.5,
      brightness: held?.brightness ?? 1,
      gobo: held ? held.gobo : gobo,
      lights: 'movers' as const,
      height: h,
      z: p.z ?? null,
    }
    look.layers = [...look.layers.filter((l) => !isPointed(l)), layer]
    if (kind === 'down') remember()
    setScratch(look)
    if (kind === 'up') {
      api.tryLook(look, 0).catch((e) => say(e.message))
      api.plan(look).then(setPlan, () => null)
    } else sendSpot(look)
  }

  const goPosition = (p: Position) => {
    setHeight(p.height)
    spotAt('down', { x: p.x, y: p.y, z: p.z }, p.height)
    spotAt('up', { x: p.x, y: p.y, z: p.z }, p.height)
  }

  const savePosition = async () => {
    const p = lastSpot.current
    if (!p) return say('Drag the beams somewhere first')
    const name = prompt('Name this position (who or what is there?)')
    if (!name) return
    const ok = await save((s) => {
      s.positions = [...(s.positions ?? []), { id: newId(), name, x: p.x, y: p.y, height, z: p.z ?? null }]
    })
    if (ok) say(`Saved "${name}"`)
  }

  const forgetPosition = async (p: Position) => {
    if (!confirm(`Forget "${p.name}"?`)) return
    await save((s) => {
      s.positions = (s.positions ?? []).filter((q) => q.id !== p.id)
    })
  }

  const onPlan = (kind: PointerKind, x: number, y: number) => {
    if (kind === 'down') drag.current = { x, y, moved: false }
    const d = drag.current
    if (!d) return
    if (kind === 'move' && Math.hypot(x - d.x, y - d.y) > 0.4) {
      d.moved = true
      setBox({ x0: d.x, y0: d.y, x1: x, y1: y })
    }
    if (kind === 'up') {
      drag.current = null
      if (!d.moved) {
        // A tap: pick the zone under the finger.
        const z = room.zones.find((z) => {
          const r = z.rect
          return (
            x >= Math.min(r.x0, r.x1) &&
            x <= Math.max(r.x0, r.x1) &&
            y >= Math.min(r.y0, r.y1) &&
            y <= Math.max(r.y0, r.y1)
          )
        })
        setBox(null)
        if (z) setZones((zs) => (zs.includes(z.id) ? zs.filter((id) => id !== z.id) : [...zs, z.id]))
      }
    }
  }

  const layerPlan = (() => {
    if (!scratch || !plan) return null
    const now = following(scratch)
    const i = now ? scratch.layers.indexOf(now) : -1
    return i >= 0 ? plan.layers[i] : null
  })()

  const saveScratch = async () => {
    if (!scratch) return
    const name = prompt('Name this look')
    if (!name) return
    const id = newId()
    const ok = await save((s) => void s.looks.push({ ...scratch, id, name }))
    if (ok) {
      say(`Saved "${name}"`)
      api.go(id)
    }
  }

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

  /* ------------------------------------------------------------ pieces */

  const lightModes = { solo: frame?.solo ?? [], out: frame?.out ?? [], hold: frame?.hold ?? [] }
  const anyModes = lightModes.solo.length + lightModes.out.length + lightModes.hold.length > 0

  const header = (
    <header className="pf-head">
      <Status />
      <span className="pf-now">
        <b>{blackout ? 'Blackout' : (frame?.look_name ?? '')}</b>
        {layout !== 'phone' && nextLook && <span className="dim"> · next: {nextLook.name}</span>}
      </span>
      <span className="grow" />
      {anyModes && (
        <button className="pf-chip warn" onClick={() => api.lightMode(null, 'none')}>
          Let all lights go
        </button>
      )}
      {layout === 'desktop' && <TapTempo tempo={frame?.tempo ?? null} />}
      {lists.length > 0 && layout !== 'desktop' && (
        <button className="pf-icon" onClick={() => setSetlistOpen(true)}>
          Set list
        </button>
      )}
      <button className="pf-icon" onClick={undoLast} aria-label="Undo">
        <Icon d="M9 14 4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3" />
      </button>
      <LockButton locked={locked} setLocked={setLocked} />
      {!locked && (
        <button className="pf-icon" onClick={openSetup} aria-label="Setup">
          <Icon d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15l1.6 1-2 3.4-1.8-.6a7 7 0 0 1-2.2 1.3L14.6 22h-4l-.4-1.9a7 7 0 0 1-2.2-1.3l-1.8.6-2-3.4 1.6-1a7 7 0 0 1 0-2.6l-1.6-1 2-3.4 1.8.6A7 7 0 0 1 10.2 3.9L10.6 2h4l.4 1.9a7 7 0 0 1 2.2 1.3l1.8-.6 2 3.4-1.6 1a7 7 0 0 1 0 2.6z" />
        </button>
      )}
    </header>
  )

  const menuFixture = fixtures.find((f) => f.id === lightMenu)
  const stage = (
    <div className="pf-stage">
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
          selectedZones={box || toPointed ? [] : zones}
          highlight={toPointed || (!zones.length && !part && !box) ? [] : zoneRects(area, room)}
          spot={spot}
          height={height}
          onPointer={onPlan}
          onSpot={spotAt}
          onLight={setLightMenu}
          maxHeight="100%"
        />
      )}
      <div className="pf-views" role="group" aria-label="View">
        {VIEWS.map((v) => (
          <button key={v.id} className={view === v.id ? 'on' : ''} onClick={() => setView(v.id)}>
            {v.name}
          </button>
        ))}
      </div>
      <div className="pf-where">
        {spot
          ? view === 'front'
            ? 'Drag: across and up'
            : 'Drag to steer · past the edge climbs the wall'
          : view === '3d'
            ? 'Drag to turn · tap a zone or a light'
            : describeArea(area, room)}
      </div>
      {menuFixture && (
        <div className="pf-menu">
          <b>{menuFixture.name}</b>
          <div className="pf-row">
            {(['solo', 'hold', 'out'] as const).map((m) => (
              <button
                key={m}
                className={lightModes[m].includes(menuFixture.id) ? 'on' : ''}
                onClick={() => {
                  api.lightMode(menuFixture.id, lightModes[m].includes(menuFixture.id) ? 'none' : m)
                  setLightMenu(null)
                }}
              >
                {m === 'solo' ? 'Only this' : m === 'hold' ? 'Keep its colour' : 'Leave it out'}
              </button>
            ))}
          </div>
          <div className="pf-row">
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
  )

  const areaChips = (
    <div className="pf-chips">
      <button
        className={zones.length === 0 && !box && !part ? 'on' : ''}
        onClick={() => {
          setZones([])
          setBox(null)
          setPart(null)
        }}
      >
        Everywhere
      </button>
      {room.zones.map((z) => (
        <button
          key={z.id}
          className={!box && zones.includes(z.id) ? 'on' : ''}
          style={{ borderColor: z.color ?? undefined }}
          onClick={() => {
            setBox(null)
            setZones((zs) => (zs.includes(z.id) ? zs.filter((id) => id !== z.id) : [...zs, z.id]))
          }}
        >
          {z.name}
        </button>
      ))}
      <span className="sep" />
      {PARTS.filter((p) => p.id).map((p) => (
        <button
          key={p.name}
          className={!box && part === p.id ? 'on' : ''}
          onClick={() => {
            setBox(null)
            setPart(part === p.id ? null : p.id)
          }}
        >
          {p.name}
        </button>
      ))}
    </div>
  )

  const swatches = (onPick: (hex: string) => void) => (
    <div className="pf-swatches">
      {SWATCHES.map(([name, hex]) => (
        <button key={hex} style={{ background: hex }} onClick={() => onPick(hex)} aria-label={name} title={name} />
      ))}
      <button className="more" onClick={() => setPicking(true)} aria-label="More colours" title="More colours" />
      <button className="off" onClick={() => paint(['#000000'], 'solid')}>
        Off
      </button>
    </div>
  )

  const heightButtons = (onChange: (h: Height) => void) =>
    room.upside_down
      ? movers > 0 && <p className="hint pf-rehearse">Rehearsing upside down: beams land on the ceiling.</p>
      : movers > 0 && (
          <div className="pf-seg" role="group" aria-label="Moving heads point at">
            {HEIGHTS.map((h) => (
              <button key={h.id} className={height === h.id ? 'on' : ''} onClick={() => onChange(h.id)}>
                {h.name}
              </button>
            ))}
          </div>
        )

  const pointing = (scratch ?? looks.find((l) => l.id === frame?.look_id))?.layers.some(isPointed) ?? false

  const setWho = (kinds: string[]) => setWhoIn((v) => ({ ...v, [spot ? 'spot' : 'colour']: kinds }))
  const shapes = shapesOf(fixtures, state.drivers)
  const shapeNow = base().layers.find((l) => kindsOf(l, allKinds).includes(MOVERS))?.gobo ?? null

  /** Which lights, their colours and their effects: on both tabs. */
  const colourControls = (
    <>
      {allKinds.length > 1 && (
        <div className="pf-seg" role="group" aria-label="Which lights to change">
          <button className={picked.length ? '' : 'on'} onClick={() => setWho([])}>
            All
          </button>
          {allKinds.map((k) => (
            <button
              key={k}
              className={picked.includes(k) ? 'on' : ''}
              onClick={() => setWho(picked.includes(k) ? picked.filter((x) => x !== k) : [...picked, k])}
            >
              {k}
            </button>
          ))}
        </div>
      )}
      {(spot ? !toPointed : layout !== 'phone') && areaChips}
      {swatches((hex) => paint([hex]))}
      <div className="pf-fx">
        {PAINT_EFFECTS.map((fx) => (
          <button key={fx} className={effect === fx ? 'on' : ''} onClick={() => changeEffect(fx)}>
            {EFFECTS.find((e) => e.id === fx)?.name}
          </button>
        ))}
      </div>
      {who.includes(MOVERS) && shapes.length > 1 && (
        <ShapeButtons shapes={shapes} value={shapeNow} onChange={changeGobo} />
      )}
      {layout === 'phone' && <TapTempo tempo={frame?.tempo ?? null} />}
      {pointing && (
        <div className="pf-pointed">
          <span>The movers are staying where you pointed them.</span>
          <button onClick={stopPointing}>Let them go</button>
        </div>
      )}
    </>
  )

  const colourPanel = (
    <>
      {colourControls}
      {heightButtons(changeHeight)}
      {layerPlan && <PlanNote used={layerPlan.used} skipped={layerPlan.skipped} />}
      {painted && !locked && (
        <div className="pf-row">
          <button onClick={saveScratch}>Save as look</button>
          <button onClick={() => show({ id: '', name: 'Off', layers: [] })}>Clear</button>
        </div>
      )}
    </>
  )

  const spotPanel = (
    <>
      {movers === 0 ? (
        <p className="hint">Set up a moving head's aim (Setup → Lights) to use the follow spot.</p>
      ) : (
        <>
          <PointButton
            label="Hold and point the phone to steer"
            onStart={() => {
              const p = lastSpot.current ?? { x: room.width / 2, y: room.depth / 2 }
              aimed.current = { x: p.x, y: p.y }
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
              spotAt('move', z != null ? { x: v.x, y: v.y, z } : wallPoint(v.x, v.y, room, height))
            }}
            onEnd={() => {
              const v = aimed.current
              const z = aimedZ.current
              if (v) spotAt('up', z != null ? { x: v.x, y: v.y, z } : wallPoint(v.x, v.y, room, height))
              aimed.current = null
            }}
          />
          {colourControls}
          <div className="pf-positions">
            {positions.map((p) => (
              <button
                key={p.id}
                onClick={() => goPosition(p)}
                onContextMenu={(e) => (e.preventDefault(), !locked && forgetPosition(p))}
              >
                {p.name}
              </button>
            ))}
            {!locked && (
              <button className="add" onClick={savePosition}>
                + Save here
              </button>
            )}
          </div>
          <div className="pf-seg">
            <button className={spread === 'same' ? 'on' : ''} onClick={() => setSpread('same')}>
              Same spot
            </button>
            <button className={spread === 'fan' ? 'on' : ''} onClick={() => setSpread('fan')}>
              Spread out
            </button>
          </div>
          {heightButtons(changeHeight)}
          {positions.length > 0 && !locked && <p className="hint">Press and hold a position to forget it.</p>}
        </>
      )}
    </>
  )

  const looksGrid = (cls = '') => (
    <div className={`pf-looks ${cls}`}>
      {looks.map((look) => (
        <LookButton
          key={look.id}
          look={look}
          on={frame?.look_id === look.id && !blackout}
          onGo={() => goLook(look.id)}
        />
      ))}
    </div>
  )

  const groupsPanel = <Groups />

  const goButton = (cls = '') => (
    <button className={`pf-go ${cls}`} onClick={go} disabled={!nextLook}>
      <b>Go</b>
      {nextLook && <span>{nextLook.name}</span>}
    </button>
  )

  const blackoutButton = (
    <button className={`pf-blackout ${blackout ? 'on' : ''}`} onClick={() => api.blackout(!blackout)}>
      {blackout ? 'Lights on' : 'Blackout'}
    </button>
  )

  const brightness = (vertical = false) => (
    <Slider
      vertical={vertical}
      label={vertical ? '' : 'Brightness'}
      value={master ?? frame?.master ?? 1}
      onChange={(v) => {
        setMaster(v)
        sendMaster(v)
      }}
      onDone={() => setTimeout(() => setMaster(null), 300)}
      color="linear-gradient(90deg,#3a3a48,#fff3d6)"
    />
  )

  const tabs = (which: Tab[]) => (
    <nav className="pf-tabs">
      {which.map((t) => (
        <button key={t} className={panelTab === t ? 'on' : ''} onClick={() => setTab(t)}>
          {t === 'colour' ? 'Colour' : t === 'looks' ? 'Looks' : t === 'spot' ? 'Spot' : 'Groups'}
        </button>
      ))}
    </nav>
  )

  const panel = (
    <div className="pf-panel">
      {panelTab === 'colour' && colourPanel}
      {panelTab === 'looks' && (
        <>
          {looksGrid()}
          <p className="hint">Tap to fade to a look. Hold to flash it until you let go.</p>
        </>
      )}
      {panelTab === 'spot' && spotPanel}
      {panelTab === 'groups' && groupsPanel}
    </div>
  )

  const setlistPanel = list && (
    <SetListPanel
      lists={lists}
      list={list}
      index={cueIndex}
      onPick={(l) => setListId(l)}
      onJump={(i) => (remember(), api.cue(list.id, { index: i }).catch((e) => say(e.message)))}
    />
  )

  let body: ReactNode
  if (layout === 'phone') {
    body = (
      <div className="pf phone">
        {header}
        {stage}
        {panelTab === 'colour' && areaChips}
        {panel}
        {tabs(['colour', 'looks', 'spot', 'groups'])}
        <footer className="pf-bar">
          {brightness()}
          {goButton()}
          {blackoutButton}
        </footer>
      </div>
    )
  } else if (layout === 'tablet') {
    body = (
      <div className="pf tablet">
        {header}
        <div className="pf-body">
          <div className="pf-main">
            {stage}
            {looksGrid('strip')}
          </div>
          <aside className="pf-side">
            {tabs(['colour', 'spot', 'groups'])}
            {panel}
          </aside>
          <div className="pf-rail">
            {goButton('tall')}
            <TapTempo tempo={frame?.tempo ?? null} />
            {brightness(true)}
            {blackoutButton}
          </div>
        </div>
      </div>
    )
  } else {
    body = (
      <div className="pf desktop">
        {header}
        <div className="pf-body">
          <aside className="pf-left">
            {setlistPanel}
            {list && (
              <div className="pf-row">
                <button onClick={back} disabled={cueIndex <= 0}>
                  Back
                </button>
                {goButton('tall')}
              </div>
            )}
            <h3>Looks</h3>
            {looksGrid('column')}
            {!list && goButton('tall')}
          </aside>
          <div className="pf-main">
            {stage}
            <Groups strip />
          </div>
          <aside className="pf-side">
            {tabs(['colour', 'spot'])}
            {panel}
            <div className="pf-row bottom">
              {brightness()}
              {blackoutButton}
            </div>
          </aside>
        </div>
      </div>
    )
  }

  return (
    <>
      {body}
      {picking && (
        <Sheet title="Pick a colour" onClose={() => setPicking(false)}>
          <PickAndPaint onPick={(hex) => paint([hex])} />
        </Sheet>
      )}
      {setlistOpen && list && (
        <Sheet title="Set list" onClose={() => setSetlistOpen(false)}>
          {setlistPanel}
          <div className="pf-row">
            <button onClick={back} disabled={cueIndex <= 0}>
              Back
            </button>
            {goButton('tall')}
          </div>
        </Sheet>
      )}
    </>
  )
}

function Icon({ d }: { d: string }) {
  return (
    <svg
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={d} />
    </svg>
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
      className={`pf-look ${on ? 'on' : ''} ${held ? 'held' : ''}`}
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

/**
 * Tap along with the music, or slide on it to nudge the tempo; Off puts each
 * effect back on its own speed.
 */
function TapTempo({ tempo }: { tempo: number | null }) {
  const taps = useRef<number[]>([])
  const slide = useRef<{ x: number; y: number; from: number; moved: boolean } | null>(null)
  const [local, setLocal] = useState<number | null>(null)
  const send = useMemo(() => throttle((bpm: number) => api.tempo(bpm), 80), [])
  const now = local ?? tempo
  return (
    <div className="pf-tempo" role="group" aria-label="Tempo">
      <button
        className="pf-tap"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId)
          slide.current = { x: e.clientX, y: e.clientY, from: now ?? 120, moved: false }
        }}
        onPointerMove={(e) => {
          const s = slide.current
          if (!s) return
          // Right or up is faster: about 5 px a beat, fine enough to land one.
          const by = e.clientX - s.x + (s.y - e.clientY)
          if (Math.abs(by) > 10) s.moved = true
          if (!s.moved) return
          const bpm = Math.max(40, Math.min(220, Math.round(s.from + by / 5)))
          setLocal(bpm)
          send(bpm)
        }}
        onPointerCancel={() => {
          slide.current = null
          setLocal(null)
        }}
        onPointerUp={() => {
          const s = slide.current
          slide.current = null
          if (!s) return
          if (s.moved) {
            taps.current = []
            setTimeout(() => setLocal(null), 400)
            return
          }
          const at = performance.now()
          const t = taps.current.filter((x) => at - x < 2500)
          t.push(at)
          taps.current = t.slice(-6)
          if (taps.current.length >= 2) {
            const gaps = taps.current.slice(1).map((x, i) => x - taps.current[i])
            const avg = gaps.reduce((a, b) => a + b, 0) / gaps.length
            api.tempo(Math.round(60000 / avg))
          }
        }}
      >
        <b>{now ? `${Math.round(now)} bpm` : 'Tap tempo'}</b>
        <span>{now ? 'tap or slide' : 'or slide'}</span>
      </button>
      {now && (
        <button
          className="pf-tempo-off"
          aria-label="Tempo off"
          onClick={() => {
            taps.current = []
            setLocal(null)
            api.tempo(null)
          }}
        >
          Off
        </button>
      )}
    </div>
  )
}

/** Locking keeps the show running but hides Setup; hold to unlock. */
function LockButton({ locked, setLocked }: { locked: boolean; setLocked: (on: boolean) => void }) {
  const { say } = useLights()
  const timer = useRef<number | null>(null)
  if (!locked)
    return (
      <button className="pf-icon" onClick={() => setLocked(true)} aria-label="Lock">
        <Icon d="M7 11V7a5 5 0 0 1 9.9-1M5 11h14v10H5z" />
      </button>
    )
  return (
    <button
      className="pf-icon on"
      aria-label="Locked: hold to unlock"
      onPointerDown={() => {
        timer.current = window.setTimeout(() => {
          setLocked(false)
          say('Unlocked')
        }, 1200)
      }}
      onPointerUp={() => {
        if (timer.current) {
          clearTimeout(timer.current)
          say('Hold to unlock')
        }
      }}
    >
      <Icon d="M7 11V7a5 5 0 0 1 10 0v4M5 11h14v10H5z" />
    </button>
  )
}

/** A fader for each zone and each kind of light. */
function Groups({ strip = false }: { strip?: boolean }) {
  const { frame } = useLights()
  const [local, setLocal] = useState<Record<string, number>>({})
  const send = useMemo(() => {
    const per: Record<string, (v: number) => void> = {}
    return (key: string, v: number) => {
      per[key] ??= throttle((x: number) => api.level(key, x), 80)
      per[key](v)
    }
  }, [])
  const groups = frame?.groups ?? []
  if (!groups.length) return null
  return (
    <div className={`pf-groups ${strip ? 'strip' : ''}`}>
      {groups.map((g) => (
        <Slider
          key={g.key}
          label={g.name}
          color="linear-gradient(90deg,#2c2c3b,#5a5a6e)"
          value={local[g.key] ?? g.level}
          onChange={(v) => {
            setLocal((l) => ({ ...l, [g.key]: v }))
            send(g.key, v)
          }}
          onDone={() =>
            setTimeout(
              () =>
                setLocal((l) => {
                  const { [g.key]: _, ...rest } = l
                  return rest
                }),
              400,
            )
          }
        />
      ))}
      {groups.some((g) => g.level < 0.99) && (
        <button onClick={() => groups.forEach((g) => api.level(g.key, 1))}>All to full</button>
      )}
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

/** The shapes (gobos) the moving heads can put in their beams. */
export function ShapeButtons({
  shapes,
  value,
  onChange,
}: {
  shapes: string[]
  value: string | null
  onChange: (name: string | null) => void
}) {
  const shaking = !!value?.endsWith(' shaking')
  const plain = value?.replace(' shaking', '') ?? 'Open'
  const canShake = shapes.includes(`${plain} shaking`)
  const pick = (name: string, shake = shaking) =>
    onChange(name === 'Open' ? null : shake && shapes.includes(`${name} shaking`) ? `${name} shaking` : name)
  return (
    <div className="pf-fx pf-shapes" role="group" aria-label="Shape in the beam">
      {shapes
        .filter((s) => !s.endsWith(' shaking'))
        .map((s) => (
          <button key={s} className={plain === s ? 'on' : ''} aria-label={s} onClick={() => pick(s)}>
            {s === 'Open' ? 'No shape' : s.replace('Shape ', '')}
          </button>
        ))}
      <button className={shaking ? 'on' : ''} disabled={!canShake} onClick={() => pick(plain, !shaking)}>
        Shake
      </button>
    </div>
  )
}

function PickAndPaint({ onPick }: { onPick: (hex: string) => void }) {
  const [color, setColor] = useState('#ffb46b')
  const send = useMemo(() => throttle(onPick, 120), [onPick])
  return (
    <ColorPicker
      value={color}
      onChange={(hex) => {
        setColor(hex)
        send(hex)
      }}
    />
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

function Status() {
  const { frame, online, state } = useLights()
  const output = frame?.output ?? state?.output
  const [cls, text] = !online
    ? ['bad', 'Not connected to the light box']
    : !output?.connected
      ? ['warn', output?.problem ?? 'No DMX interface']
      : ['ok', `${state?.show.venue ?? ''} · lights connected`]
  return (
    <span className={`pf-status ${cls}`} title={text}>
      <span className="dot" aria-hidden="true" />
      <span className="text">{text}</span>
    </span>
  )
}
