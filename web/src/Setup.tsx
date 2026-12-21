import { useEffect, useMemo, useState } from 'react'
import {
  api,
  Calibration,
  Channel,
  EFFECTS,
  Fixture,
  Look,
  lookBackground,
  newId,
  nextFreeAddress,
  pad3,
  Profile,
  Role,
  ROLES,
  throttle,
} from './api'
import { useLights } from './store'
import { ColorPicker, Sheet, Slider, Stepper } from './ui'

type Tab = 'lights' | 'looks' | 'box'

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

/* ---------------------------------------------------------------- lights */

function LightsTab() {
  const { state, frame, save, profile } = useLights()
  const [adding, setAdding] = useState(false)
  const [editing, setEditing] = useState<string | null>(null)
  const [calibrating, setCalibrating] = useState<string | null>(null)
  if (!state) return null
  const fixtures = state.show.fixtures

  return (
    <section className="page">
      <p className="lead">
        Your lights, in the order they're chained. The order matters for chases - move a light up or down to match
        where it really is.
      </p>
      {fixtures.map((f, i) => {
        const p = profile(f.profile)
        return (
          <div key={f.id} className="row">
            <div className="dot" style={{ background: frame?.lights[i] ?? '#222' }} />
            <button className="row-main" onClick={() => setEditing(f.id)}>
              <b>{f.name}</b>
              <span>
                Address {pad3(f.address)} · {p?.name ?? 'unknown type'}
              </span>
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
      {fixtures.length > 1 && (
        <p className="hint">
          Tip: put every light on White, then use <b>Match colours</b> on any light that looks different from the rest.
        </p>
      )}
      {adding && <AddLights onClose={() => setAdding(false)} />}
      {editing && (
        <EditLight
          id={editing}
          onClose={() => setEditing(null)}
          onCalibrate={() => {
            setCalibrating(editing)
            setEditing(null)
          }}
        />
      )}
      {calibrating && <Calibrate id={calibrating} onClose={() => setCalibrating(null)} />}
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
  const [kind, setKind] = useState<Profile | null>(null)
  const [count, setCount] = useState(1)
  const [name, setName] = useState('')
  const [start, setStart] = useState(() => (state ? nextFreeAddress(state.show, state.profiles) : 1))
  const [added, setAdded] = useState<string[]>([])
  if (!state) return null
  const width = kind?.channels.length ?? 1
  const yours = state.profiles.filter((p) => !p.builtin)
  const builtin = state.profiles.filter((p) => p.builtin)

  const choose = (p: Profile) => {
    setKind(p)
    setName(p.builtin ? 'Light' : p.name)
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
          profile: kind!.id,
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

  if (step === 'discover') {
    return (
      <Discover
        start={start}
        onClose={onClose}
        onMade={(p) => {
          choose(p)
        }}
      />
    )
  }

  return (
    <Sheet title="Add lights" onClose={onClose}>
      {step === 'kind' && (
        <>
          <p className="lead">What kind of light is it? Check the light's menu for how many channels (CH) it's set to.</p>
          {yours.length > 0 && <h3>Yours</h3>}
          {yours.map((p) => (
            <ProfileButton key={p.id} p={p} onClick={() => choose(p)} />
          ))}
          <h3>Common types</h3>
          {builtin.map((p) => (
            <ProfileButton key={p.id} p={p} onClick={() => choose(p)} />
          ))}
          <button className="wide primary" onClick={() => setStep('discover')}>
            Not sure? Work it out for me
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
            Now set the DMX address on the back of each light (often shown as <b>A001</b> or <b>d001</b>). Tap Flash to
            check each one is right.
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

function ProfileButton({ p, onClick }: { p: Profile; onClick: () => void }) {
  return (
    <button className="choice" onClick={onClick}>
      <b>{p.name}</b>
      <span>{p.hint ?? p.channels.map((c) => c.label ?? c.role).join(' · ')}</span>
    </button>
  )
}

/**
 * Work out an unknown light: light up one channel at a time and ask what
 * happened. Channel 1 is often a master dimmer, so if it does nothing on its
 * own it is kept up while the rest are tested.
 */
function Discover({ start, onClose, onMade }: { start: number; onClose: () => void; onMade: (p: Profile) => void }) {
  const { save, state } = useLights()
  const [step, setStep] = useState<'where' | 'test' | 'review'>('where')
  const [address, setAddress] = useState(start)
  const [count, setCount] = useState(7)
  const [k, setK] = useState(0)
  const [roles, setRoles] = useState<Channel[]>([])
  const [name, setName] = useState('My light')
  const [note, setNote] = useState<string | null>(null)

  useEffect(() => () => void api.raw(null), [])

  useEffect(() => {
    if (step !== 'test') return
    const values = Array.from({ length: count }, (_, i) =>
      i === k ? 255 : i < k && roles[i]?.role === 'dimmer' ? 255 : 0,
    )
    api.raw(address, values)
  }, [step, k, address, count, roles])

  const answer = (role: Role, value?: number) => {
    const next = [...roles.slice(0, k), { role, ...(value !== undefined ? { value } : {}) }]
    setRoles(next)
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
      const next: Channel[] = [{ role: 'dimmer' }]
      setRoles(next)
      setK(1)
    } else answer('fixed', 0)
  }

  const finish = async () => {
    const profile: Profile = { id: newId(), name, channels: roles, builtin: false }
    const ok = await save((show) => {
      show.profiles.push(profile)
    })
    if (ok) onMade(profile)
  }

  return (
    <Sheet title="Work out a new light" onClose={onClose}>
      {step === 'where' && (
        <>
          <p className="lead">
            Plug the light into the chain and set its DMX address. Look in its menu for a channel mode (like{' '}
            <b>7CH</b>) and pick the biggest one it has.
          </p>
          <label>
            Its address
            <Stepper value={address} onChange={setAddress} format={pad3} />
          </label>
          <label>
            How many channels (CH)
            <Stepper value={count} onChange={setCount} min={1} max={32} />
          </label>
          {state && state.show.fixtures.length > 0 && (
            <p className="hint">Other lights may change while we test - that's fine.</p>
          )}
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
            {(['red', 'green', 'blue', 'white', 'amber', 'uv'] as Role[]).map((r) => {
              const meta = ROLES.find((x) => x.id === r)!
              return (
                <button key={r} className="answer" style={{ borderColor: meta.color }} onClick={() => answer(r)}>
                  <span className="dot" style={{ background: meta.color }} />
                  {meta.name}
                </button>
              )
            })}
            <button className="answer" onClick={() => answer('dimmer')}>
              Got brighter
            </button>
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
          {roles.map((c, i) => (
            <label key={i} className="inline">
              Channel {i + 1}
              <select
                value={c.role}
                onChange={(e) => {
                  const next = [...roles]
                  next[i] = { role: e.target.value as Role, ...(e.target.value === 'fixed' ? { value: 0 } : {}) }
                  setRoles(next)
                }}
              >
                {ROLES.map((r) => (
                  <option key={r.id} value={r.id}>
                    {r.name}
                  </option>
                ))}
              </select>
            </label>
          ))}
          <button className="wide primary" onClick={finish} disabled={!name}>
            Save this kind of light
          </button>
        </>
      )}
    </Sheet>
  )
}

function EditLight({ id, onClose, onCalibrate }: { id: string; onClose: () => void; onCalibrate: () => void }) {
  const { state, save } = useLights()
  const original = state?.show.fixtures.find((f) => f.id === id)
  const [f, setF] = useState<Fixture | undefined>(original)
  if (!state || !f) return null
  const commit = async () => {
    if (await save((s) => (s.fixtures = s.fixtures.map((x) => (x.id === id ? f : x))))) onClose()
  }
  const remove = async () => {
    if (!confirm(`Remove ${f.name}?`)) return
    if (await save((s) => (s.fixtures = s.fixtures.filter((x) => x.id !== id)))) onClose()
  }
  return (
    <Sheet title={f.name} onClose={onClose}>
      <label>
        Name
        <input value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} />
      </label>
      <label>
        Kind of light
        <select value={f.profile} onChange={(e) => setF({ ...f, profile: e.target.value })}>
          {state.profiles.map((p) => (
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
      <div className="buttons">
        <FlashButton id={f.id} />
        <button onClick={onCalibrate}>Match colours</button>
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

const TEST_COLORS: [string, string][] = [
  ['White', '#ffffff'],
  ['Warm', '#ffb46b'],
  ['Red', '#ff0000'],
  ['Green', '#00ff00'],
  ['Blue', '#0000ff'],
]

/** Trim one light so its white matches the others and its brightness too. */
function Calibrate({ id, onClose }: { id: string; onClose: () => void }) {
  const { state, profile } = useLights()
  const fixture = state?.show.fixtures.find((f) => f.id === id)
  const [cal, setCal] = useState<Calibration>(
    fixture?.calibration ?? { red: 1, green: 1, blue: 1, white: 1, level: 1 },
  )
  const [test, setTest] = useState('#ffffff')
  const send = useMemo(() => throttle((c: Calibration) => api.calibrate(id, c), 120), [id])
  useEffect(() => {
    api.tryLook({ id: '', name: 'Test', colors: [test], effect: 'solid', speed: 0.5, brightness: 1 }, 300)
  }, [test])
  if (!fixture) return null
  const p = profile(fixture.profile)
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
  if (p?.channels.some((c) => c.role === 'white')) channels.push(['white', 'White', '#ffffff'])

  return (
    <Sheet title={`Match colours: ${fixture.name}`} onClose={onClose}>
      <p className="lead">
        All lights are showing the test colour. If this light looks different, turn down whichever colour is too strong
        until it matches.
      </p>
      <div className="chips">
        {TEST_COLORS.map(([name, hex]) => (
          <button key={hex} className={test === hex ? 'on' : ''} onClick={() => setTest(hex)}>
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
            <span>{EFFECTS.find((e) => e.id === look.effect)?.name}</span>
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
          setEditing({ id: '', name: 'New look', colors: ['#ff9a3c'], effect: 'solid', speed: 0.5, brightness: 1 })
        }
      >
        + New look
      </button>
      {editing && <LookEditor look={editing} onClose={() => setEditing(null)} />}
    </section>
  )
}

function LookEditor({ look: start, onClose }: { look: Look; onClose: () => void }) {
  const { save } = useLights()
  const [look, setLook] = useState<Look>(start)
  const [which, setWhich] = useState(0)
  const preview = useMemo(() => throttle((l: Look) => api.tryLook(l, 250), 100), [])
  const update = (l: Look) => {
    setLook(l)
    preview(l)
  }
  useEffect(() => preview(start), [start, preview])
  const isNew = !start.id
  const moving = !['solid', 'split'].includes(look.effect)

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
      <h3>Colours</h3>
      <div className="colors">
        {look.colors.map((c, i) => (
          <button
            key={i}
            className={`color ${i === which ? 'on' : ''}`}
            style={{ background: c }}
            onClick={() => setWhich(i)}
          />
        ))}
        {look.colors.length < 6 && (
          <button
            className="color add"
            onClick={() => {
              update({ ...look, colors: [...look.colors, look.colors[which]] })
              setWhich(look.colors.length)
            }}
          >
            +
          </button>
        )}
        {look.colors.length > 1 && (
          <button
            className="ghost"
            onClick={() => {
              update({ ...look, colors: look.colors.filter((_, i) => i !== which) })
              setWhich(0)
            }}
          >
            Remove this colour
          </button>
        )}
      </div>
      <ColorPicker
        value={look.colors[which] ?? '#ffffff'}
        onChange={(hex) => update({ ...look, colors: look.colors.map((c, i) => (i === which ? hex : c)) })}
      />
      <h3>Effect</h3>
      <div className="effects">
        {EFFECTS.map((e) => (
          <button
            key={e.id}
            className={look.effect === e.id ? 'on' : ''}
            onClick={() => update({ ...look, effect: e.id })}
          >
            <b>{e.name}</b>
            <span>{e.says}</span>
          </button>
        ))}
      </div>
      {moving && (
        <Slider
          label="Speed"
          value={look.speed}
          onChange={(speed) => update({ ...look, speed })}
          format={(v) => (v < 0.33 ? 'Slow' : v < 0.66 ? 'Medium' : 'Fast')}
        />
      )}
      <Slider label="Brightness" value={look.brightness} onChange={(brightness) => update({ ...look, brightness })} />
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

/* ------------------------------------------------------------- light box */

function BoxTab() {
  const { state, frame, save } = useLights()
  const [ports, setPorts] = useState<{ port: string; name: string }[]>([])
  const [fade, setFade] = useState<number | null>(null)
  useEffect(() => {
    api.ports().then(setPorts).catch(() => setPorts([]))
  }, [])
  if (!state) return null
  const output = frame?.output ?? state.output
  const chosen = state.show.settings.dmx_port
  const fadeSecs = fade ?? state.show.settings.fade_ms / 1000

  return (
    <section className="page">
      <h3>DMX interface</h3>
      <p className={output.connected ? 'ok' : 'warn'}>
        {output.connected ? `Connected: ${output.name} (${output.port})` : output.problem ?? 'Not connected'}
      </p>
      <button className={`choice ${!chosen ? 'on' : ''}`} onClick={() => save((s) => (s.settings.dmx_port = null))}>
        <b>Find it automatically</b>
        <span>Recommended. Works with Enttec DMX USB Pro and DMXking ultraDMX.</span>
      </button>
      {ports.map((p) => (
        <button
          key={p.port}
          className={`choice ${chosen === p.port ? 'on' : ''}`}
          onClick={() => save((s) => (s.settings.dmx_port = p.port))}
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
        onDone={(v) =>
          save((s) => (s.settings.fade_ms = Math.round(v * 50) * 100)).then(() => setFade(null))
        }
      />

      <h3>On your phone or iPad</h3>
      <p className="hint">
        Open <b>{location.host}</b> in Safari, tap the Share button, then <b>Add to Home Screen</b>. It then opens like
        an app.
      </p>
      <p className="hint">Every change to the setup is saved with its history on the light box, so nothing is lost.</p>
    </section>
  )
}
