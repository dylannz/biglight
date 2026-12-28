import { useEffect, useMemo, useRef, useState } from 'react'
import {
  addressClashes,
  api,
  ApiError,
  Calibration,
  channelSpan,
  headCount,
  Cap,
  CAPS,
  ChannelDef,
  describeArea,
  Driver,
  DriverDef,
  EFFECTS,
  Fixture,
  Layer,
  Look,
  lookBackground,
  newId,
  newLayer,
  nextName,
  nextFreeAddress,
  pad3,
  PARTS,
  setupSteps,
  heightLabel,
  Plan as PlanResult,
  Pose,
  Room,
  Sample,
  SetList,
  shapesOf,
  throttle,
  Zone,
  zoneRects,
} from './api'
import { Plan, PointerKind } from './Plan'
import { HeightButtons, PlanNote, ShapeButtons } from './Run'
import { useLights } from './store'
import { ColorPicker, Num, Sheet, Slider, Stepper } from './ui'
import { canPoint, PhonePointingSetup, PointButton, pointSurface } from './phone'
import { SteerScreen } from './steer'
import { Icon } from './icons'

type Tab = 'lights' | 'room' | 'looks' | 'setlists' | 'settings'
type SettingsPage = 'connection' | 'phone' | 'venue' | 'home' | null

const TABS: [Tab, string, string][] = [
  ['lights', 'Lights', 'lights'],
  ['room', 'Room', 'room'],
  ['looks', 'Looks', 'looks'],
  ['setlists', 'Set lists', 'setlists'],
  ['settings', 'Settings', 'settings'],
]

export function Setup({ close }: { close: () => void }) {
  const [tab, setTab] = useState<Tab>('lights')
  const [page, setPage] = useState<SettingsPage>(null)
  const { state } = useLights()
  const go = (t: Tab, p: SettingsPage = null) => {
    setTab(t)
    setPage(p)
    window.scrollTo(0, 0)
  }
  return (
    <div className="setup">
      <header className="top">
        <button className="ghost" onClick={close}>
          ‹ Back to lights
        </button>
        <button className="venue-chip" onClick={() => go('settings', 'venue')}>
          <Icon name="venue" size={16} /> {state?.show.venue ?? ''}
        </button>
      </header>
      <nav className="tabs icon-tabs">
        {TABS.map(([id, name, icon]) => (
          <button key={id} className={tab === id ? 'on' : ''} onClick={() => go(id)}>
            <Icon name={icon} />
            <span>{name}</span>
          </button>
        ))}
      </nav>
      {tab === 'lights' && <LightsTab />}
      {tab === 'room' && <RoomTab />}
      {tab === 'looks' && <LooksTab />}
      {tab === 'setlists' && <SetListsTab />}
      {tab === 'settings' && <SettingsTab page={page} setPage={setPage} />}
    </div>
  )
}

function move<T>(list: T[], i: number, by: number) {
  const j = i + by
  if (j < 0 || j >= list.length) return
  ;[list[i], list[j]] = [list[j], list[i]]
}

/* ---------------------------------------------------------------- lights */

function LightsTab() {
  const { state, frame, save, driver } = useLights()
  const [adding, setAdding] = useState(false)
  const [editing, setEditing] = useState<string | null>(null)
  const [sheet, setSheet] = useState(false)
  const [checking, setChecking] = useState(false)
  const [placing, setPlacing] = useState(false)
  if (!state) return null
  const fixtures = state.show.fixtures
  const { clashes, shared } = addressClashes(state.show, state.drivers)

  return (
    <section className="page">
      <p className="lead">
        Your lights in DMX chain order. Tap one to place it on the room plan, aim it, or match its colour.
      </p>
      {fixtures.length > 0 && (
        <div className="button-row">
          <button className="primary" onClick={() => setPlacing(true)}>
            📍 Where is each light?
          </button>
          <button onClick={() => setChecking(true)}>✓ Check each light</button>
          <button onClick={() => setSheet(true)}>Address sheet</button>
        </div>
      )}
      {(() => {
        const todo = fixtures.filter((f) => (driver(f.driver)?.caps.moves ? !f.aim?.pose : !f.place)).length
        return todo > 0 && clashes.size === 0 ? (
          <p className="todo-box">
            {todo} of {fixtures.length} light{fixtures.length > 1 ? 's' : ''} still need{todo === 1 ? 's' : ''} placing
            or aiming before they can light just part of the room.
          </p>
        ) : null
      })()}
      {clashes.size > 0 && (
        <p className="warn-box">
          {clashes.size} lights have addresses that run into each other, so they'll do strange things. Fix the addresses
          (red below), or use the address sheet to space them all out.
        </p>
      )}
      {fixtures.map((f, i) => {
        const d = driver(f.driver)
        const moves = d?.caps.moves
        const status = moves
          ? f.aim?.pose
            ? '✓ aim set up'
            : f.aim?.at
              ? '⚠ placed - aim not set up'
              : '⚠ not placed, aim not set up'
          : f.place
            ? f.mount
              ? '✓ on the plan'
              : '✓ where it points is set - add where it sits'
            : '⚠ not on the plan'
        return (
          <div key={f.id} className="row">
            <div className="dot" style={{ background: frame?.lights[i]?.c ?? '#222' }} />
            <button className="row-main" onClick={() => setEditing(f.id)}>
              <b>{f.name}</b>
              <span>
                {channelSpan(f, state.drivers)} · {d?.name ?? 'unknown type'}
              </span>
              {clashes.has(f.id) && <span className="bad">✗ runs into {clashes.get(f.id)!.join(', ')}</span>}
              {shared.has(f.id) && <span className="ok">shares its address with {shared.get(f.id)!.join(', ')}</span>}
              <span className={status.startsWith('✓') ? 'ok' : 'warn'}>{status}</span>
            </button>
            <FlashButton id={f.id} />
            <div className="updown">
              <button onClick={() => save((s) => move(s.fixtures, i, -1))} disabled={i === 0}>
                ↑
              </button>
              <button onClick={() => save((s) => move(s.fixtures, i, 1))} disabled={i === fixtures.length - 1}>
                ↓
              </button>
            </div>
          </div>
        )
      })}
      <button className="wide primary" onClick={() => setAdding(true)}>
        + Add lights
      </button>
      {adding && <AddLights onClose={() => setAdding(false)} />}
      {editing && <EditLight id={editing} onClose={() => setEditing(null)} />}
      {sheet && <AddressSheet onClose={() => setSheet(false)} />}
      {checking && <LightCheck onClose={() => setChecking(false)} />}
      {placing && <PlaceLights onClose={() => setPlacing(false)} />}
    </section>
  )
}

/* ------------------------------------------------------------- check aim */

/**
 * Check a moving head's aim without redoing it: it points at each spot it
 * was set up on, worked out from its setup. On the tape: good. Off: nudge it
 * on and save just that spot, and its aim is worked out again.
 */
function AimCheck({ id, onClose, onRedo }: { id: string; onClose: () => void; onRedo: () => void }) {
  const { state, driver, say, reload } = useLights()
  const fixture = state?.show.fixtures.find((f) => f.id === id)
  const samples = fixture?.aim?.samples ?? []
  const [si, setSi] = useState(0)
  const [verdict, setVerdict] = useState<Record<number, 'on' | 'off'>>({})
  const [fixing, setFixing] = useState(false)
  const [aim, setAim] = useState<[number, number] | null>(null)
  const [all, setAll] = useState(false)
  const [busy, setBusy] = useState(false)
  const movers = (state?.show.fixtures ?? []).filter((f) => f.aim?.pose && driver(f.driver)?.caps.moves)
  const touched = useRef(new Set<string>([id]))
  const send = useMemo(
    () => throttle((p: number, t: number) => api.manual(id, { color: '#ffffff', pan: p, tilt: t, zoom: 0 }), 40),
    [id],
  )

  const spot = samples[si]
  // Point at the spot from the setup as it stands (and the others too, if asked).
  useEffect(() => {
    if (!spot) return
    setFixing(false)
    api
      .point(id, spot.x, spot.y, spot.z)
      .then((r) => setAim([r.pan, r.tilt]))
      .catch((e) => say(e.message))
    if (all)
      for (const m of movers)
        if (m.id !== id) {
          touched.current.add(m.id)
          api.point(m.id, spot.x, spot.y, spot.z).catch(() => null)
        }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [si, all, samples.length])
  useEffect(() => () => touched.current.forEach((m) => void api.manual(m, null)), [])

  if (!state || !fixture?.aim?.pose) return null
  const pose = fixture.aim.pose
  const caps = driver(fixture.driver)?.caps
  const room = state.show.room
  const scale = Math.max(room.width, room.depth)
  const r = scale / 30
  const steer = steering(samples)
  const nudge = (dx: number, dy: number, size: number) => {
    if (!aim || !caps) return
    let [dp, dt] = steer ? steer(dx, dy) : [dx, dy]
    const k = size / Math.max(Math.abs(dp), Math.abs(dt), 1e-9)
    dp *= k
    dt *= k
    const hp = caps.pan_range / 2
    const ht = caps.tilt_range / 2
    const next: [number, number] = [Math.max(-hp, Math.min(hp, aim[0] + dp)), Math.max(-ht, Math.min(ht, aim[1] + dt))]
    setAim(next)
    send(next[0], next[1])
  }
  const saveSpot = async () => {
    if (!aim) return
    setBusy(true)
    try {
      const fixed = samples.map((s, i) => (i === si ? { ...s, pan: aim[0], tilt: aim[1] } : s))
      const res = await api.saveAim(id, fixed, { at: fixture.aim?.at ?? undefined })
      await reload()
      setVerdict((v) => ({ ...v, [si]: 'on' }))
      setFixing(false)
      say(
        res.pose
          ? `Saved. Its setup now agrees with its spots to about ${res.pose.error_deg.toFixed(0)}° at worst.`
          : 'Saved',
      )
    } catch (e) {
      say(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }
  const nextSpot = () => setSi((i) => (i + 1) % samples.length)
  const onCount = Object.values(verdict).filter((v) => v === 'on').length
  const offCount = Object.values(verdict).filter((v) => v === 'off').length
  const surface = room.upside_down ? 'the tape on the ceiling' : samples[0]?.ceiling ? 'the spot' : 'the tape'

  if (fixing)
    return (
      <SteerScreen
        title={`Fix spot ${si + 1} of ${samples.length}`}
        subtitle={fixture.name}
        onClose={() => setFixing(false)}
        plan={
          <Plan room={room} maxHeight="100%">
            {samples.map((s, i) => (
              <g key={i} className={`place-dot ${i === si ? 'on' : ''}`}>
                <circle cx={s.x} cy={s.y} r={r} />
                <text x={s.x} y={s.y + r * 0.42} fontSize={r * 1.25} textAnchor="middle">
                  {i + 1}
                </text>
              </g>
            ))}
          </Plan>
        }
        prompt={`Steer it onto ${surface} at spot ${si + 1}, then save that spot.`}
        onMove={nudge}
        primary={{ label: busy ? 'Saving…' : `✓ It's on now - save spot ${si + 1}`, onClick: saveSpot, disabled: busy }}
        secondary={[{ label: 'Cancel', onClick: () => setFixing(false) }]}
      />
    )

  return (
    <Sheet title={`Check aim: ${fixture.name}`} onClose={onClose}>
      <p className="lead">
        It's pointing at spot <b>{si + 1}</b> of the {samples.length} it was set up on, worked out from its setup. Is
        the middle of the beam on {surface}?
      </p>
      <Plan room={room} maxHeight="30vh">
        {samples.map((s, i) => (
          <g
            key={i}
            className={`place-dot ${i === si ? 'on' : ''}`}
            onClick={() => setSi(i)}
            style={{ cursor: 'pointer' }}
          >
            <circle
              cx={s.x}
              cy={s.y}
              r={r}
              style={verdict[i] === 'on' ? { fill: '#3ddc84' } : verdict[i] === 'off' ? { fill: '#ff5a5a' } : undefined}
            />
            <text x={s.x} y={s.y + r * 0.42} fontSize={r * 1.25} textAnchor="middle">
              {i + 1}
            </text>
          </g>
        ))}
        {(() => {
          const [px, py] = pose.pos
          const cx = Math.min(room.width, Math.max(0, px))
          const cy = Math.min(room.depth, Math.max(0, py))
          return <rect x={cx - r} y={cy - r} width={r * 2} height={r * 2} rx={r * 0.3} className="plan-mover" />
        })()}
      </Plan>
      <>
        <div className="buttons">
          <button
            className="primary"
            onClick={() => {
              setVerdict((v) => ({ ...v, [si]: 'on' }))
              nextSpot()
            }}
          >
            ✓ On it
          </button>
          <button
            onClick={() => {
              setVerdict((v) => ({ ...v, [si]: 'off' }))
              setFixing(true)
            }}
          >
            ✗ It's off
          </button>
        </div>
        {Object.keys(verdict).length > 0 && (
          <p className={offCount ? 'warn' : 'ok'}>
            {onCount} on, {offCount} off, of {samples.length} spots.
            {offCount === 0 && onCount === samples.length && ' Its aim is good - nothing to redo.'}
            {offCount >= 3 && ' Several are off: redoing its aim will be quicker.'}
          </p>
        )}
      </>
      <div className="buttons">
        <button onClick={() => setSi((i) => (i - 1 + samples.length) % samples.length)}>‹ Spot</button>
        <button onClick={nextSpot}>Spot ›</button>
      </div>
      {movers.length > 1 && (
        <button className={`wide ${all ? 'on-toggle' : ''}`} onClick={() => setAll(!all)}>
          {all ? '✓ ' : ''}Point every moving head here too
        </button>
      )}
      {all && <p className="hint">The odd one out is the one to check.</p>}
      <p className="hint">Tap a numbered spot on the plan to jump to it.</p>
      <button className="wide ghost" onClick={onRedo}>
        Redo its aim from scratch
      </button>
      <button className="wide" onClick={onClose}>
        Done
      </button>
    </Sheet>
  )
}

/* ------------------------------------------------------------ place lights */

/**
 * Every light on one clean plan: a small numbered dot each, no glows. Pick a
 * light, then drag its dot, tap where it is, or type exactly where it is.
 * A moving head is placed where it hangs (with its height). A light that
 * stays put has two dots joined by a line: a square where it is, and a
 * circle where it points (one for each head, if it has several).
 */
function PlaceLights({ onClose, start }: { onClose: () => void; start?: string }) {
  const { state, driver, save, say, reload } = useLights()
  const fixtures = state?.show.fixtures ?? []
  const moves = (f: Fixture) => !!driver(f.driver)?.caps.moves
  const spotOf = (f: Fixture): [number, number] | null =>
    moves(f)
      ? (((f.aim?.at ?? f.aim?.pose?.pos)?.slice(0, 2) as [number, number] | undefined) ?? null)
      : f.place
        ? [f.place.x, f.place.y]
        : null
  const placed = (f: Fixture) => spotOf(f) !== null && (moves(f) || !!f.mount)
  /** For a fixed light: which dot is being set - the light itself, or where
   * it points (0 = the whole light, 1 and up = one head). */
  const [picked, setPart] = useState<'light' | number | null>(null)
  /** How far the finger was from the middle of the dot it grabbed. */
  const grab = useRef<[number, number]>([0, 0])
  const [sel, setSel] = useState(() => start ?? (fixtures.find((f) => !placed(f)) ?? fixtures[0])?.id ?? null)
  const [aiming, setAiming] = useState<string | null>(null)
  const [checking, setChecking] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [note, setNote] = useState<string | null>(null)
  /** Where the dot is while it's being dragged, before it's saved. */
  const [dragAt, setDragAt] = useState<[number, number] | null>(null)
  useEffect(() => {
    document.querySelector('.place-chips .chip.on')?.scrollIntoView({ inline: 'center', block: 'nearest' })
  }, [sel])
  if (!state) return null
  if (aiming) return <AimWizard id={aiming} onClose={() => setAiming(null)} />
  if (checking)
    return (
      <AimCheck
        id={checking}
        onClose={() => setChecking(null)}
        onRedo={() => {
          setAiming(checking)
          setChecking(null)
        }}
      />
    )
  const room = state.show.room
  const ceiling = room.ceiling ?? 3
  const f = fixtures.find((x) => x.id === sel)
  const i = fixtures.findIndex((x) => x.id === sel)
  const mover = f ? moves(f) : false
  const moverAt = f?.aim?.at ?? (f?.aim?.pose ? (f.aim.pose.pos as [number, number, number]) : null)
  const heads = f && !mover ? headCount(driver(f.driver)) : 0
  const part = picked ?? (f?.place && !f.mount ? 'light' : f?.mount && !f.place ? 0 : 'light')
  const landing = (h: number) => (h > 0 ? (f?.heads?.[h - 1] ?? f?.place) : f?.place) ?? null
  /** Where one of the chosen light's dots is. */
  const dotAt = (p: 'light' | number): [number, number] | null => {
    if (!f) return null
    if (mover) return spotOf(f)
    if (p === 'light') return f.mount ? [f.mount[0], f.mount[1]] : null
    const l = landing(p)
    return l && [l.x, l.y]
  }
  const at = dotAt(part)
  const height = (mover ? moverAt?.[2] : f?.mount?.[2]) ?? ceiling - 0.4
  const size = (part === 'light' ? null : landing(part)?.r) ?? 1

  const putMover = async (x: number, y: number, z: number) => {
    if (!f) return
    setBusy(true)
    try {
      const res = await api.setWhere(f.id, [x, y, z])
      await reload()
      const err = res.pose?.error_deg ?? 0
      setNote(
        res.note
          ? res.note
          : res.fixed
            ? `Its aim spots looked like ${res.fixed} were swapped, so I flipped them.`
            : res.pose && (f.aim?.samples?.length ?? 0) > 0 && err > 5
              ? `Its aim spots only fit to about ${err.toFixed(0)}° from here - if this is right, redo its aim.`
              : null,
      )
    } catch (e) {
      say(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }
  const put = async (x: number, y: number, extra?: { z?: number; r?: number }) => {
    if (!f) return
    const cx = Math.round(Math.min(room.width, Math.max(0, x)) * 100) / 100
    const cy = Math.round(Math.min(room.depth, Math.max(0, y)) * 100) / 100
    if (mover) return putMover(cx, cy, extra?.z ?? height)
    setPart(part)
    await save((s) => {
      const g = s.fixtures.find((q) => q.id === f.id)
      if (!g) return
      if (part === 'light') {
        g.mount = [cx, cy, extra?.z ?? height]
        return
      }
      const next = { x: cx, y: cy, r: extra?.r ?? size }
      if (part > 0) {
        g.heads = Array.from({ length: heads }, (_, h) => (h === part - 1 ? next : (g.heads?.[h] ?? null)))
        g.place = g.place ?? next
        return
      }
      // The whole light: heads already placed move along with it.
      const [dx, dy] = g.place ? [cx - g.place.x, cy - g.place.y] : [0, 0]
      const inside = (v: number, max: number) => Math.round(Math.min(max, Math.max(0, v)) * 100) / 100
      g.heads = g.heads?.map(
        (p) => p && { x: inside(p.x + dx, room.width), y: inside(p.y + dy, room.depth), r: extra?.r ?? p.r },
      )
      g.place = next
    })
  }
  const onPlan = (kind: PointerKind, x: number, y: number) => {
    if (!f) return
    if (kind === 'down') {
      // A finger on one of its dots picks that dot up; anywhere else puts
      // the chosen one there (as does the first tap for one not set yet).
      const each = heads > 0 && f.heads?.length && part !== 0 ? Array.from({ length: heads }, (_, h) => h + 1) : [0]
      const near = (mover || !dotAt(part) ? [part] : [part, 'light' as const, ...each])
        .map((p) => ({ p, d: dotAt(p) }))
        .find(({ d }) => d && Math.hypot(d[0] - x, d[1] - y) < r * 2.2)
      grab.current = near?.d ? [near.d[0] - x, near.d[1] - y] : [0, 0]
      setPart(near?.p ?? part)
    }
    const to: [number, number] = [x + grab.current[0], y + grab.current[1]]
    if (kind === 'down' || kind === 'move') setDragAt(to)
    if (kind === 'up') {
      setDragAt(null)
      put(...to)
    }
  }
  const next = () => {
    const after = [...fixtures.slice(i + 1), ...fixtures.slice(0, i)]
    const n = after.find((x) => !placed(x)) ?? fixtures[i + 1] ?? fixtures[0]
    setNote(null)
    setPart(null)
    if (n) setSel(n.id)
  }

  // The dots: small, numbered, and only the chosen one stands out.
  const scale = Math.max(room.width, room.depth)
  const r = scale / 32
  // A square is a light; a circle is where a light points.
  const box = (p: [number, number]) => <rect x={p[0] - r} y={p[1] - r} width={r * 2} height={r * 2} rx={r * 0.3} />
  const label = (p: [number, number], text: string | number) => (
    <text x={p[0]} y={p[1] + r * 0.42} fontSize={r * 1.25} textAnchor="middle">
      {text}
    </text>
  )
  const crossAt = dragAt ?? at
  const lightAt = part === 'light' && dragAt ? dragAt : dotAt('light')
  const patches =
    !f || mover
      ? []
      : heads > 0 && (f.heads?.length || (part !== 'light' && part > 0))
        ? Array.from({ length: heads }, (_, h) => h + 1)
        : [0]
  const shift = part === 0 && dragAt && f?.place ? [dragAt[0] - f.place.x, dragAt[1] - f.place.y] : [0, 0]
  const patchAt = (h: number): [number, number] | null => {
    if (part === h && dragAt) return dragAt
    const p = dotAt(h)
    return p && [p[0] + shift[0], p[1] + shift[1]]
  }

  return (
    <Sheet title="Where is each light?" onClose={onClose}>
      <div className="place-chips">
        {fixtures.map((x, n) => (
          <button
            key={x.id}
            className={`chip ${x.id === sel ? 'on' : ''}`}
            onClick={() => {
              setSel(x.id)
              setPart(null)
              setNote(null)
            }}
          >
            <span className={`place-num ${placed(x) ? '' : 'unplaced'}`}>{n + 1}</span> {x.name}
          </button>
        ))}
      </div>
      {f && (
        <>
          <p className="lead">
            {mover ? (
              <>
                Drag <b>{f.name}</b>'s dot (or tap) to where it hangs or stands, or type it in exactly below.
              </>
            ) : (
              <>
                Drag the square to where <b>{f.name}</b> is, and the circle to where it points.
              </>
            )}
          </p>
          {!mover && (
            <div className="place-parts">
              <button className={part === 'light' ? 'chip on' : 'chip'} onClick={() => setPart('light')}>
                ■ Light{f.mount ? '' : ' (not set)'}
              </button>
              <button className={part === 0 ? 'chip on' : 'chip'} onClick={() => setPart(0)}>
                ● {heads > 0 ? 'All heads' : 'Where it points'}
                {f.place ? '' : ' (not set)'}
              </button>
              {Array.from({ length: heads }, (_, h) => (
                <button key={h} className={part === h + 1 ? 'chip on' : 'chip'} onClick={() => setPart(h + 1)}>
                  {h + 1}
                </button>
              ))}
            </div>
          )}
          <Plan room={room} onPointer={onPlan} maxHeight="40vh">
            {fixtures.map((x, n) => {
              if (x.id === sel) return null
              const p: [number, number] | null = !moves(x) && x.mount ? [x.mount[0], x.mount[1]] : spotOf(x)
              if (!p) return null
              return (
                <g key={x.id} pointerEvents="none" className="place-dot">
                  {moves(x) || x.mount ? box(p) : <circle cx={p[0]} cy={p[1]} r={r} />}
                  {label(p, n + 1)}
                </g>
              )
            })}
            {crossAt && (
              <g pointerEvents="none">
                <line x1={crossAt[0]} y1={-0.4} x2={crossAt[0]} y2={room.depth + 0.4} className="place-cross" />
                <line x1={-0.4} y1={crossAt[1]} x2={room.width + 0.4} y2={crossAt[1]} className="place-cross" />
              </g>
            )}
            {mover && crossAt && (
              <g pointerEvents="none" className="place-dot on">
                {box(crossAt)}
                {label(crossAt, i + 1)}
              </g>
            )}
            {patches.map((h) => {
              const p = patchAt(h)
              if (!p) return null
              const on = part === h || part === 0
              return (
                <g key={h} pointerEvents="none" className={on ? 'place-dot on' : 'place-dot ours'}>
                  <circle cx={p[0]} cy={p[1]} r={landing(h)?.r ?? 1} className="place-patch" />
                  {lightAt && <line x1={lightAt[0]} y1={lightAt[1]} x2={p[0]} y2={p[1]} className="place-throw" />}
                  <circle cx={p[0]} cy={p[1]} r={r} />
                  {h > 0 && label(p, h)}
                </g>
              )
            })}
            {!mover && lightAt && (
              <g pointerEvents="none" className={part === 'light' ? 'place-dot on' : 'place-dot ours'}>
                {box(lightAt)}
                {label(lightAt, i + 1)}
              </g>
            )}
          </Plan>
          <div className="grid2">
            <Num
              label="From the left wall"
              value={dragAt?.[0] ?? at?.[0] ?? room.width / 2}
              step={0.05}
              min={0}
              max={room.width}
              unit=" m"
              onChange={(x) => put(x, at?.[1] ?? room.depth / 2)}
            />
            <Num
              label="From the stage end"
              value={dragAt?.[1] ?? at?.[1] ?? room.depth / 2}
              step={0.05}
              min={0}
              max={room.depth}
              unit=" m"
              onChange={(y) => put(at?.[0] ?? room.width / 2, y)}
            />
          </div>
          {mover || part === 'light' ? (
            <Num
              label={heightLabel(room)}
              value={height}
              step={0.05}
              min={0}
              max={30}
              unit=" m"
              onChange={(z) => put(at?.[0] ?? room.width / 2, at?.[1] ?? room.depth / 2, { z })}
            />
          ) : (
            <Num
              label="Size of its patch of light (across)"
              value={size * 2}
              step={0.1}
              min={0.2}
              max={10}
              unit=" m"
              onChange={(d) => put(at?.[0] ?? room.width / 2, at?.[1] ?? room.depth / 2, { r: d / 2 })}
            />
          )}
          <p className="hint">
            Room: {room.width.toFixed(1)} m across × {room.depth.toFixed(1)} m deep
            {room.ceiling ? `, ${room.ceiling.toFixed(1)} m high` : ''}. Left and right as you face the stage from the
            audience.
          </p>
          {note && <p className="warn">{note}</p>}
          {mover && f.aim?.pose && (f.aim.samples?.length ?? 0) > 0 && (
            <button className="wide" onClick={() => setChecking(f.id)}>
              🎯 Check its aim
            </button>
          )}
          {mover && at && !f.aim?.pose && (
            <button className="wide" onClick={() => setAiming(f.id)}>
              Now set up which way it faces (3 spots)
            </button>
          )}
          <div className="buttons">
            <FlashButton id={f.id} />
            <button className="primary" onClick={next} disabled={busy}>
              Next light ›
            </button>
          </div>
        </>
      )}
      <button className="wide" onClick={onClose}>
        Done
      </button>
    </Sheet>
  )
}

/** Numbered steps for setting a light up by hand. */
function HowToSet({ d, address }: { d: DriverDef | undefined; address: number | null }) {
  return (
    <ol className="howto">
      {setupSteps(d, address).map((step, i) => (
        <li key={i}>{step}</li>
      ))}
    </ol>
  )
}

/** What to set on each light, for walking the rig with a phone. */
function AddressSheet({ onClose }: { onClose: () => void }) {
  const { state, save, driver } = useLights()
  if (!state) return null
  const { clashes } = addressClashes(state.show, state.drivers)
  const tidy = () => {
    if (
      !confirm(
        'Give every light its own addresses, one after another in this order? You will need to set the new address on each light.',
      )
    )
      return
    save((s) => {
      let next = 1
      for (const f of s.fixtures) {
        f.address = next
        next += state.drivers.find((d) => d.id === f.driver)?.channels.length ?? 1
      }
    })
  }
  return (
    <Sheet title="Address sheet" onClose={onClose}>
      <p className="lead">
        How to set each light, with its address filled in. The order on the DMX cable doesn't matter.
      </p>
      {state.show.fixtures.map((f) => {
        const d = driver(f.driver)
        return (
          <div key={f.id} className={clashes.has(f.id) ? 'card patch bad' : 'card patch'}>
            <div className="patch-head">
              <b>{f.name}</b>
              <span className="patch-addr">{pad3(f.address)}</span>
            </div>
            <small>
              {d?.name} · channels {channelSpan(f, state.drivers)}
            </small>
            <HowToSet d={d} address={f.address} />
          </div>
        )
      })}
      <div className="button-row">
        <button onClick={() => window.print()}>Print</button>
        <button onClick={tidy}>Space out all addresses</button>
      </div>
    </Sheet>
  )
}

/** Flash each light in turn and ask whether the right one lit. */
function LightCheck({ onClose }: { onClose: () => void }) {
  const { state, driver } = useLights()
  const [i, setI] = useState(0)
  const [answers, setAnswers] = useState<Record<string, 'ok' | 'none' | 'wrong'>>({})
  const fixtures = state?.show.fixtures ?? []
  const f = fixtures[i]
  useEffect(() => {
    if (!f) return
    api.identify(f.id, true)
    return () => void api.identify(f.id, false)
  }, [f?.id]) // eslint-disable-line react-hooks/exhaustive-deps
  if (!state) return null
  const answer = (a: 'ok' | 'none' | 'wrong') => {
    setAnswers({ ...answers, [f.id]: a })
    setI(i + 1)
  }
  if (!f) {
    const problems = fixtures.filter((x) => answers[x.id] && answers[x.id] !== 'ok')
    return (
      <Sheet title="Light check" onClose={onClose}>
        {problems.length === 0 ? (
          <p className="lead">✓ Every light answered. You're good to go.</p>
        ) : (
          <>
            <p className="lead">These need a look:</p>
            {problems.map((x) => (
              <div key={x.id} className="card">
                <b>{x.name}</b> ({pad3(x.address)}, {driver(x.driver)?.name})
                <p>
                  {answers[x.id] === 'none'
                    ? `Nothing lit. Check the light is on and set to address ${pad3(x.address)} in ${driver(x.driver)?.channels.length}-channel mode, and that the DMX cable reaches it - if the lights after it in the chain are dark too, the cable or the light before it is the problem.`
                    : `A different light lit. Two lights are probably set to the same address: check what ${x.name} is set to, and the light that lit.`}
                </p>
                <HowToSet d={driver(x.driver)} address={x.address} />
              </div>
            ))}
          </>
        )}
        <div className="button-row">
          <button onClick={() => (setAnswers({}), setI(0))}>Check again</button>
          <button className="primary" onClick={onClose}>
            Done
          </button>
        </div>
      </Sheet>
    )
  }
  return (
    <Sheet title={`Light check · ${i + 1} of ${fixtures.length}`} onClose={onClose}>
      <p className="lead">Flashing now:</p>
      <h2 className="check-name">{f.name}</h2>
      <p>
        Address {pad3(f.address)} · {driver(f.driver)?.name}
      </p>
      <p>Is that light flashing - and only that one?</p>
      <button className="wide primary" onClick={() => answer('ok')}>
        ✓ Yes
      </button>
      <div className="button-row">
        <button onClick={() => answer('none')}>Nothing lit</button>
        <button onClick={() => answer('wrong')}>A different light lit</button>
      </div>
      <div className="button-row">
        <button className="ghost" disabled={i === 0} onClick={() => setI(i - 1)}>
          ‹ Back
        </button>
        <button className="ghost" onClick={() => setI(i + 1)}>
          Skip ›
        </button>
      </div>
    </Sheet>
  )
}

/* ---------------------------------------------------------------- venue */

function VenueTab() {
  const { state, save, reload, say } = useLights()
  const [others, setOthers] = useState<{ name: string; lights: number }[]>([])
  const [name, setName] = useState('')
  const [newName, setNewName] = useState('')
  const [copy, setCopy] = useState(false)
  const venue = state?.show.venue ?? ''
  useEffect(() => setName(venue), [venue])
  useEffect(() => {
    api.venues().then((v) => setOthers(v.others))
  }, [venue, state?.show.rev])
  if (!state) return null
  const act = async (fn: () => Promise<unknown>, done: string) => {
    try {
      await fn()
      await reload()
      say(done)
    } catch (e) {
      say(e instanceof ApiError ? e.message : String(e))
    }
  }
  const placed = state.show.fixtures.filter((f) => f.place || f.aim?.pose).length
  return (
    <section className="page">
      <p className="lead">
        A venue keeps its own room, where each light is, and how the moving heads are aimed. Your lights, looks and
        addresses go with you from venue to venue.
      </p>
      <label>
        This venue
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          onBlur={() => name.trim() && name !== venue && save((s) => void (s.venue = name.trim()))}
        />
      </label>
      <p>
        {state.show.fixtures.length} lights, {placed} placed or aimed here.
      </p>

      {others.length > 0 && <h3>Other venues</h3>}
      {others.map((v) => (
        <div key={v.name} className="row">
          <div className="row-main">
            <b>{v.name}</b>
            <span>{v.lights} lights</span>
          </div>
          <button onClick={() => act(() => api.openVenue(v.name), `Now at ${v.name}`)}>Switch here</button>
          <button
            className="ghost"
            onClick={() =>
              confirm(`Forget ${v.name}? Its room and aiming will be gone.`) &&
              act(() => api.forgetVenue(v.name), `Forgot ${v.name}`)
            }
          >
            ✕
          </button>
        </div>
      ))}

      <h3>New venue</h3>
      <label>
        Name
        <input value={newName} placeholder="e.g. Festival main stage" onChange={(e) => setNewName(e.target.value)} />
      </label>
      <div className="chips">
        <button className={!copy ? 'chip on' : 'chip'} onClick={() => setCopy(false)}>
          Fresh room
        </button>
        <button className={copy ? 'chip on' : 'chip'} onClick={() => setCopy(true)}>
          Copy of this one
        </button>
      </div>
      <p className="hint">
        {copy
          ? 'Everything as it is here, room and aiming too - handy for trying changes.'
          : 'Same lights and looks; you draw the room, place the lights and aim the moving heads there.'}
      </p>
      <button
        className="wide primary"
        disabled={!newName.trim()}
        onClick={() =>
          act(() => api.newVenue(newName.trim(), copy), `Now at ${newName.trim()}`).then(() => setNewName(''))
        }
      >
        Make it and switch to it
      </button>
      <p className="hint">{venue} is kept - you can switch back any time.</p>
    </section>
  )
}

function FlashButton({ id }: { id: string }) {
  const [on, setOn] = useState(false)
  useEffect(() => () => void (on && api.identify(id, false)), [on, id])
  return (
    <button
      className={`flash ${on ? 'on' : ''}`}
      onClick={() => {
        api.identify(id, !on)
        setOn(!on)
      }}
    >
      {on ? 'Stop' : 'Flash'}
    </button>
  )
}

function AddLights({ onClose }: { onClose: () => void }) {
  const { state, save } = useLights()
  const [step, setStep] = useState<'kind' | 'discover' | 'count' | 'addresses'>('kind')
  const [kind, setKind] = useState<DriverDef | null>(null)
  const [count, setCount] = useState(1)
  const [name, setName] = useState('')
  const [start, setStart] = useState(() => (state ? nextFreeAddress(state.show, state.drivers) : 1))
  const [added, setAdded] = useState<string[]>([])
  if (!state) return null
  const width = kind?.channels.length ?? 1
  // Named models first; within a model, the mode with the most channels
  // first (it gives the most control) and marked as the one to pick.
  const model = (d: Driver) => d.name.replace(/, \d+ ch.*$/, '')
  const best = new Map<string, number>()
  for (const d of state.drivers) best.set(model(d), Math.max(best.get(model(d)) ?? 0, d.channels.length))
  const recommended = (d: Driver) =>
    !!d.manufacturer &&
    state.drivers.filter((x) => model(x) === model(d)).length > 1 &&
    best.get(model(d)) === d.channels.length
  const order = (list: Driver[]) =>
    [...list].sort(
      (a, b) =>
        Number(!a.manufacturer) - Number(!b.manufacturer) ||
        model(a).localeCompare(model(b)) ||
        b.channels.length - a.channels.length,
    )
  const groups: [string, Driver[]][] = [
    ['Yours', state.drivers.filter((d) => !d.builtin)],
    ['Moving heads', order(state.drivers.filter((d) => d.builtin && d.caps.moves))],
    ['Colour and white lights', order(state.drivers.filter((d) => d.builtin && !d.caps.moves))],
  ]

  const choose = (d: DriverDef) => {
    setKind(d)
    setName(d.short ?? d.name.split(/[,(]/)[0].trim())
    setStep('count')
  }

  const add = async () => {
    const ids: string[] = []
    const ok = await save((show) => {
      for (let i = 0; i < count; i++) {
        const id = newId()
        ids.push(id)
        show.fixtures.push({
          id,
          name: nextName(show, { ...kind!, short: name }),
          driver: kind!.id,
          address: start + i * width,
          calibration: { red: 1, green: 1, blue: 1, white: 1, level: 1 },
        })
      }
    })
    if (ok) {
      setAdded(ids)
      setStep('addresses')
    }
  }

  if (step === 'discover') return <Discover start={start} onClose={onClose} onMade={choose} />

  return (
    <Sheet title="Add lights" onClose={onClose}>
      {step === 'kind' && (
        <>
          <p className="lead">What kind of light is it? Check its menu for how many channels (CH) it's set to.</p>
          {groups.map(
            ([title, list]) =>
              list.length > 0 && (
                <div key={title}>
                  <h3>{title}</h3>
                  {list.map((d) => (
                    <button key={d.id} className="choice" onClick={() => choose(d)}>
                      <b>
                        {d.name}
                        {recommended(d) && <em className="best"> ★ recommended</em>}
                      </b>
                      <span>{d.hint ?? d.channels.map((c) => c.label ?? c.cap).join(' · ')}</span>
                    </button>
                  ))}
                </div>
              ),
          )}
          <button className="wide primary" onClick={() => setStep('discover')}>
            Not on the list? Work it out for me
          </button>
        </>
      )}
      {step === 'count' && kind && (
        <>
          <p className="lead">
            <b>{kind.name}</b> - each one uses {width} channel
            {width > 1 ? 's' : ''}.
          </p>
          <label>
            Call them (they're numbered for you)
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. SlimPAR" />
          </label>
          <label>
            How many of these?
            <Stepper value={count} onChange={setCount} min={1} max={64} />
          </label>
          <label>
            First address
            <Stepper value={start} onChange={setStart} format={pad3} />
          </label>
          <div className="addr-list">
            {Array.from({ length: count }, (_, i) => (
              <div key={i}>
                {nextName(state.show, { ...kind!, short: name }, i)} → <b>{pad3(start + i * width)}</b>
              </div>
            ))}
          </div>
          {start + count * width - 1 > 512 && <p className="warn">That runs past channel 512 - use fewer lights.</p>}
          <button className="wide primary" onClick={add} disabled={!name || start + count * width - 1 > 512}>
            Add {count} light{count > 1 ? 's' : ''}
          </button>
        </>
      )}
      {step === 'addresses' && (
        <>
          <p className="lead">Now set up each light by hand, using the buttons on its back:</p>
          <HowToSet
            d={kind ?? undefined}
            address={added.length === 1 ? (state.show.fixtures.find((f) => f.id === added[0])?.address ?? null) : null}
          />
          {added.length > 1 && <p>Each light's address:</p>}
          {state.show.fixtures
            .filter((f) => added.includes(f.id))
            .map((f) => (
              <div key={f.id} className="row">
                <div className="row-main">
                  <b>{f.name}</b>
                  <span>
                    Address <b>{pad3(f.address)}</b>
                  </span>
                </div>
                <FlashButton id={f.id} />
              </div>
            ))}
          <p className="hint">
            Tap Flash: the right light should flash. Then tap each light in the list to put it on the room plan.
          </p>
          <button className="wide primary" onClick={onClose}>
            All done
          </button>
        </>
      )}
    </Sheet>
  )
}

const ANSWERS: { cap: Cap; label: string; color?: string }[] = [
  { cap: 'red', label: 'Red', color: '#ff3030' },
  { cap: 'green', label: 'Green', color: '#30e060' },
  { cap: 'blue', label: 'Blue', color: '#3a6bff' },
  { cap: 'white', label: 'White', color: '#ffffff' },
  { cap: 'amber', label: 'Amber', color: '#ffae00' },
  { cap: 'uv', label: 'UV', color: '#8a3cff' },
  { cap: 'dimmer', label: 'Got brighter' },
  { cap: 'pan', label: 'Turned side to side' },
  { cap: 'tilt', label: 'Tilted up or down' },
  { cap: 'zoom', label: 'Beam got wider or narrower' },
]

/**
 * Work out an unknown light: light one channel at a time and ask what
 * happened. Channel 1 is often a master dimmer, so if it does nothing on its
 * own it is kept up while the rest are tested.
 */
function Discover({ start, onClose, onMade }: { start: number; onClose: () => void; onMade: (d: DriverDef) => void }) {
  const { save } = useLights()
  const [step, setStep] = useState<'where' | 'test' | 'review'>('where')
  const [address, setAddress] = useState(start)
  const [count, setCount] = useState(7)
  const [k, setK] = useState(0)
  const [chans, setChans] = useState<ChannelDef[]>([])
  const [name, setName] = useState('My light')
  const [panRange, setPanRange] = useState(540)
  const [tiltRange, setTiltRange] = useState(270)
  const [note, setNote] = useState<string | null>(null)

  useEffect(() => () => void api.raw(null), [])
  useEffect(() => {
    if (step !== 'test') return
    const values = Array.from({ length: count }, (_, i) => {
      if (i === k) return 255
      const c = chans[i]?.cap
      if (i < k && c === 'dimmer') return 255
      if (i < k && (c === 'red' || c === 'green' || c === 'blue' || c === 'white')) return 255
      if (i < k && (c === 'pan' || c === 'tilt')) return 128
      return 0
    })
    api.raw(address, values)
  }, [step, k, address, count, chans])

  const answer = (cap: Cap, value?: number) => {
    setChans([...chans.slice(0, k), { cap, ...(value !== undefined ? { value } : {}) }])
    setNote(null)
    if (k + 1 >= count) {
      api.raw(null)
      setStep('review')
    } else setK(k + 1)
  }

  const nothing = () => {
    if (k === 0) {
      setNote(
        "Lots of lights use channel 1 as the master brightness - you won't see it until a colour is on too. We'll keep it up while we test the rest.",
      )
      setChans([{ cap: 'dimmer' }])
      setK(1)
    } else answer('fixed', 0)
  }

  const moves = chans.some((c) => c.cap === 'pan' || c.cap === 'tilt')
  const finish = async () => {
    const def: DriverDef = {
      id: newId(),
      name,
      channels: chans,
      builtin: false,
      ...(moves ? { pan_range: panRange, tilt_range: tiltRange } : {}),
    }
    if (await save((show) => void show.drivers.push(def))) onMade(def)
  }

  return (
    <Sheet title="Work out a new light" onClose={onClose}>
      {step === 'where' && (
        <>
          <p className="lead">
            Plug the light into the chain and set its DMX address. In its menu, find the channel mode (like <b>7CH</b>)
            and pick the biggest one it has.
          </p>
          <label>
            Its address
            <Stepper value={address} onChange={setAddress} format={pad3} />
          </label>
          <label>
            How many channels (CH)
            <Stepper value={count} onChange={setCount} min={1} max={32} />
          </label>
          <p className="hint">Other lights may change while we test - that's fine.</p>
          <button className="wide primary" onClick={() => setStep('test')}>
            Start
          </button>
        </>
      )}
      {step === 'test' && (
        <>
          <div className="progress">
            Channel {k + 1} of {count}
          </div>
          {note && <p className="hint">{note}</p>}
          <p className="lead">What did the light do?</p>
          <div className="answers">
            {ANSWERS.map((a) => (
              <button key={a.cap} className="answer" style={{ borderColor: a.color }} onClick={() => answer(a.cap)}>
                {a.color && <span className="dot" style={{ background: a.color }} />}
                {a.label}
              </button>
            ))}
            <button className="answer" onClick={() => answer('fixed', 0)}>
              Flashing / strobe
            </button>
            <button className="answer" onClick={() => answer('fixed', 0)}>
              Something odd (colours change by themselves)
            </button>
            <button className="answer" onClick={nothing}>
              Nothing happened
            </button>
          </div>
          {k > 0 && (
            <button className="ghost" onClick={() => setK(k - 1)}>
              ‹ Back a channel
            </button>
          )}
        </>
      )}
      {step === 'review' && (
        <>
          <p className="lead">Here's what we found. Fix anything that looks wrong, give it a name, and save.</p>
          <label>
            Name for this kind of light
            <input value={name} onChange={(e) => setName(e.target.value)} />
          </label>
          {chans.map((c, i) => (
            <label key={i} className="inline">
              Channel {i + 1}
              <select
                value={c.cap}
                onChange={(e) => {
                  const next = [...chans]
                  const cap = e.target.value as Cap
                  next[i] = { cap, ...(cap === 'fixed' ? { value: 0 } : {}) }
                  setChans(next)
                }}
              >
                {CAPS.map((r) => (
                  <option key={r.id} value={r.id}>
                    {r.name}
                  </option>
                ))}
              </select>
            </label>
          ))}
          {moves && (
            <>
              <p className="hint">
                How far does it turn? It's in the manual's specs (often pan 540°, tilt 270° or 180°).
              </p>
              <Num label="Pan range" value={panRange} onChange={setPanRange} step={10} min={90} max={720} unit="°" />
              <Num label="Tilt range" value={tiltRange} onChange={setTiltRange} step={10} min={45} max={360} unit="°" />
            </>
          )}
          <button className="wide primary" onClick={finish} disabled={!name}>
            Save this kind of light
          </button>
        </>
      )}
    </Sheet>
  )
}

function EditLight({ id, onClose }: { id: string; onClose: () => void }) {
  const { state, save, driver, frame } = useLights()
  const original = state?.show.fixtures.find((f) => f.id === id)
  const [f, setLocal] = useState<Fixture | undefined>(original)
  const [sub, setSub] = useState<'colour' | 'aim' | 'check' | 'place' | 'details' | null>(null)
  // Aiming one mover after another, on the same spots.
  const [aimId, setAimId] = useState(id)
  const [aimZone, setAimZone] = useState<string | null>(null)
  // Every change is saved a moment after it's made (not on a Save button),
  // so closing the sheet or reloading never loses it.
  const pending = useRef<Fixture | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout>>()
  const flush = () => {
    clearTimeout(timer.current)
    const next = pending.current
    pending.current = null
    if (!next) return Promise.resolve(true)
    return save((s) => {
      s.fixtures = s.fixtures.map((x) =>
        x.id === id
          ? // Where it is and points is set on the plan, which saves it itself.
            { ...next, aim: x.aim, place: x.place, mount: x.mount, heads: x.heads }
          : x,
      )
    })
  }
  const setF = (next: Fixture) => {
    setLocal(next)
    pending.current = next
    clearTimeout(timer.current)
    timer.current = setTimeout(flush, 500)
  }
  const flushRef = useRef(flush)
  flushRef.current = flush
  useEffect(() => () => void flushRef.current(), [])
  if (!state || !f) return null
  const d = driver(f.driver)
  const room = state.show.room
  const index = state.show.fixtures.findIndex((x) => x.id === id)

  const close = async () => {
    await flush()
    onClose()
  }
  const remove = async () => {
    if (!confirm(`Remove ${f.name}?`)) return
    clearTimeout(timer.current)
    pending.current = null
    if (await save((s) => (s.fixtures = s.fixtures.filter((x) => x.id !== id)))) onClose()
  }
  const open = async (which: 'colour' | 'aim' | 'check' | 'place' | 'details') => {
    await flush()
    setSub(which)
  }
  if (sub === 'colour') return <MatchColour id={id} onClose={() => setSub(null)} />
  if (sub === 'check') return <AimCheck id={id} onClose={() => setSub(null)} onRedo={() => setSub('aim')} />
  if (sub === 'aim')
    return (
      <AimWizard
        key={aimId}
        id={aimId}
        startZone={aimZone}
        onNext={(next, zone) => {
          setAimZone(zone)
          setAimId(next)
        }}
        onClose={() => {
          setSub(null)
          setAimId(id)
          setAimZone(null)
        }}
      />
    )

  if (sub === 'place') return <PlaceLights start={id} onClose={() => setSub(null)} />

  const mover = !!d?.caps.moves
  const pose = original?.aim?.pose
  const at = original?.aim?.at ?? (pose ? (pose.pos as [number, number, number]) : null)
  const fromCeiling = room.upside_down
  const cal = original?.calibration
  const matched = cal && (cal.red !== 1 || cal.green !== 1 || cal.blue !== 1 || cal.white !== 1 || cal.level !== 1)
  const lands = original?.place
  const mount = original?.mount
  const color = frame?.lights[index]?.c ?? '#222'

  if (sub === 'details')
    return (
      <Sheet title={`${f.name}: details`} onClose={() => flush().then(() => setSub(null))}>
        <label>
          Name
          <input value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} />
        </label>
        <label>
          Kind of light
          <select value={f.driver} onChange={(e) => setF({ ...f, driver: e.target.value })}>
            {state.drivers.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Address
          <Stepper value={f.address} onChange={(address) => setF({ ...f, address })} format={pad3} />
        </label>
        <details className="howto-box">
          <summary>How to set this on the light</summary>
          <HowToSet d={d} address={f.address} />
        </details>
        <button className="wide primary" onClick={() => flush().then(() => setSub(null))}>
          Done
        </button>
        <button className="wide danger" onClick={remove}>
          Remove this light
        </button>
      </Sheet>
    )

  const m = (v: number) => v.toFixed(2)
  return (
    <Sheet title={f.name} onClose={close}>
      <div className="light-head">
        <span className="light-swatch" style={{ background: color }} />
        <div className="light-id">
          <b>{d?.name ?? 'Unknown type'}</b>
          <span>DMX channels {channelSpan(f, state.drivers)}</span>
        </div>
        <FlashButton id={f.id} />
      </div>
      <div className="tasks">
        <button className="task" onClick={() => open('details')}>
          <span className="task-state ok">✓</span>
          <span className="task-text">
            <b>Name, type and address</b>
            <span>Change them, or see how to set the address on the light</span>
          </span>
          <span className="task-go">›</span>
        </button>
        {mover ? (
          <>
            <button className="task" onClick={() => open('place')}>
              <span className={`task-state ${at ? 'ok' : 'todo'}`}>{at ? '✓' : '1'}</span>
              <span className="task-text">
                <b>Where it is</b>
                <span>
                  {at
                    ? `${m(at[0])} m from the left, ${m(at[1])} m from the stage end, ${at[2].toFixed(2)} m ${fromCeiling ? 'from the ceiling' : 'up'}`
                    : 'Not set - tell it exactly where it is'}
                </span>
              </span>
              <span className="task-go">›</span>
            </button>
            <button className="task" onClick={() => open(pose ? 'check' : 'aim')}>
              <span className={`task-state ${pose ? (pose.error_deg > 6 ? 'warn' : 'ok') : 'todo'}`}>
                {pose ? (pose.error_deg > 6 ? '!' : '✓') : '2'}
              </span>
              <span className="task-text">
                <b>{pose ? 'Check its aim' : 'Set up its aim'}</b>
                <span>
                  {pose
                    ? pose.error_deg > 6
                      ? `Its spots disagree by up to ${pose.error_deg.toFixed(0)}° - check which ones are off`
                      : `Set up - its spots agree to ${pose.error_deg.toFixed(0)}°. Tap to check it lands right`
                    : `Point it at a few spots so it can aim anywhere${at ? ' (3 spots)' : ''}`}
                </span>
              </span>
              <span className="task-go">›</span>
            </button>
            {pose && (
              <button className="task minor" onClick={() => open('aim')}>
                <span className="task-state" />
                <span className="task-text">
                  <b>Redo its aim from scratch</b>
                </span>
                <span className="task-go">›</span>
              </button>
            )}
          </>
        ) : (
          <button className="task" onClick={() => open('place')}>
            <span className={`task-state ${lands && mount ? 'ok' : 'todo'}`}>{lands && mount ? '✓' : '1'}</span>
            <span className="task-text">
              <b>Where it is and where it points</b>
              <span>
                {mount
                  ? `Sits ${m(mount[0])} m from the left, ${m(mount[1])} m from the stage end, ${m(mount[2])} m ${fromCeiling ? 'from the ceiling' : 'up'}. `
                  : 'Where it sits is not set. '}
                {lands
                  ? `Points at ${m(lands.x)} m from the left, ${m(lands.y)} m from the stage end.`
                  : 'Where it points is not set, so it only joins looks for the whole room.'}
              </span>
            </span>
            <span className="task-go">›</span>
          </button>
        )}
        {d?.caps.color !== 'single' && (
          <button className="task" onClick={() => open('colour')}>
            <span className={`task-state ${matched ? 'ok' : 'opt'}`}>{matched ? '✓' : '○'}</span>
            <span className="task-text">
              <b>Match colours</b>
              <span>
                {matched ? 'Matched to your other lights' : 'Optional - so its white and colours match the others'}
              </span>
            </span>
            <span className="task-go">›</span>
          </button>
        )}
      </div>
      <button className="wide primary" onClick={close}>
        Done
      </button>
    </Sheet>
  )
}

function poseSummary(pose: Pose) {
  const [, , z] = pose.pos
  const err = pose.error_deg < 0.05 ? 'exact fit' : `accurate to about ${pose.error_deg.toFixed(1)}°`
  return `✓ Aim set up - it's about ${z.toFixed(1)} m up (${err})`
}

const TEST_COLORS: [string, string][] = [
  ['White', '#ffffff'],
  ['Warm', '#ffb46b'],
  ['Red', '#ff0000'],
  ['Green', '#00ff00'],
  ['Blue', '#0000ff'],
]

/** Trim one light so its white matches the others and its brightness too. */
function MatchColour({ id, onClose }: { id: string; onClose: () => void }) {
  const { state, driver } = useLights()
  const fixture = state?.show.fixtures.find((f) => f.id === id)
  const [cal, setCal] = useState<Calibration>(fixture?.calibration ?? { red: 1, green: 1, blue: 1, white: 1, level: 1 })
  const [test, setTest] = useState('#ffffff')
  const send = useMemo(() => throttle((c: Calibration) => api.calibrate(id, c), 120), [id])
  useEffect(() => {
    api.tryLook({ id: '', name: 'Test', layers: [newLayer([test])] }, 300)
  }, [test])
  if (!fixture) return null
  const d = driver(fixture.driver)
  const set = (part: Partial<Calibration>) => {
    const next = { ...cal, ...part }
    setCal(next)
    send(next)
  }
  const channels: [keyof Calibration, string, string][] = [
    ['red', 'Red', '#ff3030'],
    ['green', 'Green', '#30e060'],
    ['blue', 'Blue', '#3a6bff'],
  ]
  if (d?.channels.some((c) => c.cap === 'white')) channels.push(['white', 'White', '#ffffff'])

  return (
    <Sheet title={`Match colours: ${fixture.name}`} onClose={onClose}>
      <p className="lead">
        All lights are showing the test colour. If this one looks different, turn down whichever colour is too strong
        until it matches.
      </p>
      <div className="chips">
        {TEST_COLORS.map(([name, hex]) => (
          <button key={hex} className={`chip ${test === hex ? 'on' : ''}`} onClick={() => setTest(hex)}>
            <span className="dot" style={{ background: hex }} /> {name}
          </button>
        ))}
      </div>
      {channels.map(([key, name, color]) => (
        <Slider key={key} label={name} value={cal[key]} color={color} onChange={(v) => set({ [key]: v })} />
      ))}
      <Slider label="Overall brightness" value={cal.level} onChange={(v) => set({ level: v })} />
      <div className="buttons">
        <FlashButton id={fixture.id} />
        <button onClick={() => set({ red: 1, green: 1, blue: 1, white: 1, level: 1 })}>Reset</button>
      </div>
    </Sheet>
  )
}

/**
 * Steer a moving head onto each floor mark in turn. From four or more, the
 * server works out where the light hangs and which way it faces, and from
 * then on it can be pointed anywhere in the room.
 */
/** A spot to put tape on, for aiming a moving head. */
interface Spot {
  x: number
  y: number
  z: number
  name: string
  ceiling?: boolean
}

/** For a light standing on the floor, which can't reach it: six spots on
 * the ceiling, where it meets the walls, so no tape is needed. The stage is
 * at the top of the plan, so "behind the stage" is the top wall. */
function ceilingSpots(room: Room): Spot[] {
  const { width: w, depth: d } = room
  const z = room.ceiling ?? 3
  return [
    {
      x: 0,
      y: 0,
      z,
      ceiling: true,
      name: 'Ceiling corner behind the stage, on the left',
    },
    {
      x: w,
      y: 0,
      z,
      ceiling: true,
      name: 'Ceiling corner behind the stage, on the right',
    },
    {
      x: w,
      y: d,
      z,
      ceiling: true,
      name: 'Ceiling corner at the far end, on the right',
    },
    {
      x: 0,
      y: d,
      z,
      ceiling: true,
      name: 'Ceiling corner at the far end, on the left',
    },
    {
      x: w / 2,
      y: 0,
      z,
      ceiling: true,
      name: 'Middle of the wall behind the stage, where it meets the ceiling',
    },
    {
      x: 0,
      y: d / 2,
      z,
      ceiling: true,
      name: 'Middle of the left wall, where it meets the ceiling',
    },
  ]
}

const CEILING = 'ceiling'

/** Six spots on a zone: its corners, the middle of its front edge and its
 * centre, described the way people think of them. Left and right are as you
 * look at the stage from the audience (left on the plan). */
function spotsFor(zone: Zone): Spot[] {
  const r = zone.rect
  const [x0, x1] = [Math.min(r.x0, r.x1), Math.max(r.x0, r.x1)]
  const [y0, y1] = [Math.min(r.y0, r.y1), Math.max(r.y0, r.y1)]
  const [fy, by] = zone.front === 'bottom' ? [y1, y0] : [y0, y1]
  const z = zone.floor
  const of = `of the ${zone.name.toLowerCase()}`
  return [
    { x: x0, y: fy, z, name: `Front-left corner ${of}` },
    { x: x1, y: fy, z, name: `Front-right corner ${of}` },
    { x: x1, y: by, z, name: `Back-right corner ${of}` },
    { x: x0, y: by, z, name: `Back-left corner ${of}` },
    { x: (x0 + x1) / 2, y: fy, z, name: `Middle of the front edge ${of}` },
    { x: (x0 + x1) / 2, y: (y0 + y1) / 2, z, name: `Middle ${of}` },
  ]
}

function SpotMarks({
  spots,
  current,
  done,
  r = 0.3,
}: {
  spots: Spot[]
  current?: number
  done?: Set<number>
  /** Size of a mark, in metres: small for a small room. */
  r?: number
}) {
  return (
    <>
      {spots.map((s, i) => (
        <g key={i}>
          <circle
            cx={s.x}
            cy={s.y}
            r={i === current ? r * 1.4 : r}
            fill={done?.has(i) ? '#3ddc84' : i === current ? '#ffb547' : '#ffffff'}
            stroke="#000"
            strokeWidth={r / 6}
          />
          <text x={s.x} y={s.y + r * 0.4} fontSize={r * 1.2} textAnchor="middle" fill="#000" fontWeight={700}>
            {i + 1}
          </text>
        </g>
      ))}
    </>
  )
}

type AimStep = 'check' | 'floor' | 'where' | 'tape' | 'spot' | 'done'

/**
 * How pan and tilt move the beam across the plan, worked out from the spots
 * done so far (a straight-line fit). Lets the arrows move the beam the way
 * they point, whichever way up the light is. Null until three spots that
 * aren't in a line.
 */
function steering(samples: Sample[]): ((dx: number, dy: number) => [number, number]) | null {
  if (samples.length < 3) return null
  // Least squares for pan and tilt as a + b·x + c·y.
  const n = samples.length
  const m = [0, 0, 0, 0, 0, 0, 0, 0, 0]
  const vp = [0, 0, 0]
  const vt = [0, 0, 0]
  for (const s of samples) {
    const r = [1, s.x, s.y]
    for (let i = 0; i < 3; i++) {
      for (let j = 0; j < 3; j++) m[i * 3 + j] += r[i] * r[j]
      vp[i] += r[i] * s.pan
      vt[i] += r[i] * s.tilt
    }
  }
  const det = (a: number[]) =>
    a[0] * (a[4] * a[8] - a[5] * a[7]) - a[1] * (a[3] * a[8] - a[5] * a[6]) + a[2] * (a[3] * a[7] - a[4] * a[6])
  const d = det(m)
  if (Math.abs(d) < 1e-6 * n) return null
  const solve3 = (v: number[]) =>
    [0, 1, 2].map((k) => det(m.map((x, i) => (i % 3 === k ? v[Math.floor(i / 3)] : x))) / d)
  const [, px, py] = solve3(vp)
  const [, tx, ty] = solve3(vt)
  return (dx, dy) => [px * dx + py * dy, tx * dx + ty * dy]
}

/** Colours while one light shows another where to point: as unlike as can be. */
const GUIDE_COLOR = '#0000ff'
const GUIDED_COLOR = '#ff0000'

/** The spot as the guide was itself steered onto it, if it was. */
const guideSample = (guide: Fixture, spot: { x: number; y: number; z?: number }) =>
  guide.aim?.samples?.find(
    (s) => Math.hypot(s.x - spot.x, s.y - spot.y) < 0.02 && Math.abs((s.z ?? 0) - (spot.z ?? 0)) < 0.02,
  )

/**
 * Holds an already calibrated light on a spot, for steering another onto it.
 * If it was set up on this very spot it goes back exactly as it was steered
 * then, so nothing is lost to its worked-out aim. Draws nothing.
 */
function GuideBeam({
  guide,
  spot,
  onReach,
}: {
  guide: Fixture
  spot: { x: number; y: number; z?: number }
  onReach: (ok: boolean) => void
}) {
  // One at a time, so letting go always comes after the last move.
  const queue = useRef<Promise<unknown>>(Promise.resolve())
  const { x, y, z } = spot
  useEffect(() => {
    let current = true
    const own = guideSample(guide, { x, y, z })
    queue.current = queue.current
      .then((): Promise<unknown> =>
        own
          ? api.manual(guide.id, { color: GUIDE_COLOR, pan: own.pan, tilt: own.tilt, zoom: 0 })
          : api.point(guide.id, x, y, z, GUIDE_COLOR),
      )
      .then(
        () => current && onReach(true),
        () => {
          if (current) onReach(false)
          return api.manual(guide.id, null).catch(() => null)
        },
      )
    return () => void (current = false)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [guide.id, x, y, z])
  useEffect(
    () => () => void (queue.current = queue.current.then(() => api.manual(guide.id, null).catch(() => null))),
    [guide.id],
  )
  return null
}

function AimWizard({
  id,
  onClose,
  startZone = null,
  onNext,
}: {
  id: string
  onClose: () => void
  /** Carrying on from another light: its spots, so no measuring or tape again. */
  startZone?: string | null
  onNext?: (id: string, zone: string) => void
}) {
  const phoneAt = useRef<{ x: number; y: number } | null>(null)
  const { state, driver, frame, say, save, reload } = useLights()
  const fixture = state?.show.fixtures.find((f) => f.id === id)
  const d = fixture ? driver(fixture.driver) : undefined
  const caps = d?.caps
  const [step, setStep] = useState<AimStep>('check')
  const [listening, setListening] = useState<boolean | null>(null)
  // A zone's id, or CEILING; a light set up on the ceiling before starts there.
  const [zoneId, setZoneId] = useState<string | null>(
    () => startZone ?? (fixture?.aim?.samples?.[0]?.ceiling ? CEILING : null),
  )
  const [roomSize, setRoomSize] = useState<{
    w: number
    d: number
    h: number
  } | null>(null)
  /** Roughly where the light is on the plan, tapped by the person. */
  const [near, setNear] = useState<[number, number] | null>(() => {
    const a = fixture?.aim
    return a?.at ? [a.at[0], a.at[1]] : (a?.near ?? null)
  })
  /** How high the light is (the middle of its head), measured. */
  const [height, setHeight] = useState<number | null>(() => fixture?.aim?.at?.[2] ?? null)
  const [fixed, setFixed] = useState<string | null>(null)
  const [size, setSize] = useState<{ w: number; d: number } | null>(null)
  const [raised, setRaised] = useState<number | null>(null)
  const [si, setSi] = useState(0)
  const [pan, setPan] = useState(0)
  const [tilt, setTilt] = useState(0)
  const [flip, setFlip] = useState<[number, number]>(() => {
    const f = localStorage.getItem('phone-flip')
    return f === '-x' ? [-1, 1] : f === '-y' ? [1, -1] : f === '-xy' ? [-1, -1] : [1, 1]
  })
  useEffect(() => {
    localStorage.setItem(
      'phone-flip',
      `${flip[0] < 0 || flip[1] < 0 ? '-' : ''}${flip[0] < 0 ? 'x' : ''}${flip[1] < 0 ? 'y' : ''}`,
    )
  }, [flip])
  const [samples, setSamples] = useState<(Sample & { spot: number })[]>([])
  const [guessed, setGuessed] = useState(false)
  const [pose, setPose] = useState<Pose | null>(null)
  const [busy, setBusy] = useState(false)
  // Spots kept from a setup that wasn't finished (a reload, a closed sheet).
  const [resume, setResume] = useState(() => (fixture?.aim?.draft?.length ?? 0) > 0)
  /** Which calibrated light shows the spots: null for none, undefined to choose the best. */
  const [guideId, setGuideId] = useState<string | null | undefined>(undefined)
  const [reached, setReached] = useState(true)
  const guides = (state?.show.fixtures ?? [])
    .filter((f) => f.id !== id && f.aim?.pose && driver(f.driver)?.caps.moves)
    .sort((a, b) => a.aim!.pose!.error_deg - b.aim!.pose!.error_deg)
  const guide =
    guideId === undefined ? guides.find((g) => g.aim!.pose!.error_deg <= 8) : guides.find((g) => g.id === guideId)
  const beam = step === 'spot' && guide && reached ? GUIDED_COLOR : '#ffffff'
  const send = useMemo(
    () => throttle((p: number, t: number) => api.manual(id, { color: beam, pan: p, tilt: t, zoom: 0 }), 40),
    [id, beam],
  )
  useEffect(() => () => void api.manual(id, null), [id])
  useEffect(() => {
    if (step === 'check' || step === 'spot') send(pan, tilt)
  }, [step, pan, tilt, send])

  if (!state || !fixture || !caps) return null
  const room = state.show.room
  const zones = room.zones
  const zone = zones.find((z) => z.id === zoneId) ?? zones.find((z) => z.front === 'bottom') ?? zones[0]
  if (!zone)
    return (
      <Sheet title={`Aim: ${fixture.name}`} onClose={onClose}>
        <p className="lead">First draw the stage in Setup → Room.</p>
      </Sheet>
    )
  const r = zone.rect
  const zw = Math.abs(r.x1 - r.x0)
  const zd = Math.abs(r.y1 - r.y0)
  const onCeiling = zoneId === CEILING
  // A light set up on the ceiling stands on the floor; one aimed at the floor hangs.
  const guessHeight = onCeiling ? 0.4 : (room.ceiling ?? 3) - 0.4
  const at: [number, number, number] | undefined = near ? [near[0], near[1], height ?? guessHeight] : undefined
  const spots = onCeiling ? ceilingSpots(room) : spotsFor(zone)
  const spot = spots[si]
  const markR = Math.max(room.width, room.depth) / 20
  // Told where it is, 3 spots are plenty; otherwise 4.
  const need = at ? 3 : 4
  /** What the beam is steered onto: tape, or a corner of the ceiling. */
  const mark = onCeiling ? 'the spot' : 'the tape'
  const index = state.show.fixtures.findIndex((f) => f.id === id)
  const hp = caps.pan_range / 2
  const ht = caps.tilt_range / 2
  const nudge = (dp: number, dt: number) => {
    setGuessed(false)
    setPan((p) => Math.max(-hp, Math.min(hp, p + dp)))
    setTilt((t) => Math.max(-ht, Math.min(ht, t + dt)))
  }
  // Once a few spots are done, the arrows move the beam across the plan the
  // way they point (whichever way up the light is); until then they swing
  // and tip it.
  const steer = steering(samples)
  const move = (dx: number, dy: number, size: number) => {
    if (!steer) return nudge(dx * size, dy * size)
    const [dp, dt] = steer(dx, dy)
    const k = size / Math.max(Math.abs(dp), Math.abs(dt), 1e-9)
    nudge(dp * k, dt * k)
  }
  const doneSpots = new Set(samples.map((s) => s.spot))
  /** Pointing the phone: turning it right moves the beam right, tipping it up moves it further away. */
  // The phone as a laser pointer onto the floor (or the ceiling, upside
  // down): each step of where it points becomes a nudge that way on the plan.
  const phonePoint = (x: number, y: number) => {
    const p = phoneAt.current
    if (!p) return
    const dx = (x - p.x) * flip[0]
    const dy = (y - p.y) * flip[1]
    const len = Math.hypot(dx, dy)
    if (len < 0.01) return
    phoneAt.current = { x, y }
    // About 25 degrees of the head per metre on the plan.
    move(dx / len, dy / len, len * 25)
  }
  // The next moving head still to aim (or just the next one along).
  const movers = state.show.fixtures.filter((f) => driver(f.driver)?.caps.moves && f.id !== id)
  const nextMover =
    movers.find((f) => !f.aim?.pose && state.show.fixtures.indexOf(f) > index) ??
    movers.find((f) => !f.aim?.pose) ??
    movers.find((f) => state.show.fixtures.indexOf(f) > index)

  const wiggle = async () => {
    const steps: [number, number][] = [
      [30, 0],
      [-30, 0],
      [0, 20],
      [0, 0],
    ]
    for (const [p, t] of steps) {
      setPan(p)
      setTilt(t)
      await new Promise((res) => setTimeout(res, 700))
    }
  }

  const goTo = async (i: number, got: typeof samples) => {
    if (i >= spots.length) return solve(got)
    setSi(i)
    setGuessed(false)
    if (got.length >= (at ? 2 : 4)) {
      try {
        const g = await api.guessAim(id, got, spots[i].x, spots[i].y, spots[i].z, at)
        setPan(g.pan)
        setTilt(g.tilt)
        setGuessed(true)
      } catch {
        /* steer by hand */
      }
    }
  }
  const keep = (got: typeof samples) =>
    api
      .saveAim(
        id,
        got.map(({ spot: _, ...s }) => s),
        { draft: true, near: near ?? undefined, at, unmeasured: !at },
      )
      .then(reload)
      .catch((e) => say(`Couldn't save that spot: ${e instanceof Error ? e.message : e}`))
  const onSpot = () => {
    const got = [
      ...samples.filter((s) => s.spot !== si),
      {
        spot: si,
        x: spot.x,
        y: spot.y,
        z: spot.z,
        pan,
        tilt,
        ceiling: spot.ceiling,
      },
    ]
    setSamples(got)
    keep(got)
    goTo(si + 1, got)
  }
  /** Pick up a setup that wasn't finished: work out which zone and spots. */
  const carryOn = () => {
    const draft = fixture.aim?.draft ?? []
    const near = (a: number, b: number) => Math.abs(a - b) < 0.02
    const home = draft[0]?.ceiling
      ? CEILING
      : zones.find((z) => draft.every((s) => spotsFor(z).some((p) => near(p.x, s.x) && near(p.y, s.y))))?.id
    setResume(false)
    if (!home) return
    const theirs = home === CEILING ? ceilingSpots(room) : spotsFor(zones.find((z) => z.id === home)!)
    const got = draft
      .map((s) => ({
        ...s,
        spot: theirs.findIndex((p) => near(p.x, s.x) && near(p.y, s.y)),
      }))
      .filter((s) => s.spot >= 0)
    setZoneId(home)
    setSamples(got)
    setStep('spot')
    const first = theirs.findIndex((_, i) => !got.some((s) => s.spot === i))
    if (first < 0) return solve(got)
    const back = got.find((s) => s.spot === first - 1) ?? got[got.length - 1]
    if (back) {
      setPan(back.pan)
      setTilt(back.tilt)
    }
    setSi(first)
    if (got.length >= 4) goTo(first, got)
  }
  /** Straight on to the spots when they're already known from the last light. */
  const afterWhere = () => {
    if (!startZone) return setStep('tape')
    setStep('spot')
    goTo(0, samples)
  }
  const solve = async (got: typeof samples) => {
    if (got.length < need) {
      say(`Need at least ${need} spots - try the ones you skipped again`)
      setSi(spots.findIndex((_, i) => !got.some((s) => s.spot === i)))
      return
    }
    setBusy(true)
    try {
      const res = await api.saveAim(
        id,
        got.map(({ spot: _, ...s }) => s),
        { near: near ?? undefined, at, unmeasured: !at },
      )
      setPose(res.pose)
      setFixed(res.fixed ?? null)
      setStep('done')
      reload()
    } catch (e) {
      say(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }
  const saveSize = async () => {
    if (onCeiling) {
      if (!roomSize) return true
      return save((s) => {
        s.room.width = roomSize.w
        s.room.depth = roomSize.d
        s.room.ceiling = roomSize.h
      })
    }
    if (!size && raised === null) return true
    return save((s) => {
      const z = s.room.zones.find((x) => x.id === zone.id)!
      if (raised !== null) z.floor = raised
      if (!size) return
      const x0 = Math.min(z.rect.x0, z.rect.x1)
      const y0 = Math.min(z.rect.y0, z.rect.y1)
      z.rect = { x0, y0, x1: x0 + size.w, y1: y0 + size.d }
      s.room.width = Math.max(s.room.width, x0 + size.w)
      s.room.depth = Math.max(s.room.depth, y0 + size.d)
    })
  }

  const progress = (n: number) => <div className="progress">Step {n} of 5</div>

  const guidePicker = guides.length > 0 && (
    <>
      <p>Which light shows the spots?</p>
      <div className="chips">
        {guides.map((g) => (
          <button key={g.id} className={guide?.id === g.id ? 'chip on' : 'chip'} onClick={() => setGuideId(g.id)}>
            {g.name} (within {Math.max(1, Math.ceil(g.aim!.pose!.error_deg))}°)
          </button>
        ))}
        <button className={guide ? 'chip' : 'chip on'} onClick={() => setGuideId(null)}>
          None - use tape
        </button>
      </div>
    </>
  )
  const guiding = !!guide && reached

  if (!resume && step === 'spot' && spot)
    return (
      <>
        {guide && <GuideBeam key={guide.id} guide={guide} spot={spot} onReach={setReached} />}
        <SteerScreen
          title={`Spot ${si + 1} of ${spots.length}`}
          subtitle={spot.name}
          onClose={onClose}
          plan={
            <Plan room={room} selectedZones={onCeiling ? [] : [zone.id]} maxHeight="100%">
              <SpotMarks spots={spots} current={si} done={doneSpots} r={markR} />
            </Plan>
          }
          prompt={
            guiding ? (
              <>
                <b className="beam-blue">{guide.name} (blue)</b> is on the spot
                {!guideSample(guide, spot) && ', as near as it can work out'}. Steer the{' '}
                <b className="beam-red">red beam</b> until it sits right on top.
              </>
            ) : guide ? (
              `${guide.name} can't reach this one. Steer the beam onto ${mark}, or skip it.`
            ) : guessed ? (
              `I've pointed it where I think this spot is. Nudge it until the middle of the beam is on ${mark}.`
            ) : (
              `Steer the beam until its middle is on ${mark}.`
            )
          }
          onMove={move}
          primary={{
            label: busy ? 'Working it out…' : guiding ? '✓ Right on top' : `✓ It's on ${mark}`,
            onClick: onSpot,
            disabled: busy,
          }}
          secondary={[
            ...(si > 0 ? [{ label: '‹ Back', onClick: () => goTo(si - 1, samples), disabled: busy }] : []),
            { label: 'Skip', onClick: () => goTo(si + 1, samples), disabled: busy },
            ...(samples.length >= need
              ? [{ label: `Finish (${samples.length})`, onClick: () => solve(samples), disabled: busy }]
              : []),
          ]}
          extra={
            <PointButton
              surface={pointSurface(room)}
              from={() => (phoneAt.current = { x: 0, y: 0 })}
              onPoint={phonePoint}
              label="Hold and point the phone"
            />
          }
          help={
            <>
              {guidePicker}
              <ul className="howto">
                <li>
                  {onCeiling
                    ? "Can't see it? It may be on a wall or the floor - keep moving up or down until it lands on the ceiling."
                    : room.upside_down
                      ? "Can't see it? It may be on a wall - keep moving until it lands on the ceiling (your stand-in floor)."
                      : "Can't see it? It may be on the ceiling or a wall - keep moving until it lands on the floor."}
                </li>
                <li>
                  Until a few spots are done, the arrows swing and tip the head, so they may go the "wrong" way. After
                  that they move the beam the way they point on the plan.
                </li>
                <li>Big moves to get close, then tiny moves to land it. If it can't reach a spot, skip it.</li>
              </ul>
              {canPoint() && (
                <div className="chips">
                  <span className="hint">Phone goes the wrong way?</span>
                  <button className={flip[0] < 0 ? 'chip on' : 'chip'} onClick={() => setFlip([-flip[0], flip[1]])}>
                    Flip left-right
                  </button>
                  <button className={flip[1] < 0 ? 'chip on' : 'chip'} onClick={() => setFlip([flip[0], -flip[1]])}>
                    Flip up-down
                  </button>
                </div>
              )}
            </>
          }
        />
      </>
    )

  return (
    <Sheet title={`Aim: ${fixture.name}`} onClose={onClose}>
      {resume && (
        <>
          <h3>Carry on where you left off?</h3>
          <p className="lead">
            You'd already steered {fixture.name} onto {fixture.aim?.draft?.length} of the 6 spots. They were saved.
          </p>
          <button className="wide primary" onClick={carryOn}>
            Carry on
          </button>
          <button
            className="wide"
            onClick={() => {
              setResume(false)
              keep([])
            }}
          >
            Start again
          </button>
        </>
      )}

      {!resume && step === 'check' && (
        <>
          {progress(1)}
          <h3>Is it listening?</h3>
          <p className="lead">
            {fixture.name} should now be shining white. Tap <b>Wiggle</b> - it should swing left, right and tip.
          </p>
          <button className="wide" onClick={wiggle}>
            Wiggle
          </button>
          {listening === false ? (
            <>
              <p className="warn">Then the light isn't getting the signal. Set it up like this:</p>
              <HowToSet d={d} address={fixture.address} />
              <p className="hint">
                Also check the DMX cable reaches it, and that the lights before it in the chain work. Then tap Wiggle
                again.
              </p>
              <button className="wide primary" onClick={() => setListening(true)}>
                It works now
              </button>
            </>
          ) : (
            <div className="buttons">
              <button onClick={() => setListening(false)}>No, nothing</button>
              <button className="primary" onClick={() => setStep(startZone ? 'where' : 'floor')}>
                Yes, it moved
              </button>
            </div>
          )}
        </>
      )}

      {step === 'floor' && (
        <>
          {progress(2)}
          <h3>Where can it reach?</h3>
          <p className="lead">
            {room.upside_down
              ? "You'll point the light at 6 spots. Pick an area it can reach easily - usually the stage. You're practising upside down, so the ceiling stands in for the floor: the spots go up there."
              : "You'll point the light at 6 spots. Pick an area it can reach easily - usually the stage. If it stands on the floor and can only point up, pick the ceiling."}
          </p>
          <div className="chips">
            {zones.map((z) => (
              <button
                key={z.id}
                className={z.id === zone.id ? 'chip on' : 'chip'}
                onClick={() => {
                  setZoneId(z.id)
                  setSize(null)
                  setRaised(null)
                }}
              >
                {z.name}
              </button>
            ))}
            {!room.upside_down && (
              <button className={onCeiling ? 'chip on' : 'chip'} onClick={() => setZoneId(CEILING)}>
                The ceiling
              </button>
            )}
          </div>
          {onCeiling ? (
            <>
              <p>
                Measure the room wall to wall, and how high the ceiling is. Everything is aimed from this, so the closer
                the better.
              </p>
              <Num
                label="Room width (left to right)"
                value={roomSize?.w ?? room.width}
                step={0.1}
                min={1}
                unit=" m"
                onChange={(w) =>
                  setRoomSize({
                    w,
                    d: roomSize?.d ?? room.depth,
                    h: roomSize?.h ?? room.ceiling ?? 3,
                  })
                }
              />
              <Num
                label="Room depth (stage end to far end)"
                value={roomSize?.d ?? room.depth}
                step={0.1}
                min={1}
                unit=" m"
                onChange={(d) =>
                  setRoomSize({
                    w: roomSize?.w ?? room.width,
                    d,
                    h: roomSize?.h ?? room.ceiling ?? 3,
                  })
                }
              />
              <Num
                label="Ceiling height"
                value={roomSize?.h ?? room.ceiling ?? 3}
                step={0.1}
                min={1.5}
                max={30}
                unit=" m"
                onChange={(h) =>
                  setRoomSize({
                    w: roomSize?.w ?? room.width,
                    d: roomSize?.d ?? room.depth,
                    h,
                  })
                }
              />
            </>
          ) : (
            <>
              <p>
                Measure the real {zone.name.toLowerCase()} and put in its size. Everything is aimed from this, so the
                closer the better.
              </p>
              <Num
                label="Width (left to right)"
                value={size?.w ?? zw}
                step={0.1}
                min={0.5}
                unit=" m"
                onChange={(w) => setSize({ w, d: size?.d ?? zd })}
              />
              <Num
                label="Depth (front to back)"
                value={size?.d ?? zd}
                step={0.1}
                min={0.5}
                unit=" m"
                onChange={(dd) => setSize({ w: size?.w ?? zw, d: dd })}
              />
              <Num
                label="How high its floor is off the ground (0 if it isn't raised)"
                value={raised ?? zone.floor}
                step={0.1}
                min={0}
                max={5}
                unit=" m"
                onChange={setRaised}
              />
              <p className="hint">
                From this the light works out where people's heads and shoulders will be, so you never set that by hand.
              </p>
            </>
          )}
          <button
            className="wide primary"
            onClick={async () => {
              if (await saveSize()) setStep('where')
            }}
          >
            Next
          </button>
        </>
      )}

      {step === 'where' && (
        <>
          {progress(3)}
          <h3>Where is {fixture.name}?</h3>
          <p className="lead">Tap the plan where the light is, and say how high it is.</p>
          <Plan room={room} onTap={(x, y) => setNear([x, y])} maxHeight="30vh">
            {near && (
              <>
                <circle cx={near[0]} cy={near[1]} r={0.2} className="near-mark" />
                <text x={near[0] + 0.28} y={near[1] + 0.1} fontSize={0.28} className="plan-label">
                  {fixture.name}
                </text>
              </>
            )}
          </Plan>
          {near && (
            <Num
              label={heightLabel(room)}
              value={height ?? guessHeight}
              step={0.1}
              min={0}
              max={30}
              unit=" m"
              onChange={setHeight}
            />
          )}
          <p className="hint">
            The closer you measure, the better it aims: then the spots only have to show which way it faces. Skip if you
            can't measure it, and the spots will be used to work out where it is too.
          </p>
          <button className="wide primary" disabled={!near} onClick={afterWhere}>
            {near ? 'Next' : 'Tap where it is first'}
          </button>
          <button
            className="wide ghost"
            onClick={() => {
              setNear(null)
              setHeight(null)
              afterWhere()
            }}
          >
            Skip
          </button>
        </>
      )}

      {step === 'tape' && (
        <>
          {progress(4)}
          <h3>
            {guide
              ? `${guide.name} will show you the spots`
              : onCeiling
                ? 'Find these spots on the ceiling'
                : room.upside_down
                  ? 'Put tape on the ceiling (your stand-in floor)'
                  : 'Put tape on the floor'}
          </h3>
          <p className="lead">
            {guide
              ? `No tape needed. ${guide.name} lights each spot in blue, and you steer ${fixture.name}'s red beam on top of it:`
              : onCeiling
                ? "No tape needed - they're where the ceiling meets the walls:"
                : 'Stick a small piece of tape at each of these 6 spots:'}
          </p>
          <Plan room={room} selectedZones={onCeiling ? [] : [zone.id]} maxHeight="30vh">
            <SpotMarks spots={spots} r={markR} />
          </Plan>
          {!guide && (
            <>
              <ol className="howto">
                {spots.map((s, i) => (
                  <li key={i}>{s.name}</li>
                ))}
              </ol>
              <p className="hint">Left and right are as you look at the stage from the audience.</p>
            </>
          )}
          {guidePicker}
          <button
            className="wide primary"
            onClick={() => {
              setStep('spot')
              goTo(0, samples)
            }}
          >
            {guide ? 'Start' : onCeiling ? 'Got it' : "The tape's down"}
          </button>
        </>
      )}

      {step === 'done' && pose && (
        <>
          <h3>✓ Aim set up</h3>
          <p className="ok">{poseSummary(pose)}</p>
          {fixed && (
            <p className="hint">
              The spots looked like {fixed} were swapped, so I flipped them to put the light where you said it is.
            </p>
          )}
          {pose.error_deg > 2 && (
            <p className="warn">
              It doesn't quite add up - maybe a spot was missed, or the size of the{' '}
              {onCeiling ? 'room' : zone.name.toLowerCase()} is off. Measure it again and redo it for the best aim.
            </p>
          )}
          <p className="lead">
            Try it: tap anywhere on the plan and the light should go there
            {onCeiling ? ', on the ceiling' : ''}.
          </p>
          <Plan
            room={room}
            fixtures={state.show.fixtures}
            lights={frame?.lights}
            maxHeight="40vh"
            onPointer={(kind, x, y) => {
              if (kind !== 'move')
                api.point(id, x, y, onCeiling ? room.ceiling : undefined).catch((e) => say(e.message))
            }}
          >
            <SpotMarks spots={spots} r={markR} />
            {frame?.lights[index]?.at && (
              <circle cx={frame.lights[index].at![0]} cy={frame.lights[index].at![1]} r={0.15} fill="#fff" />
            )}
          </Plan>
          <p className="hint">
            {onCeiling
              ? 'Set up the other moving heads the same way, on the same spots.'
              : 'This light can now show the others where the spots are, so they need no tape.'}
          </p>
          <div className="buttons">
            <button
              onClick={() => {
                setSamples([])
                setStep('tape')
              }}
            >
              Redo
            </button>
            <button className={nextMover ? '' : 'primary'} onClick={onClose}>
              Done
            </button>
          </div>
          {nextMover && onNext && (
            <button
              className="wide primary"
              onClick={() => onNext(nextMover.id, zone ? (onCeiling ? CEILING : zone.id) : CEILING)}
            >
              Next: {nextMover.name} - same spots, no measuring
            </button>
          )}
        </>
      )}
    </Sheet>
  )
}

/* ------------------------------------------------------------------ room */

function RoomTab() {
  const { state, save, frame } = useLights()
  const [selected, setSelected] = useState<string | null>(null)
  if (!state) return null
  const room = state.show.room
  const zone = room.zones.find((z) => z.id === selected)

  const saveRoom = (next: Room) => save((s) => void (s.room = next))
  const updateZone = (id: string, change: Partial<Zone>) => {
    const zones = room.zones.map((z) => (z.id === id ? { ...z, ...change } : z))
    // A zone made bigger than the room makes the room bigger too.
    const r = change.rect
    saveRoom({
      ...room,
      zones,
      width: r ? Math.max(room.width, r.x0, r.x1) : room.width,
      depth: r ? Math.max(room.depth, r.y0, r.y1) : room.depth,
    })
  }

  const box = (z: Zone) => {
    const x0 = Math.min(z.rect.x0, z.rect.x1)
    const y0 = Math.min(z.rect.y0, z.rect.y1)
    return {
      x0,
      y0,
      w: Math.abs(z.rect.x1 - z.rect.x0),
      d: Math.abs(z.rect.y1 - z.rect.y0),
    }
  }
  const setBox = (z: Zone, b: { x0: number; y0: number; w: number; d: number }) => {
    const r = (v: number) => Math.round(v * 100) / 100
    const x0 = r(Math.max(0, b.x0))
    const y0 = r(Math.max(0, b.y0))
    updateZone(z.id, { rect: { x0, y0, x1: r(x0 + b.w), y1: r(y0 + b.d) } })
  }
  const nudge = (z: Zone, dx: number, dy: number) => {
    const b = box(z)
    setBox(z, {
      ...b,
      x0: Math.min(Math.max(0, room.width - b.w), b.x0 + dx),
      y0: Math.min(Math.max(0, room.depth - b.d), b.y0 + dy),
    })
  }

  const onTap = (x: number, y: number) => {
    const hit = [...room.zones].reverse().find((z) => {
      const b = box(z)
      return x >= b.x0 && x <= b.x0 + b.w && y >= b.y0 && y <= b.y0 + b.d
    })
    setSelected(hit ? hit.id : null)
  }

  const addZone = async () => {
    const id = newId()
    const w = Math.min(4, room.width)
    const h = Math.min(3, room.depth)
    await saveRoom({
      ...room,
      zones: [
        ...room.zones,
        {
          id,
          name: `Zone ${room.zones.length + 1}`,
          rect: {
            x0: (room.width - w) / 2,
            y0: (room.depth - h) / 2,
            x1: (room.width + w) / 2,
            y1: (room.depth + h) / 2,
          },
          floor: 0,
          front: 'top',
          color: ['#7ee081', '#ff7ab6', '#b38cff', '#5ad1e6'][room.zones.length % 4],
        },
      ],
    })
    setSelected(id)
  }

  return (
    <section className="page room-page">
      <p className="lead">
        The room from above, stage at the top. Zones are the parts you light separately. Tap one to change it.
      </p>
      <div className="chips">
        {room.zones.map((z) => (
          <button
            key={z.id}
            className={`chip ${z.id === selected ? 'on' : ''}`}
            style={{ borderColor: z.color ?? undefined }}
            onClick={() => setSelected(z.id === selected ? null : z.id)}
          >
            {z.name}
          </button>
        ))}
        <button className="chip" onClick={addZone}>
          + Add a zone
        </button>
      </div>
      <Plan
        room={room}
        fixtures={state.show.fixtures}
        lights={frame?.lights}
        selectedZones={selected ? [selected] : []}
        onTap={onTap}
        maxHeight="36vh"
      />

      {zone ? (
        <ZoneCard
          key={zone.id}
          zone={zone}
          b={box(zone)}
          onChange={(change) => updateZone(zone.id, change)}
          onBox={(b) => setBox(zone, b)}
          onNudge={(dx, dy) => nudge(zone, dx, dy)}
          onDone={() => setSelected(null)}
          onDelete={() => {
            if (confirm(`Delete the zone ${zone.name}?`)) {
              saveRoom({
                ...room,
                zones: room.zones.filter((z) => z.id !== zone.id),
              })
              setSelected(null)
            }
          }}
        />
      ) : (
        <>
          <h3>Room size</h3>
          <div className="grid2">
            <Num
              label="Width"
              value={room.width}
              step={0.5}
              min={2}
              max={100}
              unit="m"
              onChange={(width) => saveRoom({ ...room, width })}
            />
            <Num
              label="Depth"
              value={room.depth}
              step={0.5}
              min={2}
              max={100}
              unit="m"
              onChange={(depth) => saveRoom({ ...room, depth })}
            />
          </div>
          <Num
            label="Ceiling height"
            value={room.ceiling ?? 3}
            step={0.1}
            min={1.5}
            max={30}
            unit="m"
            onChange={(ceiling) => saveRoom({ ...room, ceiling })}
          />
          <h3>Practising upside down?</h3>
          <button
            className={`choice ${room.upside_down ? 'on' : ''}`}
            onClick={() => saveRoom({ ...room, upside_down: !room.upside_down })}
          >
            <b>{room.upside_down ? '✓ ' : ''}Lights on the floor, shining at the ceiling</b>
            <span>
              For trying out a hung rig at home: the ceiling stands in for the floor. Put tape on the ceiling, and say
              how far each light is from the ceiling. Everything then works as it will at the show.
            </span>
          </button>
          <p className="hint">To put a light on the plan, tap it in the Lights tab.</p>
        </>
      )}
    </section>
  )
}

function ZoneCard({
  zone,
  b,
  onChange,
  onBox,
  onNudge,
  onDone,
  onDelete,
}: {
  zone: Zone
  b: { x0: number; y0: number; w: number; d: number }
  onChange: (change: Partial<Zone>) => void
  onBox: (b: { x0: number; y0: number; w: number; d: number }) => void
  onNudge: (dx: number, dy: number) => void
  onDone: () => void
  onDelete: () => void
}) {
  const step = 0.25
  return (
    <div className="card zone-card">
      <div className="zone-card-head">
        <input
          className="zone-name"
          defaultValue={zone.name}
          aria-label="Zone name"
          onBlur={(e) =>
            e.target.value.trim() && e.target.value !== zone.name && onChange({ name: e.target.value.trim() })
          }
        />
        <button className="primary" onClick={onDone}>
          Done
        </button>
      </div>

      <div className="grid2">
        <Num label="Width" value={b.w} step={0.1} min={0.5} max={100} unit="m" onChange={(w) => onBox({ ...b, w })} />
        <Num label="Depth" value={b.d} step={0.1} min={0.5} max={100} unit="m" onChange={(d) => onBox({ ...b, d })} />
      </div>

      <div className="zone-move">
        <span>Move it</span>
        <div className="arrows">
          <button aria-label="Move left" onClick={() => onNudge(-step, 0)}>
            ◀
          </button>
          <button aria-label="Move up the plan" onClick={() => onNudge(0, -step)}>
            ▲
          </button>
          <button aria-label="Move down the plan" onClick={() => onNudge(0, step)}>
            ▼
          </button>
          <button aria-label="Move right" onClick={() => onNudge(step, 0)}>
            ▶
          </button>
        </div>
      </div>

      <Num
        label="Raised off the ground (a stage)"
        value={zone.floor}
        step={0.1}
        min={0}
        max={5}
        unit="m"
        onChange={(floor) => onChange({ floor })}
      />

      <label>
        Which edge faces the action?
        <div className="chips">
          <button
            className={`chip ${zone.front === 'bottom' ? 'on' : ''}`}
            onClick={() => onChange({ front: 'bottom' })}
          >
            ↓ Bottom (a stage)
          </button>
          <button className={`chip ${zone.front === 'top' ? 'on' : ''}`} onClick={() => onChange({ front: 'top' })}>
            ↑ Top (an audience)
          </button>
        </div>
      </label>
      <p className="hint">That's the edge "Front" means on the main screen.</p>

      <button className="wide danger" onClick={onDelete}>
        Delete {zone.name}
      </button>
    </div>
  )
}

/* ----------------------------------------------------------------- looks */

function LooksTab() {
  const { state, save } = useLights()
  const [editing, setEditing] = useState<Look | null>(null)
  if (!state) return null
  const looks = state.show.looks
  return (
    <section className="page">
      <p className="lead">The buttons on the main screen. Tap one to change it.</p>
      {looks.map((look, i) => (
        <div key={look.id} className="row">
          <div className="tile-mini" style={{ background: lookBackground(look) }} />
          <button className="row-main" onClick={() => setEditing(look)}>
            <b>{look.name}</b>
            <span>{look.layers.map((l) => describeArea(l.area, state.show.room)).join(' · ') || 'Everything off'}</span>
          </button>
          <div className="updown">
            <button onClick={() => save((s) => move(s.looks, i, -1))} disabled={i === 0}>
              ↑
            </button>
            <button onClick={() => save((s) => move(s.looks, i, 1))} disabled={i === looks.length - 1}>
              ↓
            </button>
          </div>
        </div>
      ))}
      <button
        className="wide primary"
        onClick={() =>
          setEditing({
            id: '',
            name: 'New look',
            layers: [newLayer(['#ff9a3c'])],
          })
        }
      >
        + New look
      </button>
      {editing && <LookEditor look={editing} onClose={() => setEditing(null)} />}
    </section>
  )
}

/* ------------------------------------------------------------- set lists */

function SetListsTab() {
  const { state, save } = useLights()
  const [editing, setEditing] = useState<string | null>(null)
  if (!state) return null
  const lists = state.show.setlists ?? []
  const add = async () => {
    const id = newId()
    const ok = await save((s) => {
      s.setlists = [...(s.setlists ?? []), { id, name: `Set ${lists.length + 1}`, cues: [] }]
    })
    if (ok) setEditing(id)
  }
  return (
    <section className="page">
      <p className="lead">
        A set list is your looks in the order of the show. On the main screen, Go steps to the next one with its own
        fade.
      </p>
      {lists.map((l) => (
        <div key={l.id} className="row">
          <button className="row-main" onClick={() => setEditing(l.id)}>
            <b>{l.name}</b>
            <span>
              {l.cues.length} step{l.cues.length === 1 ? '' : 's'}
            </span>
          </button>
        </div>
      ))}
      <button className="wide primary" onClick={add}>
        + New set list
      </button>
      {editing && <SetListEditor id={editing} onClose={() => setEditing(null)} />}
    </section>
  )
}

function SetListEditor({ id, onClose }: { id: string; onClose: () => void }) {
  const { state, save } = useLights()
  const list = state?.show.setlists?.find((l) => l.id === id)
  if (!state || !list) return null
  const looks = state.show.looks
  const change = (fn: (l: SetList) => void) =>
    save((s) => {
      const l = s.setlists?.find((x) => x.id === id)
      if (l) fn(l)
    })
  return (
    <Sheet title={list.name} onClose={onClose}>
      <label>
        Name
        <input
          defaultValue={list.name}
          onBlur={(e) => {
            const name = e.target.value.trim()
            if (name) change((l) => void (l.name = name))
          }}
        />
      </label>
      <h3>Steps</h3>
      {list.cues.length === 0 && <p className="hint">Tap looks below to add them in the order of the show.</p>}
      {list.cues.map((c, i) => (
        <div key={`${i}-${c.look_id}`} className="card cue-edit">
          <div className="cue-top">
            <b>{i + 1}</b>
            <select
              value={c.look_id}
              onChange={(e) => change((l) => void (l.cues[i].look_id = e.target.value))}
              aria-label="Look"
            >
              {looks.map((look) => (
                <option key={look.id} value={look.id}>
                  {look.name}
                </option>
              ))}
            </select>
            <div className="updown">
              <button onClick={() => change((l) => move(l.cues, i, -1))} disabled={i === 0} aria-label="Earlier">
                ↑
              </button>
              <button
                onClick={() => change((l) => move(l.cues, i, 1))}
                disabled={i === list.cues.length - 1}
                aria-label="Later"
              >
                ↓
              </button>
            </div>
          </div>
          <div className="grid2">
            <label>
              Fade (seconds)
              <input
                inputMode="decimal"
                defaultValue={c.fade_ms == null ? '' : String(c.fade_ms / 1000)}
                placeholder={String(state.show.settings.fade_ms / 1000)}
                onBlur={(e) => {
                  const v = parseFloat(e.target.value)
                  change((l) => void (l.cues[i].fade_ms = isNaN(v) ? null : Math.round(Math.max(0, v) * 1000)))
                }}
              />
            </label>
            <label>
              Note
              <input
                defaultValue={c.note ?? ''}
                placeholder="Song, part…"
                onBlur={(e) => change((l) => void (l.cues[i].note = e.target.value))}
              />
            </label>
          </div>
          <button className="danger" onClick={() => change((l) => void l.cues.splice(i, 1))}>
            Remove step
          </button>
        </div>
      ))}
      <h3>Add a step</h3>
      <div className="pick-looks">
        {looks.map((look) => (
          <button
            key={look.id}
            style={{ background: lookBackground(look) }}
            onClick={() => change((l) => void l.cues.push({ look_id: look.id }))}
          >
            {look.name}
          </button>
        ))}
      </div>
      <button
        className="wide danger"
        onClick={async () => {
          if (!confirm(`Delete the set list "${list.name}"?`)) return
          onClose()
          await save((s) => {
            s.setlists = (s.setlists ?? []).filter((l) => l.id !== id)
          })
        }}
      >
        Delete this set list
      </button>
    </Sheet>
  )
}

function LookEditor({ look: start, onClose }: { look: Look; onClose: () => void }) {
  const { state, save, driver } = useLights()
  const [look, setLook] = useState<Look>(start)
  const [open, setOpen] = useState(0)
  const [plan, setPlan] = useState<PlanResult | null>(null)
  const preview = useMemo(
    () =>
      throttle((l: Look) => {
        api.tryLook(l, 250)
        api.plan(l).then(setPlan, () => {})
      }, 150),
    [],
  )
  useEffect(() => preview(start), [start, preview])
  if (!state) return null
  const room = state.show.room
  const hasMovers = state.show.fixtures.some((f) => driver(f.driver)?.caps.moves)
  const isNew = !start.id

  const update = (l: Look) => {
    setLook(l)
    preview(l)
  }
  const setLayer = (i: number, change: Partial<Layer>) =>
    update({
      ...look,
      layers: look.layers.map((l, j) => (j === i ? { ...l, ...change } : l)),
    })

  const commit = async () => {
    const ok = await save((s) => {
      if (isNew) s.looks.push({ ...look, id: newId() })
      else s.looks = s.looks.map((l) => (l.id === look.id ? look : l))
    })
    if (ok) onClose()
  }
  const remove = async () => {
    if (!confirm(`Delete the look "${look.name}"?`)) return
    if (await save((s) => (s.looks = s.looks.filter((l) => l.id !== look.id)))) onClose()
  }

  return (
    <Sheet title={isNew ? 'New look' : look.name} onClose={onClose}>
      <label>
        Name
        <input value={look.name} onChange={(e) => setLook({ ...look, name: e.target.value })} />
      </label>
      <Plan
        room={room}
        fixtures={state.show.fixtures}
        highlight={look.layers[open] ? zoneRects(look.layers[open].area, room) : []}
        maxHeight="28vh"
      />
      <p className="hint">
        A look is made of parts. Later parts go on top - e.g. everything warm, then the left of the stage red.
      </p>
      {look.layers.map((layer, i) =>
        i === open ? (
          <LayerEditor
            key={i}
            layer={layer}
            room={room}
            hasMovers={hasMovers}
            plan={plan?.layers[i]}
            onChange={(change) => setLayer(i, change)}
            onRemove={
              look.layers.length > 1
                ? () => {
                    update({
                      ...look,
                      layers: look.layers.filter((_, j) => j !== i),
                    })
                    setOpen(0)
                  }
                : undefined
            }
          />
        ) : (
          <button key={i} className="choice layer-closed" onClick={() => setOpen(i)}>
            <span className="swatches-inline">
              {layer.colors.map((c, k) => (
                <span key={k} className="dot" style={{ background: c }} />
              ))}
            </span>
            <b>{describeArea(layer.area, room)}</b>
            <span>{EFFECTS.find((e) => e.id === layer.effect)?.name}</span>
          </button>
        ),
      )}
      <button
        className="wide"
        onClick={() => {
          const stage = room.zones[0]?.id
          update({
            ...look,
            layers: [
              ...look.layers,
              newLayer(['#1b4dff'], {
                zones: stage ? [stage] : [],
                part: 'left',
              }),
            ],
          })
          setOpen(look.layers.length)
        }}
      >
        + Add a part
      </button>
      <button className="wide primary" onClick={commit} disabled={!look.name}>
        Save look
      </button>
      {!isNew && (
        <button className="wide danger" onClick={remove}>
          Delete look
        </button>
      )}
    </Sheet>
  )
}

function LayerEditor({
  layer,
  room,
  hasMovers,
  plan,
  onChange,
  onRemove,
}: {
  layer: Layer
  room: Room
  hasMovers: boolean
  plan?: PlanResult['layers'][0]
  onChange: (change: Partial<Layer>) => void
  onRemove?: () => void
}) {
  const { state } = useLights()
  const shapes = shapesOf(state?.show.fixtures ?? [], state?.drivers ?? [])
  const [which, setWhich] = useState(0)
  const area = layer.area
  const moving = !['solid', 'split'].includes(layer.effect)
  const toggleZone = (id: string) => {
    const zones = area.zones.includes(id) ? area.zones.filter((z) => z !== id) : [...area.zones, id]
    onChange({ area: { ...area, zones, rect: null } })
  }
  return (
    <div className="card">
      <h3>Where</h3>
      <div className="chips">
        <button
          className={`chip ${area.zones.length === 0 && !area.rect ? 'on' : ''}`}
          onClick={() => onChange({ area: { zones: [], part: area.part } })}
        >
          Everywhere
        </button>
        {room.zones.map((z) => (
          <button
            key={z.id}
            className={`chip ${area.zones.includes(z.id) ? 'on' : ''}`}
            onClick={() => toggleZone(z.id)}
          >
            {z.name}
          </button>
        ))}
      </div>
      <div className="chips small">
        {PARTS.map((p) => (
          <button
            key={p.name}
            className={`chip ${(area.part ?? null) === p.id ? 'on' : ''}`}
            onClick={() => onChange({ area: { ...area, part: p.id } })}
          >
            {p.name}
          </button>
        ))}
      </div>
      {plan && (
        <p className="hint">
          <PlanNote used={plan.used} skipped={plan.skipped} />
        </p>
      )}

      <h3>Colours</h3>
      <div className="colors">
        {layer.colors.map((c, i) => (
          <button
            key={i}
            className={`color ${i === which ? 'on' : ''}`}
            style={{ background: c }}
            onClick={() => setWhich(i)}
          />
        ))}
        {layer.colors.length < 6 && (
          <button
            className="color add"
            onClick={() => {
              onChange({ colors: [...layer.colors, layer.colors[which]] })
              setWhich(layer.colors.length)
            }}
          >
            +
          </button>
        )}
        {layer.colors.length > 1 && (
          <button
            className="ghost"
            onClick={() => {
              onChange({ colors: layer.colors.filter((_, i) => i !== which) })
              setWhich(0)
            }}
          >
            Remove this colour
          </button>
        )}
      </div>
      <ColorPicker
        value={layer.colors[which] ?? '#ffffff'}
        onChange={(hex) =>
          onChange({
            colors: layer.colors.map((c, i) => (i === which ? hex : c)),
          })
        }
      />

      <h3>Effect</h3>
      <div className="effects">
        {EFFECTS.map((e) => (
          <button key={e.id} className={layer.effect === e.id ? 'on' : ''} onClick={() => onChange({ effect: e.id })}>
            <b>{e.name}</b>
            <span>{e.says}</span>
          </button>
        ))}
      </div>
      {(moving || layer.motion !== 'still') && (
        <Slider
          label="Speed"
          value={layer.speed}
          onChange={(speed) => onChange({ speed })}
          format={(v) => (v < 0.33 ? 'Slow' : v < 0.66 ? 'Medium' : 'Fast')}
        />
      )}
      <Slider label="Brightness" value={layer.brightness} onChange={(brightness) => onChange({ brightness })} />

      {hasMovers && (
        <>
          <h3>Which lights</h3>
          {(layer.kinds?.length ?? 0) > 0 && (
            <div className="chips">
              <span className="hint">Only the {layer.kinds!.join(', ')}</span>
              <button className="chip" onClick={() => onChange({ kinds: [] })}>
                Any kind
              </button>
            </div>
          )}
          <div className="chips">
            {(
              [
                ['all', 'All that can'],
                ['fixed', 'Fixed lights only'],
                ['movers', 'Moving heads only'],
              ] as const
            ).map(([id, name]) => (
              <button
                key={id}
                className={`chip ${layer.lights === id ? 'on' : ''}`}
                onClick={() => onChange({ lights: id })}
              >
                {name}
              </button>
            ))}
          </div>
          <h3>Moving heads</h3>
          <div className="chips">
            {(
              [
                ['still', 'Hold still'],
                ['sweep', 'Sweep side to side'],
                ['circle', 'Circle'],
              ] as const
            ).map(([id, name]) => (
              <button
                key={id}
                className={`chip ${layer.motion === id ? 'on' : ''}`}
                onClick={() => onChange({ motion: id })}
              >
                {name}
              </button>
            ))}
          </div>
          {shapes.length > 1 && (
            <>
              <h3>Shape in the beam</h3>
              <ShapeButtons shapes={shapes} value={layer.gobo ?? null} onChange={(gobo) => onChange({ gobo })} />
            </>
          )}
          <h3>Moving heads point at</h3>
          <HeightButtons value={layer.height ?? 'people'} onChange={(height) => onChange({ height })} />
        </>
      )}
      {onRemove && (
        <button className="wide danger" onClick={onRemove}>
          Remove this part
        </button>
      )}
    </div>
  )
}

/* -------------------------------------------------------------- settings */

/** Ports that look like a DMX interface, rather than every serial port. */
const likelyDmx = (p: { port: string; name: string }) =>
  /dmx|enttec|ftdi|ultra/i.test(p.name) || /ttyACM|ttyUSB|usbserial|usbmodem/i.test(p.port)

function SettingsTab({ page, setPage }: { page: SettingsPage; setPage: (p: SettingsPage) => void }) {
  const { state, frame, save } = useLights()
  const [fade, setFade] = useState<number | null>(null)
  if (!state) return null
  const output = frame?.output ?? state.output
  const fadeSecs = fade ?? state.show.settings.fade_ms / 1000
  const pointing = canPoint()
  const back = (
    <button className="ghost back-link" onClick={() => setPage(null)}>
      <Icon name="back" size={18} /> Settings
    </button>
  )
  if (page === 'connection')
    return (
      <section className="page">
        {back}
        <ConnectionPage />
      </section>
    )
  if (page === 'phone')
    return (
      <section className="page">
        {back}
        <PhonePointingSetup />
      </section>
    )
  if (page === 'venue')
    return (
      <>
        <section className="page">{back}</section>
        <VenueTab />
      </>
    )
  if (page === 'home')
    return (
      <section className="page">
        {back}
        <h3>Put it on your home screen</h3>
        <ol className="howto">
          <li>
            Open <b>{location.host}</b> in Safari.
          </li>
          <li>
            Tap the <b>Share</b> button (the square with an arrow), then <b>Add to Home Screen</b>.
          </li>
          <li>It then opens like an app, full screen.</li>
        </ol>
        <p className="hint">
          If you've set up phone pointing, do this from the <b>https</b> address, so the icon opens the secure one.
        </p>
      </section>
    )

  const row = (icon: string, title: string, sub: string, state: string, go: SettingsPage) => (
    <button className="task" onClick={() => setPage(go)}>
      <span className={`task-icon ${state}`}>
        <Icon name={icon} />
      </span>
      <span className="task-text">
        <b>{title}</b>
        <span>{sub}</span>
      </span>
      <span className="task-go">›</span>
    </button>
  )
  return (
    <section className="page">
      <div className="tasks">
        {row(
          'plug',
          'Connection to the lights',
          output.connected ? `Connected - ${output.name}` : (output.problem ?? 'Not connected'),
          output.connected ? 'ok' : 'warn',
          'connection',
        )}
        {row(
          'phone',
          'Point with the phone',
          pointing ? 'Ready on this phone' : 'Steer lights by pointing your phone - set up once per phone',
          pointing ? 'ok' : '',
          'phone',
        )}
        {row('venue', 'Venue', `${state.show.venue} - switch, rename or start a new one`, '', 'venue')}
        {row('home', 'Add to home screen', 'Open it like an app', '', 'home')}
      </div>
      <div className="setting-card">
        <div className="setting-card-head">
          <span className="task-icon">
            <Icon name="fade" />
          </span>
          <span className="task-text">
            <b>Fade time</b>
            <span>How long the lights take to change to a new look</span>
          </span>
        </div>
        <Slider
          label="Fade"
          value={fadeSecs / 5}
          format={(v) => `${(v * 5).toFixed(1)} s`}
          onChange={(v) => setFade(Math.round(v * 50) / 10)}
          onDone={(v) => save((s) => void (s.settings.fade_ms = Math.round(v * 50) * 100)).then(() => setFade(null))}
        />
      </div>
      <p className="hint">Every change is saved with its history on the light box, so nothing is lost.</p>
    </section>
  )
}

function ConnectionPage() {
  const { state, frame, save } = useLights()
  const [ports, setPorts] = useState<{ port: string; name: string }[]>([])
  const [all, setAll] = useState(false)
  useEffect(() => {
    api.ports().then(setPorts, () => setPorts([]))
  }, [])
  if (!state) return null
  const output = frame?.output ?? state.output
  const chosen = state.show.settings.dmx_port
  const likely = ports.filter(likelyDmx)
  const shown = all ? ports : likely.length ? likely : []
  return (
    <>
      <h3>Connection to the lights</h3>
      <p className={output.connected ? 'ok' : 'warn'}>
        {output.connected
          ? `✓ Connected to ${output.name}`
          : `✗ ${output.problem ?? 'Not connected'} - check the USB DMX box is plugged into the light box.`}
      </p>
      <button
        className={`choice ${!chosen ? 'on' : ''}`}
        onClick={() => save((s) => void (s.settings.dmx_port = null))}
      >
        <b>Find it automatically</b>
        <span>Recommended. Works with the DMXking ultraDMX and Enttec DMX USB Pro.</span>
      </button>
      {shown.map((p) => (
        <button
          key={p.port}
          className={`choice ${chosen === p.port ? 'on' : ''}`}
          onClick={() => save((s) => void (s.settings.dmx_port = p.port))}
        >
          <b>Use {p.name}</b>
          <span>{p.port}</span>
        </button>
      ))}
      {ports.length > likely.length && (
        <button className="ghost wide" onClick={() => setAll(!all)}>
          {all ? 'Show only DMX-looking ports' : `Show every port on the box (${ports.length})`}
        </button>
      )}
    </>
  )
}
