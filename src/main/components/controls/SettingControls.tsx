import { useEffect, useMemo, useRef, useState } from "react";

import { fmt, type Messages } from "../../../shared/i18n";
import { formatCssFontFamily } from "../../../shared/lyricRender";
import {
  MIN_FPS_LIMIT, UNLIMITED_SLIDER_POSITION, FPS_TICK_MARKS,
  fpsSliderPosition, fpsLimitFromSlider, fpsLimitFromInput,
} from "../../../shared/fpsLimit";

export interface FontSizeControlProps {
  label?: string;
  value: number;
  min: number;
  max: number;
  unit?: string;
  inline?: boolean;
  inputTitle?: string;
  commitOnRelease?: boolean;
  onCommit: (next: number) => void;
}

export function FontSizeControl({
  label,
  value,
  min,
  max,
  unit = "px",
  inline = false,
  inputTitle,
  commitOnRelease = false,
  onCommit,
}: FontSizeControlProps) {
  const [draft, setDraft] = useState(String(value));
  const [dragValue, setDragValue] = useState<number | null>(null);
  const dragging = useRef(false);
  const pending = useRef(value);
  const finishDrag = () => {
    if (!dragging.current) return;
    dragging.current = false;
    setDragValue(null);
    if (pending.current !== value) {
      setDraft(String(pending.current));
      onCommit(pending.current);
    }
  };
  const rangeProps = {
    value: dragValue ?? value,
    onPointerDown: (e: React.PointerEvent<HTMLInputElement>) => {
      if (!commitOnRelease) return;
      dragging.current = true; pending.current = value;
      e.currentTarget.setPointerCapture(e.pointerId);
    },
    onPointerUp: finishDrag,
    onLostPointerCapture: finishDrag,
    onPointerCancel: () => { dragging.current = false; setDragValue(null); },
    onChange: (e: React.ChangeEvent<HTMLInputElement>) => {
      const next = Number(e.target.value);
      if (dragging.current && commitOnRelease) { pending.current = next; setDragValue(next); }
      else onCommit(next);
    },
  };

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const cancel = useRef(false);
  const commitDraft = () => {
    if (cancel.current) {
      cancel.current = false;
      return;
    }
    const parsed = Math.round(Number(draft));
    if (!Number.isFinite(parsed) || draft.trim() === "") {
      setDraft(String(value));
      return;
    }
    const clamped = Math.max(min, Math.min(max, parsed));
    setDraft(String(clamped));
    if (clamped !== value) {
      onCommit(clamped);
    }
  };

  const numBox = (
    <div className="size-input-wrap">
      <input
        type="number"
        className="size-num-input"
        min={min}
        max={max}
        value={dragValue !== null ? String(dragValue) : draft}
        title={inputTitle ?? `${min}~${max}`}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Enter") {
            e.preventDefault();
            (e.currentTarget as HTMLInputElement).blur();
          } else if (e.key === "Escape") {
            e.preventDefault();
            cancel.current = true;
            setDraft(String(value));
            (e.currentTarget as HTMLInputElement).blur();
          }
        }}
        onBlur={commitDraft}
      />
      <span className="size-unit">{unit}</span>
    </div>
  );

  if (inline) {
    return (
      <div className="inline-size-ctrl">
        <input
          type="range"
          min={min}
          max={max}
          {...rangeProps}
        />
        {numBox}
      </div>
    );
  }

  return (
    <div className="field">
      <div className="size-field-head">
        {label && <label>{label}</label>}
        {numBox}
      </div>
      <input
        type="range"
        min={min}
        max={max}
        {...rangeProps}
      />
    </div>
  );
}

// A drag only updates local preview state. Commit once at release/capture
// loss; keyboard adjustments use the normal debounced settings writer.
export function FpsLimitControl({ value, label, unlimited, onCommit }: {
  value: number | undefined;
  label: string;
  unlimited: string;
  onCommit: (next: number) => void;
}) {
  const [draft, setDraft] = useState<number | null>(null);
  const [inputDraft, setInputDraft] = useState<string | null>(null);
  const cancelInput = useRef(false);
  const dragging = useRef(false);
  const pending = useRef<number | null>(null);
  const position = draft ?? fpsSliderPosition(value);
  const limit = fpsLimitFromSlider(position);
  const display = limit === 0 ? unlimited : `${limit} FPS`;
  const commitLimit = (next: number) => {
    if (fpsSliderPosition(next) !== fpsSliderPosition(value)) onCommit(next);
  };
  const commit = (p: number) => commitLimit(fpsLimitFromSlider(p));
  const finish = () => {
    dragging.current = false;
    if (pending.current !== null) commit(pending.current);
    pending.current = null;
    setDraft(null);
  };
  const finishInput = () => {
    if (!cancelInput.current && inputDraft !== null) {
      const next = fpsLimitFromInput(inputDraft);
      if (next !== undefined) commitLimit(next);
    }
    cancelInput.current = false;
    setInputDraft(null);
  };
  return (
    <div className="fps-slider-control">
      <div className="fps-slider-track">
        <input
          type="range"
          min={MIN_FPS_LIMIT}
          max={UNLIMITED_SLIDER_POSITION}
          step={1}
          value={position}
          aria-label={label}
          aria-valuetext={display}
          onPointerDown={(e) => {
            dragging.current = true;
            pending.current = null;
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onChange={(e) => {
            const next = Number(e.target.value);
            if (dragging.current) {
              pending.current = next;
              setDraft(next);
            } else {
              commit(next);
            }
          }}
          onPointerUp={finish}
          onPointerCancel={finish}
          onLostPointerCapture={finish}
          onBlur={finish}
        />
        <div className="fps-slider-ticks" aria-hidden="true">
          {FPS_TICK_MARKS.map((mark) => {
            const major = mark === 30 || mark === 200 || mark === 400;
            const showLabel = major || mark === 120 || mark === 300;
            return (
              <span
                key={mark}
                title={`${mark} FPS`}
                className={`fps-tick ${major ? "major" : ""}`}
                style={{ left: `${(mark - MIN_FPS_LIMIT) / (UNLIMITED_SLIDER_POSITION - MIN_FPS_LIMIT) * 100}%` }}
              >
                {showLabel && <span className={`fps-tick-label ${major ? "" : "optional"}`}>{mark}</span>}
              </span>
            );
          })}
        </div>
      </div>
      <input
        className="fps-limit-input"
        type="text"
        inputMode="decimal"
        aria-label={`${label} (FPS)`}
        title={display}
        value={inputDraft ?? (limit === 0 ? "" : String(limit))}
        placeholder={unlimited}
        onChange={(e) => setInputDraft(e.target.value)}
        onBlur={finishInput}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Enter") {
            e.preventDefault();
            e.currentTarget.blur();
          } else if (e.key === "Escape") {
            e.preventDefault();
            cancelInput.current = true;
            e.currentTarget.blur();
          }
        }}
      />
    </div>
  );
}

export function ToggleSwitch({
  label,
  checked,
  onChange,
}: {
  label?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="switch">
      <input
        type="checkbox"
        aria-label={label}
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span className="switch-track" />
    </label>
  );
}

export interface FontPickerProps {
  label?: string;
  value: string;
  fonts: string[];
  t: Messages;
  onChange: (next: string) => void;
}

export function FontPicker({
  label,
  value,
  fonts,
  t,
  onChange,
}: FontPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const wrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, [open]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return fonts;
    return fonts.filter((f) => f.toLowerCase().includes(q));
  }, [fonts, query]);

  const primaryDisplay =
    value.split(",")[0].replace(/^['"]|['"]$/g, "").trim() || value;

  return (
    <div className="field font-picker" ref={wrapRef}>
      {label && <label>{label}</label>}
      <button
        type="button"
        className={`font-picker-trigger ${open ? "open" : ""}`}
        onClick={() => {
          setOpen((prev) => !prev);
          setQuery("");
        }}
      >
        <span
          className="font-picker-val"
          style={{ fontFamily: formatCssFontFamily(value) }}
        >
          {primaryDisplay}
        </span>
        <span style={{ fontSize: 10, color: "var(--muted)" }}>▼</span>
      </button>

      {open && (
        <div className="font-picker-popover">
          <input
            className="input"
            autoFocus
            placeholder={fmt(t.fontSearchPlaceholder, { count: fonts.length })}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === "Enter" && query.trim()) {
                const pick = filtered[0] ?? query.trim();
                onChange(pick);
                setOpen(false);
              } else if (e.key === "Escape") {
                setOpen(false);
              }
            }}
          />
          <div className="font-picker-list">
            {filtered.length === 0 ? (
              <button
                type="button"
                className="font-picker-option"
                onClick={() => {
                  if (query.trim()) onChange(query.trim());
                  setOpen(false);
                }}
              >
                {fmt(t.fontCustomApply, { query })}
              </button>
            ) : (
              filtered.map((f) => {
                const selected = primaryDisplay.toLowerCase() === f.toLowerCase();
                return (
                  <button
                    key={f}
                    type="button"
                    className={`font-picker-option ${selected ? "selected" : ""}`}
                    onClick={() => {
                      onChange(f);
                      setOpen(false);
                    }}
                  >
                    <span style={{ fontFamily: formatCssFontFamily(f) }}>{f}</span>
                    <span
                      style={{
                        fontFamily: formatCssFontFamily(f),
                        fontSize: 12,
                        color: "var(--muted)",
                      }}
                    >
                      {t.fontPreviewSample}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
