import { Ear, Frame, SongPart } from './api'

/** What Auto makes of the music: its mood, in a word or two. */
export const MOODS = {
  silent: 'Waiting',
  breakdown: 'Breakdown',
  build: 'Winding up',
  lull: 'Quiet part',
  groove: 'Groove',
  big: 'Going big',
}

/** A reading either side of the usual, with the usual in the middle. */
function Reading({ name, at, says, ends }: { name: string; at: number; says: string; ends: [string, string] }) {
  const v = Math.max(-1, Math.min(1, at))
  return (
    <div className="mind-reading">
      <span>{name}</span>
      <i aria-hidden="true" title={`${ends[0]} to ${ends[1]}`}>
        <b style={{ left: `${v < 0 ? 50 + v * 50 : 50}%`, width: `${Math.abs(v) * 50}%` }} />
      </i>
      <span>{says}</span>
    </div>
  )
}

const loudness = (ear: Ear) => {
  const db = ear.feel?.loud ?? 0
  return Math.abs(db) < 1 ? 'As usual' : `${db > 0 ? '+' : '−'}${Math.abs(db).toFixed(0)} dB`
}

const sureness = (v: number) => (v > 0.4 ? 'Sure' : v > 0.15 ? 'Fairly sure' : 'Not sure')

/** What to call a part: only a guess is made at which is the chorus. */
const partName = ({ name, kind }: SongPart) =>
  kind ? `${kind === 'chorus' ? 'Chorus' : 'Verse'} (${name})` : `Part ${name}`

/** The song so far, a block for each part as long as it lasted, alike when they're the same part. */
function Song({ part }: { part?: SongPart | null }) {
  return (
    <div className="mind-song">
      <span>Section</span>
      {part ? (
        <>
          <span className="mind-parts" aria-hidden="true">
            {part.song.map(([name, bars], i) => (
              <i key={i} className={`p${(name.charCodeAt(0) - 65) % 6}`} style={{ flexGrow: bars }}>
                {name}
              </i>
            ))}
          </span>
          <span>
            {partName(part)}, bar {part.bars}
          </span>
        </>
      ) : (
        <span className="mind-wait">Needs about 24 bars to learn the song</span>
      )}
    </div>
  )
}

/** The beat in the bar, lit as it goes. */
const Beats = ({ beat, per = 4 }: { beat?: number | null; per?: number }) => (
  <span className="mind-beats" aria-hidden="true">
    {Array.from({ length: per }, (_, i) => i + 1).map((n) => (
      <i key={n} className={beat === n ? (n === 1 ? 'one' : 'on') : ''} />
    ))}
  </span>
)

/**
 * Everything Auto is going by, and what it means to do. `log` is what to list
 * while Auto is off and has nothing to say for itself.
 */
export function Mind({ frame, log }: { frame: Frame; log?: { when: string; what: string }[] }) {
  const { auto, ear } = frame
  if (!auto || !ear) return null
  const why = auto.on
    ? auto.why?.map(([ago, what]) => ({
        when: ago < 60 ? `${Math.round(ago)} s` : `${Math.round(ago / 60)} min`,
        what,
      }))
    : log
  const list = !!why?.length && (
    <ul className="mind-why">
      {why.slice(0, 4).map((w, i) => (
        <li key={i}>
          <span>{w.when}</span>
          <span>{w.what}</span>
        </li>
      ))}
    </ul>
  )
  if (!ear.on)
    return (
      <>
        <p className="mind-dim">No music coming in{ear.problem ? `: ${ear.problem}` : ''}</p>
        {list}
      </>
    )
  const major = ear.feel?.major ?? 0
  const phrase = auto.phrase ?? 8
  const busy = ear.feel?.busy ?? 1
  return (
    <div className="mind">
      <div className="mind-now">
        <b>{auto.on ? MOODS[auto.mood] : 'Auto is off'}</b>
        <span>{auto.on ? (auto.plan ?? 'Lights stay blue until the music starts') : 'This is what it hears'}</span>
      </div>
      <div className="mind-where">
        <Beats beat={auto.beat} per={auto.per} />
        <span>
          {auto.beat ? `Beat ${auto.beat} of ${auto.per ?? 4}` : 'Finding the 1'}
          {auto.bar ? `, bar ${auto.bar} of ${phrase * 4}` : ''}
          {ear.bpm ? <small>{ear.trained ? 'Beat from the model' : 'Beat from the kicks'}</small> : null}
        </span>
      </div>
      <div className="mind-bars" aria-hidden="true">
        {[0, 1, 2, 3].map((part) => (
          <span key={part} style={{ gridTemplateColumns: `repeat(${phrase}, minmax(0, 1fr))` }}>
            {Array.from({ length: phrase }, (_, n) => {
              const bar = part * phrase + n + 1
              return <i key={n} className={!auto.bar ? '' : bar === auto.bar ? 'on' : bar < auto.bar ? 'done' : ''} />
            })}
          </span>
        ))}
      </div>
      <div className="mind-readings">
        <Reading name="Loudness" at={(ear.feel?.loud ?? 0) / 10} says={loudness(ear)} ends={['quieter', 'louder']} />
        <Reading
          name="Busyness"
          at={busy - 1}
          says={Math.abs(busy - 1) < 0.12 ? 'As usual' : `${Math.round(busy * 100)}%`}
          ends={['sparse', 'busy']}
        />
        <Reading
          name="Key"
          at={major}
          says={ear.harmony?.key ?? (ear.harmony?.chords.length ? 'Unclear' : 'Listening')}
          ends={['minor', 'major']}
        />
        <Reading
          name="Build"
          at={ear.feel?.build ?? 0}
          says={(ear.feel?.build ?? 0) < 0.1 ? 'None' : `${Math.round((ear.feel?.build ?? 0) * 100)}%`}
          ends={['', 'winding up']}
        />
        <Reading name="Vocals" at={ear.voice ? 1 : 0} says={ear.voice ? 'Singing' : 'None'} ends={['', 'singing']} />
      </div>
      <Song part={ear.part} />
      <p className="mind-chords">
        <span>Chords</span>
        {ear.harmony?.chords.length ? ear.harmony.chords.map((c, i) => <b key={i}>{c}</b>) : 'Listening'}
      </p>
      <dl className="mind-sure">
        {(
          [
            ['The 1', auto.sure?.[0]],
            [`${phrase} bars`, auto.sure?.[1]],
            [`${phrase * 2} bars`, auto.sure?.[2]],
            [`${phrase * 4} bars`, auto.sure?.[3]],
          ] as const
        ).map(([name, v]) => (
          <div key={name} className={(v ?? 0) > 0.15 ? 'yes' : ''}>
            <dt>{name}</dt>
            <dd>{v == null ? 'Listening' : sureness(v)}</dd>
          </div>
        ))}
      </dl>
      {list}
    </div>
  )
}

/** The short version, along the bottom of the stage while Auto has the lights. */
export function MindStrip({ frame, onOpen }: { frame: Frame; onOpen: () => void }) {
  const { auto, ear } = frame
  if (!auto || !ear) return null
  return (
    <button className="mind-strip" aria-label="What Auto is thinking" onClick={onOpen}>
      <span className="mind-top">
        <Beats beat={auto.beat} per={auto.per} />
        <b>
          {auto.bar
            ? `Bar ${((auto.bar - 1) % (auto.phrase ?? 8)) + 1} of ${auto.phrase ?? 8}`
            : ear.on
              ? 'Finding the 1'
              : 'No music input'}
        </b>
        <span>{ear.on ? loudness(ear) : ''}</span>
      </span>
      <span className="mind-plan">{auto.plan ?? 'Waiting for music'}</span>
    </button>
  )
}
