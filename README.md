# biglight

Dead-simple DMX lighting you run from a phone or iPad.

- **Run the lights:** open `http://ace.local`, tap a look. Brightness slider and Blackout at the bottom. That's it.
- **Add lights:** Setup → Lights → Add lights. Pick the kind, say how many, and it tells you what address to set on
  each one. Not sure what kind it is? "Work it out for me" lights one channel at a time and asks what happened.
- **Match colours:** Setup → Lights → a light → Match colours. Turn down whatever colour is too strong until its
  white matches the others.

On an iPhone or iPad: open the address in Safari → Share → **Add to Home Screen**. It then opens like an app.

## How it fits together

| | |
|---|---|
| `src/` | Rust server: DMX output (`dmx.rs`), show model (`show.rs`), render engine (`engine.rs`), API (`api.rs`) |
| `profiles/builtin.json` | The light types that ship with it |
| `web/` | The phone app (React + Vite) |
| `deploy/` | systemd user service and the script ace runs to update itself |

Looks are colours plus an effect, never raw channels, so one "Warm" button works on every kind of light on the chain.
On the control screen colour, movement, shape and effect are separate rows, each changing only its own thing; the five
scenes (`SCENES` in `web/src/Run.tsx`) set all of them at once.

The engine splits each colour into whatever channels a light has (RGB, RGBW, amber, plain dimmer…), about 40 times a
second, and sends it through an **Enttec DMX USB Pro–compatible** interface (Enttec Pro, DMXking ultraDMX). The
interface is found automatically and picked up again after a replug.

The show (lights, looks, light types) lives on ace in `~/biglight-data/show.json`. That folder is its own git repo
and every change from a phone is committed there, so any setup can be rolled back.

## Working on it

Code is written on the Mac and committed here; ace only ever pulls from GitHub.

```bash
cargo run                              # server on :8080, data in ./data
cd web && npm install && npm run dev   # app with hot reload, proxies /api to :8080
cargo test
```

Deploy (push, then ace pulls, builds and restarts):

```bash
./deploy.sh
```

On ace: `systemctl --user status biglight`, logs with `journalctl --user -u biglight -f`.

### ace

Ubuntu, `192.168.0.52`, user `dylan`. One-time setup already done: build tools, Node, `dialout` group (for the USB
interface), lingering (service runs without anyone logged in), unprivileged port 80, avahi for `ace.local`, ufw open
on 80 and 5353/udp.

### The status display

`http://ace.local/display` (or Status display in the control screen's menu) shows everything the lights are doing and
why, and can't change any of it: the look and its layers, each light's colour, aim and DMX values, what's overriding
the look, and what just changed.

At ace's keyboard, logged in, `biglight-screen` fills its monitor with it, and `biglight-screen controls` with the
control screen instead. Leave with `Alt`+`Esc`, or `biglight-screen stop` from anywhere. It needs `cage` and
`chromium`, and says how to install them if they're missing.

## Following the music

The box can keep the lights in time with a kick drum it hears on its audio
input: press the microphone by the tempo. It listens with `arecord`, so the box
needs `alsa-utils`, and its user must be in the `audio` group. `BIGLIGHT_MIC`
picks another ALSA device (the default is `plughw:0,0`).
