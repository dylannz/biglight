import { ReactNode, useEffect, useRef } from 'react'

/** A big finger-friendly slider: touch anywhere on it and drag. */
export function Slider({
  value,
  onChange,
  onDone,
  label,
  color = 'var(--accent)',
  format = (v) => `${Math.round(v * 100)}%`,
  tall = false,
  vertical = false,
}: {
  value: number
  onChange: (v: number) => void
  onDone?: (v: number) => void
  label?: ReactNode
  color?: string
  format?: (v: number) => string
  tall?: boolean
  /** Upright: drag up for more. */
  vertical?: boolean
}) {
  const ref = useRef<HTMLDivElement>(null)
  const last = useRef(value)
  const at = (e: React.PointerEvent) => {
    const r = ref.current!.getBoundingClientRect()
    const v = vertical ? (r.bottom - e.clientY) / r.height : (e.clientX - r.left) / r.width
    return Math.min(1, Math.max(0, v))
  }
  return (
    <div
      ref={ref}
      className={`slider ${tall ? 'tall' : ''} ${vertical ? 'vertical' : ''}`}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId)
        last.current = at(e)
        onChange(last.current)
      }}
      onPointerMove={(e) => {
        if (e.currentTarget.hasPointerCapture(e.pointerId)) {
          last.current = at(e)
          onChange(last.current)
        }
      }}
      onPointerUp={() => onDone?.(last.current)}
      onPointerCancel={() => onDone?.(last.current)}
    >
      <div
        className="slider-fill"
        style={
          vertical ? { height: `${value * 100}%`, background: color } : { width: `${value * 100}%`, background: color }
        }
      />
      <div className="slider-text">
        <span>{label}</span>
        <span>{format(value)}</span>
      </div>
    </div>
  )
}

/** A panel that slides up from the bottom. */
export function Sheet({ title, onClose, children }: { title: ReactNode; onClose: () => void; children: ReactNode }) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === 'Escape' && onClose()
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [onClose])
  return (
    <div className="sheet-back" onClick={onClose}>
      <div className="sheet" onClick={(e) => e.stopPropagation()}>
        <div className="sheet-head">
          <h2>{title}</h2>
          <button className="ghost" onClick={onClose}>
            Done
          </button>
        </div>
        <div className="sheet-body">{children}</div>
      </div>
    </div>
  )
}

export function Stepper({
  value,
  onChange,
  min = 1,
  max = 512,
  format = String,
}: {
  value: number
  onChange: (v: number) => void
  min?: number
  max?: number
  format?: (v: number) => string
}) {
  const set = (v: number) => onChange(Math.min(max, Math.max(min, v)))
  return (
    <div className="stepper">
      <button onClick={() => set(value - 1)}>−</button>
      <input
        inputMode="numeric"
        value={format(value)}
        onChange={(e) => {
          const n = parseInt(e.target.value.replace(/\D/g, ''), 10)
          if (!isNaN(n)) set(n)
        }}
      />
      <button onClick={() => set(value + 1)}>+</button>
    </div>
  )
}

export const SWATCHES = [
  ['Candle', '#ff8a2a'],
  ['Warm', '#ffb46b'],
  ['White', '#ffffff'],
  ['Cool', '#cfe2ff'],
  ['Red', '#ff1a1a'],
  ['Orange', '#ff5a00'],
  ['Yellow', '#ffd000'],
  ['Green', '#14ff4a'],
  ['Teal', '#00ffc8'],
  ['Cyan', '#00c8ff'],
  ['Blue', '#1b3dff'],
  ['Purple', '#8a2cff'],
  ['Pink', '#ff2aa8'],
  ['Magenta', '#ff00ff'],
]

function hsvToHex(h: number, s: number, v: number) {
  const f = (n: number) => {
    const k = (n + h * 6) % 6
    return v - v * s * Math.max(0, Math.min(k, 4 - k, 1))
  }
  const c = (x: number) =>
    Math.round(x * 255)
      .toString(16)
      .padStart(2, '0')
  return `#${c(f(5))}${c(f(3))}${c(f(1))}`
}

/** Tap a swatch, or drag on the colour pad for anything in between. */
export function ColorPicker({
  value,
  onChange,
  swatches = true,
}: {
  value: string
  onChange: (hex: string) => void
  swatches?: boolean
}) {
  const pad = useRef<HTMLDivElement>(null)
  const pick = (e: React.PointerEvent) => {
    const r = pad.current!.getBoundingClientRect()
    const x = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width))
    const y = Math.min(1, Math.max(0, (e.clientY - r.top) / r.height))
    onChange(hsvToHex(x, 1 - y, 1))
  }
  return (
    <div className="picker">
      {swatches && (
        <div className="swatches">
          {SWATCHES.map(([name, hex]) => (
            <button
              key={hex}
              className={`swatch ${value.toLowerCase() === hex ? 'on' : ''}`}
              style={{ background: hex }}
              onClick={() => onChange(hex)}
              title={name}
            >
              <span>{name}</span>
            </button>
          ))}
        </div>
      )}
      <div
        ref={pad}
        className="pad"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId)
          pick(e)
        }}
        onPointerMove={(e) => e.currentTarget.hasPointerCapture(e.pointerId) && pick(e)}
      />
    </div>
  )
}

/** A decimal number with − and + buttons: metres, degrees. */
export function Num({
  label,
  value,
  onChange,
  step = 1,
  min = -Infinity,
  max = Infinity,
  unit = '',
}: {
  label: string
  value: number
  onChange: (v: number) => void
  step?: number
  min?: number
  max?: number
  unit?: string
}) {
  const decimals = step < 0.1 ? 2 : step < 1 ? 1 : 0
  const set = (v: number) => onChange(Math.round(Math.min(max, Math.max(min, v)) / step) * step)
  return (
    <label className="num">
      {label}
      <div className="stepper">
        <button onClick={() => set(value - step)}>−</button>
        <input
          inputMode="decimal"
          key={value}
          defaultValue={`${value.toFixed(decimals)}${unit}`}
          onBlur={(e) => {
            const n = parseFloat(e.target.value)
            if (!isNaN(n)) set(n)
          }}
        />
        <button onClick={() => set(value + step)}>+</button>
      </div>
    </label>
  )
}
