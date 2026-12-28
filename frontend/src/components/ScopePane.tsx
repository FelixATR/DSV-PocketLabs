import React, { useEffect, useRef, useState } from 'react';
import { useDeviceStream } from '../hooks/useDeviceStream';
import type { DeviceInfo, ScopeConfig } from '../types';
import { ControlPad } from './ControlPad';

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
  const [pan, setPan] = useState(0); // normalized offset
  const [hoverNorm, setHoverNorm] = useState<number | null>(null);
  const [viewportTick, setViewportTick] = useState(0);
  const [controlsOpen, setControlsOpen] = useState(true);
  const [padOpen, setPadOpen] = useState(
    () => typeof window !== 'undefined' && window.innerWidth >= 960,
  );
  const [activeCh, setActiveCh] = useState<0 | 1>(0);
  const [traceWidth, setTraceWidth] = useState(1.8);
  const [showFft, setShowFft] = useState(false);
  const [fftLog, setFftLog] = useState(true);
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
    const fftHeight = showFft ? Math.max(84, Math.floor(height * 0.38)) : 0;
    const scopeHeight = Math.max(80, height - fftHeight);

    // Graticule grid (time-domain section)
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let i = 1; i < divsX; i++) {
      const x = Math.round((width * i) / divsX) + 0.5;
      ctx.moveTo(x, 0);
      ctx.lineTo(x, scopeHeight);
    }
    for (let j = 1; j < divsY; j++) {
      const y = Math.round((scopeHeight * j) / divsY) + 0.5;
      ctx.moveTo(0, y);
      ctx.lineTo(width, y);
    }
    ctx.stroke();

    // Center crosshairs
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.32)';
    ctx.beginPath();
    ctx.moveTo(Math.round(width / 2) + 0.5, 0);
    ctx.lineTo(Math.round(width / 2) + 0.5, scopeHeight);
    ctx.moveTo(0, Math.round(scopeHeight / 2) + 0.5);
    ctx.lineTo(width, Math.round(scopeHeight / 2) + 0.5);
    ctx.stroke();

    const frame = stream.scopeFrame;
    if (frame && cfg) {
      const pxPerDivY = scopeHeight / divsY;
      const viewSpan = 1 / zoom;
      const viewStart = Math.max(
        -viewSpan * 0.45,
        Math.min(1 - viewSpan * 0.55, 0.5 - viewSpan / 2 + pan),
      );
      const viewEnd = viewStart + viewSpan;

      ctx.save();
      ctx.beginPath();
      ctx.rect(0, 0, width, scopeHeight);
      ctx.clip();

      // Subtle shading if panned beyond captured data bounds
      const dataLeftX = Math.max(0, ((0 - viewStart) / viewSpan) * width);
      const dataRightX = Math.min(width, ((1 - viewStart) / viewSpan) * width);
      if (dataLeftX > 0) {
        ctx.fillStyle = 'rgba(2, 6, 23, 0.55)';
        ctx.fillRect(0, 0, dataLeftX, scopeHeight);
      }
      if (dataRightX < width) {
        ctx.fillStyle = 'rgba(2, 6, 23, 0.55)';
        ctx.fillRect(dataRightX, 0, width - dataRightX, scopeHeight);
      }

      // Trigger level dashed line
      const trigCh = cfg.channels[cfg.trigger.source] ?? cfg.channels[0];
      const trigY =
        scopeHeight / 2 -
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
        if (endIdx <= startIdx) continue;

        const mvToY = (mv: number) =>
          scopeHeight / 2 - (chCfg.offset_div + mv / chCfg.vdiv_mv) * pxPerDivY;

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
        ctx.lineWidth = traceWidth;
        ctx.lineJoin = 'round';
        ctx.lineCap = 'round';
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
        const gndY = scopeHeight / 2 - chCfg.offset_div * pxPerDivY;
        ctx.fillStyle = color;
        ctx.font = '600 10px monospace';
        ctx.fillText(
          `CH${trace.channel + 1}`,
          6,
          Math.max(12, Math.min(scopeHeight - 4, gndY - 3)),
        );
      }

      // Hover crosshair (time domain)
      if (hoverNorm !== null) {
        const hx = hoverNorm * width;
        ctx.strokeStyle = 'rgba(226, 232, 240, 0.5)';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(hx, 0);
        ctx.lineTo(hx, scopeHeight);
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
      ctx.restore();

      // Optional live FFT Spectrum Analyzer panel beneath the time-domain scope
      if (showFft && fftHeight > 0) {
        const y0 = scopeHeight;
        const padTop = 16;
        const padBot = 16;
        const plotTop = y0 + padTop;
        const plotH = Math.max(30, fftHeight - padTop - padBot);
        const minDb = -80;
        const maxDb = 20;
        const dbToY = (db: number) => {
          const t = (Math.max(minDb, Math.min(maxDb, db)) - minDb) / (maxDb - minDb);
          return plotTop + (1 - t) * plotH;
        };

        ctx.save();
        ctx.fillStyle = '#070b12';
        ctx.fillRect(0, y0, width, fftHeight);

        // Divider border
        ctx.strokeStyle = 'rgba(56, 189, 248, 0.45)';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(0, y0 + 0.5);
        ctx.lineTo(width, y0 + 0.5);
        ctx.stroke();

        // Horizontal dBV grid lines (-80, -60, -40, -20, 0, +20 dBV)
        ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
        ctx.fillStyle = '#64748b';
        ctx.font = '9px monospace';
        for (const db of [-60, -40, -20, 0]) {
          const gy = Math.round(dbToY(db)) + 0.5;
          ctx.beginPath();
          ctx.moveTo(0, gy);
          ctx.lineTo(width, gy);
          ctx.stroke();
          ctx.fillText(`${db} dBV`, 4, gy - 2);
        }

        const refFft = frame.traces.find(
          (t) => cfg.channels[t.channel]?.enabled && t.fft && t.fft.bins_dbv.length > 2,
        )?.fft;

        if (refFft) {
          const minHz = Math.max(1, refFft.bin_hz);
          const maxHz = Math.max(minHz * 2, refFft.nyquist_hz);
          const logMin = Math.log10(minHz);
          const logMax = Math.log10(maxHz);

          const freqToX = (hz: number) => {
            if (fftLog) {
              const clamped = Math.max(minHz, Math.min(maxHz, hz));
              return ((Math.log10(clamped) - logMin) / (logMax - logMin)) * width;
            }
            return (Math.max(0, Math.min(maxHz, hz)) / maxHz) * width;
          };
          const xToFreq = (x: number) => {
            const u = Math.max(0, Math.min(1, x / width));
            if (fftLog) {
              return Math.pow(10, logMin + u * (logMax - logMin));
            }
            return u * maxHz;
          };

          // Frequency axis grid & ticks
          ctx.strokeStyle = 'rgba(148, 163, 184, 0.11)';
          ctx.fillStyle = '#94a3b8';
          ctx.font = '9px monospace';
          for (let i = 1; i < 6; i++) {
            const tx = (width * i) / 6;
            const hz = xToFreq(tx);
            ctx.beginPath();
            ctx.moveTo(Math.round(tx) + 0.5, plotTop);
            ctx.lineTo(Math.round(tx) + 0.5, plotTop + plotH);
            ctx.stroke();
            ctx.fillText(formatFreq(hz), tx - 18, y0 + fftHeight - 4);
          }

          // Render FFT curves per enabled channel
          let peakSummary = '';
          for (const trace of frame.traces) {
            const chCfg = cfg.channels[trace.channel];
            if (!chCfg || !chCfg.enabled || !trace.fft) continue;
            const fft = trace.fft;
            const color = CH_COLORS[trace.channel] ?? '#38bdf8';

            ctx.beginPath();
            for (let k = 1; k < fft.bins_dbv.length; k++) {
              const x = freqToX(k * fft.bin_hz);
              const y = dbToY(fft.bins_dbv[k]);
              if (k === 1) ctx.moveTo(x, y);
              else ctx.lineTo(x, y);
            }
            ctx.strokeStyle = color;
            ctx.lineWidth = Math.max(1.1, traceWidth * 0.8);
            ctx.stroke();

            // Subtle fill under spectrum
            ctx.lineTo(width, plotTop + plotH);
            ctx.lineTo(freqToX(fft.bin_hz), plotTop + plotH);
            ctx.closePath();
            ctx.fillStyle = `${color}1c`;
            ctx.fill();

            // Peak diamond marker
            if (fft.peak_freq_hz > 0 && fft.peak_dbv > -85) {
              const px = freqToX(fft.peak_freq_hz);
              const py = dbToY(fft.peak_dbv);
              ctx.fillStyle = color;
              ctx.beginPath();
              ctx.moveTo(px, py - 4);
              ctx.lineTo(px + 4, py);
              ctx.lineTo(px, py + 4);
              ctx.lineTo(px - 4, py);
              ctx.closePath();
              ctx.fill();
              peakSummary += `${peakSummary ? '  ·  ' : ''}CH${trace.channel + 1} Peak ${formatFreq(fft.peak_freq_hz)} (${fft.peak_dbv.toFixed(1)} dBV)`;
            }
          }

          // Header strip inside FFT view
          ctx.fillStyle = '#7dd3fc';
          ctx.font = '600 10px monospace';
          ctx.fillText(
            `FFT (${fftLog ? 'LOG' : 'LIN'} · 0–${formatFreq(maxHz)})  ${peakSummary}`,
            6,
            y0 + 11,
          );

          // Hover frequency readout
          if (hoverNorm !== null) {
            const hx = hoverNorm * width;
            const hz = xToFreq(hx);
            ctx.strokeStyle = 'rgba(226, 232, 240, 0.45)';
            ctx.lineWidth = 1;
            ctx.beginPath();
            ctx.moveTo(hx, plotTop);
            ctx.lineTo(hx, plotTop + plotH);
            ctx.stroke();

            const binIdx = Math.max(
              1,
              Math.min(refFft.bins_dbv.length - 1, Math.round(hz / refFft.bin_hz)),
            );
            const db = refFft.bins_dbv[binIdx];
            const fLabel = `f = ${formatFreq(hz)} (${db.toFixed(1)} dBV)`;
            const bx = Math.min(hx + 8, width - 165);
            ctx.fillStyle = 'rgba(15, 23, 42, 0.9)';
            ctx.fillRect(bx, plotTop + 2, 158, 18);
            ctx.fillStyle = '#e2e8f0';
            ctx.font = '10.5px monospace';
            ctx.fillText(fLabel, bx + 5, plotTop + 14);
          }
        }
        ctx.restore();
      }
    }

    ctx.restore();
  }, [stream.scopeFrame, cfg, zoom, pan, traceWidth, showFft, fftLog, hoverNorm, viewportTick]);

  const showControls = !compactControls && controlsOpen;

  const stepTimebase = (delta: number) => {
    if (!cfg) return;
    let idx = TIMEBASES_NS.findIndex((tb) => tb.ns === cfg.timebase_ns);
    if (idx < 0) idx = 0;
    // CW (+1) zooms in (smaller ns/div); CCW (-1) zooms out (larger ns/div)
    const nextIdx = Math.max(0, Math.min(TIMEBASES_NS.length - 1, idx - delta));
    if (nextIdx !== idx) {
      updateCfg({ timebase_ns: TIMEBASES_NS[nextIdx].ns });
    }
  };

  const stepActiveVdiv = (delta: number) => {
    if (!cfg) return;
    const ch = cfg.channels[activeCh];
    let idx = VDIVS_MV.indexOf(ch.vdiv_mv);
    if (idx < 0) idx = 5;
    // CW (+1) zooms vertically in (smaller mV/div = taller waveform)
    const nextIdx = Math.max(0, Math.min(VDIVS_MV.length - 1, idx - delta));
    if (nextIdx !== idx) {
      updateChannel(activeCh, { vdiv_mv: VDIVS_MV[nextIdx] });
    }
  };

  const stepActiveOffset = (deltaDiv: number) => {
    if (!cfg) return;
    const ch = cfg.channels[activeCh];
    const next = Math.round((ch.offset_div + deltaDiv) * 100) / 100;
    updateChannel(activeCh, { offset_div: Math.max(-4, Math.min(4, next)) });
  };

  const stepTriggerLevel = (delta: number) => {
    if (!cfg) return;
    const trigCh = cfg.channels[cfg.trigger.source] ?? cfg.channels[0];
    const stepMv = Math.max(10, Math.round(trigCh.vdiv_mv / 10));
    const maxMv = trigCh.vdiv_mv * 4;
    const next = Math.max(-maxMv, Math.min(maxMv, cfg.trigger.level_mv + delta * stepMv));
    updateCfg({ trigger: { ...cfg.trigger, level_mv: next } });
  };

  const trigLevelOptions = (() => {
    const base = [-2000, -1000, -500, 0, 500, 1000, 1500, 2000];
    if (cfg && !base.includes(cfg.trigger.level_mv)) {
      return [...base, cfg.trigger.level_mv].sort((a, b) => a - b);
    }
    return base;
  })();

  const activeTimebaseLabel =
    TIMEBASES_NS.find((tb) => tb.ns === cfg?.timebase_ns)?.label.replace('/div', '') ??
    `${cfg?.timebase_ns ?? 0} ns`;
  const activeVdivMv = cfg?.channels[activeCh]?.vdiv_mv ?? 1000;
  const activeVdivLabel =
    activeVdivMv >= 1000 ? `${activeVdivMv / 1000} V` : `${activeVdivMv} mV`;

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
          <button
            className={`btn-xs ${showFft ? 'chip-on' : ''}`}
            onClick={() => setShowFft((v) => !v)}
            title="Toggle live FFT spectrum analyzer"
          >
            FFT
          </button>
          {showFft && (
            <button
              className="btn-xs"
              onClick={() => setFftLog((l) => !l)}
              title="Switch FFT frequency axis between Log and Linear"
            >
              {fftLog ? 'Log' : 'Lin'}
            </button>
          )}
          <a
            className="btn-xs btn-link"
            href={`/api/devices/${encodeURIComponent(device.id)}/export?format=csv`}
            download
            title="Download latest capture as CSV"
          >
            ↓ CSV
          </a>
          <button
            className={`btn-xs ${padOpen ? 'chip-on' : ''}`}
            onClick={() => setPadOpen((o) => !o)}
            title="Show/hide rotary control pad"
          >
            🎛 Pad
          </button>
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
              {trigLevelOptions.map((mv) => (
                <option key={mv} value={mv}>
                  {mv >= 1000 || mv <= -1000 ? `${(mv / 1000).toFixed(2)}V` : `${mv}mV`}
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

      <div className="pane-body">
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
            if (dragRef.current) {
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

        {padOpen && cfg && (
          <ControlPad
            title="Scope Pad"
            targets={[
              {
                id: 'ch0',
                label: 'CH1',
                color: CH_COLORS[0],
                active: activeCh === 0,
                onSelect: () => setActiveCh(0),
              },
              {
                id: 'ch1',
                label: 'CH2',
                color: CH_COLORS[1],
                active: activeCh === 1,
                onSelect: () => setActiveCh(1),
              },
            ]}
            onPanLeft={() => setPan((p) => Math.max(-0.5, p - 0.08 / zoom))}
            onPanRight={() => setPan((p) => Math.min(0.5, p + 0.08 / zoom))}
            onMoveUp={() => stepActiveOffset(0.25)}
            onMoveDown={() => stepActiveOffset(-0.25)}
            onResetView={() => {
              setZoom(1);
              setPan(0);
              updateChannel(activeCh, { offset_div: 0 });
            }}
            upLabel={`Move CH${activeCh + 1} up (+0.25 div)`}
            downLabel={`Move CH${activeCh + 1} down (-0.25 div)`}
            leftLabel="Pan capture left"
            rightLabel="Pan capture right"
            encoders={[
              {
                label: 'TIMEBASE',
                valueText: activeTimebaseLabel,
                accent: '#38bdf8',
                onStep: stepTimebase,
                onReset: () => updateCfg({ timebase_ns: 500_000 }),
                title: 'Turn CW to zoom timebase in, CCW to zoom out',
              },
              {
                label: 'H-ZOOM',
                valueText: `${zoom.toFixed(1)}×`,
                accent: '#38bdf8',
                onStep: (d) =>
                  setZoom((z) => Math.max(1, Math.min(20, z * (d > 0 ? 1.18 : 1 / 1.18)))),
                onReset: () => {
                  setZoom(1);
                  setPan(0);
                },
              },
              {
                label: `CH${activeCh + 1} V/DIV`,
                valueText: activeVdivLabel,
                accent: CH_COLORS[activeCh],
                onStep: stepActiveVdiv,
                onReset: () => updateChannel(activeCh, { vdiv_mv: 1000 }),
                title: 'Turn CW for taller signal (smaller V/div), CCW for shorter',
              },
              {
                label: 'TRIG LVL',
                valueText: formatMv(cfg.trigger.level_mv),
                accent: '#f43f5e',
                onStep: stepTriggerLevel,
                onReset: () => updateCfg({ trigger: { ...cfg.trigger, level_mv: 0 } }),
              },
            ]}
            traceWidth={traceWidth}
            onTraceWidthChange={setTraceWidth}
            tracePreviewColor={CH_COLORS[activeCh]}
          />
        )}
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
