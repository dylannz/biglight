import { useEffect, useMemo, useRef, useState } from 'react'
import {
  api,
  Calibration,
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
  nextFreeAddress,
  pad3,
  PARTS,
  Plan as PlanResult,
  Pose,
  Room,
  Sample,
  throttle,
  Zone,
  zoneRects,
} from './api'
import { Plan, PointerKind } from './Plan'
import { PlanNote } from './Run'
import { useLights } from './store'
import { ColorPicker, Num, Sheet, Slider, Stepper } from './ui'

type Tab = 'lights' | 'room' | 'looks' | 'box'

export function Setup({ close }: { close: () => void }) {
  const [tab, setTab] = useState<Tab>('lights')
  return (
    <div className="setup">
      <header className="top">
        <button className="ghost" onClick={close}>
          ‹ Back to lights
        </button>
      </header>
      <nav className="tabs">
        {(
          [
            ['lights', 'Lights'],
            ['room', 'Room'],
            ['looks', 'Looks'],
            ['box', 'Light box'],
          ] as [Tab, string][]
        ).map(([id, name]) => (
          <button key={id} className={tab === id ? 'on' : ''} onClick={() => setTab(id)}>
            {name}
          </button>
        ))}
      </nav>
      {tab === 'lights' && <LightsTab />}
      {tab === 'room' && <RoomTab />}
      {tab === 'looks' && <LooksTab />}
      {tab === 'box' && <BoxTab />}
    </div>
  )
}

function move<T>(list: T[], i: number, by: number) {
  const j = i + by
  if (j < 0 || j >= list.length) return
  ;[list[i], list[j]] = [list[j], list[i]]
}

function floorAt(room: Room, x: number, y: number) {
  const z = room.zones.find(
    (z) =>
      x >= Math.min(z.rect.x0, z.rect.x1) &&
      x <= Math.max(z.rect.x0, z.rect.x1) &&
      y >= Math.min(z.rect.y0, z.rect.y1) &&
      y <= Math.max(z.rect.y0, z.rect.y1),
  )
  return z?.floor ?? 0
}

/* ---------------------------------------------------------------- lights */

function LightsTab() {
  const { state, frame, save, driver } = useLights()
  const [adding, setAdding] = useState(false)
  const [editing, setEditing] = useState<string | null>(null)
  if (!state) return null
  const fixtures = state.show.fixtures

  return (
    <section className="page">
      <p className="lead">Your lights in DMX chain order. Tap one to place it on the room plan, aim it, or match its colour.</p>
      {fixtures.map((f, i) => {
        const d = driver(f.driver)
        const moves = d?.caps.moves
        const status = moves
          ? f.aim?.pose
            ? '✓ aim set up'
            : '⚠ aim not set up'
          : f.place
            ? '✓ on the plan'
            : '⚠ not on the plan'
        return (
          <div key={f.id} className="row">
            <div className="dot" style={{ background: frame?.lights[i]?.c ?? '#222' }} />
            <button className="row-main" onClick={() => setEditing(f.id)}>
              <b>{f.name}</b>
              <span>
                {pad3(f.address)} · {d?.name ?? 'unknown type'}
              </span>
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
  const groups: [string, Driver[]][] = [
    ['Yours', state.drivers.filter((d) => !d.builtin)],
    ['Moving heads', state.drivers.filter((d) => d.builtin && d.caps.moves)],
    ['Colour and white lights', state.drivers.filter((d) => d.builtin && !d.caps.moves)],
  ]

  const choose = (d: DriverDef) => {
    setKind(d)
    setName(d.builtin ? 'Light' : d.name)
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
          name: count > 1 ? `${name} ${i + 1}` : name,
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
                      <b>{d.name}</b>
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
            <b>{kind.name}</b> - each one uses {width} channel{width > 1 ? 's' : ''}.
          </p>
          <label>
            Name
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. Front par" />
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
                {count > 1 ? `${name} ${i + 1}` : name} → <b>{pad3(start + i * width)}</b>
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
          <p className="lead">
            Set the DMX address on the back of each light (often shown as <b>A001</b> or <b>d001</b>). Tap Flash to check
            each one. Then tap each light in the list to put it on the room plan.
          </p>
          {state.show.fixtures
            .filter((f) => added.includes(f.id))
            .map((f) => (
              <div key={f.id} className="row">
                <div className="row-main">
                  <b>{f.name}</b>
                  <span>Set it to {pad3(f.address)}</span>
                </div>
                <FlashButton id={f.id} />
              </div>
            ))}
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
              <p className="hint">How far does it turn? It's in the manual's specs (often pan 540°, tilt 270° or 180°).</p>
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
  const [f, setF] = useState<Fixture | undefined>(original)
  const [sub, setSub] = useState<'colour' | 'aim' | null>(null)
  if (!state || !f) return null
  const d = driver(f.driver)
  const room = state.show.room
  const index = state.show.fixtures.findIndex((x) => x.id === id)

  const commit = async () => {
    if (await save((s) => (s.fixtures = s.fixtures.map((x) => (x.id === id ? { ...f, aim: x.aim } : x))))) onClose()
  }
  const remove = async () => {
    if (!confirm(`Remove ${f.name}?`)) return
    if (await save((s) => (s.fixtures = s.fixtures.filter((x) => x.id !== id)))) onClose()
  }
  const place = (kind: PointerKind, x: number, y: number) => {
    if (kind === 'up' || kind === 'down' || kind === 'move') setF({ ...f, place: { x, y, r: f.place?.r ?? 1 } })
  }

  if (sub === 'colour') return <MatchColour id={id} onClose={() => setSub(null)} />
  if (sub === 'aim') return <AimWizard id={id} onClose={() => setSub(null)} />

  return (
    <Sheet title={f.name} onClose={onClose}>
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

      {d?.caps.moves ? (
        <>
          <h3>Aim</h3>
          {original?.aim?.pose ? (
            <p className="ok">{poseSummary(original.aim.pose)}</p>
          ) : (
            <p className="warn">Not set up yet - it needs this before it can be aimed at the stage or audience.</p>
          )}
          <button className="wide" onClick={() => setSub('aim')}>
            {original?.aim?.pose ? 'Redo aim calibration' : 'Set up aim'}
          </button>
        </>
      ) : (
        <>
          <h3>Where does its light land?</h3>
          <p className="hint">Tap the plan where this light shines. Flash it if you're not sure which one it is.</p>
          <Plan
            room={room}
            fixtures={[{ ...f }]}
            lights={frame ? [frame.lights[index] ?? { c: '#ffffff', at: null }] : []}
            onPointer={place}
            maxHeight="34vh"
          />
          {f.place && (
            <Slider
              label="Size of the patch of light"
              value={(f.place.r - 0.3) / 3.7}
              format={(v) => `${(0.3 + v * 3.7).toFixed(1)} m`}
              onChange={(v) => setF({ ...f, place: { ...f.place!, r: 0.3 + v * 3.7 } })}
            />
          )}
        </>
      )}

      <div className="buttons">
        <FlashButton id={f.id} />
        {d?.caps.color !== 'single' && <button onClick={() => setSub('colour')}>Match colours</button>}
      </div>
      <button className="wide primary" onClick={commit}>
        Save
      </button>
      <button className="wide danger" onClick={remove}>
        Remove this light
      </button>
    </Sheet>
  )
}

function poseSummary(pose: Pose) {
  const [, , z] = pose.pos
  const err = pose.error_deg < 0.05 ? 'exact fit' : `accurate to about ${pose.error_deg.toFixed(1)}°`
  return `✓ Aim set up - it hangs about ${z.toFixed(1)} m up (${err})`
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
        All lights are showing the test colour. If this one looks different, turn down whichever colour is too strong until
        it matches.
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
function AimWizard({ id, onClose }: { id: string; onClose: () => void }) {
  const { state, driver, frame, say } = useLights()
  const fixture = state?.show.fixtures.find((f) => f.id === id)
  const caps = fixture ? driver(fixture.driver)?.caps : undefined
  const [step, setStep] = useState<'intro' | 'mark' | 'done'>('intro')
  const [mi, setMi] = useState(0)
  const [pan, setPan] = useState(0)
  const [tilt, setTilt] = useState(0)
  const [fine, setFine] = useState(false)
  const [samples, setSamples] = useState<Sample[]>([])
  const [pose, setPose] = useState<Pose | null>(null)
  const [busy, setBusy] = useState(false)
  const last = useRef<[number, number] | null>(null)
  const send = useMemo(
    () => throttle((p: number, t: number) => api.manual(id, { color: '#ffffff', pan: p, tilt: t, zoom: 0 }), 40),
    [id],
  )
  useEffect(() => () => void api.manual(id, null), [id])
  useEffect(() => {
    if (step === 'mark') send(pan, tilt)
  }, [step, pan, tilt, send])

  if (!state || !fixture || !caps) return null
  const room = state.show.room
  const marks = room.marks
  const mark = marks[mi]
  const index = state.show.fixtures.findIndex((f) => f.id === id)
  const hp = caps.pan_range / 2
  const ht = caps.tilt_range / 2
  const nudge = (dp: number, dt: number) => {
    setPan((p) => Math.max(-hp, Math.min(hp, p + dp)))
    setTilt((t) => Math.max(-ht, Math.min(ht, t + dt)))
  }

  const nextMark = (got: Sample[]) => {
    if (mi + 1 < marks.length) setMi(mi + 1)
    else solve(got)
  }
  const onMark = () => {
    const got = [...samples.filter((s) => s.x !== mark.x || s.y !== mark.y), { x: mark.x, y: mark.y, z: floorAt(room, mark.x, mark.y), pan, tilt }]
    setSamples(got)
    nextMark(got)
  }
  const solve = async (got: Sample[]) => {
    setBusy(true)
    try {
      const res = await api.saveAim(id, got)
      setPose(res.pose)
      setStep('done')
    } catch (e) {
      say(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Sheet title={`Aim: ${fixture.name}`} onClose={onClose}>
      {step === 'intro' && (
        <>
          <p className="lead">
            You'll steer the light onto each of the {marks.length} marks shown on the plan, one at a time. Put a bit of tape
            on the floor at each one first (move the marks in Setup → Room if they're in an awkward place).
          </p>
          <p className="hint">
            All the marks for one light need to be on the same floor level. You only do this once per light - it then
            knows how to reach every zone in the room.
          </p>
          <Plan room={room} showMarks maxHeight="34vh" />
          <button className="wide primary" onClick={() => setStep('mark')}>
            Start
          </button>
        </>
      )}
      {step === 'mark' && mark && (
        <>
          <div className="progress">
            Mark {mi + 1} of {marks.length}: {mark.name}
          </div>
          <p className="hint">Drag on the pad to move the beam until it's right on the mark.</p>
          <Plan room={room} showMarks markHighlight={mark.id} maxHeight="24vh" />
          <div
            className="joypad"
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId)
              last.current = [e.clientX, e.clientY]
            }}
            onPointerMove={(e) => {
              if (!last.current) return
              const k = fine ? 0.03 : 0.3
              nudge((e.clientX - last.current[0]) * k, (e.clientY - last.current[1]) * k)
              last.current = [e.clientX, e.clientY]
            }}
            onPointerUp={() => (last.current = null)}
          >
            <span>
              pan {pan.toFixed(1)}° · tilt {tilt.toFixed(1)}°
            </span>
          </div>
          <div className="nudges">
            <button onClick={() => nudge(fine ? -0.2 : -2, 0)}>←</button>
            <button onClick={() => nudge(0, fine ? -0.2 : -2)}>↑</button>
            <button onClick={() => nudge(0, fine ? 0.2 : 2)}>↓</button>
            <button onClick={() => nudge(fine ? 0.2 : 2, 0)}>→</button>
            <button className={fine ? 'on' : ''} onClick={() => setFine(!fine)}>
              {fine ? 'Fine' : 'Coarse'}
            </button>
          </div>
          <button className="wide primary" onClick={onMark} disabled={busy}>
            It's on the mark
          </button>
          <div className="buttons">
            <button onClick={() => nextMark(samples)} disabled={busy}>
              Skip this mark
            </button>
            <button onClick={() => solve(samples)} disabled={samples.length < 4 || busy}>
              Finish ({samples.length} marks)
            </button>
          </div>
        </>
      )}
      {step === 'done' && pose && (
        <>
          <p className="ok">{poseSummary(pose)}</p>
          {pose.error_deg > 2 && (
            <p className="warn">
              That's not very accurate. Check the marks were hit dead on, and that the light type's pan and tilt ranges are
              right.
            </p>
          )}
          <p className="lead">Test it: tap anywhere on the plan and the light should go there.</p>
          <Plan
            room={room}
            fixtures={state.show.fixtures}
            lights={frame?.lights}
            showMarks
            maxHeight="40vh"
            onPointer={(kind, x, y) => {
              if (kind !== 'move') api.point(id, x, y).catch((e) => say(e.message))
            }}
          >
            {frame?.lights[index]?.at && (
              <circle cx={frame.lights[index].at![0]} cy={frame.lights[index].at![1]} r={0.15} fill="#fff" />
            )}
          </Plan>
          <div className="buttons">
            <button
              onClick={() => {
                setSamples([])
                setMi(0)
                setStep('mark')
              }}
            >
              Redo
            </button>
            <button className="primary" onClick={onClose}>
              Done
            </button>
          </div>
        </>
      )}
    </Sheet>
  )
}

/* ------------------------------------------------------------------ room */

type RoomMode = 'zones' | 'marks' | 'lights'

function RoomTab() {
  const { state, save, frame } = useLights()
  const [mode, setMode] = useState<RoomMode>('zones')
  const [draft, setDraft] = useState<Room | null>(null)
  const [selected, setSelected] = useState<string | null>(null)
  const [placing, setPlacing] = useState<Record<string, { x: number; y: number }>>({})
  const grab = useRef<{ kind: string; id: string; dx: number; dy: number } | null>(null)
  if (!state) return null
  const room = draft ?? state.show.room
  const fixtures = state.show.fixtures.map((f) => (placing[f.id] && f.place ? { ...f, place: { ...f.place, ...placing[f.id] } } : f))

  const saveRoom = (next: Room) => save((s) => void (s.room = next)).then(() => setDraft(null))
  const updateZone = (id: string, change: Partial<Zone>) =>
    saveRoom({ ...room, zones: room.zones.map((z) => (z.id === id ? { ...z, ...change } : z)) })

  const onPointer = (kind: PointerKind, x: number, y: number) => {
    if (kind === 'down') {
      grab.current = null
      if (mode === 'zones') {
        for (const z of [...room.zones].reverse()) {
          const r = z.rect
          const [rx1, ry1] = [Math.max(r.x0, r.x1), Math.max(r.y0, r.y1)]
          const [rx0, ry0] = [Math.min(r.x0, r.x1), Math.min(r.y0, r.y1)]
          if (Math.hypot(x - rx1, y - ry1) < 0.8) {
            grab.current = { kind: 'resize', id: z.id, dx: 0, dy: 0 }
            break
          }
          if (x >= rx0 && x <= rx1 && y >= ry0 && y <= ry1) {
            grab.current = { kind: 'zone', id: z.id, dx: x - rx0, dy: y - ry0 }
            break
          }
        }
      } else if (mode === 'marks') {
        const m = room.marks.find((m) => Math.hypot(m.x - x, m.y - y) < 0.8)
        if (m) grab.current = { kind: 'mark', id: m.id, dx: 0, dy: 0 }
      } else {
        const f = fixtures.find((f) => f.place && Math.hypot(f.place.x - x, f.place.y - y) < 0.8)
        if (f) grab.current = { kind: 'light', id: f.id, dx: 0, dy: 0 }
      }
      if (grab.current) setSelected(grab.current.id)
    }
    const g = grab.current
    if (!g) return
    const snap = (v: number) => Math.round(v * 4) / 4
    if (g.kind === 'zone') {
      const z = room.zones.find((z) => z.id === g.id)!
      const w = Math.abs(z.rect.x1 - z.rect.x0)
      const h = Math.abs(z.rect.y1 - z.rect.y0)
      const x0 = Math.max(0, Math.min(room.width - w, snap(x - g.dx)))
      const y0 = Math.max(0, Math.min(room.depth - h, snap(y - g.dy)))
      setDraft({ ...room, zones: room.zones.map((q) => (q.id === g.id ? { ...q, rect: { x0, y0, x1: x0 + w, y1: y0 + h } } : q)) })
    } else if (g.kind === 'resize') {
      setDraft({
        ...room,
        zones: room.zones.map((q) => {
          if (q.id !== g.id) return q
          const x0 = Math.min(q.rect.x0, q.rect.x1)
          const y0 = Math.min(q.rect.y0, q.rect.y1)
          return { ...q, rect: { x0, y0, x1: Math.max(x0 + 0.5, snap(x)), y1: Math.max(y0 + 0.5, snap(y)) } }
        }),
      })
    } else if (g.kind === 'mark') {
      setDraft({ ...room, marks: room.marks.map((m) => (m.id === g.id ? { ...m, x: snap(x), y: snap(y) } : m)) })
    } else if (g.kind === 'light') {
      setPlacing({ ...placing, [g.id]: { x, y } })
    }
    if (kind === 'up') {
      grab.current = null
      if (g.kind === 'light') {
        save((s) => {
          const f = s.fixtures.find((f) => f.id === g.id)
          if (f?.place) f.place = { ...f.place, x, y }
        }).then(() => setPlacing({}))
      } else if (draft) saveRoom(draft)
    }
  }

  const addZone = () => {
    const id = newId()
    const w = Math.min(4, room.width)
    const h = Math.min(3, room.depth)
    saveRoom({
      ...room,
      zones: [
        ...room.zones,
        {
          id,
          name: 'New zone',
          rect: { x0: (room.width - w) / 2, y0: (room.depth - h) / 2, x1: (room.width + w) / 2, y1: (room.depth + h) / 2 },
          floor: 0,
          aim_height: 1.2,
          front: 'top',
          color: ['#7ee081', '#ff7ab6', '#b38cff', '#5ad1e6'][room.zones.length % 4],
        },
      ],
    })
    setSelected(id)
  }

  const zone = room.zones.find((z) => z.id === selected)

  return (
    <section className="page">
      <p className="lead">
        The room from above, stage at the top. Zones are the parts you'll want to light separately - the stage, the
        audience, a dance floor.
      </p>
      <div className="chips">
        {(
          [
            ['zones', 'Move zones'],
            ['marks', 'Move aim marks'],
            ['lights', 'Move lights'],
          ] as [RoomMode, string][]
        ).map(([id, name]) => (
          <button key={id} className={`chip ${mode === id ? 'on' : ''}`} onClick={() => setMode(id)}>
            {name}
          </button>
        ))}
      </div>
      <p className="hint">
        {mode === 'zones' && 'Drag a zone to move it; drag its bottom-right corner to resize.'}
        {mode === 'marks' && 'Marks are where you steer moving heads when setting up their aim. Tape them on the real floor.'}
        {mode === 'lights' && "Drag a light's spot to where its light lands."}
      </p>
      <Plan
        room={room}
        fixtures={fixtures}
        lights={frame?.lights}
        selectedZones={selected ? [selected] : []}
        showMarks={mode === 'marks'}
        markHighlight={selected ?? undefined}
        onPointer={onPointer}
        maxHeight="50vh"
      />

      <div className="grid2">
        <Num label="Room width" value={room.width} step={0.5} min={2} max={100} unit="m" onChange={(width) => saveRoom({ ...room, width })} />
        <Num label="Room depth" value={room.depth} step={0.5} min={2} max={100} unit="m" onChange={(depth) => saveRoom({ ...room, depth })} />
      </div>

      <h3>Zones</h3>
      {room.zones.map((z) => (
        <button key={z.id} className={`choice ${z.id === selected ? 'on' : ''}`} onClick={() => setSelected(z.id)}>
          <b style={{ color: z.color ?? undefined }}>{z.name}</b>
          <span>
            {Math.abs(z.rect.x1 - z.rect.x0).toFixed(1)} × {Math.abs(z.rect.y1 - z.rect.y0).toFixed(1)} m
            {z.floor > 0 && ` · floor ${z.floor.toFixed(1)} m up`}
          </span>
        </button>
      ))}
      {zone && (
        <div className="card">
          <label>
            Name
            <input defaultValue={zone.name} key={zone.id} onBlur={(e) => updateZone(zone.id, { name: e.target.value || zone.name })} />
          </label>
          <Num
            label="Floor height (a raised stage)"
            value={zone.floor}
            step={0.1}
            min={0}
            max={5}
            unit="m"
            onChange={(floor) => updateZone(zone.id, { floor })}
          />
          <Num
            label="Moving heads aim this high above it"
            value={zone.aim_height}
            step={0.1}
            min={0}
            max={4}
            unit="m"
            onChange={(aim_height) => updateZone(zone.id, { aim_height })}
          />
          <label>
            Its front is the
            <div className="chips">
              <button className={`chip ${zone.front === 'top' ? 'on' : ''}`} onClick={() => updateZone(zone.id, { front: 'top' })}>
                Top edge
              </button>
              <button
                className={`chip ${zone.front === 'bottom' ? 'on' : ''}`}
                onClick={() => updateZone(zone.id, { front: 'bottom' })}
              >
                Bottom edge
              </button>
            </div>
          </label>
          <button
            className="wide danger"
            onClick={() => {
              if (confirm(`Delete the zone ${zone.name}?`)) {
                saveRoom({ ...room, zones: room.zones.filter((z) => z.id !== zone.id) })
                setSelected(null)
              }
            }}
          >
            Delete zone
          </button>
        </div>
      )}
      <button className="wide primary" onClick={addZone}>
        + Add a zone
      </button>
    </section>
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
      <button className="wide primary" onClick={() => setEditing({ id: '', name: 'New look', layers: [newLayer(['#ff9a3c'])] })}>
        + New look
      </button>
      {editing && <LookEditor look={editing} onClose={() => setEditing(null)} />}
    </section>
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
    update({ ...look, layers: look.layers.map((l, j) => (j === i ? { ...l, ...change } : l)) })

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
      <Plan room={room} fixtures={state.show.fixtures} highlight={look.layers[open] ? zoneRects(look.layers[open].area, room) : []} maxHeight="28vh" />
      <p className="hint">A look is made of parts. Later parts go on top - e.g. everything warm, then the left of the stage red.</p>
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
                    update({ ...look, layers: look.layers.filter((_, j) => j !== i) })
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
          update({ ...look, layers: [...look.layers, newLayer(['#1b4dff'], { zones: stage ? [stage] : [], part: 'left' })] })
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
        <button className={`chip ${area.zones.length === 0 && !area.rect ? 'on' : ''}`} onClick={() => onChange({ area: { zones: [], part: area.part } })}>
          Everywhere
        </button>
        {room.zones.map((z) => (
          <button key={z.id} className={`chip ${area.zones.includes(z.id) ? 'on' : ''}`} onClick={() => toggleZone(z.id)}>
            {z.name}
          </button>
        ))}
      </div>
      <div className="chips small">
        {PARTS.map((p) => (
          <button key={p.name} className={`chip ${(area.part ?? null) === p.id ? 'on' : ''}`} onClick={() => onChange({ area: { ...area, part: p.id } })}>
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
          <button key={i} className={`color ${i === which ? 'on' : ''}`} style={{ background: c }} onClick={() => setWhich(i)} />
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
        onChange={(hex) => onChange({ colors: layer.colors.map((c, i) => (i === which ? hex : c)) })}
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
          <div className="chips">
            {(
              [
                ['all', 'All that can'],
                ['fixed', 'Fixed lights only'],
                ['movers', 'Moving heads only'],
              ] as const
            ).map(([id, name]) => (
              <button key={id} className={`chip ${layer.lights === id ? 'on' : ''}`} onClick={() => onChange({ lights: id })}>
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
              <button key={id} className={`chip ${layer.motion === id ? 'on' : ''}`} onClick={() => onChange({ motion: id })}>
                {name}
              </button>
            ))}
          </div>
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

/* ------------------------------------------------------------- light box */

function BoxTab() {
  const { state, frame, save } = useLights()
  const [ports, setPorts] = useState<{ port: string; name: string }[]>([])
  const [fade, setFade] = useState<number | null>(null)
  useEffect(() => {
    api.ports().then(setPorts, () => setPorts([]))
  }, [])
  if (!state) return null
  const output = frame?.output ?? state.output
  const chosen = state.show.settings.dmx_port
  const fadeSecs = fade ?? state.show.settings.fade_ms / 1000

  return (
    <section className="page">
      <h3>DMX interface</h3>
      <p className={output.connected ? 'ok' : 'warn'}>
        {output.connected ? `Connected: ${output.name} (${output.port})` : (output.problem ?? 'Not connected')}
      </p>
      <button className={`choice ${!chosen ? 'on' : ''}`} onClick={() => save((s) => void (s.settings.dmx_port = null))}>
        <b>Find it automatically</b>
        <span>Recommended. Works with Enttec DMX USB Pro and DMXking ultraDMX.</span>
      </button>
      {ports.map((p) => (
        <button
          key={p.port}
          className={`choice ${chosen === p.port ? 'on' : ''}`}
          onClick={() => save((s) => void (s.settings.dmx_port = p.port))}
        >
          <b>{p.name}</b>
          <span>{p.port}</span>
        </button>
      ))}

      <h3>Fade time</h3>
      <p className="hint">How long the lights take to change when you tap a look.</p>
      <Slider
        label="Fade"
        value={fadeSecs / 5}
        format={(v) => `${(v * 5).toFixed(1)} s`}
        onChange={(v) => setFade(Math.round(v * 50) / 10)}
        onDone={(v) => save((s) => void (s.settings.fade_ms = Math.round(v * 50) * 100)).then(() => setFade(null))}
      />

      <h3>On your phone or iPad</h3>
      <p className="hint">
        Open <b>{location.host}</b> in Safari, tap the Share button, then <b>Add to Home Screen</b>. It then opens like an
        app.
      </p>
      <p className="hint">Every change to the setup is saved with its history on the light box, so nothing is lost.</p>
    </section>
  )
}
