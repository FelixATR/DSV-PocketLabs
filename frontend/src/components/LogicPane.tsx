import React, { useEffect, useRef, useState } from 'react';
import { useDeviceStream } from '../hooks/useDeviceStream';
import type {
  ActiveDecoder,
  DecodedAnnotation,
  DecoderCatalogEntry,
  DecoderStatusResponse,
  DeviceInfo,
  LogicConfig,
} from '../types';
import { ControlPad } from './ControlPad';

const SAMPLE_RATES_HZ = [
  100_000,
  200_000,
  500_000,
  1_000_000,
  2_000_000,
  5_000_000,
  10_000_000,
  20_000_000,
  50_000_000,
  100_000_000,
  125_000_000,
  250_000_000,
  500_000_000,
];

const QUICK_PRESETS: Record<string, ActiveDecoder> = {
  spi: {
    id: 'dec-spi-1',
    decoder_id: 'spi',
    channels: { clk: 0, mosi: 1, miso: 2, cs: 3 },
    options: {},
  },
  i2c: {
    id: 'dec-i2c-1',
    decoder_id: 'i2c',
    channels: { scl: 4, sda: 5 },
    options: {},
  },
  uart: {
    id: 'dec-uart-1',
    decoder_id: 'uart',
    channels: { tx: 6, rx: 7 },
    options: { baudrate: 5_000_000, format: 'ascii' },
  },
};

function laneColor(channel: number): string {
  if (channel <= 3) return '#f59e0b'; // SPI
  if (channel <= 5) return '#22d3ee'; // I2C
  if (channel <= 7) return '#a78bfa'; // UART
  if (channel <= 9) return '#34d399'; // PWM / CLK
  return '#60a5fa'; // BUS
}

function protocolColor(decoderId: string, cls: number): { fill: string; stroke: string; text: string } {
  const palette: Record<string, string[]> = {
    spi: ['#d97706', '#f59e0b', '#b45309', '#fbbf24'],
    i2c: ['#0891b2', '#06b6d4', '#0284c7', '#14b8a6'],
    uart: ['#7c3aed', '#8b5cf6', '#6d28d9', '#a78bfa'],
  };
  const group = palette[decoderId] ?? ['#059669', '#2563eb', '#0284c7', '#4f46e5'];
  const base = group[cls % group.length];
  return {
    fill: `${base}36`,
    stroke: base,
    text: '#f8fafc',
  };
}

function formatRate(hz: number): string {
  if (hz >= 1_000_000_000) return `${hz / 1_000_000_000} GHz`;
  if (hz >= 1_000_000) return `${hz / 1_000_000} MHz`;
  if (hz >= 1_000) return `${hz / 1_000} kHz`;
  return `${hz} Hz`;
}

function drawBeveledPill(
  ctx: CanvasRenderingContext2D,
  x0: number,
  x1: number,
  y0: number,
  y1: number,
) {
  const w = x1 - x0;
  const h = y1 - y0;
  const midY = (y0 + y1) * 0.5;
  const bevel = Math.min(5, w * 0.25, h * 0.45);
  ctx.beginPath();
  ctx.moveTo(x0 + bevel, y0);
  ctx.lineTo(x1 - bevel, y0);
  ctx.lineTo(x1, midY);
  ctx.lineTo(x1 - bevel, y1);
  ctx.lineTo(x0 + bevel, y1);
  ctx.lineTo(x0, midY);
  ctx.closePath();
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

  const [zoom, setZoom] = useState(4);
  const [pan, setPan] = useState(0);
  const [laneScale, setLaneScale] = useState(1.0);
  const [vScroll, setVScroll] = useState(0); // 0..1 vertical lane scroll when laneScale > 1
  const [traceWidth, setTraceWidth] = useState(1.6);
  const [padOpen, setPadOpen] = useState(
    () => typeof window !== 'undefined' && window.innerWidth >= 960,
  );
  const [hoverNorm, setHoverNorm] = useState<number | null>(null);
  const [viewportTick, setViewportTick] = useState(0);
  const [controlsOpen, setControlsOpen] = useState(true);
  const [decoderPickerOpen, setDecoderPickerOpen] = useState(false);
  const [catalog, setCatalog] = useState<DecoderCatalogEntry[]>([]);
  const [selectedNewDecoder, setSelectedNewDecoder] = useState<string>('pwm');
  const [newChMap, setNewChMap] = useState<Record<string, number>>({});
  const dragRef = useRef<{ x: number; startPan: number } | null>(null);

  useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => setViewportTick((t) => t + 1));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    let active = true;
    fetch('/api/decoders')
      .then((r) => (r.ok ? r.json() : null))
      .then((data: DecoderStatusResponse | null) => {
        if (active && data?.decoders) {
          setCatalog(data.decoders);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const info = stream.info ?? device;
  const cfg: LogicConfig | null =
    stream.config && stream.config.type === 'logic' ? stream.config : null;

  const updateCfg = (patch: Partial<LogicConfig>) => {
    if (!cfg) return;
    stream.sendConfig({ ...cfg, ...patch, type: 'logic' });
  };

  const toggleQuickDecoder = (key: 'spi' | 'i2c' | 'uart') => {
    if (!cfg) return;
    const current = cfg.decoders ?? [];
    const exists = current.some((d) => d.decoder_id === key);
    const next = exists
      ? current.filter((d) => d.decoder_id !== key)
      : [...current, QUICK_PRESETS[key]];
    updateCfg({ decoders: next });
  };

  const removeDecoder = (id: string) => {
    if (!cfg) return;
    updateCfg({ decoders: (cfg.decoders ?? []).filter((d) => d.id !== id) });
  };

  const toggleChannelBank = (bankMask: number) => {
    if (!cfg) return;
    const isOn = (cfg.enabled_channels & bankMask) !== 0;
    const next = isOn
      ? cfg.enabled_channels & ~bankMask
      : cfg.enabled_channels | bankMask;
    // Keep at least one 4-channel bank enabled
    if (next === 0) return;
    updateCfg({ enabled_channels: next });
  };

  const selectedCatalogMeta = catalog.find((c) => c.id === selectedNewDecoder);

  const addCustomDecoder = () => {
    if (!cfg || !selectedCatalogMeta) return;
    const channels: Record<string, number> = {};
    selectedCatalogMeta.channels.forEach((ch, idx) => {
      if (!ch.optional || newChMap[ch.id] !== undefined) {
        channels[ch.id] = newChMap[ch.id] ?? idx;
      }
    });
    const next: ActiveDecoder = {
      id: `dec-${selectedCatalogMeta.id}-${Date.now() % 10000}`,
      decoder_id: selectedCatalogMeta.id,
      channels,
      options: {},
    };
    updateCfg({ decoders: [...(cfg.decoders ?? []), next] });
    setDecoderPickerOpen(false);
  };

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

    const labelWidth = width < 360 ? 34 : width < 640 ? 74 : 96;
    const plotWidth = Math.max(60, width - labelWidth);

    const frame = stream.logicFrame;
    if (!frame || frame.lanes.length === 0) {
      ctx.fillStyle = '#64748b';
      ctx.font = '13px system-ui, sans-serif';
      ctx.fillText('Waiting for logic capture frames...', 20, 32);
      ctx.restore();
      return;
    }

    // Flatten visible decoded protocol rows (keep highest-value rows compactly below digital lanes)
    const decodedRows: {
      decoderId: string;
      label: string;
      annotations: DecodedAnnotation[];
    }[] = [];
    for (const track of frame.decoded ?? []) {
      for (const row of track.rows) {
        if (row.id.endsWith('-transfers')) continue;
        decodedRows.push({
          decoderId: track.decoder_id,
          label: width < 360 ? track.decoder_id.toUpperCase() : `${track.name}: ${row.label}`,
          annotations: row.annotations,
        });
      }
    }

    const protoRowH = decodedRows.length > 0 ? Math.min(22, Math.max(15, Math.floor((height * 0.34) / decodedRows.length))) : 0;
    const protoTotalH = decodedRows.length * protoRowH;
    const digitalTotalH = Math.max(60, height - protoTotalH);
    const laneCount = frame.lanes.length;
    const laneH = Math.max(12, (digitalTotalH / laneCount) * laneScale);
    const totalLanesH = laneH * laneCount;
    const maxVScrollPx = Math.max(0, totalLanesH - digitalTotalH);
    const scrollYPx = vScroll * maxVScrollPx;

    const totalSamples = frame.num_samples;
    const visibleSamples = Math.max(32, totalSamples / zoom);
    const triggerAnchored =
      cfg?.trigger_channel !== null && cfg?.trigger_channel !== undefined;
    const TRIG_ANCHOR = 0.2;
    const startSample = triggerAnchored
      ? Math.max(
          -visibleSamples * 0.85,
          Math.min(
            totalSamples - visibleSamples * 0.15,
            frame.trigger_sample - visibleSamples * TRIG_ANCHOR + pan * totalSamples,
          ),
        )
      : Math.max(0, Math.min(totalSamples - visibleSamples, pan * totalSamples));
    const endSample = startSample + visibleSamples;

    const sampleToX = (s: number) =>
      labelWidth + ((s - startSample) / visibleSamples) * plotWidth;
    const dataStartX = Math.max(labelWidth, sampleToX(0));
    const dataEndX = Math.min(width, sampleToX(totalSamples));

    // Label gutter background
    ctx.fillStyle = '#0f1623';
    ctx.fillRect(0, 0, labelWidth, height);

    // Subtle pre/post capture shading when trigger-anchored before sample 0 or past end
    if (dataStartX > labelWidth) {
      ctx.fillStyle = 'rgba(2, 6, 23, 0.55)';
      ctx.fillRect(labelWidth, 0, dataStartX - labelWidth, height);
    }
    if (dataEndX < width) {
      ctx.fillStyle = 'rgba(2, 6, 23, 0.55)';
      ctx.fillRect(dataEndX, 0, width - dataEndX, height);
    }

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

    // Render digital lanes clipped to digital region (supports vertical lane zoom & scroll)
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, 0, width, digitalTotalH);
    ctx.clip();

    frame.lanes.forEach((lane, idx) => {
      const yTop = idx * laneH - scrollYPx;
      const yBot = yTop + laneH;
      if (yBot < 0 || yTop > digitalTotalH) return;
      const pad = Math.max(2, laneH * 0.18);
      const yHigh = yTop + pad;
      const yLow = yBot - pad;
      const color = laneColor(lane.channel);

      if (idx % 2 === 1) {
        ctx.fillStyle = 'rgba(148, 163, 184, 0.035)';
        ctx.fillRect(labelWidth, yTop, plotWidth, laneH);
      }

      ctx.strokeStyle = 'rgba(148, 163, 184, 0.09)';
      ctx.beginPath();
      ctx.moveTo(0, Math.round(yBot) + 0.5);
      ctx.lineTo(width, Math.round(yBot) + 0.5);
      ctx.stroke();

      const shortLabel = width < 360 ? `D${lane.channel}` : lane.label;
      ctx.fillStyle = color;
      ctx.font = `600 ${laneH < 14 ? 8 : laneH < 19 ? 9.5 : 10.5}px monospace`;
      ctx.textBaseline = 'middle';
      ctx.fillText(shortLabel, 3, yTop + laneH / 2);

      let level = lane.initial;
      let edgeIdx = 0;
      while (edgeIdx < lane.edges.length && lane.edges[edgeIdx] <= startSample) {
        level = level ? 0 : 1;
        edgeIdx++;
      }

      ctx.save();
      ctx.beginPath();
      ctx.rect(labelWidth, yTop, plotWidth, laneH);
      ctx.clip();

      if (dataEndX > dataStartX) {
        ctx.strokeStyle = color;
        ctx.lineWidth = traceWidth;
        ctx.beginPath();
        let curX = dataStartX;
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
        ctx.lineTo(dataEndX, curY);
        ctx.stroke();
      }
      ctx.restore();
    });

    // Subtle vertical scroll indicator when lanes are taller than viewport
    if (maxVScrollPx > 2) {
      const thumbH = Math.max(18, (digitalTotalH / totalLanesH) * digitalTotalH);
      const thumbY = vScroll * (digitalTotalH - thumbH);
      ctx.fillStyle = 'rgba(56, 189, 248, 0.45)';
      ctx.fillRect(width - 4, thumbY, 3, thumbH);
    }

    ctx.restore();

    // Render upstream sigrok decoded protocol rows directly beneath digital lanes
    if (decodedRows.length > 0) {
      ctx.strokeStyle = 'rgba(56, 189, 248, 0.35)';
      ctx.beginPath();
      ctx.moveTo(0, Math.round(digitalTotalH) + 0.5);
      ctx.lineTo(width, Math.round(digitalTotalH) + 0.5);
      ctx.stroke();

      decodedRows.forEach((row, rIdx) => {
        const yTop = digitalTotalH + rIdx * protoRowH;
        const yBot = yTop + protoRowH;
        const baseColors = protocolColor(row.decoderId, 0);

        ctx.fillStyle = 'rgba(15, 23, 42, 0.65)';
        ctx.fillRect(labelWidth, yTop, plotWidth, protoRowH);

        ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
        ctx.beginPath();
        ctx.moveTo(0, Math.round(yBot) + 0.5);
        ctx.lineTo(width, Math.round(yBot) + 0.5);
        ctx.stroke();

        // Row label clipped to gutter
        ctx.save();
        ctx.beginPath();
        ctx.rect(0, yTop, labelWidth - 2, protoRowH);
        ctx.clip();
        ctx.fillStyle = baseColors.stroke;
        ctx.font = `700 ${protoRowH < 18 ? 8.5 : 9.5}px monospace`;
        ctx.textBaseline = 'middle';
        ctx.fillText(row.label, 3, yTop + protoRowH / 2);
        ctx.restore();

        // Protocol annotation pills clipped to plot area
        ctx.save();
        ctx.beginPath();
        ctx.rect(labelWidth, yTop, plotWidth, protoRowH);
        ctx.clip();
        ctx.font = `600 ${protoRowH < 18 ? 9 : 10}px monospace`;
        ctx.textBaseline = 'middle';

        for (const ann of row.annotations) {
          if (ann.es < startSample || ann.ss > endSample) continue;
          const x0 = Math.max(labelWidth, sampleToX(ann.ss));
          const x1 = Math.min(width, Math.max(x0 + 3, sampleToX(ann.es)));
          const segW = x1 - x0;
          const col = protocolColor(row.decoderId, ann.cls);

          drawBeveledPill(ctx, x0 + 0.5, x1 - 0.5, yTop + 1.5, yBot - 1.5);
          ctx.fillStyle = col.fill;
          ctx.fill();
          ctx.strokeStyle = col.stroke;
          ctx.lineWidth = 1;
          ctx.stroke();

          if (segW >= 14) {
            const fullW = ctx.measureText(ann.text).width;
            const shortW = ctx.measureText(ann.short_text).width;
            let txt: string | null = null;
            if (fullW + 8 <= segW) txt = ann.text;
            else if (shortW + 6 <= segW) txt = ann.short_text;

            if (txt) {
              ctx.fillStyle = col.text;
              const tw = ctx.measureText(txt).width;
              ctx.fillText(txt, x0 + (segW - tw) * 0.5, yTop + protoRowH * 0.5);
            }
          }
        }
        ctx.restore();
      });
    }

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
  }, [
    stream.logicFrame,
    cfg?.trigger_channel,
    zoom,
    pan,
    laneScale,
    vScroll,
    traceWidth,
    hoverNorm,
    viewportTick,
  ]);

  const showControls = !compactControls && controlsOpen;
  const activeDecoders = cfg?.decoders ?? [];
  const totalDecodedCount = (stream.logicFrame?.decoded ?? []).reduce(
    (sum, t) => sum + t.rows.reduce((s, r) => s + r.annotations.length, 0),
    0,
  );

  const allowedRates = SAMPLE_RATES_HZ.filter((r) => r <= maxAllowedRate);
  const stepSampleRate = (delta: number) => {
    if (!cfg || allowedRates.length === 0) return;
    const cur = Math.min(cfg.sample_rate_hz, maxAllowedRate);
    let idx = allowedRates.indexOf(cur);
    if (idx < 0) idx = allowedRates.findIndex((r) => r >= cur);
    if (idx < 0) idx = allowedRates.length - 1;
    const nextIdx = Math.max(0, Math.min(allowedRates.length - 1, idx + delta));
    if (nextIdx !== idx) {
      updateCfg({ sample_rate_hz: allowedRates[nextIdx] });
    }
  };

  const stepVth = (delta: number) => {
    if (!cfg) return;
    const next = Math.round((cfg.threshold_v + delta * 0.05) * 100) / 100;
    updateCfg({ threshold_v: Math.max(0.5, Math.min(3.5, next)) });
  };

  const vthOptions = (() => {
    const base = [0.9, 1.2, 1.65, 2.5, 3.3];
    if (cfg && !base.some((v) => Math.abs(v - cfg.threshold_v) < 0.005)) {
      return [...base, cfg.threshold_v].sort((a, b) => a - b);
    }
    return base;
  })();

  const panStep = (dir: -1 | 1) => {
    const triggerAnchored =
      cfg?.trigger_channel !== null && cfg?.trigger_channel !== undefined;
    const minPan = triggerAnchored ? -1 : 0;
    const maxPan = triggerAnchored ? 1 : Math.max(0, 1 - 1 / zoom);
    setPan((p) => Math.max(minPan, Math.min(maxPan, p + (dir * 0.12) / zoom)));
  };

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
          {zoom !== 4 && (
            <button
              className="btn-xs"
              onClick={() => {
                setZoom(4);
                setPan(0);
              }}
            >
              {zoom.toFixed(1)}×
            </button>
          )}
        </div>
        <div className="pane-actions">
          <a
            className="btn-xs btn-link"
            href={`/api/devices/${encodeURIComponent(device.id)}/export?format=vcd`}
            download
            title="Export capture as IEEE VCD (GTKWave / Surfer)"
          >
            ↓ VCD
          </a>
          <a
            className="btn-xs btn-link"
            href={`/api/devices/${encodeURIComponent(device.id)}/export?format=sr`}
            download
            title="Export capture as sigrok .sr archive (PulseView)"
          >
            ↓ .sr
          </a>
          <a
            className="btn-xs btn-link"
            href={`/api/devices/${encodeURIComponent(device.id)}/export?format=csv`}
            download
            title="Export capture transitions & decoded annotations as CSV"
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
            <span>Depth</span>
            <select
              value={cfg.sample_limit}
              onChange={(e) => updateCfg({ sample_limit: Number(e.target.value) })}
            >
              {[4096, 16384, 32768, 65536].map((n) => (
                <option key={n} value={n}>
                  {n / 1024}K
                </option>
              ))}
            </select>
          </label>

          <label className="ctrl">
            <span>Trig</span>
            <select
              value={cfg.trigger_channel === null || cfg.trigger_channel === undefined ? '' : String(cfg.trigger_channel)}
              onChange={(e) => {
                const v = e.target.value;
                setPan(0);
                updateCfg({ trigger_channel: v === '' ? null : Number(v) });
              }}
              title="Hardware trigger channel"
            >
              <option value="">Off</option>
              {Array.from({ length: 16 }, (_, n) => (
                <option key={n} value={n}>
                  D{n}
                </option>
              ))}
            </select>
            {cfg.trigger_channel !== null && cfg.trigger_channel !== undefined && (
              <select
                value={cfg.trigger_edge ?? 'rising'}
                onChange={(e) =>
                  updateCfg({
                    trigger_edge: e.target.value as 'rising' | 'falling' | 'either',
                  })
                }
                title="Trigger edge"
              >
                <option value="rising">↗</option>
                <option value="falling">↘</option>
                <option value="either">↕</option>
              </select>
            )}
          </label>

          <div className="ctrl-group" title="Toggle 4-channel banks independently">
            {[
              { label: '0–3', mask: 0x000f },
              { label: '4–7', mask: 0x00f0 },
              { label: '8–11', mask: 0x0f00 },
              { label: '12–15', mask: 0xf000 },
            ].map((bank) => {
              const on = (cfg.enabled_channels & bank.mask) !== 0;
              return (
                <button
                  key={bank.label}
                  className={`chip ${on ? 'chip-on' : ''}`}
                  onClick={() => toggleChannelBank(bank.mask)}
                >
                  {bank.label}
                </button>
              );
            })}
          </div>

          <label className="ctrl">
            <span>Vth</span>
            <select
              value={cfg.threshold_v}
              onChange={(e) => updateCfg({ threshold_v: Number(e.target.value) })}
            >
              {vthOptions.map((v) => (
                <option key={v} value={v}>
                  {v.toFixed(2)} V
                </option>
              ))}
            </select>
          </label>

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

          <div className="ctrl-group" title="Upstream sigrok protocol decoders">
            {(['spi', 'i2c', 'uart'] as const).map((key) => {
              const on = activeDecoders.some((d) => d.decoder_id === key);
              return (
                <button
                  key={key}
                  className={`chip ${on ? 'chip-on' : ''}`}
                  onClick={() => toggleQuickDecoder(key)}
                >
                  {key.toUpperCase()}
                </button>
              );
            })}
            <button
              className={`btn-xs ${decoderPickerOpen ? 'chip-on' : ''}`}
              onClick={() => setDecoderPickerOpen((o) => !o)}
              title={`Browse all ${catalog.length} upstream sigrok decoders`}
            >
              +PD ({catalog.length})
            </button>
          </div>

          {info.is_demo && (
            <label className="ctrl">
              <span>Pattern</span>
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

      {decoderPickerOpen && showControls && (
        <div className="decoder-drawer">
          <div className="decoder-drawer-row">
            <label className="ctrl">
              <span>Upstream sigrok PD</span>
              <select
                value={selectedNewDecoder}
                onChange={(e) => {
                  setSelectedNewDecoder(e.target.value);
                  setNewChMap({});
                }}
              >
                {catalog.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name} ({c.id})
                  </option>
                ))}
              </select>
            </label>
            {selectedCatalogMeta?.channels.slice(0, 4).map((ch, idx) => (
              <label key={ch.id} className="ctrl">
                <span>
                  {ch.name}
                  {ch.optional ? '?' : ''}
                </span>
                <select
                  value={newChMap[ch.id] ?? idx}
                  onChange={(e) =>
                    setNewChMap((m) => ({ ...m, [ch.id]: Number(e.target.value) }))
                  }
                >
                  {Array.from({ length: 16 }, (_, n) => (
                    <option key={n} value={n}>
                      D{n}
                    </option>
                  ))}
                </select>
              </label>
            ))}
            <button className="btn btn-primary" onClick={addCustomDecoder}>
              Add
            </button>
          </div>
          {activeDecoders.length > 0 && (
            <div className="decoder-active-list">
              {activeDecoders.map((d) => (
                <span key={d.id} className="badge badge-speed">
                  {d.decoder_id.toUpperCase()} (
                  {Object.entries(d.channels)
                    .map(([k, v]) => `${k}:D${v}`)
                    .join(' ')}
                  )
                  <button
                    className="decoder-rm"
                    onClick={() => removeDecoder(d.id)}
                    title="Remove decoder"
                  >
                    ×
                  </button>
                </span>
              ))}
            </div>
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
            setZoom((z) => Math.max(1, Math.min(32, z * factor)));
          }}
          onPointerDown={(e) => {
            dragRef.current = { x: e.clientX, startPan: pan };
          }}
          onPointerMove={(e) => {
            const rect = e.currentTarget.getBoundingClientRect();
            const labelW = rect.width < 360 ? 34 : rect.width < 640 ? 74 : 96;
            const plotW = Math.max(60, rect.width - labelW);
            setHoverNorm((e.clientX - rect.left - labelW) / plotW);
            if (dragRef.current) {
              const dx = (e.clientX - dragRef.current.x) / plotW;
              const triggerAnchored =
                cfg?.trigger_channel !== null && cfg?.trigger_channel !== undefined;
              const minPan = triggerAnchored ? -1 : 0;
              const maxPan = triggerAnchored ? 1 : Math.max(0, 1 - 1 / zoom);
              setPan(Math.max(minPan, Math.min(maxPan, dragRef.current.startPan - dx / zoom)));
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
            title="Logic Pad"
            onPanLeft={() => panStep(-1)}
            onPanRight={() => panStep(1)}
            onMoveUp={() => setVScroll((v) => Math.max(0, v - 0.14))}
            onMoveDown={() => {
              if (laneScale <= 1.05) {
                setLaneScale(1.4);
                setVScroll(0.14);
              } else {
                setVScroll((v) => Math.min(1, v + 0.14));
              }
            }}
            onResetView={() => {
              setZoom(4);
              setPan(0);
              setLaneScale(1.0);
              setVScroll(0);
            }}
            upLabel="Scroll lanes up"
            downLabel="Scroll lanes down"
            leftLabel="Pan capture left"
            rightLabel="Pan capture right"
            encoders={[
              {
                label: 'H-ZOOM',
                valueText: `${zoom.toFixed(1)}×`,
                accent: '#38bdf8',
                onStep: (d) =>
                  setZoom((z) => Math.max(1, Math.min(32, z * (d > 0 ? 1.2 : 1 / 1.2)))),
                onReset: () => {
                  setZoom(4);
                  setPan(0);
                },
              },
              {
                label: 'RATE',
                valueText: formatRate(Math.min(cfg.sample_rate_hz, maxAllowedRate)),
                accent: '#34d399',
                onStep: stepSampleRate,
                onReset: () => updateCfg({ sample_rate_hz: Math.min(20_000_000, maxAllowedRate) }),
              },
              {
                label: 'LANE H',
                valueText: `${laneScale.toFixed(1)}×`,
                accent: '#f59e0b',
                onStep: (d) =>
                  setLaneScale((s) => {
                    const next = Math.round((s + d * 0.15) * 100) / 100;
                    const clamped = Math.max(0.6, Math.min(3.0, next));
                    if (clamped <= 1.0) setVScroll(0);
                    return clamped;
                  }),
                onReset: () => {
                  setLaneScale(1.0);
                  setVScroll(0);
                },
              },
              {
                label: 'Vth',
                valueText: `${cfg.threshold_v.toFixed(2)} V`,
                accent: '#a78bfa',
                onStep: stepVth,
                onReset: () => updateCfg({ threshold_v: 1.65 }),
              },
            ]}
            traceWidth={traceWidth}
            onTraceWidthChange={setTraceWidth}
            tracePreviewColor="#f59e0b"
          />
        )}
      </div>

      <footer className="measurements-bar">
        <span className="meas-pill">
          {stream.logicFrame
            ? `${stream.logicFrame.lanes.length} ch · ${stream.logicFrame.num_samples} smp @ ${formatRate(stream.logicFrame.sample_rate_hz)} · ${activeDecoders.length} PD (${totalDecodedCount} ann)`
            : 'No capture yet'}
        </span>
        <span className="hint-text">Scroll to zoom · Drag to pan</span>
      </footer>
    </section>
  );
};
