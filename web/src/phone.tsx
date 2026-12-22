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

/**
 * Hold the button and point the phone: each small turn of it is passed on as
 * (degrees right, degrees up). Letting go stops, so you can re-hold and carry
 * on from a comfier angle, like lifting a mouse.
 */
export function PointButton({
  onMove,
  label = 'Hold and point the phone',
  onStart,
  onEnd,
}: {
  onMove: (right: number, up: number) => void
  label?: string
  onStart?: () => void
  onEnd?: () => void
}) {
  const [ok, setOk] = useState(allowed)
  const [held, setHeld] = useState(false)
  const [help, setHelp] = useState(false)
  const last = useRef<[number, number] | null>(null)
  const move = useRef(onMove)
  move.current = onMove

  useEffect(() => {
    if (!held) {
      last.current = null
      return
    }
    const on = (e: DeviceOrientationEvent) => {
      const p = pointing(e)
      if (!p) return
      const before = last.current
      last.current = p
      if (!before) return
      let right = p[0] - before[0]
      if (right > 180) right -= 360
      if (right < -180) right += 360
      const up = p[1] - before[1]
      // Pointing straight up or down, the heading spins: ignore the jump.
      if (Math.abs(right) > 25 || Math.abs(up) > 25) return
      move.current(right, up)
    }
    window.addEventListener('deviceorientation', on)
    return () => window.removeEventListener('deviceorientation', on)
  }, [held])

  if (!canPoint()) {
    // On a phone but not over https: offer the one-off setup instead of nothing.
    const touch = 'ontouchstart' in window || navigator.maxTouchPoints > 0
    if (!touch || window.isSecureContext) return null
    return (
      <>
        <button className="wide point-btn off" onClick={() => setHelp(true)}>
          📱 Point with the phone - set it up (once)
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
        className="wide point-btn"
        onClick={async () => {
          allowed = await askMotion()
          setOk(allowed)
          if (!allowed) alert('The phone said no to motion. Close the page fully and open it again to be asked again.')
        }}
      >
        📱 Point with the phone
      </button>
    )
  return (
    <button
      className={`wide point-btn ${held ? 'held' : ''}`}
      onPointerDown={(e) => {
        try {
          e.currentTarget.setPointerCapture(e.pointerId)
        } catch {
          /* not a real pointer */
        }
        setHeld(true)
        onStart?.()
      }}
      onPointerUp={() => {
        setHeld(false)
        onEnd?.()
      }}
      onPointerCancel={() => {
        setHeld(false)
        onEnd?.()
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {held ? 'Pointing… let go to stop' : `📱 ${label}`}
    </button>
  )
}

/** How to turn on https and install the box's certificate, for the Box tab. */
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
