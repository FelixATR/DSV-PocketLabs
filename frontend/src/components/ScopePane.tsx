import React, { useEffect, useRef, useState } from 'react';
import { useDeviceStream } from '../hooks/useDeviceStream';
import type { DeviceInfo, ScopeConfig } from '../types';

const CH_COLORS = ['#f59e0b', '#22d3ee'] as const;

const TIMEBASES_NS: { label: string; ns: number }[] = [
  { label: '200 ns/div', ns: 200 },
  { label: '500 ns/div', ns: 500 },
  { label: '1 µs/div', ns: 1_000 },
  { label: '2 µs/div', ns: 2_000 },
  { label: '5 µs/div', ns: 5_000 },
  { label: '10 µs/div', ns: 10_000 },
  { label: '50 µs/div', ns: 50_000 },
  { label: '100 µs/div', ns: 100_000 },
  { label: '200 µs/div', ns: 200_000 },
  { label: '500 µs/div', ns: 500_000 },
  { label: '1 ms/div', ns: 1_000_000 },
  { label: '2 ms/div', ns: 2_000_000 },
  { label: '5 ms/div', ns: 5_000_000 },
  { label: '10 ms/div', ns: 10_000_000 },
];

const VDIVS_MV = [10, 20, 50, 100, 200, 500, 1000, 2000];

function formatMv(mv: number): string {
  if (Math.abs(mv) >= 1000) return `${(mv / 1000).toFixed(2)} V`;
  return `${mv.toFixed(0)} mV`;
}

function formatFreq(hz: number): string {
  if (hz >= 1_000_000) return `${(hz / 1_000_000).toFixed(2)} MHz`;
  if (hz >= 1_000) return `${(hz / 1_000).toFixed(1)} kHz`;
  return `${hz.toFixed(0)} Hz`;
}

interface ScopePaneProps {
  device: DeviceInfo;
  devices?: DeviceInfo[];
  onSelectDevice?: (id: string) => void;
  compactControls?: boolean;
}

export const ScopePane: React.FC<ScopePaneProps> = ({
  device,
  devices,
  onSelectDevice,
  compactControls = false,
}) => {
  const stream = useDeviceStream(device.id);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState(0); // normalized -0.5..0.5
  const [hoverNorm, setHoverNorm] = useState<number | null>(null);
  const [viewportTick, setViewportTick] = useState(0);
  const [controlsOpen, setControlsOpen] = useState(true);
  const dragRef = useRef<{ x: number; startPan: number } | null>(null);

  useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => setViewportTick((t) => t + 1));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const info = stream.info ?? device;
  const cfg: ScopeConfig | null =
    stream.config && stream.config.type === 'scope' ? stream.config : null;

  const updateCfg = (patch: Partial<ScopeConfig>) => {
    if (!cfg) return;
    stream.sendConfig({ ...cfg, ...patch, type: 'scope' });
  };

  const updateChannel = (
    idx: 0 | 1,
    patch: Partial<ScopeConfig['channels'][0]>,
  ) => {
    if (!cfg) return;
    const next: [ScopeConfig['channels'][0], ScopeConfig['channels'][1]] = [
      { ...cfg.channels[0] },
      { ...cfg.channels[1] },
    ];
    next[idx] = { ...next[idx], ...patch };
    updateCfg({ channels: next });
  };

  useEffect(() => {
    const canvas = canvasRef.current;
    const container = containerRef.current;
    if (!canvas || !container) return;

    const dpr = window.devicePixelRatio || 1;
    const rect = container.getBoundingClientRect();
    const width = Math.max(120, Math.floor(rect.width));
    const height = Math.max(120, Math.floor(rect.height));

    if (canvas.width !== Math.floor(width * dpr) || canvas.height !== Math.floor(height * dpr)) {
      canvas.width = Math.floor(width * dpr);
      canvas.height = Math.floor(height * dpr);
    }

    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);

    // Background
    ctx.fillStyle = '#090d14';
    ctx.fillRect(0, 0, width, height);

    const divsX = 10;
    const divsY = 8;

    // Graticule grid
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let i = 1; i < divsX; i++) {
      const x = Math.round((width * i) / divsX) + 0.5;
      ctx.moveTo(x, 0);
      ctx.lineTo(x, height);
    }
    for (let j = 1; j < divsY; j++) {
      const y = Math.round((height * j) / divsY) + 0.5;
      ctx.moveTo(0, y);
      ctx.lineTo(width, y);
    }
    ctx.stroke();

    // Center crosshairs
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.32)';
    ctx.beginPath();
    ctx.moveTo(Math.round(width / 2) + 0.5, 0);
    ctx.lineTo(Math.round(width / 2) + 0.5, height);
    ctx.moveTo(0, Math.round(height / 2) + 0.5);
    ctx.lineTo(width, Math.round(height / 2) + 0.5);
    ctx.stroke();

    const frame = stream.scopeFrame;
    if (frame && cfg) {
      const pxPerDivY = height / divsY;
      const viewSpan = 1 / zoom;
      const viewStart = Math.max(0, Math.min(1 - viewSpan, 0.5 - viewSpan / 2 + pan));
      const viewEnd = viewStart + viewSpan;

      // Trigger level dashed line
      const trigCh = cfg.channels[cfg.trigger.source] ?? cfg.channels[0];
      const trigY =
        height / 2 -
        (trigCh.offset_div + cfg.trigger.level_mv / trigCh.vdiv_mv) * pxPerDivY;
      ctx.save();
      ctx.strokeStyle = 'rgba(244, 63, 94, 0.65)';
      ctx.setLineDash([5, 5]);
      ctx.beginPath();
      ctx.moveTo(0, trigY);
      ctx.lineTo(width, trigY);
      ctx.stroke();
      ctx.restore();

      // Render each analog channel using min/max decimated buckets
      for (const trace of frame.traces) {
        const chCfg = cfg.channels[trace.channel];
        if (!chCfg || !chCfg.enabled) continue;
        const color = CH_COLORS[trace.channel] ?? '#38bdf8';
        const n = trace.min_mv.length;
        if (n < 2) continue;

        const startIdx = Math.max(0, Math.floor(viewStart * (n - 1)));
        const endIdx = Math.min(n - 1, Math.ceil(viewEnd * (n - 1)));

        const mvToY = (mv: number) =>
          height / 2 - (chCfg.offset_div + mv / chCfg.vdiv_mv) * pxPerDivY;

        // Envelope fill for crisp phosphor look
        ctx.fillStyle = `${color}28`;
        ctx.beginPath();
        for (let i = startIdx; i <= endIdx; i++) {
          const u = (i / (n - 1) - viewStart) / viewSpan;
          const x = u * width;
          const y = mvToY(trace.max_mv[i]);
          if (i === startIdx) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        for (let i = endIdx; i >= startIdx; i--) {
          const u = (i / (n - 1) - viewStart) / viewSpan;
          const x = u * width;
          const y = mvToY(trace.min_mv[i]);
          ctx.lineTo(x, y);
        }
        ctx.closePath();
        ctx.fill();

        // Midline stroke
        ctx.strokeStyle = color;
        ctx.lineWidth = 1.75;
        ctx.beginPath();
        for (let i = startIdx; i <= endIdx; i++) {
          const u = (i / (n - 1) - viewStart) / viewSpan;
          const x = u * width;
          const y = mvToY((trace.min_mv[i] + trace.max_mv[i]) * 0.5);
          if (i === startIdx) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();

        // Ground reference marker on left edge
        const gndY = height / 2 - chCfg.offset_div * pxPerDivY;
        ctx.fillStyle = color;
        ctx.font = '600 10px monospace';
        ctx.fillText(`CH${trace.channel + 1}`, 6, Math.max(12, Math.min(height - 4, gndY - 3)));
      }

      // Hover crosshair
      if (hoverNorm !== null) {
        const hx = hoverNorm * width;
        ctx.strokeStyle = 'rgba(226, 232, 240, 0.5)';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(hx, 0);
        ctx.lineTo(hx, height);
        ctx.stroke();

        const relTimeNs =
          (viewStart + hoverNorm * viewSpan - 0.5) * frame.timebase_ns * divsX;
        const label =
          Math.abs(relTimeNs) >= 1_000_000
            ? `t = ${(relTimeNs / 1_000_000).toFixed(2)} ms`
            : Math.abs(relTimeNs) >= 1000
              ? `t = ${(relTimeNs / 1000).toFixed(2)} µs`
              : `t = ${relTimeNs.toFixed(0)} ns`;
        ctx.fillStyle = 'rgba(15, 23, 42, 0.88)';
        ctx.fillRect(Math.min(hx + 8, width - 115), 8, 108, 20);
        ctx.fillStyle = '#e2e8f0';
        ctx.font = '11px monospace';
        ctx.fillText(label, Math.min(hx + 14, width - 109), 22);
      }
    }

    ctx.restore();
  }, [stream.scopeFrame, cfg, zoom, pan, hoverNorm, viewportTick]);

  const showControls = !compactControls && controlsOpen;

  return (
    <section className="instrument-pane">
      <header className="pane-header">
        <div className="pane-title-group">
          <span className={`status-dot ${info.running ? 'live' : 'idle'}`} />
          {devices && onSelectDevice ? (
            <select
              className="pane-device-select"
              value={device.id}
              onChange={(e) => onSelectDevice(e.target.value)}
              aria-label="Select pane device"
            >
              {devices.map((d) => (
                <option key={d.id} value={d.id}>
                  {d.name}
                </option>
              ))}
            </select>
          ) : (
            <h2>{info.name}</h2>
          )}
          <span className="badge badge-speed">{info.usb_speed_label}</span>
          <span className="badge badge-muted">
            {stream.connected ? `${stream.fps}fps` : '...'}
          </span>
          {zoom > 1 && (
            <button
              className="btn-xs"
              onClick={() => {
                setZoom(1);
                setPan(0);
              }}
            >
              {zoom.toFixed(1)}×
            </button>
          )}
        </div>
        <div className="pane-actions">
          {!compactControls && (
            <button
              className="btn-xs"
              onClick={() => setControlsOpen((o) => !o)}
              title="Show/hide controls"
            >
              {controlsOpen ? '▴' : '⚙'}
            </button>
          )}
          <button
            className={`btn btn-sm ${info.running ? 'btn-active' : ''}`}
            onClick={() => stream.sendControl(info.running ? 'stop' : 'run')}
          >
            {info.running ? 'Stop' : 'Run'}
          </button>
          <button className="btn btn-sm" onClick={() => stream.sendControl('single')}>
            1×
          </button>
        </div>
      </header>

      {cfg && showControls && (
        <div className="control-strip">
          <label className="ctrl">
            <span>Timebase</span>
            <select
              value={cfg.timebase_ns}
              onChange={(e) => updateCfg({ timebase_ns: Number(e.target.value) })}
            >
              {TIMEBASES_NS.map((tb) => (
                <option key={tb.ns} value={tb.ns}>
                  {tb.label}
                </option>
              ))}
            </select>
          </label>

          {([0, 1] as const).map((idx) => {
            const ch = cfg.channels[idx];
            return (
              <div key={idx} className="ctrl-group" style={{ borderColor: CH_COLORS[idx] }}>
                <button
                  className={`chip ${ch.enabled ? 'chip-on' : ''}`}
                  style={ch.enabled ? { background: CH_COLORS[idx], color: '#090d14' } : undefined}
                  onClick={() => updateChannel(idx, { enabled: !ch.enabled })}
                >
                  CH{idx + 1}
                </button>
                <select
                  value={ch.vdiv_mv}
                  onChange={(e) => updateChannel(idx, { vdiv_mv: Number(e.target.value) })}
                >
                  {VDIVS_MV.map((v) => (
                    <option key={v} value={v}>
                      {v >= 1000 ? `${v / 1000} V/div` : `${v} mV/div`}
                    </option>
                  ))}
                </select>
                <button
                  className="btn-xs"
                  onClick={() =>
                    updateChannel(idx, { coupling: ch.coupling === 'DC' ? 'AC' : 'DC' })
                  }
                >
                  {ch.coupling}
                </button>
              </div>
            );
          })}

          <label className="ctrl">
            <span>Trig</span>
            <select
              value={cfg.trigger.mode === 'auto' ? 'auto' : `ch${cfg.trigger.source}`}
              onChange={(e) => {
                const v = e.target.value;
                if (v === 'auto') {
                  updateCfg({ trigger: { ...cfg.trigger, mode: 'auto' } });
                } else {
                  updateCfg({
                    trigger: {
                      ...cfg.trigger,
                      mode: 'normal',
                      source: v === 'ch1' ? 1 : 0,
                    },
                  });
                }
              }}
            >
              <option value="auto">Auto</option>
              <option value="ch0">CH1</option>
              <option value="ch1">CH2</option>
            </select>
            <select
              value={cfg.trigger.slope}
              onChange={(e) =>
                updateCfg({
                  trigger: { ...cfg.trigger, slope: e.target.value as 'rising' | 'falling' },
                })
              }
            >
              <option value="rising">↗</option>
              <option value="falling">↘</option>
            </select>
            <select
              value={cfg.trigger.level_mv}
              onChange={(e) =>
                updateCfg({
                  trigger: { ...cfg.trigger, level_mv: Number(e.target.value) },
                })
              }
              title="Trigger level"
            >
              {[-2000, -1000, -500, 0, 500, 1000, 1500, 2000].map((mv) => (
                <option key={mv} value={mv}>
                  {mv >= 1000 || mv <= -1000 ? `${(mv / 1000).toFixed(1)}V` : `${mv}mV`}
                </option>
              ))}
            </select>
          </label>

          {info.is_demo && (
            <label className="ctrl">
              <span>Demo Signal</span>
              <select
                value={cfg.demo_waveform}
                onChange={(e) => updateCfg({ demo_waveform: e.target.value })}
              >
                <option value="sine_am">AM Sine + Harmonic</option>
                <option value="square_ringing">Square + Ringing</option>
                <option value="spi_analog">SPI Analog Clock/Data</option>
                <option value="dual_chirp">Dual Chirp Sweep</option>
              </select>
            </label>
          )}
        </div>
      )}

      {stream.notice && <div className="pane-notice">{stream.notice}</div>}

      <div
        ref={containerRef}
        className="canvas-wrap"
        onWheel={(e) => {
          e.preventDefault();
          const factor = e.deltaY < 0 ? 1.25 : 0.8;
          setZoom((z) => Math.max(1, Math.min(20, z * factor)));
        }}
        onPointerDown={(e) => {
          dragRef.current = { x: e.clientX, startPan: pan };
        }}
        onPointerMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          setHoverNorm((e.clientX - rect.left) / rect.width);
          if (dragRef.current && zoom > 1) {
            const dx = (e.clientX - dragRef.current.x) / rect.width;
            setPan(Math.max(-0.5, Math.min(0.5, dragRef.current.startPan - dx / zoom)));
          }
        }}
        onPointerUp={() => {
          dragRef.current = null;
        }}
        onPointerLeave={() => {
          dragRef.current = null;
          setHoverNorm(null);
        }}
      >
        <canvas ref={canvasRef} className="waveform-canvas" />
      </div>

      <footer className="measurements-bar">
        {stream.scopeFrame?.traces.map((tr) => (
          <div key={tr.channel} className="meas-pill" style={{ borderColor: CH_COLORS[tr.channel] }}>
            <strong style={{ color: CH_COLORS[tr.channel] }}>CH{tr.channel + 1}</strong>
            <span>Vpp {formatMv(tr.measurements.vpp_mv)}</span>
            <span>Vrms {formatMv(tr.measurements.vrms_mv)}</span>
            <span>Freq {formatFreq(tr.measurements.freq_hz)}</span>
          </div>
        ))}
        <span className="hint-text">Scroll to zoom · Drag to pan</span>
      </footer>
    </section>
  );
};
