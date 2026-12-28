import { useEffect, useMemo, useRef, useState } from 'react'
import { api, throttle } from './api'
import { useLights } from './store'
import { Sheet } from './ui'

/**
 * The tempo: tap along, slide on it to nudge, × for each effect's own speed;
 * or the microphone, to keep time with the kick drum the box can hear.
 */
export function TempoControl() {
  const { frame, say } = useLights()
  const [open, setOpen] = useState(false)
  const taps = useRef<number[]>([])
  const slide = useRef<{ x: number; y: number; from: number; moved: boolean } | null>(null)
  const [local, setLocal] = useState<number | null>(null)
  const send = useMemo(() => throttle((bpm: number) => api.tempo(bpm), 80), [])
  const now = local ?? frame?.tempo ?? null
  const following = !!frame?.follow
  const beat = useKick(frame?.ear?.kicks)

  return (
    <div className="cs-tempo" role="group" aria-label="Tempo">
      <button
        className={`cs-bpm ${now ? 'on' : ''}`}
        aria-label={now ? `${Math.round(now)} beats a minute. Tap the beat, or slide to change it` : 'Tap the tempo'}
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
          taps.current = [...taps.current.filter((x) => at - x < 2500), at].slice(-6)
          const n = taps.current.length
          if (n >= 2) api.tempo(Math.round((60000 * (n - 1)) / (at - taps.current[0])))
        }}
      >
        {now ? `${Math.round(now)} bpm` : 'Tap tempo'}
      </button>
      {(now || following) && (
        <button
          className="cs-bare cs-x"
          aria-label="Tempo off"
          onClick={() => {
            taps.current = []
            setLocal(null)
            api.tempo(null)
          }}
        >
          ×
        </button>
      )}
      <button
        className={`cs-bare cs-mic ${following ? 'on' : ''} ${following && beat ? 'beat' : ''}`}
        aria-label={following ? 'Following the kick drum' : 'Follow the kick drum'}
        onClick={() => setOpen(true)}
      >
        <svg
          width="20"
          height="20"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          aria-hidden="true"
        >
          <rect x="9" y="3" width="6" height="11" rx="3" />
          <path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
        </svg>
      </button>
      {open && (
        <Sheet title="Tempo" onClose={() => setOpen(false)}>
          <Listening say={say} />
        </Sheet>
      )}
    </div>
  )
}

/** True for a moment after each kick. */
export function useKick(count: number | undefined) {
  const [on, setOn] = useState(false)
  const first = useRef(true)
  useEffect(() => {
    if (first.current) {
      first.current = false
      return
    }
    setOn(true)
    const t = setTimeout(() => setOn(false), 110)
    return () => clearTimeout(t)
  }, [count])
  return on
}

function Listening({ say }: { say: (m: string) => void }) {
  const { frame } = useLights()
  const ear = frame?.ear
  const following = !!frame?.follow
  const beat = useKick(ear?.kicks)
  const times = frame?.times ?? 1
  // Decibels, so a quiet input still shows: -60 to 0.
  const loud = ear?.level ? Math.max(0, Math.min(1, 1 + (20 * Math.log10(ear.level)) / 60)) : 0
  const heard = !ear?.on
    ? (ear?.problem ?? "The light box isn't listening")
    : ear.quiet == null || ear.quiet > 4
      ? ear.bpm && following
        ? `No kick just now: keeping ${Math.round(ear.bpm)} bpm`
        : 'Listening, but no kick drum yet'
      : ear.bpm
        ? `Hearing ${Math.round(ear.bpm)} bpm`
        : 'Hearing a kick: working out the tempo'
  const follow = (t?: number) => api.follow(t).catch((e) => say(e.message))
  return (
    <div className="cs-listen">
      <div className="cs-seg" role="group" aria-label="Where the tempo comes from">
        <button
          className={following ? '' : 'on'}
          aria-pressed={!following}
          onClick={() => api.tempo(frame?.tempo ?? null)}
        >
          Tapped
        </button>
        <button
          className={following ? 'on' : ''}
          aria-pressed={following}
          disabled={!ear?.on && !following}
          onClick={() => follow()}
        >
          Follow the kick
        </button>
      </div>
      <div className="cs-heard">
        <span className={`cs-kick ${beat ? 'on' : ''}`} aria-hidden="true" />
        <span role="status">{heard}</span>
      </div>
      <div className="cs-meter" aria-hidden="true">
        <span style={{ width: `${loud * 100}%` }} />
      </div>
      {following && ear?.bpm && (
        <div className="cs-seg" role="group" aria-label="How fast the lights go against the beat">
          {[0.5, 1, 2].map((t) => (
            <button key={t} className={times === t ? 'on' : ''} aria-pressed={times === t} onClick={() => follow(t)}>
              {t === 0.5 ? 'Half speed' : t === 1 ? 'On the beat' : 'Double'}
            </button>
          ))}
        </div>
      )}
      <p className="hint">
        {following
          ? 'Tapping or sliding the tempo takes over from the music.'
          : 'Plug the music into the light box. Tapping the tempo first helps it start at the right speed.'}
      </p>
    </div>
  )
}
