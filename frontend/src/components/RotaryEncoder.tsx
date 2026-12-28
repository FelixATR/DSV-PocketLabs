import React, { useRef, useState } from 'react';

export interface RotaryEncoderProps {
  label: string;
  valueText: string;
  accent?: string;
  /** Called with +1 (clockwise) or -1 (counter-clockwise) per detent tick */
  onStep: (delta: number) => void;
  /** Optional double-click reset action */
  onReset?: () => void;
  /** Pixels of drag per detent tick (lower = faster) */
  sensitivityPx?: number;
  title?: string;
}

const TICK_COUNT = 24;

export const RotaryEncoder: React.FC<RotaryEncoderProps> = ({
  label,
  valueText,
  accent = '#38bdf8',
  onStep,
  onReset,
  sensitivityPx = 14,
  title,
}) => {
  const [angleDeg, setAngleDeg] = useState(0);
  const [dragging, setDragging] = useState(false);

  const dragStateRef = useRef<{
    cx: number;
    cy: number;
    lastAngle: number;
    lastX: number;
    lastY: number;
    accumRad: number;
    accumPx: number;
  } | null>(null);

  const emitSteps = (steps: number) => {
    if (steps === 0) return;
    setAngleDeg((a) => (a + steps * 15) % 360);
    const dir = steps > 0 ? 1 : -1;
    const count = Math.min(8, Math.abs(steps));
    for (let i = 0; i < count; i++) {
      onStep(dir);
    }
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    const rect = e.currentTarget.getBoundingClientRect();
    const cx = rect.left + rect.width / 2;
    const cy = rect.top + rect.height / 2;
    dragStateRef.current = {
      cx,
      cy,
      lastAngle: Math.atan2(e.clientY - cy, e.clientX - cx),
      lastX: e.clientX,
      lastY: e.clientY,
      accumRad: 0,
      accumPx: 0,
    };
    setDragging(true);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const st = dragStateRef.current;
    if (!st) return;

    const rx = e.clientX - st.cx;
    const ry = e.clientY - st.cy;
    const dist = Math.hypot(rx, ry);

    // Circular knob turn when finger/cursor is on the rim; vertical/horizontal drag near center
    if (dist >= 14) {
      const curAngle = Math.atan2(ry, rx);
      let dAngle = curAngle - st.lastAngle;
      if (dAngle > Math.PI) dAngle -= Math.PI * 2;
      if (dAngle < -Math.PI) dAngle += Math.PI * 2;
      st.lastAngle = curAngle;
      st.accumRad += dAngle;

      const detentRad = (Math.PI * 2) / 22; // ~16.3 deg per detent
      const steps = Math.trunc(st.accumRad / detentRad);
      if (steps !== 0) {
        st.accumRad -= steps * detentRad;
        emitSteps(steps);
      }
    } else {
      const dx = e.clientX - st.lastX;
      const dy = e.clientY - st.lastY;
      st.accumPx += dx * 0.5 - dy;
      const steps = Math.trunc(st.accumPx / sensitivityPx);
      if (steps !== 0) {
        st.accumPx -= steps * sensitivityPx;
        emitSteps(steps);
      }
    }

    st.lastX = e.clientX;
    st.lastY = e.clientY;
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (dragStateRef.current) {
      try {
        e.currentTarget.releasePointerCapture(e.pointerId);
      } catch {
        // ignore
      }
      dragStateRef.current = null;
      setDragging(false);
    }
  };

  return (
    <div
      className={`rotary-card ${dragging ? 'rotary-dragging' : ''}`}
      title={title ?? `${label}: turn, drag, or scroll (double-click to reset)`}
    >
      <div className="rotary-label">{label}</div>
      <div
        className="rotary-dial-wrap"
        role="slider"
        aria-label={label}
        aria-valuetext={valueText}
        tabIndex={0}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        onDoubleClick={() => {
          if (onReset) {
            setAngleDeg(0);
            onReset();
          }
        }}
        onWheel={(e) => {
          e.preventDefault();
          e.stopPropagation();
          emitSteps(e.deltaY < 0 ? 1 : -1);
        }}
        onKeyDown={(e) => {
          if (e.key === 'ArrowUp' || e.key === 'ArrowRight') {
            e.preventDefault();
            emitSteps(1);
          } else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') {
            e.preventDefault();
            emitSteps(-1);
          }
        }}
      >
        <svg viewBox="0 0 64 64" className="rotary-svg" aria-hidden="true">
          {/* Outer detent tick ring */}
          {Array.from({ length: TICK_COUNT }, (_, i) => {
            const rad = (i / TICK_COUNT) * Math.PI * 2;
            const r0 = i % 3 === 0 ? 26.5 : 28;
            const r1 = 30.5;
            return (
              <line
                key={i}
                x1={32 + Math.cos(rad) * r0}
                y1={32 + Math.sin(rad) * r0}
                x2={32 + Math.cos(rad) * r1}
                y2={32 + Math.sin(rad) * r1}
                stroke={i % 6 === 0 ? accent : 'rgba(148,163,184,0.35)'}
                strokeWidth={i % 3 === 0 ? 1.4 : 0.9}
              />
            );
          })}

          {/* Knurled metallic encoder body */}
          <circle
            cx="32"
            cy="32"
            r="23"
            fill="#151f31"
            stroke={dragging ? accent : '#334155'}
            strokeWidth={dragging ? 2 : 1.5}
          />
          <circle
            cx="32"
            cy="32"
            r="17.5"
            fill="#0d1422"
            stroke="rgba(148,163,184,0.2)"
            strokeWidth="1"
          />

          {/* Rotating pointer / finger dimple */}
          <g transform={`rotate(${angleDeg} 32 32)`}>
            <line
              x1="32"
              y1="14"
              x2="32"
              y2="22"
              stroke={accent}
              strokeWidth="2.6"
              strokeLinecap="round"
            />
            <circle cx="32" cy="14" r="2.2" fill={accent} />
            <circle cx="32" cy="45" r="2.6" fill="#1e293b" stroke="rgba(148,163,184,0.22)" strokeWidth="0.9" />
          </g>
        </svg>
      </div>

      <div className="rotary-footer">
        <button
          type="button"
          className="rotary-step-btn"
          onClick={() => emitSteps(-1)}
          aria-label={`Decrease ${label}`}
        >
          −
        </button>
        <span className="rotary-val" style={{ color: accent }}>
          {valueText}
        </span>
        <button
          type="button"
          className="rotary-step-btn"
          onClick={() => emitSteps(1)}
          aria-label={`Increase ${label}`}
        >
          +
        </button>
      </div>
    </div>
  );
};
