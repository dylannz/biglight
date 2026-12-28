import { createContext, ReactNode, useCallback, useContext, useEffect, useRef, useState } from 'react'
import { api, ApiError, Driver, Frame, Show, State } from './api'

interface Ctx {
  state: State | null
  frame: Frame | null
  online: boolean
  /** Apply a change to a copy of the show and save it. */
  save: (change: (show: Show) => void) => Promise<boolean>
  reload: () => Promise<void>
  toast: string | null
  say: (message: string) => void
  driver: (id: string) => Driver | undefined
}

const LightsContext = createContext<Ctx | null>(null)

export function useLights() {
  const ctx = useContext(LightsContext)
  if (!ctx) throw new Error('useLights outside provider')
  return ctx
}

export function LightsProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<State | null>(null)
  const [frame, setFrame] = useState<Frame | null>(null)
  const build = useRef<string | null>(null)
  const [online, setOnline] = useState(false)
  const [toast, setToast] = useState<string | null>(null)
  const stateRef = useRef<State | null>(null)
  stateRef.current = state
  const toastTimer = useRef<ReturnType<typeof setTimeout>>()

  const say = useCallback((message: string) => {
    setToast(message)
    clearTimeout(toastTimer.current)
    toastTimer.current = setTimeout(() => setToast(null), 4000)
  }, [])

  const reload = useCallback(async () => {
    try {
      const s = await api.state()
      stateRef.current = s
      setState(s)
    } catch {
      /* the live socket shows that we are offline */
    }
  }, [])

  // Saves go one after another, each on top of the last, so quick changes
  // (dragging a light, typing a name) never trip over each other.
  const queue = useRef<Promise<unknown>>(Promise.resolve())
  const save = useCallback(
    (change: (show: Show) => void) => {
      const run = async () => {
        const current = stateRef.current
        if (!current) return false
        const show: Show = structuredClone(current.show)
        change(show)
        try {
          const saved = await api.saveShow(show)
          stateRef.current = { ...current, show: saved.show, drivers: saved.drivers }
          setState((s) => (s ? { ...s, show: saved.show, drivers: saved.drivers } : s))
          return true
        } catch (e) {
          say(e instanceof Error ? e.message : String(e))
          if (e instanceof ApiError && e.status === 409) await reload()
          return false
        }
      }
      const next = queue.current.then(run, run)
      queue.current = next
      return next
    },
    [reload, say],
  )

  // The live stream: what every light is doing, ~15 times a second.
  useEffect(() => {
    let socket: WebSocket | null = null
    let closed = false
    let heard = Date.now()
    let retry: ReturnType<typeof setTimeout>
    const connect = () => {
      clearTimeout(retry)
      // Only the newest counts: an old one may take its time to notice it's dead.
      const old = socket
      const proto = location.protocol === 'https:' ? 'wss' : 'ws'
      const mine = new WebSocket(`${proto}://${location.host}/api/live`)
      socket = mine
      old?.close()
      heard = Date.now()
      mine.onopen = () => {
        if (socket !== mine) return
        setOnline(true)
        reload()
      }
      mine.onmessage = (e) => {
        if (socket !== mine) return
        heard = Date.now()
        const f = JSON.parse(e.data) as Frame
        // A new version of the app was installed on the light box: load it.
        if (f.build) {
          if (build.current && build.current !== f.build) location.reload()
          build.current = f.build
        }
        setFrame(f)
      }
      mine.onclose = () => {
        if (socket !== mine) return
        setOnline(false)
        if (!closed) retry = setTimeout(connect, 1500)
      }
    }
    connect()
    // Back from the background, or from a gap in the Wi-Fi, a connection can
    // look open and be dead, leaving everything on screen stuck.
    const check = (patience: number) => {
      if (document.visibilityState !== 'visible' || Date.now() - heard < patience) return
      setOnline(false)
      connect()
    }
    const wake = () => check(700)
    const watch = setInterval(() => check(4000), 1000)
    document.addEventListener('visibilitychange', wake)
    window.addEventListener('pageshow', wake)
    window.addEventListener('focus', wake)
    return () => {
      closed = true
      clearTimeout(retry)
      clearInterval(watch)
      socket?.close()
      document.removeEventListener('visibilitychange', wake)
      window.removeEventListener('pageshow', wake)
      window.removeEventListener('focus', wake)
    }
  }, [reload])

  // Someone else changed the setup: fetch it.
  useEffect(() => {
    if (frame && state && frame.rev !== state.show.rev) {
      const t = setTimeout(reload, 300)
      return () => clearTimeout(t)
    }
  }, [frame?.rev, state?.show.rev, reload]) // eslint-disable-line react-hooks/exhaustive-deps

  const driver = useCallback((id: string) => state?.drivers.find((d) => d.id === id), [state])

  return (
    <LightsContext.Provider value={{ state, frame, online, save, reload, toast, say, driver }}>
      {children}
    </LightsContext.Provider>
  )
}
