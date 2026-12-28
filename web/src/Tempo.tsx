import { useEffect, useRef, useState } from 'react'
import { api } from './api'
import { useLights } from './store'
import { Sheet } from './ui'

/** Tap along: gives the tempo after the second tap. */
function useTaps() {
  const taps = useRef<number[]>([])
  return () => {
    const at = performance.now()
    taps.current = [...taps.current.filter((x) => at - x < 2500), at].slice(-6)
    const n = taps.current.length
    if (n >= 2) api.tapped(Math.round((60000 * (n - 1)) / (at - taps.current[0])))
  }
}

const MIC = (
  <svg
    width="18"
    height="18"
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
)

/**
 * The tempo: tap along, or press the number to type one or follow the kick
 * drum the box can hear. While it follows, nothing up here can stop it by
 * accident: that takes a choice in the sheet.
 */
export function TempoControl() {
  const { frame, say } = useLights()
  const [open, setOpen] = useState(false)
  const tap = useTaps()
  const now = frame?.tempo ?? null
  const following = !!frame?.follow
  const beat = useKick(frame?.ear?.kicks)

  return (
    <div className="cs-tempo" role="group" aria-label="Tempo">
      {!following && (
        <button className="cs-tap" aria-label="Tap the beat" onPointerDown={tap}>
          Tap
        </button>
      )}
      <button
        className={`cs-bpm ${now ? 'on' : ''} ${following ? 'follow' : ''} ${following && beat ? 'beat' : ''}`}
        aria-label={`${now ? `${Math.round(now)} beats a minute` : 'No tempo'}${following ? ', following the kick' : ''}. Change it`}
        onClick={() => setOpen(true)}
      >
        {following && MIC}
        {now ? `${Math.round(now)} bpm` : following ? 'Listening' : 'Tempo'}
      </button>
      {open && (
        <Sheet title="Tempo" onClose={() => setOpen(false)}>
          <TempoSheet say={say} />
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

/** A tempo to type, or nudge a beat at a time. */
function BpmBox({ now, set }: { now: number | null; set: (bpm: number) => void }) {
  const [typed, setTyped] = useState<string | null>(null)
  const nudge = (by: number) => {
    setTyped(null)
    set(Math.max(SLOWEST, Math.min(FASTEST, Math.round(now ?? 120) + by)))
  }
  const enter = () => {
    const bpm = parseFloat((typed ?? '').replace(',', '.'))
    setTyped(null)
    if (typed && bpm) set(Math.max(SLOWEST, Math.min(FASTEST, bpm)))
  }
  return (
    <div className="cs-bpmbox">
      <button aria-label="One slower" onClick={() => nudge(-1)}>
        −
      </button>
      <label>
        <input
          inputMode="decimal"
          enterKeyHint="done"
          aria-label="Beats a minute"
          placeholder="120"
          value={typed ?? (now ? String(Math.round(now * 10) / 10) : '')}
          onFocus={(e) => e.target.select()}
          onChange={(e) => setTyped(e.target.value.replace(/[^\d.,]/g, ''))}
          onBlur={enter}
          onKeyDown={(e) => {
            if (e.key !== 'Enter') return
            enter()
            e.currentTarget.blur()
          }}
        />
        {typed != null ? (
          <button className="set" onClick={enter}>
            Set
          </button>
        ) : (
          'bpm'
        )}
      </label>
      <button aria-label="One faster" onClick={() => nudge(1)}>
        +
      </button>
    </div>
  )
}

const SLOWEST = 20
const FASTEST = 300

/** How often effects flash or change, and how fast the movers go with them. */
const PACES: { name: string; times?: number; hits?: boolean }[] = [
  { name: 'Every kick', hits: true },
  { name: 'Twice a beat', times: 2 },
  { name: 'Every beat', times: 1 },
  { name: 'Every 2 beats', times: 0.5 },
  { name: 'Every bar', times: 0.25 },
]

function TempoSheet({ say }: { say: (m: string) => void }) {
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
  const now = frame?.tempo ?? null
  const tap = useTaps()
  const set = (bpm: number | null) => api.tempo(bpm).catch((e) => say(e.message))
  const follow = () => api.follow().catch((e) => say(e.message))
  const early = frame?.early ?? 0
  const beatBy = (how: Parameters<typeof api.beat>[1]) => {
    if (!frame) return
    api.beat(frame, how).catch((e) => say(e.message))
    if (how.early != null)
      say(how.early ? `${Math.abs(how.early)} ms ${how.early > 0 ? 'earlier' : 'later'}` : 'Back to normal')
  }
  return (
    <div className="cs-listen">
      <div className="cs-seg" role="group" aria-label="Where the tempo comes from">
        <button className={!following && !now ? 'on' : ''} aria-pressed={!following && !now} onClick={() => set(null)}>
          Off
        </button>
        <button
          className={!following && now ? 'on' : ''}
          aria-pressed={!following && !!now}
          onClick={() => set(Math.round(now ?? 120))}
        >
          Set by hand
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
      <BpmBox now={now} set={set} />
      <button className="cs-bigtap" onPointerDown={tap}>
        Tap the beat
      </button>
      <div className="cs-heard">
        <span className={`cs-kick ${beat ? 'on' : ''}`} aria-hidden="true" />
        <span role="status">{heard}</span>
      </div>
      <div className="cs-meter" aria-hidden="true">
        <span style={{ width: `${loud * 100}%` }} />
      </div>
      {frame && (following || now) && (
        <>
          <div className="cs-paces" role="group" aria-label="When the lights flash">
            {PACES.map((p) => {
              const on = p.hits ? !!(following && frame.hits) : !(following && frame.hits) && times === p.times
              return (
                <button
                  key={p.name}
                  className={on ? 'on' : ''}
                  aria-pressed={on}
                  disabled={p.hits && !following}
                  onClick={() => beatBy(p.hits ? { hits: true } : { times: p.times })}
                >
                  {p.name}
                </button>
              )
            })}
          </div>
          <div className="cs-shift">
            <button onClick={() => beatBy({ shift: true })}>
              <b>On the offbeat?</b>
              <span>Shift half a beat</span>
            </button>
            {following && (
              <>
                <button onClick={() => beatBy({ early: early + 10 })}>
                  <b>Too late</b>
                  <span>Flash earlier</span>
                </button>
                <button onClick={() => beatBy({ early: early - 10 })}>
                  <b>Too early</b>
                  <span>Flash later</span>
                </button>
              </>
            )}
          </div>
        </>
      )}
      <p className="hint">
        {following
          ? 'It keeps following when you close this. Typing or tapping a tempo takes over from the music.'
          : 'Plug the music into the light box. Tapping the tempo first helps it start at the right speed.'}
      </p>
    </div>
  )
}
