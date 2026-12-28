import { useEffect, useRef, useState } from 'react'

/** The phone's motion sensors are only given to https pages, on a touch screen. */
export const canPoint = () =>
  typeof window !== 'undefined' &&
  window.isSecureContext &&
  typeof DeviceOrientationEvent !== 'undefined' &&
  ('ontouchstart' in window || navigator.maxTouchPoints > 0)

type WithPermission = { requestPermission?: () => Promise<'granted' | 'denied'> }

/** iOS asks once per visit, and only from a tap. */
async function askMotion(): Promise<boolean> {
  const D = DeviceOrientationEvent as unknown as WithPermission
  if (typeof D.requestPermission !== 'function') return true
  try {
    return (await D.requestPermission()) === 'granted'
  } catch {
    return false
  }
}

/** Which way the top edge of the phone points: [degrees right, degrees up]. */
function pointing(e: DeviceOrientationEvent): [number, number] | null {
  if (e.alpha == null || e.beta == null) return null
  const a = (e.alpha * Math.PI) / 180
  const b = (e.beta * Math.PI) / 180
  // The phone's long axis in the earth's frame (x east, y north, z up).
  const x = -Math.sin(a) * Math.cos(b)
  const y = Math.cos(a) * Math.cos(b)
  const z = Math.sin(b)
  return [(Math.atan2(x, y) * 180) / Math.PI, (Math.asin(Math.max(-1, Math.min(1, z))) * 180) / Math.PI]
}

let allowed = false

/** Where the light should land, as you point: a surface `gap` metres above (or below) the hand. */
export interface Surface {
  /** How far the surface is from the phone in your hand, in metres. */
  gap: number
  /** The surface is above the hand (a ceiling) rather than below it (a floor). */
  above: boolean
  /**
   * The surface on the other side of the hand, and its height on the plan:
   * the ceiling over a floor, or - rehearsing upside down - the real floor
   * under the stand-in one.
   */
  other?: { gap: number; z: number }
}

/**
 * Follows the phone like a laser pointer: where the line out of its top edge
 * meets the surface. You're taken to be facing the stage when you start, and
 * standing where the line through the starting spot comes from, so the spot
 * doesn't jump when you start; after that it's geometry. Tipping the phone
 * towards straight up (or down) brings the spot towards you, on a ceiling or a
 * floor alike, and past overhead it carries on behind you.
 */
export function caster(start: { x: number; y: number }, yaw0: number, pitch0: number, s: Surface) {
  return castFrom({ x: start.x, y: start.y + reach(pitch0, s) }, yaw0, s)
}

/** How far out (across the plan) the line meets the surface, at this pitch. */
function reach(pitch: number, s: Surface) {
  const D = Math.PI / 180
  // Pitch towards the surface: positive means pointing at it.
  const toward = s.above ? pitch : -pitch
  return Math.min(s.gap / Math.tan(Math.max(4, Math.min(90, toward)) * D), 30)
}

/**
 * From you, standing at `me` on the plan, having faced the stage at heading
 * `yaw0`: where the line out of the phone meets the surface, or the other
 * surface (with its height, `z`) when pointing the other way.
 */
function castFrom(me: { x: number; y: number }, yaw0: number, s: Surface) {
  const D = Math.PI / 180
  return (yaw: number, pitch: number): { x: number; y: number; z?: number } => {
    const a = (yaw - yaw0) * D
    const toward = s.above ? pitch : -pitch
    const other = s.other && toward < -3 ? s.other : null
    const h = other ? reach(pitch, { gap: other.gap, above: !s.above }) : reach(pitch, s)
    return { x: me.x + Math.sin(a) * h, y: me.y - Math.cos(a) * h, ...(other ? { z: other.z } : {}) }
  }
}

/**
 * Which way the room lies from the phone, once you've pointed it at the
 * middle of the stage edge: from then on the beams go wherever it points. Kept
 * while the page is open (the phone's heading is only steady within a visit).
 */
let fixed: { yaw0: number; me: { x: number; y: number } } | null = null

/** Learn the room again: whoever holds the phone has moved. */
export const forgetRoom = () => {
  fixed = null
}

/** Fix the room from pointing at `centre` with the phone at (yaw, pitch), standing straight back from it. */
export function fixRoom(centre: { x: number; y: number }, yaw: number, pitch: number, s: Surface) {
  fixed = { yaw0: yaw, me: { x: centre.x, y: centre.y + reach(pitch, s) } }
  return fixed
}

type Reading = { at: { x: number; y: number }; yaw: number; pitch: number }

/**
 * Fix the room from pointing at two known spots: how steeply you point at
 * each says how far away each is, and the turn between them says which side
 * you're on - so where you stand, and which way the room lies, both follow.
 */
export function fixRoomFrom(a: Reading, b: Reading, s: Surface) {
  const D = Math.PI / 180
  const ra = reach(a.pitch, s)
  const rb = reach(b.pitch, s)
  const dx = b.at.x - a.at.x
  const dy = b.at.y - a.at.y
  const d = Math.hypot(dx, dy)
  if (d < 0.05) return fixRoom(a.at, a.yaw, a.pitch, s)
  // Where the two circles (you are ra from a, rb from b) cross; if the
  // readings are a little off and they don't, the nearest point between.
  const along = Math.max(-ra, Math.min(ra, (ra * ra - rb * rb + d * d) / (2 * d)))
  const off = Math.sqrt(Math.max(0, ra * ra - along * along))
  const [ux, uy] = [dx / d, dy / d]
  const base = { x: a.at.x + ux * along, y: a.at.y + uy * along }
  const wrap = (v: number) => ((((v + 180) % 360) + 360) % 360) - 180
  const bearing = (me: { x: number; y: number }, t: { x: number; y: number }) =>
    Math.atan2(t.x - me.x, -(t.y - me.y)) / D
  const turned = wrap(b.yaw - a.yaw)
  // Of the two crossings (mirror images), the one where turning from a to b
  // goes the way the phone did.
  const me = [1, -1]
    .map((side) => ({ x: base.x - uy * off * side, y: base.y + ux * off * side }))
    .sort(
      (p, q) =>
        Math.abs(wrap(bearing(p, b.at) - bearing(p, a.at)) - turned) -
        Math.abs(wrap(bearing(q, b.at) - bearing(q, a.at)) - turned),
    )[0]
  fixed = { yaw0: wrap(a.yaw - bearing(me, a.at)), me }
  return fixed
}

/**
 * Hold the button and point the phone: each small turn of it is passed on as
 * (degrees right, degrees up). Letting go stops, so you can re-hold and carry
 * on from a comfier angle, like lifting a mouse.
 */
/** A phone sending out a beam, for where there's no room for words. */
const Short = () => (
  <>
    <svg
      width="22"
      height="22"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      aria-hidden="true"
    >
      <rect x="7" y="9" width="10" height="13" rx="2" />
      <path d="M12 6V2M7 6 5 3M17 6l2-3" strokeLinecap="round" />
    </svg>
    <span>Point</span>
  </>
)

export function PointButton({
  onMove,
  onPoint,
  surface,
  from,
  marks,
  label = 'Hold and point the phone',
  onStart,
  onEnd,
  recentre = true,
  small = false,
}: {
  /** Small turns, in degrees (right, up): for steering a head directly. */
  onMove?: (right: number, up: number) => void
  /** Or: where on the plan the phone points, on `surface`, starting at `from`. */
  onPoint?: (x: number, y: number, z?: number) => void
  surface?: Surface
  from?: () => { x: number; y: number }
  /**
   * Go where the phone points, not from where the beams are: the first two
   * holds point at these (the beams wait at each) to learn which way the
   * room lies and where you're standing.
   */
  marks?: { x: number; y: number }[]
  label?: string
  onStart?: () => void
  onEnd?: () => void
  /** Just a phone and a word, except while it's explaining how to set up. */
  small?: boolean
  /** Offer to learn the room again under the button (else see forgetRoom). */
  recentre?: boolean
}) {
  const [ok, setOk] = useState(allowed)
  const [held, setHeld] = useState(false)
  const [help, setHelp] = useState(false)
  const last = useRef<[number, number] | null>(null)
  const move = useRef(onMove)
  move.current = onMove
  const point = useRef(onPoint)
  point.current = onPoint
  const where = useRef({ surface, from, marks })
  where.current = { surface, from, marks }
  const [isFixed, setFixed] = useState(() => !!fixed)
  /** Every reading during a hold, sent to the box (with what the lights were told) on letting go. */
  const log = useRef<{ t0: number; rows: Record<string, unknown>[] }>({ t0: 0, rows: [] })
  /** Setting up: the first mark's reading, once it's taken. */
  const [first, setFirst] = useState<Reading | null>(null)
  const mark = marks?.[first ? 1 : 0]
  /** While learning the room: the latest way the phone pointed. */
  const seen = useRef<[number, number] | null>(null)

  useEffect(() => {
    if (!held) {
      last.current = null
      return
    }
    let cast: ((yaw: number, pitch: number) => { x: number; y: number }) | null = null
    const on = (e: DeviceOrientationEvent) => {
      const p = pointing(e)
      if (!p) return
      const { surface, from, marks } = where.current
      if (point.current && surface && marks) {
        const raw = {
          ms: Math.round(performance.now() - log.current.t0),
          alpha: e.alpha,
          beta: e.beta,
          gamma: e.gamma,
          heading: (e as unknown as { webkitCompassHeading?: number }).webkitCompassHeading ?? null,
          yaw: p[0],
          pitch: p[1],
        }
        if (!fixed) {
          seen.current = p
          log.current.rows.push({ ...raw, setup: true })
          return
        }
        const at = castFrom(fixed.me, fixed.yaw0, surface)(p[0], p[1])
        log.current.rows.push({ ...raw, x: at.x, y: at.y, z: at.z ?? null })
        point.current(at.x, at.y, at.z)
        return
      }
      if (point.current && surface && from) {
        if (!cast) cast = caster(from(), p[0], p[1], surface)
        const at = cast(p[0], p[1])
        point.current(at.x, at.y)
        return
      }
      const before = last.current
      last.current = p
      if (!before) return
      let right = p[0] - before[0]
      if (right > 180) right -= 360
      if (right < -180) right += 360
      const up = p[1] - before[1]
      // Pointing straight up or down, the heading spins: ignore the jump.
      if (Math.abs(right) > 25 || Math.abs(up) > 25) return
      move.current?.(right, up)
    }
    window.addEventListener('deviceorientation', on)
    return () => window.removeEventListener('deviceorientation', on)
  }, [held])

  const short = small && !(marks && !isFixed)

  if (!canPoint()) {
    // On a phone but not over https: offer the one-off setup instead of nothing.
    const touch = 'ontouchstart' in window || navigator.maxTouchPoints > 0
    if (!touch || window.isSecureContext) return null
    return (
      <>
        <button
          className={`wide point-btn off ${small ? 'small' : ''}`}
          aria-label="Point with the phone - set it up (once)"
          onClick={() => setHelp(true)}
        >
          {small ? <Short /> : '📱 Point with the phone - set it up (once)'}
        </button>
        {help && (
          <div className="point-setup" onClick={() => setHelp(false)}>
            <div onClick={(e) => e.stopPropagation()}>
              <PhonePointingSetup />
              <button className="wide" onClick={() => setHelp(false)}>
                Close
              </button>
            </div>
          </div>
        )}
      </>
    )
  }
  if (!ok)
    return (
      <button
        className={`wide point-btn ${small ? 'small' : ''}`}
        aria-label="Point with the phone"
        onClick={async () => {
          allowed = await askMotion()
          setOk(allowed)
          if (!allowed) alert('The phone said no to motion. Close the page fully and open it again to be asked again.')
        }}
      >
        {small ? <Short /> : '📱 Point with the phone'}
      </button>
    )
  return (
    <>
      <button
        className={`wide point-btn ${held ? 'held' : ''} ${short ? 'small' : ''}`}
        aria-label={short ? label : undefined}
        onPointerDown={(e) => {
          try {
            e.currentTarget.setPointerCapture(e.pointerId)
          } catch {
            /* not a real pointer */
          }
          setHeld(true)
          if (marks) {
            log.current = { t0: performance.now(), rows: [] }
            void fetch('/api/trace', {
              method: 'POST',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ action: 'start' }),
            }).catch(() => null)
          }
          onStart?.()
          // Learning the room: the beams wait at the mark, to point the phone at.
          if (mark && !fixed) onPoint?.(mark.x, mark.y)
        }}
        onPointerUp={() => {
          setHeld(false)
          if (marks)
            void fetch('/api/trace', {
              method: 'POST',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({
                action: 'stop',
                phone: log.current.rows,
                about: { fixed, first, mark, surface, marks, ua: navigator.userAgent },
              }),
            }).catch(() => null)
          const p = seen.current
          seen.current = null
          if (mark && surface && !fixed && p) {
            // Pointing almost straight up (or down), a phone can't tell which
            // way it faces: learning the room from that would send every beam astray.
            const steep = surface.above ? p[1] : -p[1]
            if (steep > 72)
              alert("You're almost underneath it. Step back so you point at it at more of an angle, then try again.")
            else if (steep < 3)
              alert(`That's pointing away from the ${surface.above ? 'ceiling' : 'floor'}. Try again.`)
            else if (!first) setFirst({ at: mark, yaw: p[0], pitch: p[1] })
            else {
              fixRoomFrom(first, { at: mark, yaw: p[0], pitch: p[1] }, surface)
              setFirst(null)
              setFixed(true)
            }
          }
          onEnd?.()
        }}
        onPointerCancel={() => {
          setHeld(false)
          onEnd?.()
        }}
        onContextMenu={(e) => e.preventDefault()}
      >
        {marks && !isFixed ? (
          held ? (
            `Point at the beams (${first ? 'left side' : 'middle of the stage edge'})… let go when on them`
          ) : (
            `📱 Setting up, ${first ? 2 : 1} of 2: hold, point at the beams, let go`
          )
        ) : short ? (
          <Short />
        ) : held ? (
          'Pointing… let go to stop'
        ) : (
          `📱 ${label}`
        )}
      </button>
      {recentre && marks && isFixed && !held && (
        <button
          className="ghost point-recentre"
          onClick={() => {
            fixed = null
            setFirst(null)
            setFixed(false)
          }}
        >
          Moved? Recentre the phone
        </button>
      )}
    </>
  )
}

/** How to turn on https and install the box's certificate, for Settings. */
export function PhonePointingSetup() {
  const [info, setInfo] = useState<{ port: number | null; names: string[] } | null>(null)
  useEffect(() => {
    fetch('/api/https')
      .then((r) => r.json())
      .then(setInfo, () => setInfo(null))
  }, [])
  const secure = window.isSecureContext && location.protocol === 'https:'
  const standalone =
    window.matchMedia('(display-mode: standalone)').matches ||
    (navigator as { standalone?: boolean }).standalone === true
  const port = info?.port
  const host = info?.names.find((n) => n.endsWith('.local')) ?? location.hostname
  const url = port ? `https://${host}${port === 443 ? '' : `:${port}`}` : null
  const ip = info?.names.find((n) => /^\d+\.\d+\.\d+\.\d+$/.test(n) && n !== '127.0.0.1')
  const ipUrl = port && ip ? `https://${ip}${port === 443 ? '' : `:${port}`}` : null

  return (
    <>
      <h3>Phone pointing</h3>
      {secure ? (
        <p className="ok">
          ✓ This page is secure, so you can steer lights by pointing the phone (in aiming, and in the follow spot).
        </p>
      ) : !port ? (
        <p className="warn">The box isn't running its secure (https) side. Restart it, or update it.</p>
      ) : (
        <>
          <p className="lead">
            Pointing the phone needs the secure version of this app, and that needs your phone to trust the light box -
            once, about a minute. On an iPhone or iPad:
          </p>
          {standalone && (
            <p className="warn">
              You've opened this from the home-screen icon. Open <b>{location.host}</b> in <b>Safari</b> first and do
              these steps there - downloads don't work from the icon.
            </p>
          )}
          <ol className="howto">
            <li>
              In Safari, tap{' '}
              <a className="button primary" href="/api/cert/biglight.crt">
                Get the box's certificate
              </a>
              . It asks to download a configuration profile: tap <b>Allow</b>, then <b>Close</b>.
            </li>
            <li>
              Open the <b>Settings</b> app. Near the top is <b>Profile Downloaded</b> - tap it, then <b>Install</b> (top
              right), type your phone's passcode, and <b>Install</b> twice more, then <b>Done</b>.
            </li>
            <li>
              Still in Settings: <b>General → About</b>, scroll right to the bottom, tap{' '}
              <b>Certificate Trust Settings</b>, and switch on <b>biglight light box</b> (tap <b>Continue</b>).
            </li>
            <li>
              Back in Safari, open{' '}
              <a href={url!}>
                <b>{url}</b>
              </a>{' '}
              - note the <b>https</b>. It should open with no warning. Add that one to your home screen (Share → Add to
              Home Screen) and use it from now on.
            </li>
            <li>
              Then, when steering a light (aim setup, fixing a spot, or the follow spot), tap{' '}
              <b>📱 Point with the phone</b>, allow motion when asked, and <b>hold</b> the button while you point the
              top of the phone where the beam should go. Let go to stop.
            </li>
          </ol>
          {ipUrl && (
            <p className="hint">
              If {host} doesn't open, use <a href={ipUrl}>{ipUrl}</a>. On Android, install the certificate from Settings
              → Security → Encryption → Install a certificate → CA certificate.
            </p>
          )}
        </>
      )}
    </>
  )
}

/** Where your hand is: about chest height, so the floor is ~1.2 m below it, or the ceiling (if rehearsing upside down) some way above. */
export function pointSurface(room: { ceiling?: number; upside_down?: boolean }): Surface {
  const hand = 1.2
  const ceiling = room.ceiling ?? 2.4
  return room.upside_down
    ? // The stand-in floor is the ceiling; the real floor is at the plan's ceiling height.
      { gap: Math.max(0.3, ceiling - hand), above: true, other: { gap: hand, z: ceiling } }
    : { gap: hand, above: false, other: { gap: Math.max(0.3, ceiling - hand), z: ceiling } }
}
