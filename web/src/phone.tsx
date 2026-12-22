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

  if (!canPoint()) return null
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
            To steer lights by pointing the phone, the phone has to trust this light box once. About a minute per phone:
          </p>
          <ol className="howto">
            <li>
              <a className="button primary" href="/api/cert/biglight.crt">
                Get the box's certificate
              </a>{' '}
              - tap <b>Allow</b>.
            </li>
            <li>
              Open <b>Settings</b>, tap <b>Profile Downloaded</b> near the top, then <b>Install</b> (and Install again).
            </li>
            <li>
              In <b>Settings → General → About → Certificate Trust Settings</b>, switch on <b>biglight light box</b>.
            </li>
            <li>
              Open{' '}
              <a href={url!}>
                <b>{url}</b>
              </a>{' '}
              from now on (add that to your home screen instead of this one).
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
