import { useMemo, useState } from 'react'
import { api, EFFECTS, Look, lookBackground, newId, throttle } from './api'
import { useLights } from './store'
import { ColorPicker, Sheet, Slider } from './ui'

/** The screen people actually use: tap a look, move the brightness. */
export function Run({ openSetup }: { openSetup: () => void }) {
  const { state, frame, say } = useLights()
  const [master, setMaster] = useState<number | null>(null)
  const [picking, setPicking] = useState(false)
  const sendMaster = useMemo(() => throttle((v: number) => api.master(v), 60), [])
  if (!state) return null

  const looks = state.show.looks
  const lights = frame?.lights ?? []
  const shownMaster = master ?? frame?.master ?? 1
  const blackout = frame?.blackout ?? false
  const go = (look: Look) => api.go(look.id).catch((e) => say(e.message))

  return (
    <div className="run">
      <header className="top">
        <Status />
        <button className="ghost icon" onClick={openSetup} aria-label="Set up">
          ⚙︎ Setup
        </button>
      </header>

      {state.show.fixtures.length === 0 ? (
        <button className="empty" onClick={openSetup}>
          <b>No lights set up yet</b>
          <span>Tap here to add your lights - it takes a minute.</span>
        </button>
      ) : (
        <div className="strip" aria-label="What the lights are doing">
          {lights.map((c, i) => (
            <div key={i} className="dot" style={{ background: c, boxShadow: `0 0 14px ${c}` }} />
          ))}
        </div>
      )}

      <div className="looks">
        {looks.map((look) => {
          const on = frame?.look_id === look.id && !blackout
          return (
            <button
              key={look.id}
              className={`look ${on ? 'on' : ''}`}
              style={{ background: lookBackground(look) }}
              onClick={() => go(look)}
            >
              <span className="look-name">{look.name}</span>
              {look.effect !== 'solid' && (
                <span className="look-effect">{EFFECTS.find((e) => e.id === look.effect)?.name}</span>
              )}
            </button>
          )
        })}
        <button className="look pick" onClick={() => setPicking(true)}>
          <span className="look-name">Pick a colour</span>
        </button>
      </div>

      <footer className="controls">
        <Slider
          tall
          label="Brightness"
          value={shownMaster}
          onChange={(v) => {
            setMaster(v)
            sendMaster(v)
          }}
          onDone={() => setTimeout(() => setMaster(null), 300)}
          color="linear-gradient(90deg,#3a3a48,#fff3d6)"
        />
        <button className={`blackout ${blackout ? 'on' : ''}`} onClick={() => api.blackout(!blackout)}>
          {blackout ? 'Lights on' : 'Blackout'}
        </button>
      </footer>

      {picking && <QuickColor onClose={() => setPicking(false)} />}
    </div>
  )
}

function Status() {
  const { frame, online, state } = useLights()
  const output = frame?.output ?? state?.output
  if (!online) return <span className="status bad">● Not connected to the light box</span>
  if (!output?.connected) return <span className="status warn">● {output?.problem ?? 'No DMX interface'}</span>
  return <span className="status ok">● Lights connected</span>
}

/** Drag a colour and every light follows; keep it as a look if you like it. */
function QuickColor({ onClose }: { onClose: () => void }) {
  const { save, say } = useLights()
  const [color, setColor] = useState('#ffb46b')
  const send = useMemo(
    () =>
      throttle(
        (hex: string) =>
          api.tryLook({ id: '', name: 'Colour', colors: [hex], effect: 'solid', speed: 0.5, brightness: 1 }, 150),
        60,
      ),
    [],
  )
  const keep = async () => {
    const name = prompt('Name this look', 'My colour')
    if (!name) return
    const ok = await save((show) => {
      show.looks.push({ id: newId(), name, colors: [color], effect: 'solid', speed: 0.5, brightness: 1 })
    })
    if (ok) say(`Saved "${name}"`)
  }
  return (
    <Sheet title="Pick a colour" onClose={onClose}>
      <ColorPicker
        value={color}
        onChange={(hex) => {
          setColor(hex)
          send(hex)
        }}
      />
      <button className="wide" onClick={keep}>
        Save as a look
      </button>
    </Sheet>
  )
}
