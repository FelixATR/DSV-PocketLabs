import React, { useEffect, useRef } from 'react';
import { RotaryEncoder, type RotaryEncoderProps } from './RotaryEncoder';

export interface ControlPadProps {
  title: string;
  /** Optional channel/target pill switcher (e.g. CH1 / CH2 on scope) */
  targets?: {
    id: string;
    label: string;
    color: string;
    active: boolean;
    onSelect: () => void;
  }[];
  /** 4-way navigation callbacks */
  onPanLeft: () => void;
  onPanRight: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onResetView: () => void;
  upLabel?: string;
  downLabel?: string;
  leftLabel?: string;
  rightLabel?: string;
  /** Up to 4 rotary encoders */
  encoders: RotaryEncoderProps[];
  /** Signal stroke thickness in CSS px */
  traceWidth: number;
  onTraceWidthChange: (w: number) => void;
  tracePreviewColor?: string;
}

const HoldButton: React.FC<{
  onFire: () => void;
  className?: string;
  title?: string;
  children: React.ReactNode;
}> = ({ onFire, className, title, children }) => {
  const cbRef = useRef(onFire);
  cbRef.current = onFire;

  const timersRef = useRef<{ delay?: number; repeat?: number }>({});

  const stop = () => {
    if (timersRef.current.delay !== undefined) {
      window.clearTimeout(timersRef.current.delay);
      timersRef.current.delay = undefined;
    }
    if (timersRef.current.repeat !== undefined) {
      window.clearInterval(timersRef.current.repeat);
      timersRef.current.repeat = undefined;
    }
  };

  useEffect(() => stop, []);

  return (
    <button
      type="button"
      className={className}
      title={title}
      onPointerDown={(e) => {
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        cbRef.current();
        stop();
        timersRef.current.delay = window.setTimeout(() => {
          timersRef.current.repeat = window.setInterval(() => {
            cbRef.current();
          }, 70);
        }, 230);
      }}
      onPointerUp={stop}
      onPointerCancel={stop}
      onPointerLeave={stop}
    >
      {children}
    </button>
  );
};

export const ControlPad: React.FC<ControlPadProps> = ({
  title,
  targets,
  onPanLeft,
  onPanRight,
  onMoveUp,
  onMoveDown,
  onResetView,
  upLabel = 'Move up',
  downLabel = 'Move down',
  leftLabel = 'Pan left',
  rightLabel = 'Pan right',
  encoders,
  traceWidth,
  onTraceWidthChange,
  tracePreviewColor = '#38bdf8',
}) => {
  const stepWidth = (delta: number) => {
    const next = Math.round((traceWidth + delta) * 10) / 10;
    onTraceWidthChange(Math.max(0.8, Math.min(5.0, next)));
  };

  return (
    <aside className="control-pad-dock" aria-label={title}>
      <div className="pad-section-head">
        <span>{title}</span>
        {targets && targets.length > 0 && (
          <div className="pad-targets">
            {targets.map((t) => (
              <button
                key={t.id}
                type="button"
                className={`chip ${t.active ? 'chip-on' : ''}`}
                style={
                  t.active
                    ? { background: t.color, borderColor: t.color, color: '#06121f' }
                    : { borderColor: `${t.color}66`, color: t.color }
                }
                onClick={t.onSelect}
              >
                {t.label}
              </button>
            ))}
          </div>
        )}
      </div>

      {/* 4-Way Navigation D-Pad */}
      <div className="pad-dpad-box">
        <div className="dpad-grid">
          <span />
          <HoldButton onFire={onMoveUp} className="dpad-btn" title={upLabel}>
            ▲
          </HoldButton>
          <span />

          <HoldButton onFire={onPanLeft} className="dpad-btn" title={leftLabel}>
            ◀
          </HoldButton>
          <button
            type="button"
            className="dpad-btn dpad-center"
            onClick={onResetView}
            title="Reset zoom & position"
          >
            ◎
          </button>
          <HoldButton onFire={onPanRight} className="dpad-btn" title={rightLabel}>
            ▶
          </HoldButton>

          <span />
          <HoldButton onFire={onMoveDown} className="dpad-btn" title={downLabel}>
            ▼
          </HoldButton>
          <span />
        </div>
      </div>

      {/* Rotary Encoders */}
      <div className="pad-encoders-grid">
        {encoders.map((enc) => (
          <RotaryEncoder key={enc.label} {...enc} />
        ))}
      </div>

      {/* Signal Trace Width */}
      <div className="pad-width-box">
        <div className="pad-width-head">
          <span>TRACE W</span>
          <strong>{traceWidth.toFixed(1)} px</strong>
        </div>
        <div className="pad-width-preview">
          <span
            className="pad-width-line"
            style={{
              height: `${Math.max(1, traceWidth)}px`,
              background: tracePreviewColor,
              boxShadow: `0 0 6px ${tracePreviewColor}66`,
            }}
          />
        </div>
        <div className="pad-width-controls">
          <button
            type="button"
            className="rotary-step-btn"
            onClick={() => stepWidth(-0.3)}
            aria-label="Thinner trace"
          >
            −
          </button>
          <input
            type="range"
            min={0.8}
            max={5.0}
            step={0.2}
            value={traceWidth}
            onChange={(e) => onTraceWidthChange(Number(e.target.value))}
            aria-label="Trace width"
          />
          <button
            type="button"
            className="rotary-step-btn"
            onClick={() => stepWidth(0.3)}
            aria-label="Thicker trace"
          >
            +
          </button>
        </div>
      </div>
    </aside>
  );
};
