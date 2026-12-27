import React, { useEffect, useRef, useState } from 'react';
import { useDeviceStream } from '../hooks/useDeviceStream';
import type { DeviceInfo, LogicConfig } from '../types';

const SAMPLE_RATES_HZ = [
  1_000_000,
  10_000_000,
  20_000_000,
  50_000_000,
  100_000_000,
  125_000_000,
  250_000_000,
  500_000_000,
];

function laneColor(channel: number): string {
  if (channel <= 3) return '#f59e0b'; // SPI
  if (channel <= 5) return '#22d3ee'; // I2C
  if (channel <= 7) return '#a78bfa'; // UART
  if (channel <= 9) return '#34d399'; // PWM / CLK
  return '#60a5fa'; // BUS
}

function formatRate(hz: number): string {
  if (hz >= 1_000_000_000) return `${hz / 1_000_000_000} GHz`;
  if (hz >= 1_000_000) return `${hz / 1_000_000} MHz`;
  if (hz >= 1_000) return `${hz / 1_000} kHz`;
  return `${hz} Hz`;
}

interface LogicPaneProps {
  device: DeviceInfo;
  devices?: DeviceInfo[];
  onSelectDevice?: (id: string) => void;
  compactControls?: boolean;
}

export const LogicPane: React.FC<LogicPaneProps> = ({
  device,
  devices,
  onSelectDevice,
  compactControls = false,
}) => {
  const stream = useDeviceStream(device.id);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const [zoom, setZoom] = useState(2);
  const [pan, setPan] = useState(0); // normalized 0..1 start offset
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
  const cfg: LogicConfig | null =
    stream.config && stream.config.type === 'logic' ? stream.config : null;

  const updateCfg = (patch: Partial<LogicConfig>) => {
    if (!cfg) return;
    stream.sendConfig({ ...cfg, ...patch, type: 'logic' });
  };

  // Max allowed rate depends on mode (stream vs buffer) and USB link speed
  const maxAllowedRate = info.supported_modes
    .filter((m) => (cfg ? m.mode === cfg.mode : true))
    .reduce((acc, m) => Math.max(acc, m.max_samplerate_hz), 20_000_000);

  useEffect(() => {
    const canvas = canvasRef.current;
    const container = containerRef.current;
    if (!canvas || !container) return;

    const dpr = window.devicePixelRatio || 1;
    const rect = container.getBoundingClientRect();
    const width = Math.max(120, Math.floor(rect.width));
    const height = Math.max(140, Math.floor(rect.height));

    if (canvas.width !== Math.floor(width * dpr) || canvas.height !== Math.floor(height * dpr)) {
      canvas.width = Math.floor(width * dpr);
      canvas.height = Math.floor(height * dpr);
    }

    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);

    ctx.fillStyle = '#090d14';
    ctx.fillRect(0, 0, width, height);

    const labelWidth = width < 360 ? 28 : width < 640 ? 64 : 88;
    const plotWidth = Math.max(60, width - labelWidth);

    const frame = stream.logicFrame;
    if (!frame || frame.lanes.length === 0) {
      ctx.fillStyle = '#64748b';
      ctx.font = '13px system-ui, sans-serif';
      ctx.fillText('Waiting for logic capture frames...', 20, 32);
      ctx.restore();
      return;
    }

    const laneCount = frame.lanes.length;
    const laneH = height / laneCount;
    const totalSamples = frame.num_samples;
    const visibleSamples = Math.max(32, totalSamples / zoom);
    const startSample = Math.max(
      0,
      Math.min(totalSamples - visibleSamples, pan * totalSamples),
    );
    const endSample = startSample + visibleSamples;

    const sampleToX = (s: number) =>
      labelWidth + ((s - startSample) / visibleSamples) * plotWidth;

    // Label gutter background
    ctx.fillStyle = '#0f1623';
    ctx.fillRect(0, 0, labelWidth, height);

    // Subtle vertical timing grid
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.1)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let i = 0; i <= 10; i++) {
      const x = Math.round(labelWidth + (plotWidth * i) / 10) + 0.5;
      ctx.moveTo(x, 0);
      ctx.lineTo(x, height);
    }
    ctx.stroke();

    // Render each digital lane from exact edge transitions
    frame.lanes.forEach((lane, idx) => {
      const yTop = idx * laneH;
      const yBot = yTop + laneH;
      const pad = Math.max(3, laneH * 0.18);
      const yHigh = yTop + pad;
      const yLow = yBot - pad;
      const color = laneColor(lane.channel);

      // Alternating lane band
      if (idx % 2 === 1) {
        ctx.fillStyle = 'rgba(148, 163, 184, 0.035)';
        ctx.fillRect(labelWidth, yTop, plotWidth, laneH);
      }

      // Lane divider
      ctx.strokeStyle = 'rgba(148, 163, 184, 0.1)';
      ctx.beginPath();
      ctx.moveTo(0, Math.round(yBot) + 0.5);
      ctx.lineTo(width, Math.round(yBot) + 0.5);
      ctx.stroke();

      // Channel label (compact D0..D15 on narrow side-by-side panes, tight gutter)
      const shortLabel = width < 360 ? `D${lane.channel}` : lane.label;
      ctx.fillStyle = color;
      ctx.font = `600 ${laneH < 15 ? 8.5 : laneH < 20 ? 9.5 : 10.5}px monospace`;
      ctx.textBaseline = 'middle';
      ctx.fillText(shortLabel, 3, yTop + laneH / 2);

      // Determine level at startSample
      let level = lane.initial;
      let edgeIdx = 0;
      while (edgeIdx < lane.edges.length && lane.edges[edgeIdx] <= startSample) {
        level = level ? 0 : 1;
        edgeIdx++;
      }

      // Draw crisp digital trace clipped to plot area
      ctx.save();
      ctx.beginPath();
      ctx.rect(labelWidth, yTop, plotWidth, laneH);
      ctx.clip();

      ctx.strokeStyle = color;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      let curX = labelWidth;
      let curY = level ? yHigh : yLow;
      ctx.moveTo(curX, curY);

      while (edgeIdx < lane.edges.length && lane.edges[edgeIdx] <= endSample) {
        const nextX = sampleToX(lane.edges[edgeIdx]);
        ctx.lineTo(nextX, curY);
        level = level ? 0 : 1;
        const nextY = level ? yHigh : yLow;
        ctx.lineTo(nextX, nextY);
        curX = nextX;
        curY = nextY;
        edgeIdx++;
      }
      ctx.lineTo(width, curY);
      ctx.stroke();
      ctx.restore();
    });

    // Trigger marker line
    if (frame.trigger_sample >= startSample && frame.trigger_sample <= endSample) {
      const tx = sampleToX(frame.trigger_sample);
      ctx.save();
      ctx.strokeStyle = 'rgba(244, 63, 94, 0.75)';
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(tx, 0);
      ctx.lineTo(tx, height);
      ctx.stroke();
      ctx.restore();
    }

    // Hover time cursor
    if (hoverNorm !== null && hoverNorm >= 0 && hoverNorm <= 1) {
      const hx = labelWidth + hoverNorm * plotWidth;
      const sampleAtCursor = startSample + hoverNorm * visibleSamples;
      const deltaUs =
        ((sampleAtCursor - frame.trigger_sample) / frame.sample_rate_hz) * 1e6;
      ctx.strokeStyle = 'rgba(226, 232, 240, 0.5)';
      ctx.beginPath();
      ctx.moveTo(hx, 0);
      ctx.lineTo(hx, height);
      ctx.stroke();

      const label = `Δt ${deltaUs >= 0 ? '+' : ''}${deltaUs.toFixed(2)} µs`;
      const bx = Math.min(hx + 8, width - 122);
      ctx.fillStyle = 'rgba(15, 23, 42, 0.9)';
      ctx.fillRect(bx, 6, 114, 20);
      ctx.fillStyle = '#e2e8f0';
      ctx.font = '11px monospace';
      ctx.textBaseline = 'alphabetic';
      ctx.fillText(label, bx + 6, 20);
    }

    ctx.restore();
  }, [stream.logicFrame, zoom, pan, hoverNorm, viewportTick]);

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
          {zoom !== 2 && (
            <button
              className="btn-xs"
              onClick={() => {
                setZoom(2);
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
            <span>Mode</span>
            <select
              value={cfg.mode}
              onChange={(e) =>
                updateCfg({ mode: e.target.value as 'stream' | 'buffer' })
              }
            >
              <option value="stream">Stream</option>
              <option value="buffer">Buffer (2 Gbit)</option>
            </select>
          </label>

          <label className="ctrl">
            <span>Rate</span>
            <select
              value={Math.min(cfg.sample_rate_hz, maxAllowedRate)}
              onChange={(e) => updateCfg({ sample_rate_hz: Number(e.target.value) })}
            >
              {SAMPLE_RATES_HZ.filter((r) => r <= maxAllowedRate).map((r) => (
                <option key={r} value={r}>
                  {formatRate(r)}
                </option>
              ))}
            </select>
          </label>

          <label className="ctrl">
            <span>Vth</span>
            <select
              value={cfg.threshold_v}
              onChange={(e) => updateCfg({ threshold_v: Number(e.target.value) })}
            >
              {[0.9, 1.2, 1.65, 2.5, 3.3].map((v) => (
                <option key={v} value={v}>
                  {v.toFixed(2)} V
                </option>
              ))}
            </select>
          </label>

          <div className="ctrl-group">
            <button
              className={`chip ${cfg.enabled_channels === 0xffff ? 'chip-on' : ''}`}
              onClick={() => updateCfg({ enabled_channels: 0xffff })}
            >
              All 16
            </button>
            <button
              className={`chip ${cfg.enabled_channels === 0x00ff ? 'chip-on' : ''}`}
              onClick={() => updateCfg({ enabled_channels: 0x00ff })}
            >
              D0–D7
            </button>
            <button
              className={`chip ${cfg.enabled_channels === 0xff00 ? 'chip-on' : ''}`}
              onClick={() => updateCfg({ enabled_channels: 0xff00 })}
            >
              D8–D15
            </button>
          </div>

          {info.is_demo && (
            <label className="ctrl">
              <span>Demo Pattern</span>
              <select
                value={cfg.demo_pattern}
                onChange={(e) => updateCfg({ demo_pattern: e.target.value })}
              >
                <option value="mixed_protocols">SPI + I2C + UART + Bus</option>
                <option value="counter_stress">16-ch Counter Stress</option>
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
          setZoom((z) => Math.max(1, Math.min(32, z * factor)));
        }}
        onPointerDown={(e) => {
          dragRef.current = { x: e.clientX, startPan: pan };
        }}
        onPointerMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const labelW = rect.width < 360 ? 28 : rect.width < 640 ? 64 : 88;
          const plotW = Math.max(60, rect.width - labelW);
          setHoverNorm((e.clientX - rect.left - labelW) / plotW);
          if (dragRef.current) {
            const dx = (e.clientX - dragRef.current.x) / plotW;
            const maxPan = Math.max(0, 1 - 1 / zoom);
            setPan(Math.max(0, Math.min(maxPan, dragRef.current.startPan - dx / zoom)));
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
        <span className="meas-pill">
          {stream.logicFrame
            ? `${stream.logicFrame.lanes.length} ch · ${stream.logicFrame.num_samples} samples @ ${formatRate(stream.logicFrame.sample_rate_hz)}`
            : 'No capture yet'}
        </span>
        <span className="hint-text">Scroll to zoom · Drag to pan</span>
      </footer>
    </section>
  );
};
