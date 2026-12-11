# Glance mode (second monitor)

Glance mode is the default live layout for an at-a-glance read while gaming. Investigator charts, maps, and controls stay under **Full session details**.

## Layout (top to bottom)

1. **Health strip** — `OK` / `WATCH` / `SPIKE`, match status, recording duration.
2. **Spike banner** (sticky up to 45s) — last loss-related event with timestamp; dismissible.
3. **Game row** — large **packet loss %** and **latency** (OCR when enabled).
4. **Path row** — Router · ISP · Public each `OK` / `Degraded` / `Down` / `No data` (15s window).
5. **Server row** — headline server RTT (existing priority chain) and `ip:port`.
6. **Recent signals** — up to three loss- or probe-related session notes.

## Health rules (15s path window unless noted)

| State | When |
|-------|------|
| **SPIKE** | Active probe burst; or game loss &gt; 0% (OCR, ~6s fresh); or router **and** public both **Down**; or any two path segments **Down**. |
| **WATCH** | Match uncertain; no server yet; any path **Degraded**/**Down**; or game telemetry present without SPIKE. |
| **OK** | Server confirmed, match not uncertain, all path lights **OK** or **No data** only with no game loss. |

### Path lights (per segment)

- **OK** — 0 misses in window.
- **Degraded** — some misses, below ⅔ of samples.
- **Down** — misses ≥ ⅔ of samples (minimum 1 sample).
- **No data** — 0 samples.

## Glance sizes

| Size | Use |
|------|-----|
| **Full** | Large typography; fills the window for a second monitor. |
| **Compact** | Single essentials bar (health, ping, loss, path lights, server RTT, Finish). Hides nav and footer. |
| **Minimized** | Thinnest strip for corner overlay while playing. **Expand** / **Bar** / **Finish** on the bar. |

Persisted in `work/packetboss-glance-density.txt` (`full` default). Switch during a live session via **Glance size** on the full layout or the bar buttons.

## Settings

- **Glance layout (second monitor)** — `work/packetboss-glance-mode.txt` (`true` default).
- Disable to restore the full live dashboard.