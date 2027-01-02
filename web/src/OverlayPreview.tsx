import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { CompanionAvatar } from "./components/Mascot";

/**
 * Dev-only page at `#overlay-preview`: a 3D phone and desktop mock that places
 * the real overlays at the coordinates the native shells use, so placement can
 * be judged before a build.
 */

const DEVICES = {
  pixel: { label: "Pixel 7 · 390×844 dp", w: 390, h: 844, dpr: 2.6 },
  compact: { label: "Android 8 kecil · 360×740 dp", w: 360, h: 740, dpr: 2 },
  tablet: { label: "Tablet · 800×1280 dp", w: 800, h: 1280, dpr: 1.5 },
} as const;

type DeviceKey = keyof typeof DEVICES;
type Scene = "android" | "windows" | "inapp";
type Presence = "idle" | "working" | "thinking" | "attention";

const STATES: Array<{ key: Presence; label: string; step: string }> = [
  { key: "idle", label: "Diam", step: "" },
  { key: "working", label: "Bekerja", step: "Menulis laporan" },
  { key: "thinking", label: "Berpikir", step: "Membaca 3 berkas" },
  { key: "attention", label: "Perlu review", step: "Setujui tulis berkas" },
];

const DESKTOP = { w: 1280, h: 800, winW: 300, winH: 132 };

export function OverlayPreview() {
  const [scene, setScene] = useState<Scene>("android");
  const [device, setDevice] = useState<DeviceKey>("pixel");
  const [presence, setPresence] = useState<Presence>("working");
  const [appInFront, setAppInFront] = useState(false);
  const [guides, setGuides] = useState(true);
  const [rot, setRot] = useState({ x: -3, y: -15 });
  const [phonePos, setPhonePos] = useState({ x: 16, y: 180 });
  const [deskPos, setDeskPos] = useState({
    x: DESKTOP.w - 316,
    y: DESKTOP.h - 220,
  });
  const [size, setSize] = useState({ w: 64, h: 64 });

  const screen = DEVICES[device];
  const scale = Math.min(1, 700 / screen.h);
  const deskScale = 0.54;
  const pillRef = useRef<HTMLDivElement | null>(null);
  const drag = useRef<{ x: number; y: number; s: number } | null>(null);
  const spin = useRef<{ x: number; y: number; rx: number; ry: number } | null>(null);

  const step = STATES.find((entry) => entry.key === presence)?.step ?? "";

  // The phone is laid out in dp (1 CSS px = 1 dp) and scaled by transform, so
  // offsetWidth is already the size the native window would use.
  useLayoutEffect(() => {
    const node = pillRef.current;
    if (!node) return;
    setSize({
      w: Math.max(64, node.offsetWidth),
      h: Math.max(64, node.offsetHeight),
    });
  }, [presence, scene, device]);

  // A tap on the background spins the mock so the overlay can be seen in place.
  useEffect(() => {
    const move = (event: PointerEvent) => {
      const state = spin.current;
      if (!state) return;
      setRot({
        x: Math.max(-32, Math.min(24, state.rx - (event.clientY - state.y) * 0.18)),
        y: Math.max(-48, Math.min(48, state.ry + (event.clientX - state.x) * 0.22)),
      });
    };
    const up = () => {
      spin.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
  }, []);

  const startDrag = useCallback(
    (event: React.PointerEvent, kind: "phone" | "desktop") => {
      event.stopPropagation();
      drag.current = {
        x: event.clientX,
        y: event.clientY,
        s: kind === "phone" ? scale : deskScale,
      };
      (event.target as HTMLElement).setPointerCapture?.(event.pointerId);
    },
    [scale],
  );

  const moveDrag = useCallback(
    (event: React.PointerEvent, kind: "phone" | "desktop") => {
      const state = drag.current;
      if (!state) return;
      const dx = (event.clientX - state.x) / state.s;
      const dy = (event.clientY - state.y) / state.s;
      state.x = event.clientX;
      state.y = event.clientY;
      if (kind === "phone") {
        setPhonePos((current) => ({
          x: Math.round(Math.max(0, Math.min(screen.w - size.w, current.x + dx))),
          y: Math.round(Math.max(0, Math.min(screen.h - size.h, current.y + dy))),
        }));
      } else {
        setDeskPos((current) => ({
          x: Math.round(Math.max(0, Math.min(DESKTOP.w - DESKTOP.winW, current.x + dx))),
          y: Math.round(Math.max(0, Math.min(DESKTOP.h - DESKTOP.winH, current.y + dy))),
        }));
      }
    },
    [screen.h, screen.w, size.h, size.w],
  );

  const endDrag = () => {
    drag.current = null;
  };

  const snap = (where: "default" | "tr" | "mr" | "bl" | "br") => {
    const gap = 16;
    const nav = 96;
    const next = {
      default: { x: 16, y: 180 },
      tr: { x: screen.w - size.w - gap, y: 180 },
      mr: { x: screen.w - size.w, y: Math.round(screen.h / 2 - size.h / 2) },
      bl: { x: gap, y: screen.h - size.h - nav },
      br: { x: screen.w - size.w - gap, y: screen.h - size.h - nav },
    }[where];
    setPhonePos(next);
  };

  const hidden = scene === "android" && appInFront;

  return (
    <div className="ovp">
      <header className="ovp-head">
        <span className="ovp-eyebrow">Axo · Exelyn Research</span>
        <h1>Pratinjau overlay</h1>
        <p>
          Posisi di bawah ini memakai angka asli dari kode: bubble Android 64 dp di 16 dp /
          180 dp, jendela desktop 300 × 132 di kanan bawah. Geser bubble untuk mencoba, geser
          latar untuk memutar tampilan 3D.
        </p>
        <div className="ovp-links">
          <a href="#chat">Buka aplikasi →</a>
          <a href="#call-preview">Layar panggilan →</a>
          <a href="#tone-preview">Nada dering →</a>
        </div>
      </header>

      <div className="ovp-body">
        <div
          className="ovp-stage"
          onPointerDown={(event) => {
            spin.current = {
              x: event.clientX,
              y: event.clientY,
              rx: rot.x,
              ry: rot.y,
            };
          }}
        >
          <div
            className="ovp-3d"
            style={{ transform: `rotateX(${rot.x}deg) rotateY(${rot.y}deg)` }}
          >
            {scene === "windows" ? (
              <div className="ovp-scale" style={{ zoom: deskScale }}>
                <div className="ovp-desktop" style={{ width: DESKTOP.w, height: DESKTOP.h }}>
                  <div className="ovp-desk-wall" />
                  <div className="ovp-desk-window" style={{ left: 90, top: 70, width: 520, height: 360 }}>
                    <span>Dokumen · Q4.docx</span>
                  </div>
                  <div className="ovp-desk-window" style={{ left: 640, top: 150, width: 470, height: 300 }}>
                    <span>Browser</span>
                  </div>
                  <div className="ovp-desk-taskbar">
                    <i />
                    <i />
                    <i />
                    <span>9:41</span>
                  </div>

                  <div
                    className="ovp-win"
                    style={{ left: deskPos.x, top: deskPos.y, width: DESKTOP.winW, height: DESKTOP.winH }}
                    onPointerDown={(event) => startDrag(event, "desktop")}
                    onPointerMove={(event) => moveDrag(event, "desktop")}
                    onPointerUp={endDrag}
                  >
                    <span className="ovp-win-tag">always on top · 300 × 132</span>
                    <div className="ovp-win-inner">
                      <span className="ovp-mascot">
                        <CompanionAvatar alive={presence !== "idle"} working={presence !== "idle"} />
                      </span>
                      <div className="ovp-bubble">
                        <strong>Axo</strong>
                        <span className={presence === "attention" ? "attention" : ""}>
                          {presence === "idle" ? "Tap to chat" : step}
                        </span>
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            ) : (
              <div className="ovp-scale" style={{ zoom: scale }}>
                <div
                  className="ovp-phone"
                  style={{ width: screen.w + 24, height: screen.h + 24 }}
                >
                  <div className="ovp-screen" style={{ width: screen.w, height: screen.h }}>
                    {scene === "android" ? (
                      <>
                        <div className="ovp-wall" />
                        <div className="ovp-status">
                          <span>9:41</span>
                          <span className="ovp-status-icons">
                            <i />
                            <i />
                            <i />
                          </span>
                        </div>
                        <div className="ovp-appgrid">
                          {Array.from({ length: 20 }).map((_, index) => (
                            <span key={index} style={{ opacity: 0.14 + (index % 5) * 0.05 }} />
                          ))}
                        </div>
                        <div className="ovp-dock">
                          <i />
                          <i />
                          <i />
                          <i />
                        </div>
                        <div className="ovp-nav" />

                        {guides ? (
                          <>
                            <span className="ovp-guide v" style={{ left: 16 }} data-label="16dp" />
                            <span
                              className="ovp-guide v"
                              style={{ right: 16 }}
                              data-label="16dp"
                            />
                            <span className="ovp-guide h" style={{ top: 24 }} data-label="status 24dp" />
                            <span
                              className="ovp-guide h"
                              style={{ bottom: 24 }}
                              data-label="gesture 24dp"
                            />
                          </>
                        ) : null}

                        {hidden ? (
                          <div className="ovp-hidden">
                            Axo sedang di depan — bubble disembunyikan
                            <br />
                            <code>appInForeground = true</code>
                          </div>
                        ) : (
                          <div
                            ref={pillRef}
                            className={`ovp-pill${presence === "idle" ? " idle" : ""}${
                              presence === "attention" ? " attention" : ""
                            }`}
                            style={{ left: phonePos.x, top: phonePos.y }}
                            onPointerDown={(event) => startDrag(event, "phone")}
                            onPointerMove={(event) => moveDrag(event, "phone")}
                            onPointerUp={endDrag}
                          >
                            <span className="ovp-disc">
                              <CompanionAvatar alive={presence !== "idle"} working={presence !== "idle"} />
                            </span>
                            {presence !== "idle" ? <span className="ovp-label">{step}</span> : null}
                          </div>
                        )}
                      </>
                    ) : (
                      <>
                        <div className="ovp-app-bg" />
                        <div className="ovp-app-head">
                          <span className="ovp-app-dot" />
                          <strong>Chat</strong>
                        </div>
                        <div className="ovp-thread">
                          <div className="ovp-msg them">Halo, ada tiga berkas menunggu.</div>
                          <div className="ovp-msg me">Ringkas yang paling panjang ya.</div>
                          <div className="ovp-msg them">Siap. Saya tulis ringkasannya sekarang.</div>
                        </div>
                        <div className="ovp-callpill">
                          <span className="ovp-callpill-disc">
                            <CompanionAvatar alive working />
                          </span>
                          <span className="ovp-callpill-text">
                            <strong>Axo</strong>
                            <em>00:12 · terhubung</em>
                          </span>
                          <span className="ovp-callpill-btn" />
                          <span className="ovp-callpill-btn end" />
                        </div>
                        <div className="ovp-composer">Tulis pesan…</div>
                        <div className="ovp-tabs">
                          <i />
                          <i />
                          <i />
                          <i />
                          <i />
                        </div>
                      </>
                    )}
                  </div>
                  <span className="ovp-notch" />
                </div>
              </div>
            )}
          </div>
        </div>

        <aside className="ovp-panel">
          <div className="ovp-tabs-row">
            {(
              [
                ["android", "Android"],
                ["windows", "Windows"],
                ["inapp", "Dalam app"],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                data-active={scene === key}
                onClick={() => setScene(key)}
              >
                {label}
              </button>
            ))}
          </div>

          {scene !== "inapp" ? (
            <>
              <div className="ovp-field">
                <span>Keadaan Axo</span>
                <div className="ovp-chips">
                  {STATES.map((entry) => (
                    <button
                      key={entry.key}
                      type="button"
                      data-active={presence === entry.key}
                      onClick={() => setPresence(entry.key)}
                    >
                      {entry.label}
                    </button>
                  ))}
                </div>
              </div>
            </>
          ) : null}

          {scene === "android" ? (
            <>
              <div className="ovp-field">
                <span>Perangkat</span>
                <div className="ovp-chips">
                  {(Object.keys(DEVICES) as DeviceKey[]).map((key) => (
                    <button
                      key={key}
                      type="button"
                      data-active={device === key}
                      onClick={() => setDevice(key)}
                    >
                      {DEVICES[key].label.split(" · ")[0]}
                    </button>
                  ))}
                </div>
              </div>

              <div className="ovp-field">
                <span>Posisi cepat</span>
                <div className="ovp-chips">
                  <button type="button" onClick={() => snap("default")}>
                    Default 16·180
                  </button>
                  <button type="button" onClick={() => snap("tr")}>
                    Kanan atas
                  </button>
                  <button type="button" onClick={() => snap("mr")}>
                    Tengah kanan
                  </button>
                  <button type="button" onClick={() => snap("bl")}>
                    Kiri bawah
                  </button>
                  <button type="button" onClick={() => snap("br")}>
                    Kanan bawah
                  </button>
                </div>
              </div>

              <label className="ovp-toggle">
                <input
                  type="checkbox"
                  checked={appInFront}
                  onChange={(event) => setAppInFront(event.target.checked)}
                />
                Axo sedang di depan (bubble disembunyikan)
              </label>
            </>
          ) : null}

          <label className="ovp-toggle">
            <input
              type="checkbox"
              checked={guides}
              onChange={(event) => setGuides(event.target.checked)}
            />
            Tampilkan garis safe-area
          </label>

          <div className="ovp-field">
            <span>Putar tampilan</span>
            <div className="ovp-chips">
              <button type="button" onClick={() => setRot({ x: 0, y: 0 })}>
                Depan
              </button>
              <button type="button" onClick={() => setRot({ x: -3, y: -15 })}>
                Miring
              </button>
              <button type="button" onClick={() => setRot({ x: -6, y: 26 })}>
                Miring kanan
              </button>
            </div>
          </div>

          <div className="ovp-readout">
            {scene === "inapp" ? (
              <>
                <div>
                  <span>atas</span>
                  <strong>10px</strong>
                </div>
                <div>
                  <span>+ safe-area</span>
                  <strong>tengah</strong>
                </div>
                <div>
                  <span>lebar</span>
                  <strong>isi</strong>
                </div>
              </>
            ) : scene === "windows" ? (
              <>
                <div>
                  <span>x</span>
                  <strong>{deskPos.x}px</strong>
                </div>
                <div>
                  <span>y</span>
                  <strong>{deskPos.y}px</strong>
                </div>
                <div>
                  <span>jendela</span>
                  <strong>
                    {DESKTOP.winW}×{DESKTOP.winH}
                  </strong>
                </div>
              </>
            ) : (
              <>
                <div>
                  <span>x</span>
                  <strong>{phonePos.x}dp</strong>
                </div>
                <div>
                  <span>y</span>
                  <strong>{phonePos.y}dp</strong>
                </div>
                <div>
                  <span>bubble</span>
                  <strong>
                    {size.w}×{size.h}dp
                  </strong>
                </div>
              </>
            )}
          </div>

          <p className="ovp-note">
            {scene === "windows"
              ? `Posisi awal: x = lebar monitor − 316, y = tinggi monitor − 220. Jendela transparan, tanpa dekorasi, selalu di atas.`
              : scene === "android"
                ? `Android menyimpan posisi dalam piksel: ${Math.round(phonePos.x * screen.dpr)}×${Math.round(
                    phonePos.y * screen.dpr,
                  )} px pada density ${screen.dpr}. Lebar jendela minimal 64 dp walau bubble terlihat 54 dp.`
                : `Pil panggilan ini bagian dari aplikasi, bukan overlay sistem: posisinya top: 10px + safe-area, di tengah.`}
          </p>
        </aside>
      </div>

      <section className="ovp-legend">
        <h2>Di mana saja overlay-nya</h2>
        <table>
          <thead>
            <tr>
              <th>Overlay</th>
              <th>Tempat</th>
              <th>Posisi &amp; ukuran</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>Bubble companion (Android)</td>
              <td>
                <code>AxoOverlayService.kt</code>
              </td>
              <td>64 dp, default 16 dp / 180 dp, hanya saat Axo di belakang</td>
            </tr>
            <tr>
              <td>Jendela companion (Windows)</td>
              <td>
                <code>src-tauri/src/overlay.rs</code>
              </td>
              <td>300 × 132, kanan bawah, always-on-top, transparan</td>
            </tr>
            <tr>
              <td>Pil panggilan (dalam app)</td>
              <td>
                <code>.call-pill</code> di <code>call.css</code>
              </td>
              <td>Atas tengah, 10 px + safe-area, lebar mengikuti isi</td>
            </tr>
            <tr>
              <td>Layar panggilan penuh</td>
              <td>
                <code>VoiceCall.tsx</code>
              </td>
              <td>Menutup seluruh layar, 5 tombol kontrol di bawah</td>
            </tr>
            <tr>
              <td>Drawer riwayat &amp; popover mode</td>
              <td>
                <code>HistoryDrawer.tsx</code>, <code>ModePopover.tsx</code>
              </td>
              <td>Drawer dari kiri, popover menempel di tombolnya</td>
            </tr>
          </tbody>
        </table>
      </section>
    </div>
  );
}

export function isOverlayPreview() {
  if (!import.meta.env.DEV) return false;
  return window.location.hash.replace("#", "").split("?")[0] === "overlay-preview";
}
