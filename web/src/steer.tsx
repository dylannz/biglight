import { ReactNode, useEffect, useRef, useState } from 'react'

/**
 * A whole phone screen for steering a beam: nothing scrolls, so dragging on
 * the pad only ever moves the light. A small plan at the top, the drag pad
 * filling the middle (arrows on its edges), and the buttons at the bottom
 * within thumb reach.
 */
export function SteerScreen({
  title,
  subtitle,
  plan,
  prompt,
  onMove,
  primary,
  secondary = [],
  extra,
  help,
  onClose,
}: {
  title: string
  subtitle?: string
  plan: ReactNode
  prompt: ReactNode
  /** Move the beam: a direction (dx, dy as on the plan) and a size in degrees. */
  onMove: (dx: number, dy: number, size: number) => void
  primary: { label: string; onClick: () => void; disabled?: boolean }
  secondary?: { label: string; onClick: () => void; disabled?: boolean }[]
  /** Anything else for the bottom, such as phone pointing. */
  extra?: ReactNode
  help?: ReactNode
  onClose: () => void
}) {
  const [small, setSmall] = useState(false)
  const [helping, setHelping] = useState(false)
  const last = useRef<[number, number] | null>(null)
  const big = small ? 0.3 : 3
  // Nothing behind it may scroll while you steer.
  useEffect(() => {
    const was = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    return () => void (document.body.style.overflow = was)
  }, [])

  return (
    <div className="steer" role="dialog" aria-label={title}>
      <header className="steer-top">
        <button className="steer-x" onClick={onClose} aria-label="Close">
          ✕
        </button>
        <div className="steer-title">
          <b>{title}</b>
          {subtitle && <span>{subtitle}</span>}
        </div>
        {help && (
          <button className={`steer-x ${helping ? 'on' : ''}`} onClick={() => setHelping(!helping)} aria-label="Help">
            ?
          </button>
        )}
      </header>
      <div className="steer-plan">{plan}</div>
      <p className="steer-prompt">{prompt}</p>
      <div
        className="steer-pad"
        onPointerDown={(e) => {
          if ((e.target as HTMLElement).closest('button')) return
          e.currentTarget.setPointerCapture(e.pointerId)
          last.current = [e.clientX, e.clientY]
        }}
        onPointerMove={(e) => {
          if (!last.current) return
          const [dx, dy] = [e.clientX - last.current[0], e.clientY - last.current[1]]
          const len = Math.hypot(dx, dy)
          if (len > 0) onMove(dx / len, dy / len, len * (small ? 0.03 : 0.3))
          last.current = [e.clientX, e.clientY]
        }}
        onPointerUp={() => (last.current = null)}
        onPointerCancel={() => (last.current = null)}
      >
        <span className="steer-hint">Drag anywhere here to move the beam</span>
        <button className="steer-arrow up" aria-label="Move up the plan" onClick={() => onMove(0, -1, big)}>
          ▲
        </button>
        <button className="steer-arrow down" aria-label="Move down the plan" onClick={() => onMove(0, 1, big)}>
          ▼
        </button>
        <button className="steer-arrow left" aria-label="Move left" onClick={() => onMove(-1, 0, big)}>
          ◀
        </button>
        <button className="steer-arrow right" aria-label="Move right" onClick={() => onMove(1, 0, big)}>
          ▶
        </button>
        <button className="steer-size" onClick={() => setSmall(!small)}>
          {small ? 'Tiny moves' : 'Big moves'}
        </button>
        {helping && (
          <div className="steer-help" onPointerDown={(e) => e.stopPropagation()}>
            {help}
            <button className="wide" onClick={() => setHelping(false)}>
              OK
            </button>
          </div>
        )}
      </div>
      <footer className="steer-bar">
        {extra}
        <button className="primary steer-go" onClick={primary.onClick} disabled={primary.disabled}>
          {primary.label}
        </button>
        {secondary.length > 0 && (
          <div className="steer-row">
            {secondary.map((b) => (
              <button key={b.label} onClick={b.onClick} disabled={b.disabled}>
                {b.label}
              </button>
            ))}
          </div>
        )}
      </footer>
    </div>
  )
}
