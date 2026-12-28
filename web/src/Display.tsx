import { ReactNode, useEffect, useRef, useState } from 'react'
import { api, Cap, Driver, EFFECTS, Fixture, Frame, Layer, LightFrame, Look, MOTIONS, Plan as LookPlan } from './api'
import { Stage, View } from './Stage'
import { useLights } from './store'
import { useKick } from './Tempo'
import { Mind } from './Mind'
import './display.css'

/**
 * What the lights are doing right now, to look at and never to touch: for a
 * monitor on the box, or for working out why something isn't doing what it
 * should. Nothing here changes the show.
 */
export function Display() {
  const { state, frame, online } = useLights()
  const now = useClock()
  const seen = useRef(0)
  const lastFrame = useRef<Frame | null>(null)
  if (frame !== lastFrame.current) {
    lastFrame.current = frame
    seen.current = Date.now()
  }
  const log = useLog(frame, state?.show.fixtures ?? [])
  const look = frame?.mix ?? state?.show.looks.find((l) => l.id === frame?.look_id) ?? null
  const plan = useLookPlan(look, state?.show.rev)
  if (!state || !frame) return <div className="loading">Waiting for the light box…</div>

  const { room, fixtures } = state.show
  const output = frame.output
  const stale = !online || now - seen.current > 3000
  const levels = (frame.groups ?? []).filter((g) => g.key.startsWith('kind:') || g.level < 0.995)
  const dmx = bytes(frame.dmx)
  const names = (ids: string[] = []) => ids.map((id) => fixtures.find((f) => f.id === id)?.name ?? id).join(', ')
  const overrides = [
    frame.flash && 'A look is being flashed',
    frame.raw && 'Setup is sending its own channel values',
    frame.solo?.length && `Only: ${names(frame.solo)}`,
    frame.out?.length && `Left out: ${names(frame.out)}`,
    frame.hold?.length && `Keeping its colour: ${names(frame.hold)}`,
    frame.manual?.length && `Steered by hand: ${names(frame.manual)}`,
    frame.identify?.length && `Flashing to be found: ${names(frame.identify)}`,
  ].filter((x): x is string => !!x)
  const view = (v: View, name: string) => (
    <figure className={`ds-view ds-${v}`}>
      <figcaption>{name}</figcaption>
      <Stage view={v} room={room} fixtures={fixtures} lights={frame.lights} maxHeight="100%" />
    </figure>
  )

  return (
    <div className={`ds ${fixtures.length > 9 ? 'many' : ''}`}>
      <header className="ds-head">
        <h1>{frame.look_name || 'Off'}</h1>
        {frame.blackout && <b className="ds-badge bad">Blackout</b>}
        <Tempo frame={frame} />
        <span className="ds-fact">
          <small>All</small>
          {percent(frame.master)}
        </span>
        <span className={`ds-fact ${output.connected ? 'ok' : 'bad'}`}>
          <small>DMX</small>
          {output.connected ? (output.name ?? 'Connected') : (output.problem ?? 'Not connected')}
        </span>
        <time>{new Date(now).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })}</time>
      </header>
      {stale && (
        <p className="ds-stale" role="alert">
          Lost the light box {ago(now - seen.current)} ago. This is the last thing it said.
        </p>
      )}

      <section className="ds-stage">
        {view('3d', '3D')}
        {view('plan', 'Plan')}
        {view('front', 'Front')}
      </section>

      <div className="ds-side">
        <Card title="What Auto is thinking" className="ds-mind">
          <Mind
            frame={frame}
            log={log.map((e) => ({
              id: e.id,
              when: new Date(e.at).toLocaleTimeString([], { hour12: false }),
              what: e.text,
            }))}
          />
        </Card>

        <Card title="Playing">
          {!look?.layers.length && <p className="ds-dim">Nothing</p>}
          {look?.layers.map((l, i) => (
            <LayerRow key={i} layer={l} plan={plan?.layers[i]} zones={room.zones} />
          ))}
          {overrides.map((o) => (
            <p key={o} className="ds-override">
              {o}
            </p>
          ))}
        </Card>

        <Card title="Brightness">
          <div className="ds-levels">
            {levels.map((g) => (
              <div key={g.key}>
                <span>{g.name}</span>
                <i>
                  <b style={{ width: percent(g.level) }} />
                </i>
                <span>{percent(g.level)}</span>
              </div>
            ))}
          </div>
        </Card>

        <Card title="Lights" className="ds-lights">
          {fixtures.map((f, i) => (
            <Light
              key={f.id}
              f={f}
              live={frame.lights[i]}
              driver={state.drivers.find((d) => d.id === f.driver)}
              dmx={dmx}
              why={whyDark(
                f,
                frame.lights[i],
                frame,
                plan,
                state.drivers.find((d) => d.id === f.driver),
              )}
            />
          ))}
        </Card>
      </div>

      <footer className="ds-foot">
        <span>{state.show.venue}</span>
        <span>{frame.fps ?? '–'} updates a second</span>
        <span>
          {frame.screens ?? '–'} {frame.screens === 1 ? 'screen' : 'screens'} connected
        </span>
        <span>Running for {ago((frame.up ?? 0) * 1000)}</span>
        <span>Setup revision {frame.rev}</span>
        <a href="/">Open the controls</a>
      </footer>
    </div>
  )
}

/* -------------------------------------------------------------- pieces */

const Card = ({ title, className = '', children }: { title: string; className?: string; children: ReactNode }) => (
  <section className={`ds-card ${className}`}>
    <h2>{title}</h2>
    {children}
  </section>
)

function Tempo({ frame }: { frame: Frame }) {
  const beat = useKick(frame.ear?.kicks)
  const { ear, follow, tempo } = frame
  return (
    <span className={`ds-fact ${follow && ear?.problem ? 'bad' : ''}`}>
      <small>
        {follow ? 'Following the kick' : 'Tempo'}
        {follow && <i className={`ds-kick ${beat ? 'on' : ''}`} />}
      </small>
      {follow && ear?.problem ? ear.problem : tempo ? `${tempo.toFixed(1)} bpm` : follow ? 'Listening…' : 'Off'}
      {follow && frame.hits ? ', every kick' : frame.times && frame.times !== 1 ? ` ×${frame.times}` : ''}
    </span>
  )
}

const WHY = { colour: "can't make that colour", reach: "can't reach", covered: '' }

function LayerRow({
  layer,
  plan,
  zones,
}: {
  layer: Layer
  plan?: LookPlan['layers'][number]
  zones: { id: string; name: string }[]
}) {
  const r = layer.area.rect
  const where =
    r && layer.lights === 'movers'
      ? `pointed at ${metres([(r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2, ...(layer.z != null ? [layer.z] : [])])}`
      : r
        ? 'in a drawn box'
        : layer.area.zones.map((id) => zones.find((z) => z.id === id)?.name ?? id).join(', ')
  const facts = [
    EFFECTS.find((e) => e.id === layer.effect)?.name ?? layer.effect,
    layer.effect !== 'solid' && `speed ${percent(layer.speed)}`,
    layer.brightness < 0.995 && percent(layer.brightness),
    layer.motion !== 'still' && MOTIONS.find((m) => m.id === layer.motion)?.name,
    layer.gobo,
    where,
  ].filter(Boolean)
  // A light with several heads is named once, unless only some are used.
  const used = [
    ...new Set(
      plan?.used.map((p) => {
        const whole = !plan.skipped.some((q) => parent(q.id) === parent(p.id))
        return whole && p.id.includes('#') ? p.name.replace(/ \d+$/, '') : p.name
      }),
    ),
  ]
  const out = plan?.skipped.filter((p) => p.why && WHY[p.why]) ?? []
  return (
    <div className="ds-layer">
      <span className="ds-chips">
        {layer.colors.map((c, i) => (
          <i key={i} style={{ background: c }} title={c} />
        ))}
      </span>
      <div>
        <b>{plan ? used.join(', ') || 'No lights' : '…'}</b>
        <span>{facts.join(' · ')}</span>
        {out.map((p) => (
          <span key={p.id} className="ds-warn">
            {p.name} {WHY[p.why!]}
          </span>
        ))}
      </div>
    </div>
  )
}

/** What each channel does, short enough to sit under its value. */
const SHORT: Record<Cap, string> = {
  dimmer: 'dim',
  red: 'R',
  green: 'G',
  blue: 'B',
  white: 'W',
  amber: 'A',
  uv: 'UV',
  pan: 'pan',
  pan_fine: 'p.f',
  tilt: 'tilt',
  tilt_fine: 't.f',
  speed: 'spd',
  shutter: 'shut',
  color_wheel: 'col',
  gobo: 'gobo',
  zoom: 'zoom',
  fixed: 'fix',
}

function Light({
  f,
  live,
  driver,
  dmx,
  why,
}: {
  f: Fixture
  live?: LightFrame
  driver?: Driver
  dmx: number[]
  why: string | null
}) {
  const channels = driver?.channels ?? []
  const color = live?.c ?? '#000000'
  return (
    <div className="ds-light">
      <div className="ds-light-head">
        <i style={{ background: color }} />
        <b>{f.name}</b>
        <span>{why ?? `${percent(strength(color))} · ${color}`}</span>
        <small className="ds-dim">
          DMX {f.address}–{f.address + Math.max(1, channels.length) - 1} · {driver?.short ?? driver?.name ?? f.driver}
        </small>
      </div>
      {live?.aim && (
        <p>
          pan {live.aim[0].toFixed(1)}° · tilt {live.aim[1].toFixed(1)}°{live.at && ` · aimed at ${metres(live.at)}`}
        </p>
      )}
      {f.aim && !f.aim.pose && <p className="ds-warn">Not calibrated</p>}
      <div className="ds-dmx">
        {channels.map((c, i) => {
          const v = dmx[f.address - 1 + i] ?? 0
          return (
            <span key={i} className={v ? 'on' : ''} title={`Channel ${f.address + i}`}>
              {v}
              <small>
                {SHORT[c.cap] ?? c.cap}
                {c.head ?? ''}
              </small>
            </span>
          )
        })}
      </div>
    </div>
  )
}

/* --------------------------------------------------------------- facts */

const percent = (v: number) => `${Math.round(v * 100)}%`
const metres = (p: number[]) => p.map((v) => v.toFixed(2)).join(', ') + ' m'
const strength = (hex: string) => Math.max(...[1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16))) / 255
const bytes = (hex = '') => Array.from({ length: hex.length / 2 }, (_, i) => parseInt(hex.slice(i * 2, i * 2 + 2), 16))
const parent = (id: string) => id.split('#')[0]

function ago(ms: number) {
  const s = Math.max(0, Math.round(ms / 1000))
  if (s < 60) return `${s} s`
  if (s < 3600) return `${Math.floor(s / 60)} min`
  if (s < 86400) return `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`
  return `${Math.floor(s / 86400)} d ${Math.floor((s % 86400) / 3600)} h`
}

/** Why a light is dark, the strongest reason first; null if it's lit. */
function whyDark(f: Fixture, live: LightFrame | undefined, frame: Frame, plan: LookPlan | null, driver?: Driver) {
  if (live && strength(live.c) > 0) return null
  if (frame.identify?.includes(f.id)) return 'Flashing to be found'
  if (frame.manual?.includes(f.id)) return 'Dark, steered by hand'
  if (frame.out?.includes(f.id)) return 'Left out'
  if (frame.solo?.length && !frame.solo.includes(f.id)) return 'Another light is on its own'
  if (frame.blackout) return 'Blackout'
  if (frame.master <= 0) return 'All is at 0%'
  const kind = driver?.caps.moves ? 'Movers' : (driver?.short ?? driver?.name)
  if (frame.groups?.find((g) => g.key === `kind:${kind}`)?.level === 0) return `${kind} is at 0%`
  if (!plan) return 'Dark'
  if (plan.layers.some((l) => l.used.some((p) => parent(p.id) === f.id))) return 'Dark for now in this look'
  const skipped = plan.layers.flatMap((l) => l.skipped).find((p) => parent(p.id) === f.id && p.why && WHY[p.why])
  return skipped ? `Dark: ${WHY[skipped.why!]}` : 'Not in this look'
}

function useClock() {
  const [now, setNow] = useState(Date.now)
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(t)
  }, [])
  return now
}

/** Which lights each part of the look uses, asked once it stops changing. */
function useLookPlan(look: Look | null, rev?: number) {
  const [plan, setPlan] = useState<LookPlan | null>(null)
  const key = look ? JSON.stringify(look.layers) : ''
  useEffect(() => {
    if (!look) return setPlan(null)
    let gone = false
    const t = setTimeout(
      () =>
        api.plan(look).then(
          (p) => !gone && setPlan(p),
          () => null,
        ),
      250,
    )
    return () => {
      gone = true
      clearTimeout(t)
    }
  }, [key, rev]) // eslint-disable-line react-hooks/exhaustive-deps
  return plan
}

interface Entry {
  id: number
  at: number
  /** The same thing changing again (a slider) replaces its last line. */
  what: string
  text: string
}

/** What changed, worked out by comparing one update with the next. */
function useLog(frame: Frame | null, fixtures: Fixture[]) {
  const [log, setLog] = useState<Entry[]>([])
  const before = useRef<Frame | null>(null)
  const count = useRef(0)
  useEffect(() => {
    const a = before.current
    before.current = frame
    if (!a || !frame) return
    const news: [string, string][] = []
    const mix = (f: Frame) => (f.mix ? JSON.stringify(f.mix.layers) : '')
    if (a.look_id !== frame.look_id || a.look_name !== frame.look_name) news.push(['look', `Look: ${frame.look_name}`])
    else if (mix(a) !== mix(frame)) news.push(['mix', 'The mix was changed by hand'])
    if (a.blackout !== frame.blackout) news.push(['blackout', frame.blackout ? 'Blackout' : 'Lights back on'])
    if (a.master !== frame.master) news.push(['all', `All: ${percent(frame.master)}`])
    for (const g of frame.groups ?? []) {
      const was = a.groups?.find((x) => x.key === g.key)
      if (was && was.level !== g.level) news.push([g.key, `${g.name}: ${percent(g.level)}`])
    }
    if (!!a.follow !== !!frame.follow)
      news.push(['follow', frame.follow ? 'Following the kick' : 'Stopped following the kick'])
    const bpm = (f: Frame) => (f.tempo ? Math.round(f.tempo) : null)
    if (bpm(a) !== bpm(frame)) news.push(['tempo', bpm(frame) ? `Tempo: ${bpm(frame)} bpm` : 'No tempo'])
    if (a.output.connected !== frame.output.connected)
      news.push([
        'dmx',
        frame.output.connected ? 'DMX connected' : `DMX lost: ${frame.output.problem ?? 'no reason given'}`,
      ])
    if (a.rev !== frame.rev) news.push(['setup', 'Setup was changed'])
    if (a.screens !== frame.screens)
      news.push(['screens', `${frame.screens} ${frame.screens === 1 ? 'screen' : 'screens'} connected`])
    const lists = [
      ['solo', 'Only'],
      ['out', 'Left out'],
      ['hold', 'Keeping its colour'],
      ['manual', 'Steered by hand'],
      ['identify', 'Flashing to be found'],
    ] as const
    for (const [k, name] of lists) {
      const [x, y] = [a[k] ?? [], frame[k] ?? []]
      if ([...x].sort().join() === [...y].sort().join()) continue
      const who = y.map((id) => fixtures.find((f) => f.id === id)?.name ?? id).join(', ')
      news.push([k, `${name}: ${who || 'nobody now'}`])
    }
    if (!news.length) return
    const at = Date.now()
    setLog((old) => {
      let next = old
      for (const [what, text] of news) {
        const same = next.find((e) => e.what === what && at - e.at < 2000)
        next = [{ id: same?.id ?? ++count.current, at, what, text }, ...next.filter((e) => e !== same)]
      }
      return next.slice(0, 40)
    })
  }, [frame]) // eslint-disable-line react-hooks/exhaustive-deps
  return log
}
