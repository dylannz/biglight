import { useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  Area,
  describeArea,
  Effect,
  EFFECTS,
  Height,
  HEIGHTS,
  Look,
  lookBackground,
  newId,
  newLayer,
  Part,
  PARTS,
  Plan as PlanResult,
  Rect,
  sameArea,
  throttle,
  zoneRects,
} from "./api";
import { Plan, PointerKind } from "./Plan";
import { useLights } from "./store";
import { ColorPicker, Sheet, Slider, SWATCHES } from "./ui";

const PAINT_EFFECTS: Effect[] = [
  "solid",
  "chase",
  "fade",
  "pulse",
  "sparkle",
  "rainbow",
];

/** The screen people actually use. */
export function Run({ openSetup }: { openSetup: () => void }) {
  const { state, frame, say, save } = useLights();
  const [master, setMaster] = useState<number | null>(null);
  const sendMaster = useMemo(
    () => throttle((v: number) => api.master(v), 60),
    [],
  );

  // Painting: a look being built by tapping areas and colours, not saved yet.
  const [scratch, setScratch] = useState<Look | null>(null);
  const [zones, setZones] = useState<string[]>([]);
  const [part, setPart] = useState<Part | null>(null);
  const [box, setBox] = useState<Rect | null>(null);
  const [effect, setEffect] = useState<Effect>("solid");
  const [height, setHeight] = useState<Height>("people");
  const [spot, setSpot] = useState(false);
  const [picking, setPicking] = useState(false);
  const [plan, setPlan] = useState<PlanResult | null>(null);
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const sendSpot = useMemo(
    () => throttle((l: Look) => api.tryLook(l, 0), 50),
    [],
  );

  const blackout = frame?.blackout ?? false;
  const painted = scratch && !frame?.look_id;
  useEffect(() => {
    if (frame?.look_id) setScratch(null);
  }, [frame?.look_id]);

  if (!state) return null;
  const { room, fixtures, looks } = state.show;
  const area: Area = box ? { zones: [], rect: box } : { zones, part };
  const placed = fixtures.some((f) => f.place || f.aim?.pose);
  const movers = fixtures.filter((f) => f.aim?.pose).length;

  const base = (): Look => {
    if (scratch) return scratch;
    const active = looks.find((l) => l.id === frame?.look_id);
    return {
      id: "",
      name: "Painted",
      layers: active ? structuredClone(active.layers) : [],
    };
  };

  const show = async (look: Look, fade = 600) => {
    setScratch(look);
    api.tryLook(look, fade).catch((e) => say(e.message));
    setPlan(await api.plan(look).catch(() => null));
  };

  const paint = (color: string, fx = effect) => {
    const look = base();
    const layer = {
      ...newLayer([color], area),
      effect: fx,
      motion: fx === "solid" ? ("still" as const) : ("sweep" as const),
      height,
    };
    if (!area.zones.length && !area.part && !area.rect) look.layers = [layer];
    else
      look.layers = [
        ...look.layers.filter((l) => !sameArea(l.area, area)),
        layer,
      ];
    show(look);
  };

  const changeEffect = (fx: Effect) => {
    setEffect(fx);
    const look = base();
    const layer = look.layers.find((l) => sameArea(l.area, area));
    if (layer) {
      layer.effect = fx;
      layer.motion = fx === "solid" ? "still" : "sweep";
      show(look);
    }
  };

  const changeHeight = (h: Height) => {
    setHeight(h);
    const look = base();
    const layer = look.layers.find((l) => sameArea(l.area, area));
    if (layer) {
      layer.height = h;
      show(look);
    }
  };

  const spotAt = (x: number, y: number, kind: PointerKind) => {
    const look = base();
    const s = 0.25;
    const layer = {
      ...newLayer(["#ffffff"], {
        zones: [],
        rect: { x0: x - s, y0: y - s, x1: x + s, y1: y + s },
      }),
      lights: "movers" as const,
    };
    look.layers = [
      ...look.layers.filter((l) => l.lights !== "movers" || !l.area.rect),
      layer,
    ];
    setScratch(look);
    if (kind === "up") show(look, 0);
    else sendSpot(look);
  };

  const onPlan = (kind: PointerKind, x: number, y: number) => {
    if (spot) return spotAt(x, y, kind);
    if (kind === "down") drag.current = { x, y, moved: false };
    const d = drag.current;
    if (!d) return;
    if (kind === "move" && Math.hypot(x - d.x, y - d.y) > 0.4) {
      d.moved = true;
      setBox({ x0: d.x, y0: d.y, x1: x, y1: y });
    }
    if (kind === "up") {
      drag.current = null;
      if (!d.moved) {
        // A tap: pick the zone under the finger.
        const z = room.zones.find((z) => {
          const r = z.rect;
          return (
            x >= Math.min(r.x0, r.x1) &&
            x <= Math.max(r.x0, r.x1) &&
            y >= Math.min(r.y0, r.y1) &&
            y <= Math.max(r.y0, r.y1)
          );
        });
        setBox(null);
        if (z)
          setZones((zs) =>
            zs.includes(z.id) ? zs.filter((id) => id !== z.id) : [...zs, z.id],
          );
      }
    }
  };

  const layerPlan = (() => {
    if (!scratch || !plan) return null;
    const i = scratch.layers.findIndex((l) => sameArea(l.area, area));
    return i >= 0 ? plan.layers[i] : null;
  })();

  const saveScratch = async () => {
    if (!scratch) return;
    const name = prompt("Name this look");
    if (!name) return;
    const id = newId();
    const ok = await save((s) => void s.looks.push({ ...scratch, id, name }));
    if (ok) {
      say(`Saved "${name}"`);
      api.go(id);
    }
  };

  return (
    <div className="run">
      <header className="top">
        <Status />
        <button className="ghost icon" onClick={openSetup} aria-label="Set up">
          ⚙︎ Setup
        </button>
      </header>

      <div className={`run-main ${fixtures.length ? "split" : ""}`}>
        {fixtures.length === 0 ? (
          <button className="empty" onClick={openSetup}>
            <b>No lights set up yet</b>
            <span>Tap here to add your lights - it takes a minute.</span>
          </button>
        ) : (
          <div className="run-plan">
            <Plan
              room={room}
              fixtures={fixtures}
              lights={frame?.lights}
              selectedZones={box ? [] : zones}
              highlight={spot ? [] : zoneRects(area, room)}
              onPointer={onPlan}
              maxHeight="var(--plan-max)"
            />
            {!placed && (
              <p className="hint center">
                Place your lights on the room plan (Setup → Lights) to light
                just part of the room.
              </p>
            )}
          </div>
        )}

        <div className="run-side">
          {fixtures.length > 0 && (
            <div className="paint">
              <div className="chips scroll">
                <button
                  className={`chip ${!spot && zones.length === 0 && !box ? "on" : ""}`}
                  onClick={() => {
                    setSpot(false);
                    setZones([]);
                    setBox(null);
                  }}
                >
                  Everywhere
                </button>
                {room.zones.map((z) => (
                  <button
                    key={z.id}
                    className={`chip ${!spot && !box && zones.includes(z.id) ? "on" : ""}`}
                    style={{ borderColor: z.color ?? undefined }}
                    onClick={() => {
                      setSpot(false);
                      setBox(null);
                      setZones((zs) =>
                        zs.includes(z.id)
                          ? zs.filter((id) => id !== z.id)
                          : [...zs, z.id],
                      );
                    }}
                  >
                    {z.name}
                  </button>
                ))}
                {movers > 0 && (
                  <button
                    className={`chip spot ${spot ? "on" : ""}`}
                    onClick={() => setSpot(!spot)}
                  >
                    ◎ Follow spot
                  </button>
                )}
              </div>
              {spot ? (
                <p className="hint center">
                  Touch the plan and drag - the moving heads follow your finger.
                </p>
              ) : (
                <>
                  <div className="chips scroll small">
                    {PARTS.map((p) => (
                      <button
                        key={p.name}
                        className={`chip ${!box && (part ?? null) === p.id ? "on" : ""}`}
                        onClick={() => {
                          setBox(null);
                          setPart(p.id);
                        }}
                      >
                        {p.name}
                      </button>
                    ))}
                  </div>
                  <div className="where">
                    <b>{describeArea(area, room)}</b>
                    {layerPlan && (
                      <PlanNote
                        used={layerPlan.used}
                        skipped={layerPlan.skipped}
                      />
                    )}
                  </div>
                  <div className="swatch-row">
                    {SWATCHES.map(([name, hex]) => (
                      <button
                        key={hex}
                        className="swatch"
                        style={{ background: hex }}
                        onClick={() => paint(hex)}
                      >
                        <span>{name}</span>
                      </button>
                    ))}
                    <button
                      className="swatch more"
                      onClick={() => setPicking(true)}
                    >
                      <span>More…</span>
                    </button>
                    <button
                      className="swatch off"
                      onClick={() => paint("#000000", "solid")}
                    >
                      <span>Off</span>
                    </button>
                  </div>
                  {movers > 0 && (
                    <HeightButtons value={height} onChange={changeHeight} />
                  )}
                  <div className="chips scroll small">
                    {PAINT_EFFECTS.map((fx) => (
                      <button
                        key={fx}
                        className={`chip ${effect === fx ? "on" : ""}`}
                        onClick={() => changeEffect(fx)}
                      >
                        {EFFECTS.find((e) => e.id === fx)?.name}
                      </button>
                    ))}
                  </div>
                </>
              )}
              {painted && (
                <div className="buttons">
                  <button onClick={saveScratch}>Save as a look</button>
                  <button
                    onClick={() => show({ id: "", name: "Off", layers: [] })}
                  >
                    Clear
                  </button>
                </div>
              )}
            </div>
          )}

          <h3>Looks</h3>
          <div className="looks">
            {looks.map((look) => {
              const on = frame?.look_id === look.id && !blackout;
              return (
                <button
                  key={look.id}
                  className={`look ${on ? "on" : ""}`}
                  style={{ background: lookBackground(look) }}
                  onClick={() => api.go(look.id).catch((e) => say(e.message))}
                >
                  <span className="look-name">{look.name}</span>
                  {look.layers.length === 1 &&
                    look.layers[0].effect !== "solid" && (
                      <span className="look-effect">
                        {
                          EFFECTS.find((e) => e.id === look.layers[0].effect)
                            ?.name
                        }
                      </span>
                    )}
                  {look.layers.length > 1 && (
                    <span className="look-effect">
                      {look.layers.length} parts
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        </div>
      </div>

      <footer className="controls">
        <Slider
          tall
          label="Brightness"
          value={master ?? frame?.master ?? 1}
          onChange={(v) => {
            setMaster(v);
            sendMaster(v);
          }}
          onDone={() => setTimeout(() => setMaster(null), 300)}
          color="linear-gradient(90deg,#3a3a48,#fff3d6)"
        />
        <button
          className={`blackout ${blackout ? "on" : ""}`}
          onClick={() => api.blackout(!blackout)}
        >
          {blackout ? "Lights on" : "Blackout"}
        </button>
      </footer>

      {picking && (
        <Sheet title="Pick a colour" onClose={() => setPicking(false)}>
          <PickAndPaint onPick={(hex) => paint(hex)} />
        </Sheet>
      )}
    </div>
  );
}

/** Floor / People / In the air: how high the moving heads aim. */
export function HeightButtons({
  value,
  onChange,
}: {
  value: Height;
  onChange: (h: Height) => void;
}) {
  return (
    <div className="heights" role="group" aria-label="Moving heads point at">
      {HEIGHTS.map((h) => (
        <button
          key={h.id}
          className={value === h.id ? "on" : ""}
          onClick={() => onChange(h.id)}
        >
          <span aria-hidden="true">{h.icon}</span>
          {h.name}
        </button>
      ))}
    </div>
  );
}

function PickAndPaint({ onPick }: { onPick: (hex: string) => void }) {
  const [color, setColor] = useState("#ffb46b");
  const send = useMemo(() => throttle(onPick, 120), [onPick]);
  return (
    <ColorPicker
      value={color}
      onChange={(hex) => {
        setColor(hex);
        send(hex);
      }}
    />
  );
}

export function PlanNote({
  used,
  skipped,
}: {
  used: PlanResult["layers"][0]["used"];
  skipped: PlanResult["layers"][0]["skipped"];
}) {
  const cant = skipped.filter((s) => s.why === "colour" || s.why === "reach");
  return (
    <span className="plan-note">
      {used.length === 0 ? (
        <span className="warn">No lights can do this here</span>
      ) : (
        <span>
          {used.length} light{used.length > 1 ? "s" : ""}
          {used.some((u) => u.note === "aimed here") && " (incl. moving heads)"}
        </span>
      )}
      {cant.length > 0 && (
        <span className="dim">
          {" "}
          · {cant.map((c) => c.name).join(", ")} can't{" "}
          {cant[0].why === "reach" ? "reach" : "make that colour"}
        </span>
      )}
    </span>
  );
}

function Status() {
  const { frame, online, state } = useLights();
  const output = frame?.output ?? state?.output;
  if (!online)
    return <span className="status bad">● Not connected to the light box</span>;
  if (!output?.connected)
    return (
      <span className="status warn">
        ● {output?.problem ?? "No DMX interface"}
      </span>
    );
  return <span className="status ok">● Lights connected</span>;
}
