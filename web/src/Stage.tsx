import { useRef, useState } from 'react'
import { Fixture, Height, landings, LightFrame, Rect, Room } from './api'
import { Plan, PointerKind } from './Plan'

export type View = 'plan' | '3d' | 'front'
export const VIEWS: { id: View; name: string }[] = [
  { id: 'plan', name: 'Plan' },
  { id: '3d', name: '3D' },
  { id: 'front', name: 'Front' },
]

/** A point in the room; z is set when it is up a wall or on the ceiling. */
export interface StagePoint {
  x: number
  y: number
  z?: number | null
}

type Vec = [number, number, number]
const sub = (a: Vec, b: Vec): Vec => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
const add = (a: Vec, b: Vec): Vec => [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
const mul = (a: Vec, k: number): Vec => [a[0] * k, a[1] * k, a[2] * k]
const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const cross = (a: Vec, b: Vec): Vec => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
const norm = (a: Vec): Vec => mul(a, 1 / Math.hypot(...a))

export const ceilingOf = (room: Room) => room.ceiling ?? 3
// Rehearsing upside down, every height lands on the stand-in floor (the ceiling).
const heightZ = (h: Height, room: Room) =>
  room.upside_down || h === 'floor' ? 0 : h === 'people' ? 1.5 : ceilingOf(room)

/** How far past the room's edge (on the plan) reaches the top of the wall. */
export const WALL_REACH = 1.2

/**
 * A finger past the edge of the plan climbs the wall there: the further
 * out, the higher, from the aim height at the edge up to the ceiling.
 */
export function wallPoint(x: number, y: number, room: Room, height: Height): StagePoint {
  const over = Math.max(x < 0 ? -x : x - room.width, y < 0 ? -y : y - room.depth, 0)
  const cx = Math.min(room.width, Math.max(0, x))
  const cy = Math.min(room.depth, Math.max(0, y))
  if (over <= 0) return { x: cx, y: cy, z: null }
  const base = heightZ(height, room)
  const top = ceilingOf(room)
  return { x: cx, y: cy, z: base + (top - base) * Math.min(1, over / WALL_REACH) }
}

interface Mark {
  id: string
  name: string
  x: number
  y: number
  z?: number | null
}

/** Where a saved spot is: `s` is the size of its writing. */
function Marks({ marks = [], at, s }: { marks?: Mark[]; at: (m: Mark) => number[]; s: number }) {
  return (
    <g className="cs-marks" pointerEvents="none">
      {marks.map((m) => {
        const [x, y] = at(m)
        return (
          <g key={m.id}>
            <circle cx={x} cy={y} r={s * 0.35} strokeWidth={s * 0.14} />
            <text x={x} y={y - s * 0.7} fontSize={s} strokeWidth={s * 0.25} textAnchor="middle">
              {m.name}
            </text>
          </g>
        )
      })}
    </g>
  )
}

interface Props {
  view: View
  room: Room
  fixtures: Fixture[]
  lights?: LightFrame[]
  selectedZones?: string[]
  highlight?: Rect[]
  /** Follow spot: dragging steers the moving heads. */
  spot?: boolean
  height?: Height
  /** Plan: the raw pointer, for picking zones and drawing a box. */
  onPointer?: (kind: PointerKind, x: number, y: number) => void
  onSpot?: (kind: PointerKind, p: StagePoint) => void
  onLight?: (id: string) => void
  /** The mover picked up: a tap places its beam. */
  held?: string
  maxHeight?: string
  /** Places to show by name. Only to look at. */
  marks?: Mark[]
}

/** How near a tap must be to a mover to pick it up, in screen pixels. */
const REACH = 24

/** The mover nearest a tap, if one's close enough. */
function moverAt(svg: SVGSVGElement, e: React.PointerEvent, movers: { id: string; x: number; y: number }[]) {
  const m = svg.getScreenCTM()!
  const far = ({ x, y }: { x: number; y: number }) => Math.hypot(m.a * x + m.e - e.clientX, m.d * y + m.f - e.clientY)
  return movers.filter((p) => far(p) < REACH).sort((a, b) => far(a) - far(b))[0]?.id
}

/** On a light itself, rather than the light it throws. */
const onBody = (e: React.SyntheticEvent) => !!(e.target as Element).closest('.s3-mover')

/** The room as a plan, in 3D or from the front, all driven the same way. */
export function Stage(props: Props) {
  const { view, room, spot, onPointer } = props
  if (view === '3d') return <View3D {...props} />
  if (view === 'front') return <FrontView {...props} />
  return (
    <Plan
      room={room}
      fixtures={props.fixtures}
      lights={props.lights}
      selectedZones={props.selectedZones}
      highlight={props.highlight}
      maxHeight={props.maxHeight}
      free={spot}
      onPointer={onPointer}
      held={props.held}
      quiet
    >
      <Marks marks={props.marks} at={(m) => [m.x, m.y]} s={Math.max(room.width, room.depth) / 26} />
    </Plan>
  )
}

/* ------------------------------------------------------------------ 3D */

interface Camera {
  pos: Vec
  f: Vec
  r: Vec
  u: Vec
  s: number
  ox: number
  oy: number
}

const W3 = 1000
const H3 = 640

function camera(room: Room, yaw: number, pitch: number, zoom: number): Camera {
  const H = ceilingOf(room)
  const c: Vec = [room.width / 2, room.depth / 2, H / 3]
  const R = 2.2 * Math.max(room.width, room.depth, H) + 1
  const pos: Vec = add(c, mul([Math.sin(yaw) * Math.cos(pitch), Math.cos(yaw) * Math.cos(pitch), Math.sin(pitch)], R))
  const f = norm(sub(c, pos))
  // Seen from the audience x runs right, y towards you and z up: left-handed,
  // so the usual cross products the other way round, or it's a mirror image.
  const r = norm(cross([0, 0, 1], f))
  const u = cross(f, r)
  // Fit the room's corners in the frame.
  const corners: Vec[] = []
  for (const x of [0, room.width]) for (const y of [0, room.depth]) for (const z of [0, H]) corners.push([x, y, z])
  const pts = corners.map((p) => {
    const d = sub(p, pos)
    const zc = dot(d, f)
    return [dot(d, r) / zc, -dot(d, u) / zc]
  })
  const xs = pts.map((p) => p[0])
  const ys = pts.map((p) => p[1])
  const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)]
  const s = Math.min((W3 * 0.86) / (x1 - x0), (H3 * 0.86) / (y1 - y0)) * zoom
  return { pos, f, r, u, s, ox: W3 / 2 - ((x0 + x1) / 2) * s, oy: H3 / 2 - ((y0 + y1) / 2) * s }
}

function project(cam: Camera, p: Vec): [number, number, number] {
  const d = sub(p, cam.pos)
  const zc = dot(d, cam.f)
  return [cam.ox + (cam.s * dot(d, cam.r)) / zc, cam.oy - (cam.s * dot(d, cam.u)) / zc, zc]
}

/** The outline around some points on the screen. */
function outline(pts: [number, number][]): string {
  const sorted = [...pts].sort((a, b) => a[0] - b[0] || a[1] - b[1])
  const half = (list: [number, number][]) => {
    const h: [number, number][] = []
    for (const p of list) {
      while (h.length > 1) {
        const [a, b] = [h[h.length - 2], h[h.length - 1]]
        if ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 0) break
        h.pop()
      }
      h.push(p)
    }
    return h.slice(0, -1)
  }
  return [...half(sorted), ...half(sorted.reverse())].map((p) => `${p[0]},${p[1]}`).join(' ')
}

/** Where a line of sight from the screen meets the room's far surfaces. */
function pick(cam: Camera, sx: number, sy: number, room: Room): StagePoint {
  const H = ceilingOf(room)
  const dir = norm(add(cam.f, add(mul(cam.r, (sx - cam.ox) / cam.s), mul(cam.u, -(sy - cam.oy) / cam.s))))
  const P = cam.pos
  const eps = 1e-6
  let best: { t: number; p: StagePoint } | null = null
  const consider = (t: number, p: StagePoint) => {
    if (t > 0 && (!best || t < best.t)) best = { t, p }
  }
  const inX = (x: number) => x >= -eps && x <= room.width + eps
  const inY = (y: number) => y >= -eps && y <= room.depth + eps
  const inZ = (z: number) => z >= -eps && z <= H + eps
  // Floor and ceiling, seen from inside.
  if (Math.abs(dir[2]) > eps) {
    for (const [z, seen] of [
      [0, P[2] > 0],
      [H, P[2] < H],
    ] as [number, boolean][]) {
      if (!seen) continue
      const t = (z - P[2]) / dir[2]
      const x = P[0] + dir[0] * t
      const y = P[1] + dir[1] * t
      if (inX(x) && inY(y)) consider(t, { x, y, z: z > 0 ? z : null })
    }
  }
  // Walls whose inside faces the camera (the far ones).
  const walls: [number, number, number][] = [
    [0, 0, 1],
    [0, room.width, -1],
    [1, 0, 1],
    [1, room.depth, -1],
  ]
  for (const [axis, at, inward] of walls) {
    if ((P[axis] - at) * inward > 0) continue // camera inside of this wall's plane: it's a near wall
    if (Math.abs(dir[axis]) < eps) continue
    const t = (at - P[axis]) / dir[axis]
    const hit = add(P, mul(dir, t))
    const ok = axis === 0 ? inY(hit[1]) : inX(hit[0])
    if (ok && inZ(hit[2])) consider(t, { x: hit[0], y: hit[1], z: Math.max(0.05, hit[2]) })
  }
  if (best) return (best as { p: StagePoint }).p
  // Off into space: the floor plane, pulled back into the room.
  const t = Math.abs(dir[2]) > eps ? -P[2] / dir[2] : 1
  const x = P[0] + dir[0] * t
  const y = P[1] + dir[1] * t
  return { x: Math.min(room.width, Math.max(0, x)), y: Math.min(room.depth, Math.max(0, y)), z: null }
}

const poly = (cam: Camera, pts: Vec[]) =>
  pts
    .map((p) => project(cam, p))
    .map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`)
    .join(' ')

const rectPts = (r: Rect, z: number): Vec[] => {
  const [x0, x1] = [Math.min(r.x0, r.x1), Math.max(r.x0, r.x1)]
  const [y0, y1] = [Math.min(r.y0, r.y1), Math.max(r.y0, r.y1)]
  return [
    [x0, y0, z],
    [x1, y0, z],
    [x1, y1, z],
    [x0, y1, z],
  ]
}

const circlePts = (x: number, y: number, z: number, r: number): Vec[] =>
  Array.from({ length: 18 }, (_, i) => [
    x + r * Math.cos((i / 18) * Math.PI * 2),
    y + r * Math.sin((i / 18) * Math.PI * 2),
    z,
  ])

function View3D({
  marks,
  room,
  fixtures,
  lights = [],
  selectedZones = [],
  highlight = [],
  spot,
  onPointer,
  onSpot,
  onLight,
  held,
  maxHeight,
}: Props) {
  const ref = useRef<SVGSVGElement>(null)
  const [yaw, setYaw] = useState(0.35)
  const [pitch, setPitch] = useState(0.55)
  const [zoom, setZoom] = useState(1.15)
  /** Fingers down now, by pointer. */
  const fingers = useRef(new Map<number, { x: number; y: number }>())
  /** One finger: steering the movers, or turning the room if it can't. */
  const drag = useRef<{
    x: number
    y: number
    yaw: number
    pitch: number
    turning: boolean
    moved: boolean
    /** Where the movers were last sent, once they've been. */
    sent: StagePoint | null
  } | null>(null)
  /** Two fingers: turning the room, and pinching to zoom. */
  const turn = useRef<{ x: number; y: number; apart: number; yaw: number; pitch: number; zoom: number } | null>(null)
  /** The last press was a drag, so the click that ends it isn't a tap. */
  const dragged = useRef(false)
  const cam = camera(room, yaw, pitch, zoom)
  const H = ceilingOf(room)

  const toView = (e: React.PointerEvent) => {
    const svg = ref.current!
    const pt = svg.createSVGPoint()
    pt.x = e.clientX
    pt.y = e.clientY
    const p = pt.matrixTransform(svg.getScreenCTM()!.inverse())
    return [p.x, p.y] as const
  }

  const look = (from: { yaw: number; pitch: number }, dx: number, dy: number) => {
    setYaw(from.yaw - dx * 0.008)
    setPitch(Math.min(1.45, Math.max(0.05, from.pitch + dy * 0.006)))
  }
  const pair = () => {
    const [a, b] = [...fingers.current.values()]
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, apart: Math.max(20, Math.hypot(a.x - b.x, a.y - b.y)) }
  }
  /** Leave the movers where they were last sent. */
  const settle = () => {
    if (drag.current?.sent) onSpot?.('up', drag.current.sent)
    drag.current = null
  }
  const lift = (e: React.PointerEvent) => {
    fingers.current.delete(e.pointerId)
    // The finger left behind does nothing until it's lifted too.
    if (fingers.current.size < 2) turn.current = null
  }

  // Walls: draw the far ones (their inside faces the camera).
  const walls: { pts: Vec[]; far: boolean }[] = [
    {
      pts: [
        [0, 0, 0],
        [room.width, 0, 0],
        [room.width, 0, H],
        [0, 0, H],
      ],
      far: cam.pos[1] > 0,
    },
    {
      pts: [
        [0, room.depth, 0],
        [room.width, room.depth, 0],
        [room.width, room.depth, H],
        [0, room.depth, H],
      ],
      far: cam.pos[1] < room.depth,
    },
    {
      pts: [
        [0, 0, 0],
        [0, room.depth, 0],
        [0, room.depth, H],
        [0, 0, H],
      ],
      far: cam.pos[0] > 0,
    },
    {
      pts: [
        [room.width, 0, 0],
        [room.width, room.depth, 0],
        [room.width, room.depth, H],
        [room.width, 0, H],
      ],
      far: cam.pos[0] < room.width,
    },
  ]

  return (
    <svg
      ref={ref}
      className="plan stage3d"
      viewBox={`0 0 ${W3} ${H3}`}
      style={{ maxHeight, touchAction: 'none' }}
      role="img"
      aria-label="The room in 3D"
      onWheel={(e) => setZoom((z) => Math.min(3, Math.max(0.5, z * (e.deltaY < 0 ? 1.1 : 0.9))))}
      onPointerDown={(e) => {
        const down = fingers.current
        if (e.isPrimary) {
          down.clear()
          turn.current = null
          dragged.current = false
        }
        down.set(e.pointerId, { x: e.clientX, y: e.clientY })
        if (down.size === 1) {
          // With a mouse, the right button or Shift turns the room.
          const turning = !spot || e.shiftKey || e.button === 2
          drag.current = { x: e.clientX, y: e.clientY, yaw, pitch, turning, moved: false, sent: null }
        } else if (down.size === 2) {
          settle()
          dragged.current = true
          for (const id of down.keys()) e.currentTarget.setPointerCapture(id)
          turn.current = { ...pair(), yaw, pitch, zoom }
        }
      }}
      onPointerMove={(e) => {
        if (!fingers.current.has(e.pointerId)) return
        fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY })
        const t = turn.current
        if (t) {
          const now = pair()
          look(t, now.x - t.x, now.y - t.y)
          setZoom(Math.min(3, Math.max(0.5, (t.zoom * now.apart) / t.apart)))
          return
        }
        const d = drag.current
        if (!d) return
        const first = !d.moved
        // Not until it moves: it may be a tap, or the first of two fingers.
        if (first && Math.hypot(e.clientX - d.x, e.clientY - d.y) <= 6) return
        if (first) {
          d.moved = dragged.current = true
          e.currentTarget.setPointerCapture(e.pointerId)
        }
        if (d.turning) return look(d, e.clientX - d.x, e.clientY - d.y)
        d.sent = pick(cam, ...toView(e), room)
        onSpot?.(first ? 'down' : 'move', d.sent)
      }}
      onPointerCancel={(e) => {
        lift(e)
        settle()
      }}
      onContextMenu={(e) => e.preventDefault()}
      onClickCapture={(e) => dragged.current && e.stopPropagation()}
      onPointerUp={(e) => {
        lift(e)
        const d = drag.current
        settle()
        // A tap: on a light, that's its own; on the floor, it picks the zone.
        if (!d || d.moved) return
        const mover = moverAt(
          e.currentTarget,
          e,
          fixtures.flatMap((f) => {
            if (!f.aim?.pose) return []
            const [x, y] = project(cam, f.aim.pose.pos as Vec)
            return [{ id: f.id, x, y }]
          }),
        )
        if (mover) {
          // Not a tap on whatever is behind it as well.
          dragged.current = true
          return onLight?.(mover)
        }
        if (onBody(e)) return
        if (held) {
          const at = pick(cam, ...toView(e), room)
          onSpot?.('down', at)
          return onSpot?.('up', at)
        }
        if (!spot && (e.target as Element).closest('[data-light]')) return
        const p = pick(cam, ...toView(e), room)
        if (p.z != null) return
        onPointer?.('down', p.x, p.y)
        onPointer?.('up', p.x, p.y)
      }}
    >
      {walls
        .filter((w) => w.far)
        .map((w, i) => (
          <polygon key={i} points={poly(cam, w.pts)} className="s3-wall" />
        ))}
      <polygon points={poly(cam, rectPts({ x0: 0, y0: 0, x1: room.width, y1: room.depth }, 0))} className="s3-floor" />
      {Array.from({ length: Math.floor(room.width) }, (_, i) => (
        <polyline
          key={`x${i}`}
          points={poly(cam, [
            [i + 1, 0, 0],
            [i + 1, room.depth, 0],
          ])}
          className="s3-grid"
        />
      ))}
      {Array.from({ length: Math.floor(room.depth) }, (_, i) => (
        <polyline
          key={`y${i}`}
          points={poly(cam, [
            [0, i + 1, 0],
            [room.width, i + 1, 0],
          ])}
          className="s3-grid"
        />
      ))}
      {room.zones.map((z) => {
        const on = selectedZones.includes(z.id)
        const color = z.color ?? '#888'
        const pts = rectPts(z.rect, z.floor)
        const [lx, ly] = project(cam, pts[0])
        return (
          <g key={z.id}>
            <polygon
              points={poly(cam, pts)}
              fill={color}
              fillOpacity={on ? 0.24 : 0.08}
              stroke={color}
              strokeOpacity={on ? 1 : 0.5}
              strokeWidth={on ? 3 : 1.5}
            />
            <text x={lx + 6} y={ly + 16} fill={color} fontSize={16} fontWeight={600}>
              {z.name}
            </text>
          </g>
        )
      })}
      {highlight.map((r, i) => (
        <polygon key={i} points={poly(cam, rectPts(r, 0.01))} className="s3-highlight" />
      ))}
      <polygon
        points={poly(cam, rectPts({ x0: 0, y0: 0, x1: room.width, y1: room.depth }, H))}
        className="s3-ceiling"
      />

      {/* Lights that stay put: the light, its beam, and the patch it makes. */}
      {fixtures.map((f, i) => {
        if (f.aim?.pose) return null
        const live = lights[i]
        const mount = f.mount
        const body = mount && project(cam, mount)
        const size = body ? Math.max(6, (cam.s * 0.12) / body[2]) : 0
        const spots = landings(f).map((p, h) => ({ p, c: live?.heads?.[h]?.c ?? live?.c }))
        return (
          <g
            key={f.id}
            data-light
            onClick={(e) => {
              // While steering, the floor is for steering, lit or not.
              if (spot && !onBody(e)) return
              e.stopPropagation()
              onLight?.(f.id)
            }}
          >
            {body &&
              spots.map(({ p, c }, h) => {
                if (!p) return null
                if (!c || c === '#000000') {
                  const [x, y] = project(cam, [p.x, p.y, 0.02])
                  return <line key={`b${h}`} x1={body[0]} y1={body[1]} x2={x} y2={y} className="s3-throw" />
                }
                const ring = circlePts(p.x, p.y, 0.02, Math.max(0.15, p.r)).map((q) => project(cam, q))
                return (
                  <polygon
                    key={`b${h}`}
                    points={outline([body, ...ring].map((q) => [q[0], q[1]]))}
                    fill={c}
                    fillOpacity={0.16}
                    pointerEvents="none"
                  />
                )
              })}
            {spots.map(({ p, c }, h) =>
              p ? (
                <polygon
                  key={h}
                  points={poly(cam, circlePts(p.x, p.y, 0.02, Math.max(0.15, p.r)))}
                  fill={c && c !== '#000000' ? c : '#333'}
                  fillOpacity={c && c !== '#000000' ? 0.45 : 0.3}
                  stroke={c && c !== '#000000' ? c : '#555'}
                />
              ) : null,
            )}
            {body && (
              <>
                <rect
                  x={body[0] - size / 2}
                  y={body[1] - size / 2}
                  width={size}
                  height={size}
                  rx={2}
                  className="s3-mover"
                />
                <text x={body[0] + size} y={body[1] + 4} fontSize={13} className="plan-label">
                  {f.name}
                </text>
              </>
            )}
          </g>
        )
      })}

      {/* Moving heads: a beam from the light to where it lands. */}
      {fixtures.map((f, i) => {
        const pose = f.aim?.pose
        if (!pose) return null
        const live = lights[i]
        const c = live?.c ?? '#000000'
        const lit = c !== '#000000' && live?.at
        const [px, py, pz] = project(cam, pose.pos as Vec)
        const size = Math.max(7, (cam.s * 0.14) / pz)
        let beam = null
        if (lit && live?.at) {
          const t: Vec = live.to ?? [live.at[0], live.at[1], live.at[2] ?? 0]
          const [tx, ty, tz] = project(cam, t)
          const w = Math.max(6, (cam.s * 0.22) / tz)
          const n = norm([-(ty - py), tx - px, 0])
          beam = (
            <g pointerEvents="none">
              <polygon
                points={`${px},${py} ${tx + n[0] * w},${ty + n[1] * w} ${tx - n[0] * w},${ty - n[1] * w}`}
                fill={c}
                fillOpacity={0.28}
              />
              <ellipse cx={tx} cy={ty} rx={w} ry={w * 0.55} fill={c} fillOpacity={0.75} />
            </g>
          )
        }
        return (
          <g key={f.id}>
            {beam}
            <g className={f.id === held ? 'held' : undefined}>
              {f.id === held && <circle cx={px} cy={py} r={size * 1.1} className="held-ring" />}
              <rect x={px - size / 2} y={py - size / 2} width={size} height={size} rx={2} className="s3-mover" />
              <text x={px + size} y={py + 4} fontSize={13} className="plan-label">
                {f.name}
              </text>
            </g>
          </g>
        )
      })}
      <Marks marks={marks} at={(m) => project(cam, [m.x, m.y, m.z ?? 0])} s={24} />
    </svg>
  )
}

/* --------------------------------------------------------------- front */

function FrontView({
  marks,
  room,
  fixtures,
  lights = [],
  spot,
  height = 'people',
  onSpot,
  onLight,
  held,
  maxHeight,
}: Props) {
  const ref = useRef<SVGSVGElement>(null)
  const drag = useRef<{ x: number; y: number; sent: StagePoint | null } | null>(null)
  const H = ceilingOf(room)
  const pad = 0.3
  const fs = Math.max(room.width, H) / 26
  // Where a front-view spot sits, front to back: the stage's middle.
  const stage = room.zones.find((z) => z.front === 'bottom') ?? room.zones[0]
  const depthAt = stage ? (stage.rect.y0 + stage.rect.y1) / 2 : room.depth / 3
  const toPoint = (e: React.PointerEvent): StagePoint => {
    const svg = ref.current!
    const pt = svg.createSVGPoint()
    pt.x = e.clientX
    pt.y = e.clientY
    const p = pt.matrixTransform(svg.getScreenCTM()!.inverse())
    const z = H - p.y
    return {
      x: Math.min(room.width, Math.max(0, p.x)),
      y: depthAt,
      z: z <= 0.1 ? (height === 'floor' ? null : 0.01) : Math.min(H, z),
    }
  }
  const sy = (z: number) => H - z
  return (
    <svg
      ref={ref}
      className="plan front"
      viewBox={`${-pad} ${-pad} ${room.width + pad * 2} ${H + pad * 2}`}
      style={{ maxHeight, touchAction: spot ? 'none' : undefined }}
      role="img"
      aria-label="The room from the audience"
      onPointerDown={(e) => {
        if (e.isPrimary) drag.current = { x: e.clientX, y: e.clientY, sent: null }
      }}
      onPointerMove={(e) => {
        const d = drag.current
        if (!d || !spot || !e.isPrimary) return
        const first = !d.sent
        // Not until it moves: it may be a tap on a light.
        if (first && Math.hypot(e.clientX - d.x, e.clientY - d.y) <= 6) return
        if (first) e.currentTarget.setPointerCapture(e.pointerId)
        d.sent = toPoint(e)
        onSpot?.(first ? 'down' : 'move', d.sent)
      }}
      onPointerCancel={() => {
        if (drag.current?.sent) onSpot?.('up', drag.current.sent)
        drag.current = null
      }}
      onPointerUp={(e) => {
        const d = drag.current
        if (!d || !e.isPrimary) return
        drag.current = null
        if (d.sent) return onSpot?.('up', toPoint(e))
        const mover = moverAt(
          e.currentTarget,
          e,
          fixtures.flatMap((f) => (f.aim?.pose ? [{ id: f.id, x: f.aim.pose.pos[0], y: sy(f.aim.pose.pos[2]) }] : [])),
        )
        if (mover) return onLight?.(mover)
        const fixed = (e.target as Element).closest('[data-fixed]')?.getAttribute('data-fixed')
        if (fixed) return onLight?.(fixed)
        if (!spot) return
        onSpot?.('down', toPoint(e))
        onSpot?.('up', toPoint(e))
      }}
    >
      <rect x={0} y={0} width={room.width} height={H} className="s3-wall" />
      <line x1={0} y1={H} x2={room.width} y2={H} className="front-floor" />
      {room.zones.map((z) => (
        <line
          key={z.id}
          x1={Math.min(z.rect.x0, z.rect.x1)}
          x2={Math.max(z.rect.x0, z.rect.x1)}
          y1={sy(z.floor) - 0.03}
          y2={sy(z.floor) - 0.03}
          stroke={z.color ?? '#888'}
          strokeWidth={0.06}
        />
      ))}
      <text x={0.08} y={fs * 1.2} fontSize={fs * 0.8} className="plan-label">
        ceiling {H.toFixed(1)} m
      </text>
      {fixtures.map((f, i) => {
        const live = lights[i]
        const c = live?.c ?? '#000000'
        const lit = c !== '#000000'
        const pose = f.aim?.pose
        if (!pose) {
          const m = f.mount
          return (
            <g key={f.id} data-fixed={f.id}>
              {landings(f).map((p, h) => {
                if (!p) return null
                const col = live?.heads?.[h]?.c ?? c
                const on = col !== '#000000'
                const r = Math.max(0.15, p.r)
                if (!on) return m && <line key={h} x1={m[0]} y1={sy(m[2])} x2={p.x} y2={H} className="plan-throw" />
                return (
                  <g key={h} pointerEvents="none">
                    {m && (
                      <polygon
                        points={`${m[0]},${sy(m[2])} ${p.x - r},${H} ${p.x + r},${H}`}
                        fill={col}
                        fillOpacity={0.2}
                      />
                    )}
                    <ellipse cx={p.x} cy={H} rx={r} ry={0.08} fill={col} fillOpacity={0.6} />
                  </g>
                )
              })}
              {m && (
                <rect x={m[0] - 0.08} y={sy(m[2]) - 0.08} width={0.16} height={0.16} rx={0.03} className="plan-mover" />
              )}
            </g>
          )
        }
        const [px, , pz] = pose.pos
        const t = live?.to ?? live?.at
        return (
          <g key={f.id}>
            {lit && t && (
              <>
                <polygon
                  points={`${px},${sy(pz)} ${t[0] - 0.15},${sy(t[2] ?? 0)} ${t[0] + 0.15},${sy(t[2] ?? 0)}`}
                  fill={c}
                  fillOpacity={0.3}
                  pointerEvents="none"
                />
                <ellipse
                  cx={t[0]}
                  cy={sy(t[2] ?? 0)}
                  rx={0.17}
                  ry={0.06}
                  fill={c}
                  fillOpacity={0.8}
                  pointerEvents="none"
                />
              </>
            )}
            {f.id === held && <circle cx={px} cy={sy(pz)} r={0.18} className="held-ring" />}
            <rect x={px - 0.1} y={sy(pz) - 0.1} width={0.2} height={0.2} rx={0.03} className="plan-mover" />
          </g>
        )
      })}
      <Marks marks={marks} at={(m) => [m.x, sy(m.z ?? 0)]} s={fs} />
    </svg>
  )
}
