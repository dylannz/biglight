import { ReactNode, useRef } from 'react'
import { Fixture, LightFrame, Rect, Room, landings } from './api'

export type PointerKind = 'down' | 'move' | 'up'

/**
 * The room from above: stage at the top, audience below, lights glowing where
 * they land. Everything inside is in metres.
 */
export function Plan({
  room,
  fixtures = [],
  lights = [],
  highlight = [],
  selectedZones = [],
  showMarks = false,
  markHighlight,
  onPointer,
  onTap,
  children,
  maxHeight = '52vh',
  pad = 0.4,
  free = false,
  onLight,
  held,
  quiet = false,
}: {
  room: Room
  fixtures?: Fixture[]
  lights?: LightFrame[]
  highlight?: Rect[]
  selectedZones?: string[]
  showMarks?: boolean
  markHighlight?: string
  onPointer?: (kind: PointerKind, x: number, y: number) => void
  /** A plain tap; unlike onPointer, the page still scrolls under a finger. */
  onTap?: (x: number, y: number) => void
  children?: ReactNode
  maxHeight?: string
  /** Room around the plan, in metres. */
  pad?: number
  /** Report points past the room's edge too (a follow spot up the walls). */
  free?: boolean
  /** A light was tapped. */
  onLight?: (id: string) => void
  /** The mover picked up, to be ringed. */
  held?: string
  /** For during the show: bigger names, and lights as markers that never cover the floor. */
  quiet?: boolean
}) {
  const ref = useRef<SVGSVGElement>(null)
  const fs = Math.max(room.width, room.depth) / (quiet ? 22 : 32)
  const ms = quiet ? fs * 1.1 : Math.min(0.36, fs * 2.6)

  const toRoom = (e: React.MouseEvent) => {
    const svg = ref.current!
    const pt = svg.createSVGPoint()
    pt.x = e.clientX
    pt.y = e.clientY
    const p = pt.matrixTransform(svg.getScreenCTM()!.inverse())
    if (free) return [p.x, p.y] as const
    return [Math.min(room.width, Math.max(0, p.x)), Math.min(room.depth, Math.max(0, p.y))] as const
  }

  // A light can be tapped without starting a drag on the plan.
  const tap = (id: string) =>
    onLight && !free
      ? {
          onPointerDown: (e: React.PointerEvent) => e.stopPropagation(),
          onClick: (e: React.MouseEvent) => {
            e.stopPropagation()
            onLight(id)
          },
          style: { cursor: 'pointer' },
        }
      : {}

  return (
    <svg
      ref={ref}
      className={`plan ${quiet ? 'quiet' : ''}`}
      viewBox={`${-pad} ${-pad} ${room.width + pad * 2} ${room.depth + pad * 2}`}
      style={{ maxHeight, touchAction: onPointer ? 'none' : undefined }}
      onPointerDown={
        onPointer &&
        ((e) => {
          e.currentTarget.setPointerCapture(e.pointerId)
          onPointer('down', ...toRoom(e))
        })
      }
      onPointerMove={
        onPointer &&
        ((e) => {
          if (e.currentTarget.hasPointerCapture(e.pointerId)) onPointer('move', ...toRoom(e))
        })
      }
      onPointerUp={onPointer && ((e) => onPointer('up', ...toRoom(e)))}
      onClick={onTap && ((e) => onTap(...toRoom(e)))}
    >
      <defs>
        <radialGradient id="glow">
          <stop offset="0" stopColor="#fff" stopOpacity="1" />
          <stop offset="0.45" stopColor="#fff" stopOpacity="0.55" />
          <stop offset="1" stopColor="#fff" stopOpacity="0" />
        </radialGradient>
        <mask id="glowmask" maskContentUnits="objectBoundingBox">
          <rect width="1" height="1" fill="url(#glow)" />
        </mask>
      </defs>

      <rect x={0} y={0} width={room.width} height={room.depth} rx={0.2} className="plan-room" />
      {Array.from({ length: Math.floor(room.width) }, (_, i) => (
        <line key={`x${i}`} x1={i + 1} y1={0} x2={i + 1} y2={room.depth} className="plan-grid" />
      ))}
      {Array.from({ length: Math.floor(room.depth) }, (_, i) => (
        <line key={`y${i}`} x1={0} y1={i + 1} x2={room.width} y2={i + 1} className="plan-grid" />
      ))}

      {room.zones.map((z) => {
        const on = selectedZones.includes(z.id)
        const color = z.color ?? '#888'
        return (
          <g key={z.id}>
            <rect
              x={Math.min(z.rect.x0, z.rect.x1)}
              y={Math.min(z.rect.y0, z.rect.y1)}
              width={Math.abs(z.rect.x1 - z.rect.x0)}
              height={Math.abs(z.rect.y1 - z.rect.y0)}
              rx={0.15}
              className={`plan-zone ${on ? 'on' : ''}`}
              fill={color}
              fillOpacity={on ? 0.22 : 0.08}
              stroke={color}
              strokeOpacity={on ? 1 : 0.5}
              strokeWidth={on ? 0.08 : 0.04}
            />
            <text
              x={Math.min(z.rect.x0, z.rect.x1) + 0.2}
              y={
                quiet && z.rect.y0 + z.rect.y1 > room.depth
                  ? Math.max(z.rect.y0, z.rect.y1) - fs * 0.6
                  : Math.min(z.rect.y0, z.rect.y1) + fs * 1.4
              }
              fontSize={fs}
              fill={color}
            >
              {z.name}
            </text>
          </g>
        )
      })}

      {highlight.map((r, i) => (
        <rect
          key={i}
          x={Math.min(r.x0, r.x1)}
          y={Math.min(r.y0, r.y1)}
          width={Math.abs(r.x1 - r.x0)}
          height={Math.abs(r.y1 - r.y0)}
          rx={0.12}
          className="plan-highlight"
        />
      ))}

      {showMarks &&
        room.marks.map((m) => {
          const on = m.id === markHighlight
          const s = on ? 0.35 : 0.2
          return (
            <g key={m.id} className={on ? 'plan-mark on' : 'plan-mark'}>
              <line x1={m.x - s} y1={m.y} x2={m.x + s} y2={m.y} />
              <line x1={m.x} y1={m.y - s} x2={m.x} y2={m.y + s} />
              <text x={m.x + 0.25} y={m.y - 0.2} fontSize={fs * 0.8}>
                {m.name}
              </text>
            </g>
          )
        })}

      {quiet && <ShowLights fixtures={fixtures} lights={lights} room={room} fs={fs} ms={ms} tap={tap} held={held} />}

      {!quiet &&
        fixtures.map((f, i) => {
          const live = lights[i]
          const color = live?.c ?? '#000000'
          const dark = color === '#000000'
          const pose = f.aim?.pose
          const at = pose?.pos ?? f.aim?.at
          if (at) {
            const [px, py] = at
            const hx = Math.min(room.width, Math.max(0, px))
            const hy = Math.min(room.depth, Math.max(0, py))
            return (
              <g key={f.id} {...tap(f.id)}>
                {pose && live?.at && !dark && (
                  <>
                    <line
                      x1={hx}
                      y1={hy}
                      x2={live.at[0]}
                      y2={live.at[1]}
                      stroke={color}
                      strokeWidth={0.06}
                      strokeOpacity={0.6}
                    />
                    <circle cx={live.at[0]} cy={live.at[1]} r={0.7} fill={color} mask="url(#glowmask)" />
                  </>
                )}
                <rect
                  x={hx - ms / 2}
                  y={hy - ms / 2}
                  width={ms}
                  height={ms}
                  rx={ms / 6}
                  className={pose ? 'plan-mover' : 'plan-mover unaimed'}
                />
                <text x={hx + 0.3} y={hy + fs * 0.35} fontSize={fs * 0.75} className="plan-label">
                  {f.name}
                </text>
              </g>
            )
          }
          // Where a fixed light sits, with a line to each place it points.
          const body = f.mount && (
            <>
              {landings(f).map(
                (p, h) =>
                  p && <line key={h} x1={f.mount![0]} y1={f.mount![1]} x2={p.x} y2={p.y} className="plan-throw" />,
              )}
              <rect
                x={f.mount[0] - ms * 0.35}
                y={f.mount[1] - ms * 0.35}
                width={ms * 0.7}
                height={ms * 0.7}
                rx={ms / 8}
                className="plan-mover"
              />
            </>
          )
          if (live?.heads || (f.heads?.length ?? 0) > 0) {
            const n = Math.max(live?.heads?.length ?? 0, f.heads?.length ?? 0)
            return (
              <g key={f.id} {...tap(f.id)}>
                {body}
                {Array.from({ length: n }, (_, h) => {
                  const p = f.heads?.[h] ?? f.place
                  if (!p) return null
                  const c = live?.heads?.[h]?.c ?? '#000000'
                  const off = c === '#000000'
                  return (
                    <g key={h}>
                      {!off && <circle cx={p.x} cy={p.y} r={p.r * 1.3} fill={c} mask="url(#glowmask)" />}
                      <circle cx={p.x} cy={p.y} r={p.r} className="plan-spot" />
                      <circle cx={p.x} cy={p.y} r={0.12} fill={off ? '#444' : c} />
                      <text x={p.x + 0.18} y={p.y - 0.15} fontSize={fs * 0.6} className="plan-label">
                        {h + 1}
                      </text>
                    </g>
                  )
                })}
              </g>
            )
          }
          if (!f.place)
            return body ? (
              <g key={f.id} {...tap(f.id)}>
                {body}
              </g>
            ) : null
          const { x, y, r } = f.place
          return (
            <g key={f.id} {...tap(f.id)}>
              {body}
              {!dark && <circle cx={x} cy={y} r={r * 1.3} fill={color} mask="url(#glowmask)" />}
              <circle cx={x} cy={y} r={r} className="plan-spot" />
              <circle cx={x} cy={y} r={0.12} fill={dark ? '#444' : color} />
            </g>
          )
        })}

      {children}
    </svg>
  )
}

const OFF = '#000000'

/** The colour at full strength, so a marker still says red when it's dimmed. */
function vivid(hex: string) {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16))
  const top = Math.max(...c, 1)
  return `rgb(${c.map((v) => Math.round((v / top) * 255)).join(' ')})`
}

/**
 * The lights during the show. Light is never painted over the floor: a lit
 * light wears its colour, with a line to a dot where it lands (ringed for the
 * movers). Names go wherever there's room, or are left out.
 */
function ShowLights({
  fixtures,
  lights,
  room,
  fs,
  ms,
  tap,
  held,
}: {
  fixtures: Fixture[]
  lights: LightFrame[]
  room: Room
  fs: number
  ms: number
  tap: (id: string) => object
  held?: string
}) {
  const inside = ([x, y]: number[]) =>
    [Math.min(room.width, Math.max(0, x)), Math.min(room.depth, Math.max(0, y))] as const
  const all = fixtures.map((f, i) => {
    const live = lights[i]
    const from = f.aim?.pose?.pos ?? f.aim?.at ?? f.mount
    const n = Math.max(live?.heads?.length ?? 0, f.heads?.length ?? 0)
    const beams = f.aim
      ? live?.at
        ? [{ x: live.at[0], y: live.at[1], c: live.c }]
        : []
      : n > 0
        ? Array.from({ length: n }, (_, h) => {
            const p = f.heads?.[h] ?? f.place
            return p && { x: p.x, y: p.y, c: live?.heads?.[h]?.c ?? OFF }
          })
        : [f.place && { x: f.place.x, y: f.place.y, c: live?.c ?? OFF }]
    return {
      f,
      body: from && inside(from as number[]),
      beams: beams.flatMap((b) => (b ? [b] : [])),
      color: live?.c ?? OFF,
    }
  })
  const ts = fs * 0.7
  const marks = all.flatMap(({ f, body, beams, color }) => {
    // Not placed itself: it's tapped, and named, where it lands.
    const at = body ?? (beams[0] && inside([beams[0].x, beams[0].y]))
    if (!at) return []
    const c = beams.find((b) => b.c !== OFF)?.c ?? color
    return [{ id: f.id, name: f.name, x: at[0], y: at[1], c, round: !!f.aim, size: body ? ms : ms * 0.75 }]
  })
  // Movers on top: they're the ones to pick up.
  marks.sort((a, b) => Number(a.round) - Number(b.round))
  // Each name goes below, above or beside its light, clear of the others.
  type Box = { x: number; y: number; w: number; h: number }
  const taken: Box[] = marks.map((m) => ({ x: m.x, y: m.y, w: m.size, h: m.size }))
  const clear = (b: Box) =>
    b.x - b.w / 2 > 0 &&
    b.x + b.w / 2 < room.width &&
    b.y - b.h / 2 > 0 &&
    b.y + b.h / 2 < room.depth &&
    taken.every((t) => Math.abs(t.x - b.x) * 2 >= t.w + b.w || Math.abs(t.y - b.y) * 2 >= t.h + b.h)
  const named = marks.map((m) => {
    const w = m.name.length * ts * 0.62
    const up = m.size / 2 + ts * 0.65
    const along = m.size / 2 + w / 2 + ts * 0.3
    const label = [
      { x: m.x, y: m.y + up, w, h: ts },
      { x: m.x, y: m.y - up, w, h: ts },
      { x: m.x + along, y: m.y, w, h: ts },
      { x: m.x - along, y: m.y, w, h: ts },
    ].find(clear)
    if (label) taken.push(label)
    return { ...m, label }
  })
  return (
    <>
      <g pointerEvents="none">
        {all.map(({ f, body, beams }) =>
          beams
            .filter((b) => b.c !== OFF)
            .map((b, i) => (
              <g key={`${f.id}${i}`} stroke={vivid(b.c)} className="plan-beam">
                {f.aim && <circle cx={b.x} cy={b.y} r={ms * 0.7} />}
                {body && <line x1={body[0]} y1={body[1]} x2={b.x} y2={b.y} />}
                <circle cx={b.x} cy={b.y} r={ms * 0.24} fill={vivid(b.c)} className="plan-dot" />
              </g>
            )),
        )}
      </g>
      {named.map((m) => (
        <g key={m.id} {...tap(m.id)} className={m.id === held ? 'held' : undefined}>
          {m.id === held && <circle cx={m.x} cy={m.y} r={ms * 0.95} className="held-ring" />}
          <circle cx={m.x} cy={m.y} r={ms * 1.1} fill="transparent" />
          <rect
            x={m.x - m.size / 2}
            y={m.y - m.size / 2}
            width={m.size}
            height={m.size}
            rx={m.round ? m.size / 2 : ms / 6}
            className="plan-mover"
            style={m.c === OFF ? undefined : { fill: vivid(m.c) }}
          />
          {m.label && (
            <text x={m.label.x} y={m.label.y + ts * 0.35} fontSize={ts} textAnchor="middle" className="plan-name">
              {m.name}
            </text>
          )}
        </g>
      ))}
    </>
  )
}
