import { useRef, type KeyboardEvent, type PointerEvent } from "react";
import "./ResizeHandle.css";

export function ResizeHandle({ label, value, min, max, onChange, reverse = false, className = "" }: {
  label: string;
  value: number;
  min: number;
  max: number;
  onChange: (value: number) => void;
  reverse?: boolean;
  className?: string;
}) {
  const drag = useRef<{ x: number; value: number } | null>(null);
  const clamp = (next: number) => Math.min(max, Math.max(min, Math.round(next)));
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const direction = reverse ? -1 : 1;
    const next = event.key === "ArrowRight" ? value + 20 * direction
      : event.key === "ArrowLeft" ? value - 20 * direction
      : event.key === "Home" ? min
      : event.key === "End" ? max
      : null;
    if (next === null) return;
    event.preventDefault();
    onChange(clamp(next));
  };
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    drag.current = { x: event.clientX, value };
    event.currentTarget.setPointerCapture?.(event.pointerId);
    event.preventDefault();
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    onChange(clamp(drag.current.value + (event.clientX - drag.current.x) * (reverse ? -1 : 1)));
  };
  const onPointerUp = (event: PointerEvent<HTMLDivElement>) => {
    drag.current = null;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
  };
  return <div className={`resize-handle ${className}`.trim()} role="separator" aria-label={label} aria-description="Drag or use the left and right arrow keys to resize." title={`${label} · drag or use arrow keys`} aria-orientation="vertical" aria-valuemin={min} aria-valuemax={max} aria-valuenow={value} tabIndex={0} onKeyDown={onKeyDown} onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={onPointerUp} onPointerCancel={onPointerUp} />;
}
