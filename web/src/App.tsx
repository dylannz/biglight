import { useEffect, useState } from 'react'
import { Display } from './Display'
import { Run } from './Run'
import { Setup } from './Setup'
import { LightsProvider, useLights } from './store'

export function App() {
  return (
    <LightsProvider>{location.pathname.replace(/\/$/, '') === '/display' ? <Display /> : <Screens />}</LightsProvider>
  )
}

function Screens() {
  const { state, online, toast } = useLights()
  const [setup, setSetup] = useState(() => location.hash === '#setup')
  useEffect(() => {
    history.replaceState(null, '', setup ? '#setup' : '#')
  }, [setup])

  if (!state) {
    return <div className="loading">{online ? 'Loading…' : 'Looking for the light box…'}</div>
  }
  return (
    <>
      {setup ? <Setup close={() => setSetup(false)} /> : <Run openSetup={() => setSetup(true)} />}
      {toast && <div className="toast">{toast}</div>}
    </>
  )
}
